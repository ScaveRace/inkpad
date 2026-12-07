//! Talks to a local AI server through the OpenAI style chat API.
//! llama.cpp's `llama-server`, LM Studio and Ollama all speak it.
//! Runs on a background thread (no async runtime) and streams the answer
//! into an `Arc<Mutex<..>>` that the UI reads every frame.

use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config;

pub const DEFAULT_URL: &str = "http://127.0.0.1:8080/v1";

/// Common local servers, shown as buttons in Settings.
pub const PRESETS: [(&str, &str); 3] = [
    ("llama.cpp", "http://127.0.0.1:8080/v1"),
    ("LM Studio", "http://127.0.0.1:1234/v1"),
    ("Ollama", "http://127.0.0.1:11434/v1"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub url: String,
    pub model: String,
    pub key: String,
}

impl Settings {
    pub fn load() -> Self {
        Self {
            url: config::get("ai_url").filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_URL.to_string()),
            model: config::get("ai_model").unwrap_or_default(),
            key: config::get("ai_key").unwrap_or_default(),
        }
    }

    pub fn save(&self) {
        let _ = config::set("ai_url", self.url.trim());
        let _ = config::set("ai_model", self.model.trim());
        let _ = config::set("ai_key", self.key.trim());
    }

    /// "localhost:1234", "http://x:8080/" and "http://x:8080/v1" all become ".../v1".
    pub fn base(&self) -> String {
        let mut u = self.url.trim().trim_end_matches('/').to_string();
        if u.is_empty() {
            u = DEFAULT_URL.to_string();
        }
        if !u.starts_with("http://") && !u.starts_with("https://") {
            u = format!("http://{u}");
        }
        if !u.contains("/v1") {
            u.push_str("/v1");
        }
        u
    }
}

fn agent(read_timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_recv_body(read_timeout)
        .http_status_as_error(false)
        .build()
        .into()
}

fn connect_error(base: &str, e: ureq::Error) -> String {
    format!("Can't reach the AI server at {base} ({e}). Is it running? See Settings.")
}

// ---------------------------------------------------------------------------
// Model list
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Models {
    #[default]
    Idle,
    Loading,
    Ready(Vec<String>),
    Failed(String),
}

/// Asks the server which models it has, in the background.
pub fn load_models(s: &Settings, out: Arc<Mutex<Models>>, ctx: egui::Context) {
    if let Ok(mut g) = out.lock() {
        *g = Models::Loading;
    }
    let s = s.clone();
    std::thread::spawn(move || {
        let result = fetch_models(&s);
        if let Ok(mut g) = out.lock() {
            *g = match result {
                Ok(m) => Models::Ready(m),
                Err(e) => Models::Failed(e),
            };
        }
        ctx.request_repaint();
    });
}

fn fetch_models(s: &Settings) -> Result<Vec<String>, String> {
    let base = s.base();
    let mut req = agent(Some(Duration::from_secs(10))).get(&format!("{base}/models"));
    if !s.key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", s.key.trim()));
    }
    let mut resp = req.call().map_err(|e| connect_error(&base, e))?;
    let status = resp.status();
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("The server answered {status}"));
    }
    parse_models(&body)
}

pub fn parse_models(json: &str) -> Result<Vec<String>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("Bad answer from the server: {e}"))?;
    let list = v["data"].as_array().or_else(|| v["models"].as_array()).ok_or("The server sent no model list")?;
    Ok(list.iter().filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()).map(String::from)).collect())
}

