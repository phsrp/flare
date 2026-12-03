//! AI chat, Quick AI and AI commands (Claude and Gemini), streamed over HTTPS with your own keys.
use super::*;
use crate::ui::ToastKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const API_VERSION: &str = "2026-10-21";
/// Models that accept server-side refusal fallbacks.
const FALLBACK_MODELS: [&str; 5] = ["claude-opus-5-5", "claude-opus-5", "claude-fable-5-2", "claude-fable-5-1", "claude-sonnet-5-5"];
const CLAUDE_MODELS: [(&str, &str); 4] = [("claude-opus-5-5", "Claude Opus 5.5"), ("claude-sonnet-5-5", "Claude Sonnet 5.5"), ("claude-haiku-5-5", "Claude Haiku 5.5"), ("claude-fable-5-2", "Claude Fable 5.2")];
const GEMINI_MODELS: [(&str, &str); 2] = [("gemini-2.5-flash", "Gemini 2.5 Flash"), ("gemini-2.5-pro", "Gemini 2.5 Pro")];
const COMMAND_SYSTEM: &str = "You are a writing and coding assistant inside a desktop launcher. Follow the instruction exactly. Never add preambles like \"Here is\".";

// ------------------------------------------------------------------ data
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiCommand {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub prompt: String,
    /// "detail" = show the result, "paste" = replace the selected text
    pub mode: String,
    /// Empty = the default model.
    pub model: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Message {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub error: bool,
}
impl Message {
    fn new(role: &str, content: impl Into<String>) -> Message {
        Message { role: role.into(), content: content.into(), ..Default::default() }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub model: String,
    pub messages: Vec<Message>,
    pub created: i64,
    pub updated: i64,
}

#[derive(Default)]
pub struct AiState {
    pub claude: Vec<(String, String)>,
    pub gemini: Vec<(String, String)>,
    models_rx: Option<Receiver<(Vec<(String, String)>, Vec<(String, String)>)>>,
    models_for: String,
}

fn sel() -> &'static str {
    "\n\nText:\n\"\"\"\n{selection}\n\"\"\""
}
fn default_commands() -> Vec<AiCommand> {
    let c = |id: &str, name: &str, icon: &str, mode: &str, prompt: &str| AiCommand { id: id.into(), name: name.into(), icon: icon.into(), mode: mode.into(), prompt: format!("{prompt}{}", sel()), model: String::new() };
    vec![
        c("ai-grammar", "Fix Spelling and Grammar", "SpellCheck", "paste", "Fix all spelling and grammar mistakes in the text. Keep the meaning, tone, language and formatting the same. Reply with only the corrected text, nothing else."),
        c("ai-improve", "Improve Writing", "PenLine", "detail", "Improve the writing of the text: make it clearer, more concise and better structured while keeping the meaning and language. Reply with only the improved text."),
        c("ai-shorter", "Make Shorter", "Minimize2", "detail", "Make the text noticeably shorter while keeping its key points and tone. Reply with only the new text."),
        c("ai-longer", "Make Longer", "Maximize2", "detail", "Expand the text with more detail while keeping its tone. Reply with only the new text."),
        c("ai-professional", "Change Tone to Professional", "Briefcase", "detail", "Rewrite the text in a professional tone. Reply with only the rewritten text."),
        c("ai-friendly", "Change Tone to Friendly", "Smile", "detail", "Rewrite the text in a warm, friendly tone. Reply with only the rewritten text."),
        c("ai-summarize", "Summarize", "AlignLeft", "detail", "Summarize the text in a few concise bullet points."),
        c("ai-explain", "Explain This in Simple Terms", "Lightbulb", "detail", "Explain the following in simple terms that anyone can understand."),
        c("ai-explain-code", "Explain Code Step by Step", "Code", "detail", "Explain what this code does, step by step, in Markdown."),
        c("ai-bugs", "Find Bugs in Code", "Bug", "detail", "Review this code and point out bugs, edge cases and improvements. Use Markdown with code blocks for fixes."),
        c("ai-comments", "Add Comments to Code", "MessageSquareCode", "detail", "Add concise, useful comments to this code. Reply with only the commented code in one code block."),
        c("ai-actions", "Create Action Items", "ListChecks", "detail", "Extract the action items from the text as a Markdown checklist."),
        c("ai-translate-en", "Translate to English", "Languages", "detail", "Translate the text to English. Reply with only the translation."),
        c("ai-reply", "Write a Reply", "Reply", "detail", "Write a short, helpful reply to this message, in the same language."),
        c("ai-tweet", "Rephrase as Tweet", "AtSign", "detail", "Rephrase the text as an engaging tweet under 280 characters. Reply with only the tweet."),
        c("ai-regex", "Regex Generator", "Regex", "detail", "Write a regular expression for the description below. Give the regex in a code block followed by a one-paragraph explanation."),
    ]
}

pub fn is_gemini(model: &str) -> bool {
    let m = model.to_lowercase();
    m.starts_with("gemini") || m.starts_with("gemma") || m.starts_with("learnlm")
}

// ------------------------------------------------------------------ streaming
pub struct Keys {
    pub anthropic: String,
    pub gemini: String,
    pub mcp: String,
}
pub fn keys(app: &Flare) -> Keys {
    Keys { anthropic: app.s.anthropic_key.clone(), gemini: app.s.gemini_key.clone(), mcp: app.s.mcp_servers.clone() }
}

pub struct Req {
    pub model: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub effort: String,
    pub web_search: bool,
    /// Let @mentioned MCP servers lend their tools.
    pub mcp: bool,
}

pub enum Ev {
    Chunk(String),
    Approve { server: String, title: String, input: String, reply: Sender<bool> },
    Done { text: String, cancelled: bool },
    Error(String),
}

pub struct Stream {
    rx: Receiver<Ev>,
    cancel: Arc<AtomicBool>,
}
impl Stream {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(20))).timeout_global(None).build().into())
}

/// Start streaming a reply in the background.
pub fn start(app: &Flare, req: Req) -> Stream {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let k = keys(app);
    let ctx = app.ctx.clone();
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let tx2 = tx.clone();
        let ctx2 = ctx.clone();
        let mut emit = move |s: &str| {
            let _ = tx2.send(Ev::Chunk(s.to_string()));
            ctx2.request_repaint();
        };
        let tx3 = tx.clone();
        let ctx3 = ctx.clone();
        let c3 = c2.clone();
        let ask = move |t: &super::mcp::Tool, input: &Value| -> bool {
            let (rtx, rrx) = channel();
            let args = input.to_string();
            let args = if args.chars().count() > 300 { format!("{}…", args.chars().take(300).collect::<String>()) } else { args };
            let _ = tx3.send(Ev::Approve { server: t.server.clone(), title: t.title.clone(), input: args, reply: rtx });
            ctx3.request_repaint();
            loop {
                match rrx.recv_timeout(Duration::from_millis(200)) {
                    Ok(v) => return v,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return false,
                    Err(_) if c3.load(Ordering::Relaxed) => return false,
                    Err(_) => {}
                }
            }
        };
        let r = run(&req, &k, &mut emit, &ask, &c2);
        let ev = match r {
            Ok((text, cancelled)) => Ev::Done { text, cancelled },
            Err(_) if c2.load(Ordering::Relaxed) => Ev::Done { text: String::new(), cancelled: true },
            Err(e) => Ev::Error(e),
        };
        let _ = tx.send(ev);
        ctx.request_repaint();
    });
    Stream { rx, cancel }
}

/// Run a request to the end on this thread (dictation cleanup, chat titles).
pub fn complete(k: &Keys, req: &Req) -> Result<String, String> {
    let cancel = AtomicBool::new(false);
    let r = run(req, k, &mut |_| {}, &|_, _| false, &cancel)?;
    Ok(r.0)
}

fn run(req: &Req, k: &Keys, emit: &mut dyn FnMut(&str), ask: &dyn Fn(&super::mcp::Tool, &Value) -> bool, cancel: &AtomicBool) -> Result<(String, bool), String> {
    if is_gemini(&req.model) { gemini(req, &k.gemini, emit, cancel) } else { claude(req, k, emit, ask, cancel) }
}

