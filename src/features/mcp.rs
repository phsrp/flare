//! MCP servers: plug-ins that give the AI tools (files, GitHub, browser, databases…).
//! Config uses Claude Desktop's format: { "mcpServers": { "name": { "command", "args", "env" } } }.
//! A server starts the first time you @mention it in a chat and keeps running until Flare quits.
//! Talks JSON-RPC over the server's stdin/stdout, one JSON message per line.
use super::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Default)]
pub struct Mcp {}

/// A tool as Claude sees it ("server__tool"), plus what Flare needs to run it.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,
    pub server: String,
    pub tool: String,
    pub title: String,
}

struct Conn {
    stdin: Mutex<ChildStdin>,
    child: Mutex<Child>,
    pending: Mutex<HashMap<u64, Sender<Result<Value, String>>>>,
    next: AtomicU64,
    tools: Mutex<Vec<Value>>,
}

#[derive(Default)]
struct State {
    config: serde_json::Map<String, Value>,
    conns: HashMap<String, Arc<Conn>>,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Accepts Claude Desktop's shape or just the inner { name: {...} } map.
pub fn parse(json: &str) -> Result<serde_json::Map<String, Value>, String> {
    if json.trim().is_empty() {
        return Ok(Default::default());
    }
    let v: Value = serde_json::from_str(json).map_err(|e| format!("MCP config isn't valid JSON: {e}"))?;
    let servers = v.get("mcpServers").cloned().unwrap_or(v);
    let Value::Object(map) = servers else { return Err("MCP config must be a JSON object.".into()) };
    for (name, s) in &map {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("Server name \"{name}\" can only use letters, numbers, - and _."));
        }
        if !s["command"].is_string() {
            return Err(format!("Server \"{name}\" needs a \"command\"."));
        }
    }
    Ok(map)
}

/// Apply the config from Settings. Servers whose config changed are restarted on next use.
pub fn configure(json: &str) -> Result<(), String> {
    let parsed = parse(json);
    let next = parsed.clone().unwrap_or_default();
    let mut st = state().lock().unwrap();
    let stale: Vec<String> = st.conns.keys().filter(|n| next.get(*n) != st.config.get(*n)).cloned().collect();
    for n in stale {
        if let Some(c) = st.conns.remove(&n) {
            kill(&c);
        }
    }
    st.config = next;
    parsed.map(|_| ())
}

pub fn names() -> Vec<String> {
    state().lock().unwrap().config.keys().cloned().collect()
}

fn kill(c: &Conn) {
    if let Ok(mut ch) = c.child.lock() {
        let pid = ch.id();
        // npx and friends start a tree of processes: end the whole tree.
        let _ = crate::win::hidden("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        let _ = ch.kill();
    }
}

fn quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"', '&', '|', '<', '>', '^']) { a.to_string() } else { format!("\"{}\"", a.replace('"', "\\\"")) }
}

fn spawn(cfg: &Value) -> Result<Child, String> {
    use std::os::windows::process::CommandExt;
    let command = cfg["command"].as_str().unwrap_or_default().to_string();
    let args: Vec<String> = cfg["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let env: Vec<(String, String)> = cfg["env"].as_object().map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect()).unwrap_or_default();
    let prep = |c: &mut std::process::Command| {
        c.envs(env.iter().cloned()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    };
    let mut direct = crate::win::hidden(&command);
    direct.args(&args);
    prep(&mut direct);
    match direct.spawn() {
        Ok(c) => Ok(c),
        // "npx", "uvx" etc. are .cmd scripts on Windows: run them through cmd.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut c = crate::win::hidden("cmd.exe");
            let line = std::iter::once(quote(&command)).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ");
            c.raw_arg("/d /s /c").raw_arg(format!("\"{line}\""));
            prep(&mut c);
            c.spawn().map_err(|e| format!("couldn't start \"{command}\": {e}"))
        }
        Err(e) => Err(format!("couldn't start \"{command}\": {e}")),
    }
}

impl Conn {
    fn send(&self, msg: &Value) -> Result<(), String> {
        let mut s = self.stdin.lock().unwrap();
        let mut line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        line.push('\n');
        s.write_all(line.as_bytes()).and_then(|_| s.flush()).map_err(|_| "the server closed its connection".to_string())
    }
    fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let r = rx.recv_timeout(timeout).map_err(|_| format!("{method} timed out"));
        self.pending.lock().unwrap().remove(&id);
        r?
    }
}