// ---------------------------------------------------------------------------
// Chat
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    fn name(&self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

#[derive(Default)]
pub struct Shared {
    /// The answer so far
    pub text: String,
    /// The model is in its thinking phase (reasoning tokens, no answer yet)
    pub thinking: bool,
    pub done: bool,
    pub error: Option<String>,
}

pub struct Job {
    pub shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl Job {
    pub fn start(s: &Settings, messages: Vec<(Role, String)>, ctx: egui::Context) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (sh, st, s) = (shared.clone(), stop.clone(), s.clone());
        std::thread::spawn(move || {
            let result = stream(&s, &messages, &sh, &st, &ctx);
            if let Ok(mut g) = sh.lock() {
                g.done = true;
                g.thinking = false;
                if let Err(e) = result {
                    g.error = Some(e);
                }
            }
            ctx.request_repaint();
        });
        Self { shared, stop }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> (String, bool, bool, Option<String>) {
        match self.shared.lock() {
            Ok(g) => (g.text.clone(), g.thinking, g.done, g.error.clone()),
            Err(_) => (String::new(), false, true, Some("Internal error".into())),
        }
    }
}

fn stream(s: &Settings, messages: &[(Role, String)], shared: &Mutex<Shared>, stop: &AtomicBool, ctx: &egui::Context) -> Result<(), String> {
    let base = s.base();
    let msgs: Vec<serde_json::Value> =
        messages.iter().map(|(r, c)| serde_json::json!({ "role": r.name(), "content": c })).collect();
    let model = if s.model.trim().is_empty() { "local" } else { s.model.trim() };
    let body = serde_json::json!({ "model": model, "messages": msgs, "stream": true, "temperature": 0.3 });
    // Big local models can think for minutes before the first token, so no read timeout.
    let mut req = agent(None).post(&format!("{base}/chat/completions")).header("Content-Type", "application/json");
    if !s.key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", s.key.trim()));
    }
    let mut resp = req.send(body.to_string()).map_err(|e| connect_error(&base, e))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(format!("The AI server answered {status}: {}", error_message(&text)));
    }
    let reader = BufReader::new(resp.into_body().into_reader());
    for line in reader.lines() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let line = line.map_err(|e| format!("Connection lost: {e}"))?;
        let Some(data) = line.trim().strip_prefix("data:") else { continue };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { continue };
        if !v["error"].is_null() {
            return Err(error_message(data));
        }
        let delta = &v["choices"][0]["delta"];
        let reasoning = delta["reasoning_content"].as_str().or_else(|| delta["reasoning"].as_str()).unwrap_or("");
        let content = delta["content"].as_str().unwrap_or("");
        if let Ok(mut g) = shared.lock() {
            if !reasoning.is_empty() {
                g.thinking = true;
            }
            if !content.is_empty() {
                g.thinking = false;
                g.text.push_str(content);
            }
        }
        ctx.request_repaint();
    }
    Ok(())
}

fn error_message(body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let msg = v["error"]["message"].as_str().or_else(|| v["error"].as_str()).or_else(|| v["message"].as_str());
    match msg {
        Some(m) => m.to_string(),
        None => body.chars().take(200).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url() {
        let s = |u: &str| Settings { url: u.into(), model: String::new(), key: String::new() }.base();
        assert_eq!(s("localhost:1234"), "http://localhost:1234/v1");
        assert_eq!(s("http://127.0.0.1:8080/"), "http://127.0.0.1:8080/v1");
        assert_eq!(s("http://127.0.0.1:8080/v1/"), "http://127.0.0.1:8080/v1");
        assert_eq!(s(""), DEFAULT_URL);
    }

    /// A one-shot fake server that answers like llama-server with stream=true.
    fn fake_server(chunks: Vec<String>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 65536];
            let mut req = Vec::new();
            // read headers and the JSON body
            loop {
                let n = sock.read(&mut buf).unwrap();
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req);
                if let Some(h) = text.find("\r\n\r\n") {
                    let len = text[..h]
                        .lines()
                        .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                        .unwrap_or(0);
                    if req.len() >= h + 4 + len {
                        assert!(text.contains("\"stream\":true"));
                        break;
                    }
                }
            }
            let mut body = String::new();
            for c in chunks {
                body.push_str(&format!("data: {c}\n\n"));
            }
            body.push_str("data: [DONE]\n\n");
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n", body.len());
            sock.write_all(head.as_bytes()).unwrap();
            sock.write_all(body.as_bytes()).unwrap();
        });
        format!("http://{addr}")
    }

    #[test]
    fn streams_an_answer() {
        let delta = |field: &str, s: &str| serde_json::json!({ "choices": [{ "delta": { field: s } }] }).to_string();
        let url = fake_server(vec![
            delta("reasoning_content", "thinking about routers"),
            delta("content", "Added it. <append>\n```network\n"),
            delta("content", "device R1 router 0 0\n```\n</append>"),
        ]);
        let s = Settings { url, model: String::new(), key: String::new() };
        let job = Job::start(&s, vec![(Role::User, "hi".into())], egui::Context::default());
        for _ in 0..500 {
            if job.snapshot().2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (text, thinking, done, err) = job.snapshot();
        assert!(done && !thinking && err.is_none(), "{err:?}");
        let (shown, actions, _) = crate::chat::parse_reply(&text);
        assert_eq!(shown, "Added it.");
        assert_eq!(actions, vec![crate::chat::Action::Append("```network\ndevice R1 router 0 0\n```".into())]);
    }

    #[test]
    fn server_down_gives_a_clear_error() {
        let s = Settings { url: "http://127.0.0.1:9".into(), model: String::new(), key: String::new() };
        let job = Job::start(&s, vec![(Role::User, "hi".into())], egui::Context::default());
        for _ in 0..600 {
            if job.snapshot().2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let err = job.snapshot().3.unwrap_or_default();
        assert!(err.contains("Can't reach the AI server"), "{err}");
    }

    #[test]
    fn models() {
        let j = r#"{"object":"list","data":[{"id":"qwen3"},{"id":"llama"}]}"#;
        assert_eq!(parse_models(j).unwrap(), vec!["qwen3", "llama"]);
        assert!(parse_models("nope").is_err());
    }
}