fn data_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (mime, data) = rest.split_once(";base64,")?;
    Some((mime.to_string(), data.to_string()))
}

fn to_claude(messages: &[Message]) -> Vec<Value> {
    messages
        .iter()
        .filter(|m| !m.content.is_empty() || !m.images.is_empty())
        .map(|m| {
            let text = match &m.context {
                Some(c) => format!("{}\n\n<attached>\n{c}\n</attached>", m.content),
                None => m.content.clone(),
            };
            if m.images.is_empty() || m.role != "user" {
                return json!({ "role": m.role, "content": text });
            }
            let mut blocks: Vec<Value> = m.images.iter().filter_map(|u| data_url(u)).map(|(mime, data)| json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } })).collect();
            blocks.push(json!({ "type": "text", "text": if text.is_empty() { "Describe this image.".to_string() } else { text } }));
            json!({ "role": "user", "content": blocks })
        })
        .collect()
}

fn friendly_error(status: u16, msg: &str, model: &str) -> String {
    let l = msg.to_lowercase();
    if status == 401 || l.contains("api key not valid") || l.contains("invalid x-api-key") || l.contains("api_key_invalid") {
        return format!("Your API key was rejected. Check it in Settings → AI.

{msg}");
    }
    if status == 404 || l.contains("not found") {
        return format!("Model \"{model}\" isn't available for your key. Open Settings → AI and pick another model.\n\n{msg}");
    }
    if status == 429 {
        return "Rate limited by the provider. Wait a moment and try again.".into();
    }
    if status == 529 {
        return "The provider is overloaded right now. Try again in a moment.".into();
    }
    msg.to_string()
}

fn error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or_else(|| body.chars().take(400).collect())
}

/// Read Server-Sent Events, calling `on` with each JSON payload. Stops early when cancelled.
fn read_sse(resp: ureq::http::Response<ureq::Body>, cancel: &AtomicBool, on: &mut dyn FnMut(Value) -> Result<(), String>) -> Result<bool, String> {
    let mut reader = BufReader::new(resp.into_body().into_reader());
    let mut line = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(true);
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return Ok(false),
            Ok(_) => {
                if let Some(data) = line.trim_end().strip_prefix("data:") {
                    let data = data.trim();
                    if data.is_empty() || data == "[DONE]" {
                        continue;
                    }
                    if let Ok(v) = serde_json::from_str::<Value>(data) {
                        on(v)?;
                    }
                }
            }
            Err(e) => {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(true);
                }
                return Err(format!("Connection lost: {e}"));
            }
        }
    }
}

struct Turn {
    blocks: Vec<Value>,
    bad_input: Vec<bool>,
    stop: String,
}