fn connect(name: &str) -> Result<Arc<Conn>, String> {
    let cfg = {
        let st = state().lock().unwrap();
        if let Some(c) = st.conns.get(name) {
            return Ok(c.clone());
        }
        st.config.get(name).cloned().ok_or_else(|| format!("No MCP server named \"{name}\"."))?
    };
    let mut child = spawn(&cfg)?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let conn = Arc::new(Conn { stdin: Mutex::new(stdin), child: Mutex::new(child), pending: Default::default(), next: AtomicU64::new(1), tools: Default::default() });
    // Reader: route responses to whoever is waiting; answer the server's own pings.
    let weak = Arc::downgrade(&conn);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else { continue };
            let Some(conn) = weak.upgrade() else { break };
            if let (Some(id), Some(method)) = (msg.get("id"), msg["method"].as_str()) {
                let reply = if method == "ping" { json!({ "jsonrpc": "2.0", "id": id, "result": {} }) } else { json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }) };
                let _ = conn.send(&reply);
                continue;
            }
            if let Some(id) = msg["id"].as_u64() {
                if let Some(tx) = conn.pending.lock().unwrap().remove(&id) {
                    let r = if let Some(e) = msg.get("error") { Err(e["message"].as_str().unwrap_or("error").to_string()) } else { Ok(msg["result"].clone()) };
                    let _ = tx.send(r);
                }
            }
        }
        // The server exited: fail everything still waiting.
        if let Some(conn) = weak.upgrade() {
            for (_, tx) in conn.pending.lock().unwrap().drain() {
                let _ = tx.send(Err("the server stopped".into()));
            }
        }
    });
    let setup = (|| {
        conn.request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "flare", "version": env!("CARGO_PKG_VERSION") } }), Duration::from_secs(60))?;
        conn.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        let mut tools = vec![];
        let mut cursor: Option<String> = None;
        loop {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let page = conn.request("tools/list", params, Duration::from_secs(30))?;
            tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
            cursor = page["nextCursor"].as_str().map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        *conn.tools.lock().unwrap() = tools;
        Ok::<(), String>(())
    })();
    if let Err(e) = setup {
        kill(&conn);
        return Err(e);
    }
    state().lock().unwrap().conns.insert(name.to_string(), conn.clone());
    Ok(conn)
}

/// Tools of the given servers in Claude's format. Errors are per server.
pub fn tools_for(servers: &[String]) -> (Vec<Tool>, Vec<String>) {
    let mut out = vec![];
    let mut errors = vec![];
    for name in servers {
        match connect(name) {
            Ok(c) => {
                for t in c.tools.lock().unwrap().iter() {
                    let tool = t["name"].as_str().unwrap_or_default().to_string();
                    let schema = if t["inputSchema"]["type"] == "object" { t["inputSchema"].clone() } else { json!({ "type": "object", "properties": {} }) };
                    let title = t["annotations"]["title"].as_str().or(t["title"].as_str()).unwrap_or(&tool).to_string();
                    out.push(Tool {
                        name: format!("{name}__{tool}").chars().take(64).collect(),
                        description: format!("[{name}] {}", t["description"].as_str().unwrap_or(&tool)).chars().take(1024).collect(),
                        input_schema: schema,
                        read_only: t["annotations"]["readOnlyHint"].as_bool().unwrap_or(false),
                        server: name.clone(),
                        tool,
                        title,
                    });
                }
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    (out, errors)
}

/// Run one tool. Returns (text for the tool_result, is_error).
pub fn call(t: &Tool, input: &Value) -> (String, bool) {
    let c = match connect(&t.server) {
        Ok(c) => c,
        Err(e) => return (format!("Tool failed: {e}"), true),
    };
    match c.request("tools/call", json!({ "name": t.tool, "arguments": input }), Duration::from_secs(300)) {
        Ok(res) => {
            let text = res["content"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|b| match b["type"].as_str() {
                            Some("text") => b["text"].as_str().unwrap_or_default().to_string(),
                            Some("resource") => b["resource"]["text"].as_str().map(String::from).unwrap_or_else(|| format!("[resource {}]", b["resource"]["uri"].as_str().unwrap_or(""))),
                            Some(other) => format!("[{other}]"),
                            None => String::new(),
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            let text: String = text.chars().take(100_000).collect();
            let text = if text.is_empty() { res.get("structuredContent").map(|s| s.to_string()).unwrap_or_else(|| "(no output)".into()) } else { text };
            (text, res["isError"].as_bool().unwrap_or(false))
        }
        Err(e) => (format!("Tool failed: {e}"), true),
    }
}

/// For Settings: start every server and list its tools.
pub fn test() -> Vec<(String, Result<Vec<String>, String>)> {
    names()
        .into_iter()
        .map(|n| {
            let r = connect(&n).map(|c| c.tools.lock().unwrap().iter().filter_map(|t| t["name"].as_str().map(String::from)).collect());
            (n, r)
        })
        .collect()
}

/// Servers @mentioned in a message ("@github", "@filesystem").
pub fn mentioned(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    names()
        .into_iter()
        .filter(|n| {
            let needle = format!("@{}", n.to_lowercase());
            let mut from = 0;
            while let Some(i) = lower[from..].find(&needle) {
                let at = from + i;
                let before_ok = at == 0 || lower[..at].ends_with(char::is_whitespace);
                let after = lower[at + needle.len()..].chars().next();
                let after_ok = after.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
                if before_ok && after_ok {
                    return true;
                }
                from = at + needle.len();
            }
            false
        })
        .collect()
}

pub fn tick(_app: &mut Flare) {}

pub fn shutdown(_app: &mut Flare) {
    shutdown_all();
}

pub fn shutdown_all() {
    let conns: Vec<Arc<Conn>> = state().lock().unwrap().conns.drain().map(|(_, c)| c).collect();
    for c in conns {
        kill(&c);
    }
}
