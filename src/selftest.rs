//! `flare.exe --selftest [wav]`: checks the AI providers, dictation cleanup, Whisper and MCP
//! without opening any window. Prints results only, never keys.
use crate::features::{ai, dictation, mcp};
use crate::store::Settings;

pub fn run(args: &[String]) {
    let s = Settings::load();
    let keys = ai::Keys { anthropic: s.anthropic_key.clone(), gemini: s.gemini_key.clone(), mcp: s.mcp_servers.clone() };
    println!("claude key: {}", if keys.anthropic.is_empty() { "missing" } else { "present" });
    let k = &keys.anthropic;
    println!("claude key shape: len={} sk-ant={} ascii={} whitespace={}", k.len(), k.starts_with("sk-ant-"), k.is_ascii(), k.chars().any(char::is_whitespace));
    println!("gemini key: {}", if keys.gemini.is_empty() { "missing" } else { "present" });
    let ask = |model: &str, q: &str, web: bool, effort: &str| {
        let req = ai::Req {
            model: model.into(),
            system: String::new(),
            messages: vec![ai::Message { role: "user".into(), content: q.into(), ..Default::default() }],
            effort: effort.into(),
            web_search: web,
            mcp: false,
        };
        let t = std::time::Instant::now();
        match ai::complete(&keys, &req) {
            Ok(r) => println!("[{model}{}] ok in {:.1}s: {}", if web { " +web" } else { "" }, t.elapsed().as_secs_f32(), r.trim().replace('\n', " ⏎ ").chars().take(300).collect::<String>()),
            Err(e) => println!("[{model}] ERROR: {e}"),
        }
    };
    let only = |name: &str| args.iter().any(|a| a == name) || !args.iter().any(|a| a.starts_with("--only"));
    if only("--only-ai") && !keys.anthropic.is_empty() {
        ask("claude-haiku-5-5", "Reply with exactly the word: pong", false, "low");
        ask(&s.ai_model, "Reply with exactly the word: pong", false, "low");
        ask("claude-haiku-5-5", "Use web search: what is the latest stable Rust version? One line.", true, "low");
    }
    if only("--only-ai") && !keys.gemini.is_empty() {
        ask("gemini-2.5-flash", "Reply with exactly the word: pong", false, "low");
    }
    if only("--only-clean") {
        let raw = "um so I think we should uh meet at 5 no wait 6 tomorrow and like bring the the slides new paragraph thanks";
        println!("cleanup ({}): {}", s.dictation_cleanup_model, dictation::cleanup(raw, &s.dictation_cleanup_model, &s.dictation_words, &keys));
        let zh = "嗯 我觉得 我们明天 呃 六点见面吧";
        println!("cleanup zh: {}", dictation::cleanup(zh, &s.dictation_cleanup_model, &s.dictation_words, &keys));
    }
    if let Some(wav) = args.iter().find(|a| a.ends_with(".wav")) {
        let t = std::time::Instant::now();
        println!("languages: {:?}, model: {}", s.dictation_languages, s.dictation_model);
        match dictation::transcribe(&s.dictation_model, std::path::Path::new(wav), &s.dictation_languages, "") {
            Ok(r) => println!("whisper ok in {:.1}s: {r}", t.elapsed().as_secs_f32()),
            Err(e) => println!("whisper ERROR: {e}"),
        }
    }
    if args.iter().any(|a| a == "--mcp-chat") {
        for model in ["claude-sonnet-5-5", "claude-opus-5-5"] {
            let req = ai::Req {
                model: model.into(),
                system: String::new(),
                messages: vec![ai::Message { role: "user".into(), content: "@files Which directories are you allowed to access? Use your tool, then answer in one line.".into(), ..Default::default() }],
                effort: "low".into(),
                web_search: false,
                mcp: true,
            };
            let t = std::time::Instant::now();
            match ai::complete(&keys, &req) {
                Ok(r) => println!("[{model} +mcp] ok in {:.1}s: {}", t.elapsed().as_secs_f32(), r.trim().replace('\n', " ⏎ ").chars().take(400).collect::<String>()),
                Err(e) => println!("[{model} +mcp] ERROR: {e}"),
            }
        }
        mcp::shutdown_all();
    }
    if only("--only-mcp") {
        let _ = mcp::configure(&keys.mcp);
        for (name, r) in mcp::test() {
            match r {
                Ok(tools) => println!("mcp @{name}: {} tools ({})", tools.len(), tools.iter().take(6).cloned().collect::<Vec<_>>().join(", ")),
                Err(e) => println!("mcp @{name}: ERROR {e}"),
            }
        }
        mcp::shutdown_all();
    }
}