fn claude_turn(body: &Value, key: &str, beta: bool, emit: &mut dyn FnMut(&str), cancel: &AtomicBool) -> Result<(Turn, bool), String> {
    let mut rq = agent().post("https://api.anthropic.com/v1/messages").header("x-api-key", key).header("anthropic-version", API_VERSION).header("content-type", "application/json");
    if beta {
        rq = rq.header("anthropic-beta", "server-side-fallback-2026-07-01");
    }
    let mut resp = rq.send_json(body).map_err(|e| format!("Couldn't reach Claude: {e}"))?;
    let status = resp.status().as_u16();
    let model = body["model"].as_str().unwrap_or_default();
    if status != 200 {
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(friendly_error(status, &error_message(&text), model));
    }
    let mut turn = Turn { blocks: vec![], bad_input: vec![], stop: String::new() };
    let mut partial: Vec<String> = vec![];
    let cancelled = read_sse(resp, cancel, &mut |ev| {
        match ev["type"].as_str().unwrap_or_default() {
            "content_block_start" => {
                let i = ev["index"].as_u64().unwrap_or(0) as usize;
                while turn.blocks.len() <= i {
                    turn.blocks.push(Value::Null);
                    turn.bad_input.push(false);
                    partial.push(String::new());
                }
                turn.blocks[i] = ev["content_block"].clone();
            }
            "content_block_delta" => {
                let i = ev["index"].as_u64().unwrap_or(0) as usize;
                let Some(b) = turn.blocks.get_mut(i) else { return Ok(()) };
                let d = &ev["delta"];
                match d["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        let s = d["text"].as_str().unwrap_or_default();
                        let cur = b["text"].as_str().unwrap_or_default().to_string();
                        b["text"] = Value::String(cur + s);
                        emit(s);
                    }
                    "input_json_delta" => partial[i].push_str(d["partial_json"].as_str().unwrap_or_default()),
                    "thinking_delta" => {
                        let cur = b["thinking"].as_str().unwrap_or_default().to_string();
                        b["thinking"] = Value::String(cur + d["thinking"].as_str().unwrap_or_default());
                    }
                    "signature_delta" => b["signature"] = d["signature"].clone(),
                    "citations_delta" => {
                        if !b["citations"].is_array() {
                            b["citations"] = json!([]);
                        }
                        if let Some(a) = b["citations"].as_array_mut() {
                            a.push(d["citation"].clone());
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let i = ev["index"].as_u64().unwrap_or(0) as usize;
                if let Some(p) = partial.get(i).filter(|p| !p.is_empty()) {
                    match serde_json::from_str::<Value>(p) {
                        Ok(v) if v.is_object() => turn.blocks[i]["input"] = v,
                        _ => {
                            turn.blocks[i]["input"] = json!({});
                            turn.bad_input[i] = true;
                        }
                    }
                }
            }
            "message_delta" => {
                if let Some(s) = ev["delta"]["stop_reason"].as_str() {
                    turn.stop = s.to_string();
                }
            }
            "error" => return Err(friendly_error(0, ev["error"]["message"].as_str().unwrap_or("Stream error"), model)),
            _ => {}
        }
        Ok(())
    })?;
    turn.blocks.retain(|b| !b.is_null());
    Ok((turn, cancelled))
}

fn claude(req: &Req, k: &Keys, emit: &mut dyn FnMut(&str), ask: &dyn Fn(&super::mcp::Tool, &Value) -> bool, cancel: &AtomicBool) -> Result<(String, bool), String> {
    if k.anthropic.is_empty() {
        return Err("Add your Claude API key in Settings → AI.".into());
    }
    let mut full = String::new();
    let mut out = |s: &str, full: &mut String| {
        full.push_str(s);
        emit(s);
    };
    let model = req.model.as_str();
    let mut tools: Vec<Value> = vec![];
    if req.web_search {
        tools.push(json!({ "type": "web_search_20260209", "name": "web_search", "max_uses": 5 }));
    }
    // MCP: servers @mentioned in your latest message lend their tools for this request.
    let mut mcp_tools = vec![];
    if req.mcp {
        let _ = super::mcp::configure(&k.mcp);
        let last = req.messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();
        let wanted = super::mcp::mentioned(&last);
        if !wanted.is_empty() {
            let (t, errors) = super::mcp::tools_for(&wanted);
            if !errors.is_empty() {
                out(&format!("> ⚠️ Couldn't start {}\n\n", errors.join("; ")), &mut full);
            }
            mcp_tools = t;
        }
    }
    for t in &mcp_tools {
        tools.push(json!({ "name": t.name, "description": t.description, "input_schema": t.input_schema, "eager_input_streaming": true }));
    }
    let mut body = json!({ "model": model, "max_tokens": 64000, "stream": true });
    if !(model.starts_with("claude-haiku-4") || model.starts_with("claude-3")) {
        body["output_config"] = json!({ "effort": if req.effort.is_empty() { "low" } else { req.effort.as_str() } });
    }
    if !req.system.is_empty() {
        body["system"] = Value::String(req.system.clone());
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
    }
    let beta = FALLBACK_MODELS.contains(&model);
    if beta {
        body["fallbacks"] = json!("default");
    }
    let mut messages = to_claude(&req.messages);
    // Tool loop: keep going while Claude asks for tools (or the server pauses a long turn).
    for _ in 0..12 {
        body["messages"] = Value::Array(messages.clone());
        let (turn, cancelled) = claude_turn(&body, &k.anthropic, beta, &mut |s| out(s, &mut full), cancel)?;
        if cancelled {
            return Ok((full, true));
        }
        match turn.stop.as_str() {
            "refusal" => {
                out("\n\n_The model declined this request._", &mut full);
                break;
            }
            // Never run tool calls from a cut-off response: their input may be incomplete.
            "max_tokens" => {
                out("\n\n_(response truncated)_", &mut full);
                break;
            }
            "pause_turn" => {
                messages.push(json!({ "role": "assistant", "content": turn.blocks }));
                continue;
            }
            "tool_use" => {}
            _ => break,
        }
        let calls: Vec<(usize, &Value)> = turn.blocks.iter().enumerate().filter(|(_, b)| b["type"] == "tool_use").collect();
        if calls.is_empty() {
            break;
        }
        let mut results = vec![];
        for (i, b) in calls {
            let name = b["name"].as_str().unwrap_or_default();
            let id = b["id"].clone();
            let input = &b["input"];
            let (text, is_error) = match mcp_tools.iter().find(|t| t.name == name) {
                None => (format!("Unknown tool {name}."), true),
                Some(_) if turn.bad_input[i] || !input.is_object() => ("INVALID_JSON: the tool input was not a JSON object. Try the call again.".to_string(), true),
                Some(t) => {
                    let sep = if !full.is_empty() && !full.ends_with('\n') { "\n\n" } else { "" };
                    out(&format!("{sep}> 🔧 {} › {}\n\n", t.server, t.title), &mut full);
                    // Read-only tools run on their own; anything that could change something asks first.
                    if t.read_only || ask(t, input) {
                        super::mcp::call(t, input)
                    } else {
                        ("The user declined this action. Do not retry it; continue without it or ask the user.".to_string(), true)
                    }
                }
            };
            let mut r = json!({ "type": "tool_result", "tool_use_id": id, "content": text });
            if is_error {
                r["is_error"] = json!(true);
            }
            results.push(r);
            if cancel.load(Ordering::Relaxed) {
                return Ok((full, true));
            }
        }
        // Append-only: the assistant turn goes back exactly as received (thinking blocks included).
        messages.push(json!({ "role": "assistant", "content": turn.blocks }));
        messages.push(json!({ "role": "user", "content": results }));
    }
    Ok((full, false))
}

fn gemini(req: &Req, key: &str, emit: &mut dyn FnMut(&str), cancel: &AtomicBool) -> Result<(String, bool), String> {
    if key.is_empty() {
        return Err("Add your Gemini API key in Settings → AI.".into());
    }
    let contents: Vec<Value> = req
        .messages
        .iter()
        .filter(|m| !m.content.is_empty() || !m.images.is_empty())
        .map(|m| {
            let mut parts: Vec<Value> = m.images.iter().filter_map(|u| data_url(u)).map(|(mime, data)| json!({ "inlineData": { "mimeType": mime, "data": data } })).collect();
            let text = match &m.context {
                Some(c) => format!("{}\n\n<attached>\n{c}\n</attached>", m.content),
                None => m.content.clone(),
            };
            if !text.is_empty() {
                parts.push(json!({ "text": text }));
            }
            json!({ "role": if m.role == "assistant" { "model" } else { "user" }, "parts": parts })
        })
        .collect();
    let mut body = json!({ "contents": contents });
    if !req.system.is_empty() {
        body["systemInstruction"] = json!({ "parts": [{ "text": req.system }] });
    }
    if req.web_search {
        body["tools"] = json!([{ "googleSearch": {} }]);
    }
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse", req.model);
    let mut resp = agent().post(&url).header("x-goog-api-key", key).header("content-type", "application/json").send_json(&body).map_err(|e| format!("Couldn't reach Gemini: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(friendly_error(status, &error_message(&text), &req.model));
    }
    let mut full = String::new();
    let cancelled = read_sse(resp, cancel, &mut |v| {
        if let Some(e) = v.get("error") {
            return Err(friendly_error(e["code"].as_u64().unwrap_or(0) as u16, e["message"].as_str().unwrap_or("error"), &req.model));
        }
        for p in v["candidates"][0]["content"]["parts"].as_array().into_iter().flatten() {
            if p["thought"].as_bool() == Some(true) {
                continue;
            }
            if let Some(t) = p["text"].as_str() {
                full.push_str(t);
                emit(t);
            }
        }
        Ok(())
    })?;
    Ok((full, cancelled))
}

/// Model lists for your keys (falls back to the built-in lists).
fn fetch_models(k: &Keys) -> (Vec<(String, String)>, Vec<(String, String)>) {
    let mut claude: Vec<(String, String)> = CLAUDE_MODELS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let mut gemini: Vec<(String, String)> = GEMINI_MODELS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    if !k.anthropic.is_empty() {
        if let Ok(mut r) = agent().get("https://api.anthropic.com/v1/models?limit=100").header("x-api-key", &k.anthropic).header("anthropic-version", API_VERSION).call() {
            if r.status().as_u16() == 200 {
                if let Ok(v) = r.body_mut().read_json::<Value>() {
                    let list: Vec<(String, String)> = v["data"].as_array().into_iter().flatten().filter_map(|m| Some((m["id"].as_str()?.to_string(), m["display_name"].as_str().or(m["id"].as_str())?.to_string()))).collect();
                    if !list.is_empty() {
                        claude = list;
                    }
                }
            }
        }
    }
    if !k.gemini.is_empty() {
        if let Ok(mut r) = agent().get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=200").header("x-goog-api-key", &k.gemini).call() {
            if r.status().as_u16() == 200 {
                if let Ok(v) = r.body_mut().read_json::<Value>() {
                    let list: Vec<(String, String)> = v["models"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|m| {
                            let methods = m["supportedGenerationMethods"].as_array();
                            if methods.is_some_and(|a| !a.is_empty() && !a.iter().any(|x| x == "generateContent")) {
                                return None;
                            }
                            let id = m["name"].as_str()?.trim_start_matches("models/").to_string();
                            let l = id.to_lowercase();
                            if !l.starts_with("gemini") || ["embedding", "tts", "image", "audio", "live"].iter().any(|w| l.contains(w)) {
                                return None;
                            }
                            Some((id.clone(), m["displayName"].as_str().unwrap_or(&id).to_string()))
                        })
                        .collect();
                    if !list.is_empty() {
                        gemini = list;
                    }
                }
            }
        }
    }
    (claude, gemini)
}

pub fn refresh_models(app: &mut Flare) {
    let k = keys(app);
    app.st.ai.models_for = format!("{}|{}", k.anthropic.len(), k.gemini.len());
    let (tx, rx) = channel();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(fetch_models(&k));
        ctx.request_repaint();
    });
    app.st.ai.models_rx = Some(rx);
}

pub fn model_options(app: &Flare) -> Vec<(String, String)> {
    let a = &app.st.ai;
    let claude = if a.claude.is_empty() { CLAUDE_MODELS.iter().map(|(x, y)| (x.to_string(), y.to_string())).collect() } else { a.claude.clone() };
    let gemini = if a.gemini.is_empty() { GEMINI_MODELS.iter().map(|(x, y)| (x.to_string(), y.to_string())).collect() } else { a.gemini.clone() };
    let mut out: Vec<(String, String)> = claude.into_iter().map(|(id, n)| (id, format!("Claude · {}", n.trim_start_matches("Claude ")))).collect();
    out.extend(gemini.into_iter().map(|(id, n)| (id, format!("Gemini · {}", n.trim_start_matches("Gemini ")))));
    out
}
pub fn model_name(app: &Flare, id: &str) -> String {
    model_options(app).into_iter().find(|o| o.0 == id).map(|o| o.1).unwrap_or_else(|| id.to_string())
}

fn needs_key(app: &Flare, model: &str) -> Option<&'static str> {
    if is_gemini(model) {
        app.s.gemini_key.is_empty().then_some("Gemini")
    } else {
        app.s.anthropic_key.is_empty().then_some("Claude")
    }
}

fn missing_key_view(provider: &str) -> View {
    let mut v = View::detail(
        "ai-key",
        "API key needed",
        t("KeyRound", Tint::Orange),
        format!("## Add your {provider} API key\n\nFlare talks to {provider} directly with your own key. Nothing goes through a middleman.\n\n- **Claude:** get a key at console.anthropic.com → API Keys\n- **Gemini:** get a key at aistudio.google.com → Get API key\n\nPress **Enter** to open Settings → AI."),
    );
    if let Body::Detail(d) = &mut v.body {
        d.actions.push(Action::new("Open AI Settings", l("Settings"), |app| {
            app.pop();
            super::run_command(app, "settings", Opts { query: Some("ai".into()), ..Default::default() });
        }));
    }
    v
}

// ------------------------------------------------------------------ setup
pub fn init(app: &mut Flare) {
    app.st.ai_commands = crate::store::load_or("ai-commands", default_commands);
    refresh_models(app);
}

pub fn tick(app: &mut Flare) {
    if let Some(rx) = &app.st.ai.models_rx {
        if let Ok((c, g)) = rx.try_recv() {
            app.st.ai.claude = c;
            app.st.ai.gemini = g;
            app.st.ai.models_rx = None;
        }
    }
    // Keys changed in Settings: fetch the model lists again.
    let now = format!("{}|{}", app.s.anthropic_key.len(), app.s.gemini_key.len());
    if app.st.ai.models_rx.is_none() && now != app.st.ai.models_for {
        refresh_models(app);
    }
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("quick-ai", "Ask AI", "Quick AI", t("Sparkles", Tint::Purple), &["ai", "question", "claude", "gemini", "gpt"], |app, o| match o.query.filter(|q| !q.trim().is_empty()) {
        Some(q) => {
            let v = quick_view(app, &q);
            app.push(v);
        }
        None => app.push(ask_form()),
    }));
    v.push(cmd("ai-chat", "AI Chat", "AI", t("MessagesSquare", Tint::Purple), &["chat", "claude", "gemini", "conversation", "gpt"], |app, o| {
        let v = chat_view(app, None, o);
        app.push(v);
    }));
    v.push(cmd("ai-chat-history", "AI Chat History", "AI", t("History", Tint::Purple), &["conversations"], |app, _| app.push(history_view())));
    v.push(cmd("ai-commands", "Search AI Commands", "AI", t("Wand2", Tint::Purple), &["ai", "prompts"], |app, _| app.push(commands_view())));
    v.push(cmd("create-ai-command", "Create AI Command", "AI", t("WandSparkles", Tint::Purple), &["prompt"], |app, _| {
        let f = command_form(app, None);
        app.push(f);
    }));
    v.push(cmd("translate", "Translate", "AI", t("Languages", Tint::Purple), &["language", "spanish", "french", "german"], |app, _| {
        app.push(arguments_form("Translate", t("Languages", Tint::Purple), vec![("Text".into(), false), ("To language (default English)".into(), true)], "Translate", |app, vals| {
            let lang = if vals[1].trim().is_empty() { "English".to_string() } else { vals[1].trim().to_string() };
            let c = AiCommand { name: "Translate".into(), icon: "Languages".into(), mode: "detail".into(), prompt: format!("Translate the text to {lang}. Reply with only the translation.{}", sel()), ..Default::default() };
            let v = command_view(app, &c, &vals[0], false);
            app.replace(v);
        }));
    }));
}

// ------------------------------------------------------------------ conversation view (Quick AI, AI commands, chat)
#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Quick,
    Command,
    Chat,
}

pub struct Convo {
    kind: Kind,
    chat: Chat,
    stream: Option<Stream>,
    live: Option<String>,
    system: String,
    web: bool,
    /// AI command: name, the text it ran on, whether that was your selection, replace-selection mode.
    cmd_name: String,
    original: String,
    from_selection: bool,
    paste_mode: bool,
    pending_images: Vec<String>,
    pending_text: String,
    query: String,
    seen_model: String,
    title_stream: Option<(Stream, String)>,
    started: bool,
    send_on_open: Option<String>,
}

impl Convo {
    fn new(kind: Kind, model: &str) -> Convo {
        Convo {
            kind,
            chat: Chat { title: "New Chat".into(), model: model.into(), created: crate::store::now_ms(), ..Default::default() },
            stream: None,
            live: None,
            system: String::new(),
            web: false,
            cmd_name: String::new(),
            original: String::new(),
            from_selection: false,
            paste_mode: false,
            pending_images: vec![],
            pending_text: String::new(),
            query: String::new(),
            seen_model: model.into(),
            title_stream: None,
            started: false,
            send_on_open: None,
        }
    }
    fn last_answer(&self) -> String {
        self.chat.messages.iter().rev().find(|m| m.role == "assistant" && !m.error).map(|m| m.content.clone()).unwrap_or_default()
    }
    fn generate(&mut self, app: &mut Flare) {
        let effort = match (self.kind, app.s.ai_effort.as_str()) {
            (Kind::Chat, "low") => "medium".to_string(),
            (_, e) => e.to_string(),
        };
        let web = if self.kind == Kind::Chat { self.web } else { app.s.ai_web_search };
        let system = if self.system.is_empty() { app.s.ai_system_prompt.clone() } else { self.system.clone() };
        self.stream = Some(start(app, Req { model: self.chat.model.clone(), system, messages: self.chat.messages.clone(), effort, web_search: web, mcp: self.kind == Kind::Chat }));
        self.live = Some(String::new());
        app.loading = true;
    }
    fn send(&mut self, app: &mut Flare, text: &str) {
        let text = text.trim();
        if text.is_empty() && self.pending_images.is_empty() {
            return;
        }
        if self.stream.is_some() {
            app.fail("Wait for the current response, or press Ctrl+. to stop");
            return;
        }
        let mut m = Message::new("user", text);
        m.images = std::mem::take(&mut self.pending_images);
        if !self.pending_text.is_empty() {
            m.context = Some(std::mem::take(&mut self.pending_text));
        }
        self.chat.messages.push(m);
        self.generate(app);
    }
    fn regenerate(&mut self, app: &mut Flare) {
        self.stream = None;
        if self.chat.messages.last().is_some_and(|m| m.role == "assistant") {
            self.chat.messages.pop();
        }
        if !self.chat.messages.is_empty() {
            self.generate(app);
        }
    }
    fn save(&mut self) {
        if self.kind != Kind::Chat || self.chat.messages.is_empty() {
            return;
        }
        self.chat.updated = crate::store::now_ms();
        if self.chat.id.is_empty() {
            self.chat.id = crate::store::uid("chat");
        }
        let mut all: Vec<Chat> = crate::store::load("chats");
        match all.iter_mut().find(|c| c.id == self.chat.id) {
            Some(c) => *c = self.chat.clone(),
            None => all.push(self.chat.clone()),
        }
        crate::store::save("chats", &all);
    }
    fn finish(&mut self, app: &mut Flare, text: String, cancelled: bool, error: Option<String>) {
        self.stream = None;
        self.live = None;
        app.loading = false;
        let model = Some(self.chat.model.clone());
        match error {
            Some(e) => self.chat.messages.push(Message { role: "assistant".into(), content: format!("> ⚠️ {e}"), model, error: true, ..Default::default() }),
            None => {
                let content = if text.trim().is_empty() && !cancelled { "_(no response)_".to_string() } else { text.clone() };
                self.chat.messages.push(Message { role: "assistant".into(), content, model, ..Default::default() });
                if self.kind == Kind::Command && self.paste_mode && self.from_selection && !cancelled && !text.trim().is_empty() {
                    app.paste_text(text.trim());
                }
            }
        }
        if self.kind == Kind::Chat {
            if self.chat.title == "New Chat" {
                let first = self.chat.messages.iter().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();
                self.chat.title = first.chars().take(50).collect();
                if self.chat.title.trim().is_empty() {
                    self.chat.title = "New Chat".into();
                }
                let req = Req {
                    model: self.chat.model.clone(),
                    system: String::new(),
                    messages: vec![Message::new("user", format!("Give a 2-5 word title for a chat that starts with this message. Reply with the title only, no quotes.\n\n{}", first.chars().take(1000).collect::<String>()))],
                    effort: "low".into(),
                    web_search: false,
                    mcp: false,
                };
                self.title_stream = Some((start(app, req), String::new()));
            }
            self.save();
        }
    }
    fn attach_clipboard_image(&mut self, app: &mut Flare) {
        let img = app.st.clip.list.iter().find(|e| e.kind == "image").and_then(|e| e.image.clone());
        match img.and_then(|p| image_data_url(&p)) {
            Some(u) => {
                self.pending_images.push(u);
                app.ok("Image attached");
            }
            None => app.fail("No image in clipboard history"),
        }
    }
    fn attach_clipboard_text(&mut self, app: &mut Flare) {
        match app.st.clip.list.iter().find(|e| e.kind != "image" && e.kind != "file").map(|e| e.text.clone()) {
            Some(t) => {
                self.pending_text = t;
                app.ok("Text attached");
            }
            None => app.fail("No text in clipboard history"),
        }
    }
}

/// An image file or data URL as a data URL, at most 1280 px (plenty for vision, cheaper on tokens).
pub fn image_data_url(src: &str) -> Option<String> {
    use base64::Engine;
    if src.starts_with("data:") {
        return Some(src.to_string());
    }
    let img = image::open(src).ok()?;
    let img = if img.width() > 1280 || img.height() > 1280 { img.thumbnail(1280, 1280) } else { img };
    let mut buf = std::io::Cursor::new(vec![]);
    img.write_to(&mut buf, image::ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(buf.into_inner())))
}

/// Run `f` on the conversation view on top of the stack (with its search text).
fn with_convo<R>(app: &mut Flare, f: impl FnOnce(&mut Convo, &mut Flare, &mut String) -> R) -> Option<R> {
    let mut v = app.stack.pop()?;
    let mut out = None;
    if let Body::Custom(c) = &mut v.body {
        if let Some(cv) = c.as_any().downcast_mut::<Convo>() {
            out = Some(f(cv, app, &mut v.query));
        }
    }
    app.stack.push(v);
    out
}

impl Custom for Convo {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn accessory(&mut self, app: &mut Flare, value: &str) {
        if value == self.seen_model {
            return;
        }
        self.seen_model = value.to_string();
        self.chat.model = value.to_string();
        match self.kind {
            Kind::Chat => self.save(),
            _ => self.regenerate(app),
        }
    }
    fn tick(&mut self, app: &mut Flare) {
        if !self.started {
            self.started = true;
            if let Some(q) = self.send_on_open.take() {
                self.send(app, &q);
            } else if self.kind != Kind::Chat && !self.chat.messages.is_empty() {
                self.generate(app);
            }
        }
        let mut done: Option<(String, bool, Option<String>)> = None;
        if let Some(s) = &self.stream {
            while let Ok(ev) = s.rx.try_recv() {
                match ev {
                    Ev::Chunk(t) => self.live.get_or_insert_with(String::new).push_str(&t),
                    Ev::Approve { server, title, input, reply } => {
                        app.confirm(&format!("Let Claude use “{title}”?"), &format!("From @{server}. This tool can make changes.\n{input}"), "Allow", false, move |_| {
                            let _ = reply.send(true);
                        });
                    }
                    Ev::Done { text, cancelled } => done = Some((text, cancelled, None)),
                    Ev::Error(e) => done = Some((self.live.clone().unwrap_or_default(), false, Some(e))),
                }
            }
        }
        if let Some((text, cancelled, err)) = done {
            // Keep what streamed before an error.
            if let Some(e) = &err {
                if !text.is_empty() {
                    self.chat.messages.push(Message { role: "assistant".into(), content: text.clone(), model: Some(self.chat.model.clone()), ..Default::default() });
                }
                self.finish(app, String::new(), false, Some(e.clone()));
            } else {
                self.finish(app, text, cancelled, None);
            }
        }
        let mut title_done = None;
        if let Some((s, buf)) = &mut self.title_stream {
            while let Ok(ev) = s.rx.try_recv() {
                match ev {
                    Ev::Chunk(t) => buf.push_str(&t),
                    Ev::Done { text, .. } => title_done = Some(Some(text)),
                    Ev::Error(_) => title_done = Some(None),
                    _ => {}
                }
            }
        }
        if let Some(r) = title_done {
            self.title_stream = None;
            if let Some(t) = r {
                let t = t.trim().trim_matches(['"', '\'']).to_string();
                if !t.is_empty() && t.chars().count() < 80 {
                    self.chat.title = t;
                    self.save();
                }
            }
        }
    }
    fn key(&mut self, _app: &mut Flare, combo: &str, query: &mut String) -> bool {
        if combo == "arrowup" && query.is_empty() && self.kind == Kind::Chat {
            if let Some(m) = self.chat.messages.iter().rev().find(|m| m.role == "user") {
                *query = m.content.clone();
                return true;
            }
        }
        false
    }
    fn actions(&mut self, app: &mut Flare) -> Vec<Action> {
        let follow = !self.query.trim().is_empty();
        let streaming = self.stream.is_some();
        let stop = Action::new("Stop Generating", l("Square"), |app| {
            with_convo(app, |c, _, _| {
                if let Some(s) = &c.stream {
                    s.cancel();
                }
            });
        })
        .key("ctrl+.");
        let regen = Action::new("Regenerate", l("RefreshCw"), |app| {
            with_convo(app, |c, app, _| c.regenerate(app));
        })
        .key("ctrl+r");
        let copy = Action::new("Copy Answer", l("Copy"), |app| {
            if let Some(a) = with_convo(app, |c, _, _| c.last_answer()) {
                app.copy(&a, "Copied to Clipboard");
            }
        });
        let paste = Action::new("Paste Answer", l("ClipboardPaste"), |app| {
            if let Some(a) = with_convo(app, |c, _, _| c.last_answer()) {
                app.paste_text(&a);
            }
        });
        let to_chat = |send: bool| {
            Action::new("Continue in Chat", l("MessagesSquare"), move |app| {
                let next = with_convo(app, |c, app, q| {
                    let o = Opts { query: if send && !q.trim().is_empty() { Some(q.clone()) } else { None }, send, ..Default::default() };
                    let mut chat = c.chat.clone();
                    chat.id = String::new();
                    chat.title = "New Chat".into();
                    chat_view(app, Some(chat), o)
                });
                if let Some(v) = next {
                    app.replace(v);
                }
            })
        };
        let follow_up = Action::new("Ask Follow-up", l("Send"), |app| {
            with_convo(app, |c, app, q| {
                let text = std::mem::take(q);
                c.send(app, &text);
            });
        });
        match self.kind {
            Kind::Quick => {
                let mut v = vec![];
                if follow {
                    v.push(follow_up);
                    v.push(paste);
                    v.push(copy.key("ctrl+shift+c"));
                } else {
                    v.push(copy);
                    v.push(paste);
                }
                v.push(to_chat(false).key("ctrl+j"));
                v.push(if streaming { stop } else { regen });
                v
            }
            Kind::Command => {
                let mut v = vec![];
                if follow {
                    v.push(to_chat(true));
                }
                if self.from_selection {
                    v.push(paste.clone_titled("Paste Response"));
                    v.push(copy.clone_titled("Copy Response"));
                } else {
                    v.push(copy.clone_titled("Copy Response"));
                    v.push(paste.clone_titled("Paste Response"));
                }
                if !follow {
                    v.push(to_chat(false).key("ctrl+j"));
                }
                v.push(if streaming { stop } else { regen });
                let orig = self.original.clone();
                v.push(Action::new("Copy Original Text", l("Copy"), move |app| app.copy(&orig, "Copied to Clipboard")).key("ctrl+shift+o"));
                v
            }
            Kind::Chat => {
                let mut v = vec![Action::new("Send Message", l("Send"), |app| {
                    with_convo(app, |c, app, q| {
                        let text = std::mem::take(q);
                        c.send(app, &text);
                    });
                })];
                if streaming {
                    v.push(stop);
                }
                v.push(copy.clone_titled("Copy Last Response").key("ctrl+shift+c"));
                v.push(paste.clone_titled("Paste Last Response").key("ctrl+shift+v"));
                let model = self.chat.model.clone();
                v.push(
                    Action::new("New Chat", l("Plus"), move |app| {
                        let mut c = Chat { title: "New Chat".into(), model: model.clone(), created: crate::store::now_ms(), ..Default::default() };
                        c.model = model.clone();
                        let v = chat_view(app, Some(c), Opts::default());
                        app.replace(v);
                    })
                    .key("ctrl+n"),
                );
                v.push(Action::new("Chat History", l("History"), |app| app.push(history_view())).key("ctrl+p"));
                v.push(Action::new("Attach Clipboard Image", l("Image"), |app| {
                    with_convo(app, |c, app, _| c.attach_clipboard_image(app));
                })
                .key("ctrl+shift+i"));
                v.push(Action::new("Attach Clipboard Text", l("Paperclip"), |app| {
                    with_convo(app, |c, app, _| c.attach_clipboard_text(app));
                })
                .key("ctrl+shift+t"));
                v.push(
                    Action::new(if self.web { "Turn Off Web Search" } else { "Turn On Web Search" }, l("Globe"), |app| {
                        if let Some(on) = with_convo(app, |c, _, _| {
                            c.web = !c.web;
                            c.web
                        }) {
                            app.ok(if on { "Web search on" } else { "Web search off" });
                        }
                    })
                    .key("ctrl+shift+w"),
                );
                if !self.chat.messages.is_empty() {
                    v.push(regen.clone_titled("Regenerate Last Response"));
                }
                if !self.chat.id.is_empty() {
                    let id = self.chat.id.clone();
                    let model = self.chat.model.clone();
                    v.push(
                        Action::new("Delete Chat", l("Trash2"), move |app| {
                            let (id, model) = (id.clone(), model.clone());
                            app.confirm("Delete this chat?", "", "Delete", true, move |app| {
                                let mut all: Vec<Chat> = crate::store::load("chats");
                                all.retain(|c| c.id != id);
                                crate::store::save("chats", &all);
                                let c = Chat { title: "New Chat".into(), model: model.clone(), created: crate::store::now_ms(), ..Default::default() };
                                let v = chat_view(app, Some(c), Opts::default());
                                app.replace(v);
                            });
                        })
                        .danger()
                        .key("ctrl+x"),
                    );
                }
                let _ = app;
                v
            }
        }
    }
    fn ui(&mut self, app: &mut Flare, ui: &mut egui::Ui, query: &mut String) {
        use crate::ui::paint::*;
        self.query = query.clone();
        let th = app.theme.clone();
        let rect = ui.max_rect();
        let model_label = model_name(app, &self.chat.model);
        // Empty chat: suggestions.
        if self.kind == Kind::Chat && self.chat.messages.is_empty() && self.live.is_none() {
            let p = ui.painter().clone();
            let c = rect.center() - egui::vec2(0.0, 60.0);
            app.draw_icon(&p, egui::Rect::from_center_size(c, egui::vec2(44.0, 44.0)), &t("Sparkles", Tint::Purple));
            text_at(&p, c + egui::vec2(0.0, 42.0), egui::Align2::CENTER_CENTER, &model_label, semi(15.0), th.text, rect.width() - 40.0);
            text_at(&p, c + egui::vec2(0.0, 66.0), egui::Align2::CENTER_CENTER, "Ask anything. Ctrl+K for actions: attach a clipboard image, web search, history. @mention an MCP server to use its tools.", font(12.5), th.text3, rect.width() - 60.0);
            let chips = ["Explain quantum computing simply", "Write a haiku about Mondays", "Plan a 3-day trip to Tokyo", "Help me write a cover letter"];
            let mut y = c.y + 100.0;
            let mut picked = None;
            for row in chips.chunks(2) {
                let widths: Vec<f32> = row.iter().map(|s| text_width(&p, s, font(12.5)) + 24.0).collect();
                let total: f32 = widths.iter().sum::<f32>() + 8.0 * (row.len() as f32 - 1.0);
                let mut x = rect.center().x - total / 2.0;
                for (s, w) in row.iter().zip(widths) {
                    let r = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, 30.0));
                    let resp = ui.interact(r, ui.id().with(("chip", *s)), egui::Sense::click());
                    p.rect_filled(r, crate::ui::paint::r(15.0), if resp.hovered() { th.hover } else { th.field });
                    p.rect_stroke(r, crate::ui::paint::r(15.0), egui::Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
                    text_at(&p, r.center(), egui::Align2::CENTER_CENTER, s, font(12.5), th.text2, w);
                    if resp.clicked() {
                        picked = Some(s.to_string());
                    }
                    x += w + 8.0;
                }
                y += 38.0;
            }
            if let Some(s) = picked {
                self.send(app, &s);
            }
            self.attachments(app, ui, rect);
            return;
        }
        let bottom_pad = if self.has_attachments() { 34.0 } else { 0.0 };
        let area = egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.max.y - bottom_pad));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let kind = self.kind;
        let live = self.live.clone();
        let msgs = self.chat.messages.clone();
        let (cmd_name, from_sel, orig_len) = (self.cmd_name.clone(), self.from_selection, self.original.chars().count());
        egui::ScrollArea::vertical().id_salt("convo").auto_shrink([false, false]).stick_to_bottom(true).show(&mut child, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 24, top: 14, bottom: 16 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if kind == Kind::Command {
                    let info = format!("{cmd_name}  ·  {model_label}  ·  {}  ·  {orig_len} characters", if from_sel { "Selected text" } else { "Typed text" });
                    ui.label(egui::RichText::new(info).font(font(11.5)).color(th.text3));
                    ui.add_space(8.0);
                }
                let n = msgs.len();
                for (i, m) in msgs.iter().enumerate() {
                    // AI commands show only the result; the prompt stays hidden.
                    if kind == Kind::Command && m.role == "user" && i == 0 {
                        continue;
                    }
                    if m.role == "user" {
                        if kind == Kind::Chat {
                            header(app, ui, "User", Tint::Gray, "You");
                        }
                        let mut body = String::new();
                        if !m.images.is_empty() {
                            body += &format!("🖼  {} image{} attached\n", m.images.len(), if m.images.len() == 1 { "" } else { "s" });
                        }
                        if let Some(c) = &m.context {
                            body += &format!("📎  Attached text ({} characters)\n", c.chars().count());
                        }
                        body += &m.content;
                        let frame = if kind == Kind::Chat { egui::Frame::NONE } else { egui::Frame::NONE.fill(th.field).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)) };
                        frame.show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(body).font(if kind == Kind::Chat { font(14.0) } else { semi(14.0) }).color(th.text)).wrap());
                        });
                        ui.add_space(12.0);
                    } else {
                        if kind == Kind::Chat {
                            let name = m.model.as_deref().map(|id| model_name(app, id)).unwrap_or_else(|| model_label.clone());
                            header(app, ui, "Sparkles", Tint::Purple, &name);
                        }
                        app.markdown(ui, &m.content, 13.0);
                        if i + 1 < n || live.is_some() {
                            ui.add_space(14.0);
                        }
                    }
                }
                if let Some(l) = &live {
                    if kind == Kind::Chat {
                        header(app, ui, "Sparkles", Tint::Purple, &model_label);
                    }
                    if l.is_empty() {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 18.0), egui::Sense::hover());
                        let time = ui.input(|i| i.time);
                        for d in 0..3 {
                            let a = ((time * 3.0 - d as f64 * 0.4).sin() * 0.5 + 0.5) as f32;
                            ui.painter().circle_filled(egui::pos2(r.min.x + 6.0 + d as f32 * 10.0, r.center().y), 3.0, th.text3.gamma_multiply(0.35 + 0.65 * a));
                        }
                        ui.ctx().request_repaint();
                    } else {
                        app.markdown(ui, l, 13.0);
                    }
                }
            });
        });
        self.attachments(app, ui, rect);
    }
}

fn header(app: &mut Flare, ui: &mut egui::Ui, icon: &str, tint: Tint, name: &str) {
    let text2 = app.theme.text2;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        app.draw_icon(ui.painter(), r, &t(icon, tint));
        ui.label(egui::RichText::new(name).font(crate::ui::paint::semi(12.5)).color(text2));
    });
    ui.add_space(4.0);
}

impl Convo {
    fn has_attachments(&self) -> bool {
        !self.pending_images.is_empty() || !self.pending_text.is_empty() || (self.kind == Kind::Chat && self.web)
    }
    /// Chips for what goes with your next message (click one to remove it).
    fn attachments(&mut self, app: &mut Flare, ui: &mut egui::Ui, rect: egui::Rect) {
        use crate::ui::paint::*;
        if !self.has_attachments() {
            return;
        }
        let th = app.theme.clone();
        let p = ui.painter().clone();
        let mut x = rect.min.x + 20.0;
        let y = rect.max.y - 17.0;
        let mut chips: Vec<(String, u8, usize)> = vec![];
        for i in 0..self.pending_images.len() {
            chips.push((format!("Image {} ×", i + 1), 0, i));
        }
        if !self.pending_text.is_empty() {
            chips.push(("Text ×".into(), 1, 0));
        }
        if self.kind == Kind::Chat && self.web {
            chips.push(("Web".into(), 2, 0));
        }
        let mut remove = None;
        for (label, kind, i) in chips {
            let icon = match kind {
                0 => "Image",
                1 => "Paperclip",
                _ => "Globe",
            };
            let w = text_width(&p, &label, font(11.5)) + 34.0;
            let r = egui::Rect::from_min_size(egui::pos2(x, y - 12.0), egui::vec2(w, 24.0));
            let resp = ui.interact(r, ui.id().with(("att", kind, i)), egui::Sense::click());
            p.rect_filled(r, crate::ui::paint::r(12.0), if resp.hovered() { th.hover } else { th.field });
            glyph(&p, egui::pos2(r.min.x + 14.0, r.center().y), l(icon), 12.0, if kind == 2 { th.accent } else { th.text2 });
            text_at(&p, egui::pos2(r.min.x + 26.0, r.center().y), egui::Align2::LEFT_CENTER, &label, font(11.5), th.text2, w);
            if resp.clicked() {
                remove = Some((kind, i));
            }
            x += w + 6.0;
        }
        match remove {
            Some((0, i)) => {
                self.pending_images.remove(i);
            }
            Some((1, _)) => self.pending_text.clear(),
            Some((2, _)) => self.web = false,
            _ => {}
        }
    }
}

trait Retitle {
    fn clone_titled(&self, title: &str) -> Action;
}
impl Retitle for Action {
    fn clone_titled(&self, title: &str) -> Action {
        let mut a = self.clone();
        a.title = title.into();
        a
    }
}

fn convo_view(app: &Flare, id: &str, title: &str, icon: Icon, c: Convo, placeholder: &str) -> View {
    let model = c.chat.model.clone();
    let mut v = View::custom(id, title, icon, Box::new(c));
    v.placeholder = placeholder.into();
    let opts = model_options(app);
    let mut options = opts.clone();
    if !options.iter().any(|o| o.0 == model) {
        options.insert(0, (model.clone(), model.clone()));
    }
    v.accessory = Some(Dropdown { value: model, options });
    v.backspace_pops = false;
    v
}

pub fn quick_view(app: &Flare, question: &str) -> View {
    let model = if app.s.quick_ai_model.is_empty() { app.s.ai_model.clone() } else { app.s.quick_ai_model.clone() };
    if let Some(p) = needs_key(app, &model) {
        return missing_key_view(p);
    }
    let mut c = Convo::new(Kind::Quick, &model);
    c.chat.messages.push(Message::new("user", question));
    convo_view(app, "quick-ai", "Quick AI", t("Sparkles", Tint::Purple), c, "Ask a follow-up…")
}

fn ask_form() -> View {
    let mut v = View::form(
        "Ask AI",
        t("Sparkles", Tint::Purple),
        vec![field("q", "Question", FieldKind::Text).ph("Ask anything…")],
        vec![Action::new("Ask", l("Sparkles"), |app| {
            let q = form_values(app).get("q").cloned().unwrap_or_default();
            if !q.trim().is_empty() {
                let v = quick_view(app, &q);
                app.replace(v);
            }
        })],
    );
    if let Some(f) = v.form_mut() {
        f.enter_submits = true;
    }
    v
}

/// AI Chat: a saved chat, or a new one (optionally starting with a question or attachments).
pub fn chat_view(app: &Flare, chat: Option<Chat>, o: Opts) -> View {
    let model = chat.as_ref().map(|c| c.model.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| app.s.ai_model.clone());
    if let Some(p) = needs_key(app, &model) {
        return missing_key_view(p);
    }
    let mut c = Convo::new(Kind::Chat, &model);
    if let Some(ch) = chat {
        c.chat = ch;
        c.chat.model = model.clone();
    }
    c.web = app.s.ai_web_search;
    if let Some(t) = o.attach_text {
        c.pending_text = t;
    }
    if let Some(i) = o.attach_image.and_then(|i| image_data_url(&i)) {
        c.pending_images.push(i);
    }
    let mut prefill = None;
    match o.query {
        Some(q) if o.send => c.send_on_open = Some(q),
        Some(q) => prefill = Some(q),
        None => {}
    }
    let mut v = convo_view(app, "ai-chat", "AI Chat", t("MessagesSquare", Tint::Purple), c, "Ask anything…  (Enter to send)");
    if let Some(q) = prefill {
        v.query = q;
    }
    v
}

fn command_view(app: &Flare, c: &AiCommand, text: &str, from_selection: bool) -> View {
    let model = if c.model.is_empty() { app.s.ai_model.clone() } else { c.model.clone() };
    if let Some(p) = needs_key(app, &model) {
        return missing_key_view(p);
    }
    let prompt = if c.prompt.contains("{selection}") {
        c.prompt.replace("{selection}", text)
    } else if text.is_empty() {
        c.prompt.clone()
    } else {
        format!("{}\n\n{text}", c.prompt)
    };
    let mut cv = Convo::new(Kind::Command, &model);
    cv.system = COMMAND_SYSTEM.into();
    cv.cmd_name = c.name.clone();
    cv.original = text.to_string();
    cv.from_selection = from_selection;
    cv.paste_mode = c.mode == "paste";
    cv.chat.messages.push(Message::new("user", prompt));
    convo_view(app, "ai-command", &c.name, Icon::from_spec(&c.icon, t("Sparkles", Tint::Purple)), cv, "Ask a follow-up…")
}

/// Run an AI command on the selected text (from a hotkey) or text you type / your latest clipboard text.
pub fn run_ai_command(app: &mut Flare, c: &AiCommand, o: Opts) {
    let model = if c.model.is_empty() { app.s.ai_model.clone() } else { c.model.clone() };
    if let Some(p) = needs_key(app, &model) {
        app.push(missing_key_view(p));
        return;
    }
    if let Some(text) = o.query.filter(|t| !t.trim().is_empty()) {
        let v = command_view(app, c, &text, true);
        app.push(v);
        return;
    }
    if !c.prompt.contains("{selection}") {
        let v = command_view(app, c, "", false);
        app.push(v);
        return;
    }
    let clip = app.st.clip.list.iter().find(|e| e.kind != "image" && e.kind != "file").map(|e| e.text.clone()).unwrap_or_default();
    let c2 = c.clone();
    let mut f = View::form(
        &c.name,
        Icon::from_spec(&c.icon, t("Sparkles", Tint::Purple)),
        vec![field("text", "Text", FieldKind::TextArea(10)).info("No text was selected, so your latest clipboard text is filled in. Edit it or paste something else.")],
        vec![Action::new(format!("Run {}", c.name), l("Sparkles"), move |app| {
            let text = form_values(app).get("text").cloned().unwrap_or_default();
            if text.trim().is_empty() {
                app.fail("Add some text first");
                return;
            }
            let v = command_view(app, &c2, &text, false);
            app.replace(v);
        })],
    );
    if let Some(form) = f.form_mut() {
        form.enter_submits = false;
    }
    app.push(prefill(f, &[("text", clip)]));
}

// ------------------------------------------------------------------ chat history
fn history_view() -> View {
    View::list("chat-history", "AI Chat History", t("History", Tint::Purple))
        .with_detail()
        .empty(t("MessagesSquare", Tint::Purple), "No chats yet", "Start one with AI Chat.")
        .loader(|_, _, _| {
            let mut all: Vec<Chat> = crate::store::load("chats");
            all.sort_by(|a, b| b.updated.max(b.created).cmp(&a.updated.max(a.created)));
            vec![section(
                "",
                all.into_iter()
                    .map(|c| {
                        let mut it = Item::new(&c.id, &c.title).sub(format!("{} messages", c.messages.len())).icon(Icon::Plain(l("MessagesSquare"))).acc(Acc::Text(time_ago(c.updated.max(c.created))));
                        for m in &c.messages {
                            it.keywords.push(m.content.chars().take(500).collect());
                        }
                        let preview: String = c
                            .messages
                            .iter()
                            .rev()
                            .take(6)
                            .rev()
                            .map(|m| format!("**{}** {}", if m.role == "user" { "You" } else { "AI" }, m.content.chars().take(400).collect::<String>()))
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        it.detail = Some(Rc::new(move |_| vec![Block::Markdown(preview.clone())]));
                        let c1 = c.clone();
                        it.actions.push(Action::new("Open Chat", l("MessagesSquare"), move |app| {
                            let v = chat_view(app, Some(c1.clone()), Opts::default());
                            app.push(v);
                        }));
                        let transcript = c.messages.iter().map(|m| format!("{}: {}", if m.role == "user" { "You" } else { "AI" }, m.content)).collect::<Vec<_>>().join("\n\n");
                        it.actions.push(Action::new("Copy Transcript", l("Copy"), move |app| app.copy(&transcript, "Copied to Clipboard")).key("ctrl+shift+c"));
                        let (id, title) = (c.id.clone(), c.title.clone());
                        it.actions.push(
                            Action::new("Delete Chat", l("Trash2"), move |app| {
                                let id = id.clone();
                                app.confirm(&format!("Delete “{title}”?"), "", "Delete", true, move |app| {
                                    let mut all: Vec<Chat> = crate::store::load("chats");
                                    all.retain(|c| c.id != id);
                                    crate::store::save("chats", &all);
                                    app.refresh();
                                });
                            })
                            .danger()
                            .key("ctrl+x"),
                        );
                        it
                    })
                    .collect(),
            )]
        })
        .extra(|_| {
            vec![Action::new("New Chat", l("Plus"), |app| {
                let v = chat_view(app, None, Opts::default());
                app.push(v);
            })
            .key("ctrl+n")]
        })
}

// ------------------------------------------------------------------ AI commands list and editor
fn save_commands(app: &mut Flare) {
    crate::store::save("ai-commands", &app.st.ai_commands);
}

fn commands_view() -> View {
    View::list("ai-commands", "AI Commands", t("Wand2", Tint::Purple))
        .with_detail()
        .loader(|app, _, _| {
            let list = app.st.ai_commands.clone();
            vec![section(
                "",
                list.into_iter()
                    .map(|c| {
                        let mut it = Item::new(&c.id, &c.name).icon(Icon::from_spec(&c.icon, t("Sparkles", Tint::Purple)));
                        if c.mode == "paste" {
                            it.acc.push(Acc::Tag("Replaces selection".into()));
                        }
                        let (prompt, mode, model) = (c.prompt.clone(), c.mode.clone(), c.model.clone());
                        it.detail = Some(Rc::new(move |app| {
                            vec![
                                Block::Text(prompt.clone()),
                                Block::Meta(vec![
                                    ("Output".into(), if mode == "paste" { "Replace selected text".into() } else { "Show result".into() }),
                                    ("Model".into(), if model.is_empty() { "Default".into() } else { model_name(app, &model) }),
                                ]),
                            ]
                        }));
                        let c1 = c.clone();
                        it.actions.push(Action::new("Run AI Command", l("Sparkles"), move |app| run_ai_command(app, &c1, Opts::default())));
                        let c2 = c.clone();
                        it.actions.push(
                            Action::new("Edit AI Command", l("Pencil"), move |app| {
                                let f = command_form(app, Some(c2.clone()));
                                app.push(f);
                            })
                            .key("ctrl+e"),
                        );
                        let c3 = c.clone();
                        it.actions.push(
                            Action::new("Duplicate", l("Copy"), move |app| {
                                let mut d = c3.clone();
                                d.id = String::new();
                                d.name = format!("{} Copy", d.name);
                                let f = command_form(app, Some(d));
                                app.push(f);
                            })
                            .key("ctrl+d"),
                        );
                        let (id, name) = (c.id.clone(), c.name.clone());
                        it.actions.push(
                            Action::new("Delete AI Command", l("Trash2"), move |app| {
                                let id = id.clone();
                                app.confirm(&format!("Delete “{name}”?"), "", "Delete", true, move |app| {
                                    app.st.ai_commands.retain(|c| c.id != id);
                                    save_commands(app);
                                    app.refresh();
                                });
                            })
                            .danger()
                            .key("ctrl+x"),
                        );
                        it
                    })
                    .collect(),
            )]
        })
        .extra(|_| {
            vec![
                Action::new("Create AI Command", l("Plus"), |app| {
                    let f = command_form(app, None);
                    app.push(f);
                })
                .key("ctrl+n"),
                Action::new("Restore Default AI Commands", l("RotateCcw"), |app| {
                    app.confirm("Restore the default AI commands?", "Your custom AI commands will be removed.", "Restore", true, |app| {
                        app.st.ai_commands = default_commands();
                        save_commands(app);
                        app.refresh();
                    });
                }),
            ]
        })
}

fn command_form(app: &Flare, c: Option<AiCommand>) -> View {
    let c = c.unwrap_or_default();
    let editing = !c.id.is_empty();
    let mut models = vec![(String::new(), "Default model".to_string())];
    models.extend(model_options(app));
    let id = c.id.clone();
    let mut v = View::form(
        if editing { "Edit AI Command" } else { "Create AI Command" },
        t("WandSparkles", Tint::Purple),
        vec![
            field("name", "Name", FieldKind::Text).ph("Convert to Bullet Points"),
            field("prompt", "Prompt", FieldKind::TextArea(8)).info("{selection} is replaced with the selected text (or text you type when nothing is selected)."),
            field("mode", "Output", FieldKind::Dropdown(vec![("detail".into(), "Show result in Flare".into()), ("paste".into(), "Replace selected text automatically".into())])),
            field("model", "Model", FieldKind::Dropdown(models)),
            field("icon", "Icon", FieldKind::Text).ph("Lucide icon name, e.g. Sparkles, PenLine, Code").info("Browse names at lucide.dev/icons (PascalCase), or use an emoji."),
        ],
        vec![Action::new("Save AI Command", l("Check"), move |app| {
            let v = form_values(app);
            let g = |k: &str| v.get(k).cloned().unwrap_or_default();
            if g("name").trim().is_empty() || g("prompt").trim().is_empty() {
                app.fail("Name and prompt are required");
                return;
            }
            let cmd = AiCommand {
                id: if id.is_empty() { super::extras::new_id("ai-commands") } else { id.clone() },
                name: g("name").trim().into(),
                prompt: g("prompt"),
                mode: if g("mode").is_empty() { "detail".into() } else { g("mode") },
                model: g("model"),
                icon: if g("icon").trim().is_empty() { "Sparkles".into() } else { g("icon").trim().into() },
            };
            match app.st.ai_commands.iter_mut().find(|x| x.id == cmd.id) {
                Some(x) => *x = cmd,
                None => app.st.ai_commands.push(cmd),
            }
            save_commands(app);
            app.toast("AI command saved", ToastKind::Success);
            app.pop();
            app.refresh();
        })],
    );
    if let Some(f) = v.form_mut() {
        f.enter_submits = false;
    }
    prefill(
        v,
        &[
            ("name", c.name),
            ("prompt", if c.prompt.is_empty() { format!("Rewrite the text as concise bullet points.{}", sel()) } else { c.prompt }),
            ("mode", if c.mode.is_empty() { "detail".into() } else { c.mode }),
            ("model", c.model),
            ("icon", if c.icon.is_empty() { "Sparkles".into() } else { c.icon }),
        ],
    )
}
