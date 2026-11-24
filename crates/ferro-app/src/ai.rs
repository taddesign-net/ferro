//! In-app AI chat (D-26, D-44): the user brings their own key for the
//! Anthropic Messages API or any OpenAI-compatible endpoint (OpenAI, Ollama,
//! LM Studio, ...). The model gets the same tools as MCP agents; its tool
//! calls go through Ferro Link to the UI thread, so its changes arrive as a
//! proposal the user accepts or rejects.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Which wire format the endpoint speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Anthropic,
    OpenaiCompatible,
}

/// Chat settings, stored in `~/.ferro/settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiSettings {
    pub provider: Provider,
    pub model: String,
    /// Stored in plain text (the UI says so).
    #[serde(default)]
    pub api_key: String,
    /// Endpoint root, e.g. `https://api.anthropic.com` or
    /// `http://localhost:11434/v1`.
    pub base_url: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            provider: Provider::Anthropic,
            model: "claude-sonnet-5-5".into(),
            api_key: String::new(),
            base_url: "https://api.anthropic.com".into(),
        }
    }
}

impl AiSettings {
    pub fn load() -> AiSettings {
        crate::app_settings::read_key("ai")
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    /// Write the chat settings under the `ai` key (the app settings under
    /// `app` stay).
    pub fn save(&self) -> Result<(), String> {
        let v = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let p = crate::app_settings::write_key("ai", v)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
        #[cfg(not(unix))]
        let _ = p;
        Ok(())
    }

    pub fn is_ready(&self) -> bool {
        !self.model.trim().is_empty()
            && (self.provider == Provider::OpenaiCompatible || !self.api_key.trim().is_empty())
    }
}

/// An image sent with a user message (already encoded, at most
/// [`crate::ui::ai::attach::MAX_IMAGE_BYTES`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePart {
    /// `image/png` or `image/jpeg`.
    pub media_type: String,
    /// The encoded file, base64.
    pub data_base64: String,
}

/// One user message: text (with attached text files folded in) and images.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserTurn {
    /// What the model reads.
    pub text: String,
    /// Images for vision models.
    pub images: Vec<ImagePart>,
}

#[cfg(test)]
impl UserTurn {
    /// A text-only message.
    pub fn text(t: impl Into<String>) -> UserTurn {
        UserTurn {
            text: t.into(),
            images: Vec::new(),
        }
    }
}

/// Whether the configured model takes image content blocks. Anthropic
/// models do; for OpenAI-compatible endpoints it is guessed from the model
/// name (GPT-4o / 4.1 / 5, o-series, and the usual local vision models).
pub fn sees_images(cfg: &AiSettings) -> bool {
    match cfg.provider {
        Provider::Anthropic => true,
        Provider::OpenaiCompatible => {
            let m = cfg.model.to_ascii_lowercase();
            [
                "gpt-4o",
                "gpt-4.1",
                "gpt-5",
                "o3",
                "o4",
                "vision",
                "llava",
                "-vl",
                "vl:",
                "gemma3",
                "minicpm-v",
                "moondream",
                "pixtral",
                "llama4",
                "mistral-small3",
            ]
            .iter()
            .any(|k| m.contains(k))
        }
    }
}

/// What the chat panel shows.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    /// A piece of answer text as it streams in.
    Delta(String),
    /// A finished block of answer text (replaces the streamed pieces).
    Assistant(String),
    /// The model asked for a tool; its result follows as [`ChatEvent::Tool`].
    ToolStart {
        /// Tool (MCP) name.
        name: String,
        /// The arguments the model sent.
        args: Value,
    },
    /// A tool call the model made and how it went.
    Tool {
        /// Tool (MCP) name, e.g. `create_wall`.
        name: String,
        /// Whether the tool succeeded.
        ok: bool,
        /// The arguments the model sent.
        args: Value,
        /// The tool's answer (or its error body).
        result: Value,
    },
    /// Tokens the provider reported for one request.
    Usage {
        /// Prompt tokens.
        input: u64,
        /// Answer tokens.
        output: u64,
    },
    Error(String),
    Done,
}

/// HTTP POST of a JSON body. A streamed answer is fed to `on_data` one
/// server-sent `data:` payload at a time (stop reading when it returns
/// false) and gives `Ok(None)`; a plain JSON answer gives `Ok(Some(json))`.
pub type Post<'a> = dyn Fn(
        &str,
        &[(String, String)],
        &Value,
        &mut dyn FnMut(&str) -> bool,
    ) -> Result<Option<Value>, String>
    + 'a;
/// Run a tool; Ok / Err carry the JSON tool result.
pub type Exec<'a> = dyn Fn(&str, &Value) -> Result<Value, Value> + 'a;

const SYSTEM: &str = "You are the design assistant inside Ferro, an architectural 3D modelling app. \
Use the tools to inspect and change the model. Units are millimetres unless you write a unit (\"3m\"); \
Z is up. Draw exterior walls clockwise seen from above (the exterior is on the left, as in Revit). \
Check the model with list_elements before editing when you need ids. Your changes are shown to the \
user as a proposal they accept or reject; keep each request focused and explain briefly what you did. \
Answer in the user's language. Images the user attaches may be captures of the Ferro viewport.";

/// Most model ↔ tool round trips per user message.
const MAX_STEPS: usize = 24;
/// Longest tool result sent back to the model, in characters.
pub const MAX_TOOL_RESULT_CHARS: usize = 12_000;
/// Most answer tokens per request.
const MAX_TOKENS: u32 = 4096;

fn tool_defs(provider: Provider) -> Vec<Value> {
    let mut tools = ferro_tools::list();
    tools.push(ferro_mcp::python::tool());
    tools
        .into_iter()
        .map(|t| match provider {
            Provider::Anthropic => json!({
                "name": t["name"], "description": t["description"], "input_schema": t["inputSchema"]
            }),
            Provider::OpenaiCompatible => json!({
                "type": "function",
                "function": {"name": t["name"], "description": t["description"], "parameters": t["inputSchema"]}
            }),
        })
        .collect()
}

/// A tool result as text for the model, cut at [`MAX_TOOL_RESULT_CHARS`]
/// with a note asking for a narrower query.
pub fn tool_result_text(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() <= MAX_TOOL_RESULT_CHARS {
        return s;
    }
    let mut t: String = s.chars().take(MAX_TOOL_RESULT_CHARS).collect();
    t.push_str("…[truncated: narrow the query]");
    t
}

/// The user message in the provider's format (images first, then text).
pub fn user_message(provider: Provider, turn: &UserTurn) -> Value {
    if turn.images.is_empty() {
        return json!({"role": "user", "content": turn.text});
    }
    let text = if turn.text.trim().is_empty() {
        "Here is an image for the request above."
    } else {
        &turn.text
    };
    let mut content: Vec<Value> = turn
        .images
        .iter()
        .map(|im| match provider {
            Provider::Anthropic => json!({
                "type": "image",
                "source": {"type": "base64", "media_type": im.media_type, "data": im.data_base64}
            }),
            Provider::OpenaiCompatible => json!({
                "type": "image_url",
                "image_url": {"url": format!("data:{};base64,{}", im.media_type, im.data_base64)}
            }),
        })
        .collect();
    content.push(json!({"type": "text", "text": text}));
    json!({"role": "user", "content": content})
}

/// Replace the images of earlier user messages with a short text, so each
/// request carries only the newest images.
pub fn forget_old_images(history: &mut [Value]) {
    for m in history.iter_mut().filter(|m| m["role"] == "user") {
        let Some(blocks) = m["content"].as_array_mut() else {
            continue;
        };
        for b in blocks.iter_mut() {
            if matches!(b["type"].as_str(), Some("image" | "image_url")) {
                *b = json!({"type": "text", "text": "[image sent earlier]"});
            }
        }
    }
}

/// Rebuilds an Anthropic message from its server-sent events.
#[derive(Debug, Default)]
pub struct AnthropicStream {
    blocks: Vec<Value>,
    partial_json: Vec<String>,
    usage: (u64, u64),
}

impl AnthropicStream {
    /// Take one `data:` payload; text deltas and finished text blocks go to
    /// `emit`. An `error` event is returned as `Err`.
    pub fn feed(&mut self, data: &str, emit: &mut dyn FnMut(ChatEvent)) -> Result<(), String> {
        let Ok(ev) = serde_json::from_str::<Value>(data) else {
            return Ok(());
        };
        let index = ev["index"].as_u64().unwrap_or(0) as usize;
        match ev["type"].as_str() {
            Some("message_start") => {
                self.usage.0 = ev["message"]["usage"]["input_tokens"].as_u64().unwrap_or(0);
            }
            Some("content_block_start") => {
                while self.blocks.len() <= index {
                    self.blocks.push(Value::Null);
                    self.partial_json.push(String::new());
                }
                self.blocks[index] = ev["content_block"].clone();
            }
            Some("content_block_delta") => {
                let Some(block) = self.blocks.get_mut(index) else {
                    return Ok(());
                };
                let d = &ev["delta"];
                match d["type"].as_str() {
                    Some("text_delta") => {
                        let piece = d["text"].as_str().unwrap_or("");
                        let old = block["text"].as_str().unwrap_or("").to_string();
                        block["text"] = Value::String(old + piece);
                        if !piece.is_empty() {
                            emit(ChatEvent::Delta(piece.to_string()));
                        }
                    }
                    Some("input_json_delta") => {
                        if let Some(p) = self.partial_json.get_mut(index) {
                            p.push_str(d["partial_json"].as_str().unwrap_or(""));
                        }
                    }
                    _ => {}
                }
            }
            Some("content_block_stop") => {
                let Some(block) = self.blocks.get_mut(index) else {
                    return Ok(());
                };
                match block["type"].as_str() {
                    Some("tool_use") => {
                        let raw = self
                            .partial_json
                            .get(index)
                            .map(String::as_str)
                            .unwrap_or("");
                        block["input"] = if raw.trim().is_empty() {
                            json!({})
                        } else {
                            serde_json::from_str(raw).unwrap_or(json!({}))
                        };
                    }
                    Some("text") => {
                        let t = block["text"].as_str().unwrap_or("").trim();
                        if !t.is_empty() {
                            emit(ChatEvent::Assistant(t.to_string()));
                        }
                    }
                    _ => {}
                }
            }
            Some("message_delta") => {
                self.usage.1 = ev["usage"]["output_tokens"]
                    .as_u64()
                    .unwrap_or(self.usage.1);
            }
            Some("error") => {
                return Err(ev["error"]["message"]
                    .as_str()
                    .unwrap_or("API error")
                    .to_string())
            }
            _ => {}
        }
        Ok(())
    }

    /// The message as the non-streaming API would have returned it.
    pub fn finish(self) -> Value {
        let content: Vec<Value> = self.blocks.into_iter().filter(|b| !b.is_null()).collect();
        json!({"content": content, "usage": {"input_tokens": self.usage.0, "output_tokens": self.usage.1}})
    }
}

/// Rebuilds an OpenAI-compatible chat completion from its stream chunks.
#[derive(Debug, Default)]
pub struct OpenAiStream {
    text: String,
    calls: Vec<Value>,
    usage: Option<Value>,
}

impl OpenAiStream {
    /// Take one `data:` payload (`[DONE]` is ignored); text deltas go to
    /// `emit`. An `error` chunk is returned as `Err`.
    pub fn feed(&mut self, data: &str, emit: &mut dyn FnMut(ChatEvent)) -> Result<(), String> {
        let Ok(ev) = serde_json::from_str::<Value>(data) else {
            return Ok(());
        };
        if let Some(e) = ev.get("error") {
            return Err(e["message"].as_str().unwrap_or("API error").to_string());
        }
        if ev["usage"].is_object() {
            self.usage = Some(ev["usage"].clone());
        }
        let d = &ev["choices"][0]["delta"];
        if let Some(piece) = d["content"].as_str() {
            if !piece.is_empty() {
                self.text.push_str(piece);
                emit(ChatEvent::Delta(piece.to_string()));
            }
        }
        for c in d["tool_calls"].as_array().into_iter().flatten() {
            let i = c["index"].as_u64().unwrap_or(self.calls.len() as u64) as usize;
            while self.calls.len() <= i {
                self.calls.push(json!({"id": "", "type": "function", "function": {"name": "", "arguments": ""}}));
            }
            let call = &mut self.calls[i];
            if let Some(id) = c["id"].as_str() {
                call["id"] = Value::String(id.to_string());
            }
            for key in ["name", "arguments"] {
                if let Some(p) = c["function"][key].as_str() {
                    let old = call["function"][key].as_str().unwrap_or("").to_string();
                    call["function"][key] = Value::String(old + p);
                }
            }
        }
        Ok(())
    }

    /// The completion as the non-streaming API would have returned it.
    pub fn finish(self) -> Value {
        let mut msg = json!({"role": "assistant", "content": if self.text.is_empty() { Value::Null } else { Value::String(self.text) }});
        if !self.calls.is_empty() {
            msg["tool_calls"] = Value::Array(self.calls);
        }
        let mut r = json!({"choices": [{"message": msg}]});
        if let Some(u) = self.usage {
            r["usage"] = u;
        }
        r
    }
}

fn api_error(r: &Value) -> Option<String> {
    r.get("error").map(|e| {
        e["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| e.to_string())
    })
}

/// One user message: call the model, run its tool calls, repeat until it
/// answers in text. `history` holds provider-native messages and grows;
/// after a failure it still alternates user / assistant correctly.
pub fn run_turn(
    cfg: &AiSettings,
    history: &mut Vec<Value>,
    turn: &UserTurn,
    post: &Post,
    exec: &Exec,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), String> {
    let r = run_steps(cfg, history, turn, post, exec, emit);
    if let Err(m) = &r {
        if history.last().is_some_and(|h| h["role"] != "assistant") {
            history.push(json!({"role": "assistant", "content": format!("(interrupted: {m})")}));
        }
    }
    r
}

fn run_steps(
    cfg: &AiSettings,
    history: &mut Vec<Value>,
    turn: &UserTurn,
    post: &Post,
    exec: &Exec,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), String> {
    let base = cfg.base_url.trim_end_matches('/');
    let mut turn = turn.clone();
    if !sees_images(cfg) {
        turn.images.clear();
    }
    let mut stream_err: Option<String> = None;
    forget_old_images(history);
    match cfg.provider {
        Provider::Anthropic => {
            history.push(user_message(Provider::Anthropic, &turn));
            let url = format!("{base}/v1/messages");
            let headers = vec![
                ("x-api-key".to_string(), cfg.api_key.clone()),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
            ];
            for _ in 0..MAX_STEPS {
                let body = json!({
                    "model": cfg.model, "max_tokens": MAX_TOKENS, "system": SYSTEM, "stream": true,
                    "tools": tool_defs(Provider::Anthropic), "messages": history,
                });
                let mut acc = AnthropicStream::default();
                let answer = post(&url, &headers, &body, &mut |d| match acc.feed(d, emit) {
                    Ok(()) => true,
                    Err(e) => {
                        stream_err = Some(e);
                        false
                    }
                });
                if let Some(e) = stream_err.take() {
                    return Err(e);
                }
                let (r, streamed) = match answer? {
                    Some(v) => (v, false),
                    None => (acc.finish(), true),
                };
                if let Some(e) = api_error(&r) {
                    return Err(e);
                }
                emit(ChatEvent::Usage {
                    input: r["usage"]["input_tokens"].as_u64().unwrap_or(0),
                    output: r["usage"]["output_tokens"].as_u64().unwrap_or(0),
                });
                let content = r["content"].as_array().cloned().unwrap_or_default();
                history.push(json!({"role": "assistant", "content": content}));
                let mut results = Vec::new();
                for block in &content {
                    match block["type"].as_str() {
                        Some("text") if !streamed => {
                            let t = block["text"].as_str().unwrap_or("").trim();
                            if !t.is_empty() {
                                emit(ChatEvent::Assistant(t.to_string()));
                            }
                        }
                        Some("tool_use") => {
                            let name = block["name"].as_str().unwrap_or("");
                            let (ok, out) = call_tool(exec, emit, name, &block["input"]);
                            results.push(json!({
                                "type": "tool_result", "tool_use_id": block["id"],
                                "content": tool_result_text(&out), "is_error": !ok
                            }));
                        }
                        _ => {}
                    }
                }
                if results.is_empty() {
                    emit(ChatEvent::Done);
                    return Ok(());
                }
                history.push(json!({"role": "user", "content": results}));
            }
        }
        Provider::OpenaiCompatible => {
            if history.is_empty() {
                history.push(json!({"role": "system", "content": SYSTEM}));
            }
            history.push(user_message(Provider::OpenaiCompatible, &turn));
            let url = format!("{base}/chat/completions");
            let mut headers = Vec::new();
            if !cfg.api_key.trim().is_empty() {
                headers.push((
                    "authorization".to_string(),
                    format!("Bearer {}", cfg.api_key.trim()),
                ));
            }
            for _ in 0..MAX_STEPS {
                let body = json!({
                    "model": cfg.model, "messages": history, "stream": true,
                    "tools": tool_defs(Provider::OpenaiCompatible),
                });
                let mut acc = OpenAiStream::default();
                let answer = post(&url, &headers, &body, &mut |d| match acc.feed(d, emit) {
                    Ok(()) => true,
                    Err(e) => {
                        stream_err = Some(e);
                        false
                    }
                });
                if let Some(e) = stream_err.take() {
                    return Err(e);
                }
                let r = match answer? {
                    Some(v) => v,
                    None => acc.finish(),
                };
                if let Some(e) = api_error(&r) {
                    return Err(e);
                }
                if r["usage"].is_object() {
                    emit(ChatEvent::Usage {
                        input: r["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
                        output: r["usage"]["completion_tokens"].as_u64().unwrap_or(0),
                    });
                }
                let msg = r["choices"][0]["message"].clone();
                if msg.is_null() {
                    return Err("the endpoint returned no message".into());
                }
                history.push(msg.clone());
                if let Some(t) = msg["content"].as_str().map(str::trim) {
                    if !t.is_empty() {
                        emit(ChatEvent::Assistant(t.to_string()));
                    }
                }
                let calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
                if calls.is_empty() {
                    emit(ChatEvent::Done);
                    return Ok(());
                }
                for c in calls {
                    let name = c["function"]["name"].as_str().unwrap_or("");
                    let args: Value = match &c["function"]["arguments"] {
                        Value::String(s) if s.trim().is_empty() => json!({}),
                        Value::String(s) => serde_json::from_str(s).unwrap_or(json!({})),
                        v => v.clone(),
                    };
                    let (_, out) = call_tool(exec, emit, name, &args);
                    history.push(json!({"role": "tool", "tool_call_id": c["id"], "content": tool_result_text(&out)}));
                }
            }
        }
    }
    Err(format!(
        "stopped after {MAX_STEPS} steps; say \"continue\" to go on"
    ))
}

fn call_tool(
    exec: &Exec,
    emit: &mut dyn FnMut(ChatEvent),
    name: &str,
    args: &Value,
) -> (bool, Value) {
    emit(ChatEvent::ToolStart {
        name: name.to_string(),
        args: args.clone(),
    });
    let (ok, out) = match exec(name, args) {
        Ok(v) => (true, v),
        Err(v) => (false, v),
    };
    emit(ChatEvent::Tool {
        name: name.to_string(),
        ok,
        args: args.clone(),
        result: out.clone(),
    });
    (ok, out)
}

/// Real HTTP transport (blocking; call from a worker thread). Reads a
/// `text/event-stream` answer line by line, anything else as JSON.
pub fn http_post(
    url: &str,
    headers: &[(String, String)],
    body: &Value,
    on_data: &mut dyn FnMut(&str) -> bool,
) -> Result<Option<Value>, String> {
    use std::io::BufRead;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(300)))
        .build()
        .into();
    let mut req = agent.post(url).header("content-type", "application/json");
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let mut resp = req.send_json(body).map_err(|e| e.to_string())?;
    let status = resp.status();
    let is_stream = resp
        .body()
        .mime_type()
        .is_some_and(|m| m.eq_ignore_ascii_case("text/event-stream"));
    if status.is_success() && is_stream {
        let reader = std::io::BufReader::new(resp.body_mut().as_reader());
        for line in reader.lines() {
            let line = line.map_err(|e| e.to_string())?;
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                break;
            }
            if !on_data(data) {
                return Err("stopped".into());
            }
        }
        return Ok(None);
    }
    let v: Value = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("HTTP {status}: {e}"))?;
    if !status.is_success() && v.get("error").is_none() {
        return Err(format!("HTTP {status}: {v}"));
    }
    Ok(Some(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn anthropic_tool_loop_runs_tools_and_finishes() {
        let cfg = AiSettings {
            api_key: "k".into(),
            ..Default::default()
        };
        let calls = RefCell::new(0);
        let post = |url: &str,
                    headers: &[(String, String)],
                    body: &Value,
                    _: &mut dyn FnMut(&str) -> bool| {
            assert!(url.ends_with("/v1/messages"));
            assert!(headers.iter().any(|(k, v)| k == "x-api-key" && v == "k"));
            assert!(body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "create_wall"));
            let mut n = calls.borrow_mut();
            *n += 1;
            Ok(Some(if *n == 1 {
                json!({"content": [
                    {"type": "text", "text": "Adding a wall."},
                    {"type": "tool_use", "id": "t1", "name": "create_wall", "input": {"start": [0,0,0], "end": ["4m",0,0]}}
                ]})
            } else {
                let last = body["messages"].as_array().unwrap().last().unwrap().clone();
                assert_eq!(last["content"][0]["type"], "tool_result");
                assert_eq!(last["content"][0]["tool_use_id"], "t1");
                json!({"content": [{"type": "text", "text": "Done."}]})
            }))
        };
        let exec = |name: &str, _args: &Value| {
            assert_eq!(name, "create_wall");
            Ok(json!({"result": {"element": 3}}))
        };
        let mut events = Vec::new();
        let mut history = Vec::new();
        run_turn(
            &cfg,
            &mut history,
            &UserTurn::text("draw a wall"),
            &post,
            &exec,
            &mut |e| events.push(e),
        )
        .unwrap();
        assert_eq!(*calls.borrow(), 2);
        assert_eq!(
            events[0],
            ChatEvent::Usage {
                input: 0,
                output: 0
            }
        );
        assert_eq!(events[1], ChatEvent::Assistant("Adding a wall.".into()));
        assert!(matches!(&events[2], ChatEvent::ToolStart { name, .. } if name == "create_wall"));
        assert!(
            matches!(&events[3], ChatEvent::Tool { name, ok: true, .. } if name == "create_wall")
        );
        assert_eq!(events.last(), Some(&ChatEvent::Done));
        assert_eq!(history.len(), 4);
    }

    #[test]
    fn openai_compatible_parses_string_arguments() {
        let cfg = AiSettings {
            provider: Provider::OpenaiCompatible,
            model: "llama".into(),
            api_key: String::new(),
            base_url: "http://localhost:11434/v1/".into(),
        };
        let calls = RefCell::new(0);
        let post = |url: &str,
                    headers: &[(String, String)],
                    body: &Value,
                    _: &mut dyn FnMut(&str) -> bool| {
            assert_eq!(url, "http://localhost:11434/v1/chat/completions");
            assert!(headers.is_empty());
            assert_eq!(body["messages"][0]["role"], "system");
            let mut n = calls.borrow_mut();
            *n += 1;
            Ok(Some(if *n == 1 {
                json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "c1", "type": "function", "function": {"name": "list_elements", "arguments": "{\"category\":\"walls\"}"}}
                ]}}]})
            } else {
                json!({"choices": [{"message": {"role": "assistant", "content": "There are no walls."}}]})
            }))
        };
        let exec = |name: &str, args: &Value| {
            assert_eq!(name, "list_elements");
            assert_eq!(args["category"], "walls");
            Err(json!({"error": "nope"}))
        };
        let mut events = Vec::new();
        let mut history = Vec::new();
        run_turn(
            &cfg,
            &mut history,
            &UserTurn::text("walls?"),
            &post,
            &exec,
            &mut |e| events.push(e),
        )
        .unwrap();
        assert!(matches!(&events[1], ChatEvent::Tool { ok: false, .. }));
        assert_eq!(
            events[2],
            ChatEvent::Assistant("There are no walls.".into())
        );
        assert_eq!(history[3]["role"], "tool");
    }

    #[test]
    fn api_errors_surface() {
        let cfg = AiSettings {
            api_key: "bad".into(),
            ..Default::default()
        };
        let post = |_: &str, _: &[(String, String)], _: &Value, _: &mut dyn FnMut(&str) -> bool| {
            Ok(Some(
                json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
            ))
        };
        let exec = |_: &str, _: &Value| Ok(json!({}));
        let mut history = Vec::new();
        let r = run_turn(
            &cfg,
            &mut history,
            &UserTurn::text("hi"),
            &post,
            &exec,
            &mut |_| {},
        );
        assert_eq!(r.unwrap_err(), "invalid x-api-key");
        // The history still alternates: the failed prompt has an answer.
        assert_eq!(history.len(), 2);
        assert_eq!(history[1]["role"], "assistant");
    }

    fn sse(events: &[Value]) -> Vec<String> {
        events.iter().map(|e| e.to_string()).collect()
    }

    #[test]
    fn anthropic_stream_rebuilds_text_and_tool_use() {
        let cfg = AiSettings {
            api_key: "k".into(),
            ..Default::default()
        };
        let calls = RefCell::new(0);
        let post = |_: &str,
                    _: &[(String, String)],
                    body: &Value,
                    on: &mut dyn FnMut(&str) -> bool| {
            assert_eq!(body["stream"], true);
            let mut n = calls.borrow_mut();
            *n += 1;
            let evs = if *n == 1 {
                sse(&[
                    json!({"type": "message_start", "message": {"usage": {"input_tokens": 12}}}),
                    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Draw"}}),
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ing."}}),
                    json!({"type": "content_block_stop", "index": 0}),
                    json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "t1", "name": "create_wall", "input": {}}}),
                    json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "{\"start\": [0,0"}}),
                    json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": ",0]}"}}),
                    json!({"type": "content_block_stop", "index": 1}),
                    json!({"type": "message_delta", "usage": {"output_tokens": 7}}),
                ])
            } else {
                sse(&[
                    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Done."}}),
                    json!({"type": "content_block_stop", "index": 0}),
                ])
            };
            for e in evs {
                assert!(on(&e));
            }
            Ok(None)
        };
        let exec = |name: &str, args: &Value| {
            assert_eq!(name, "create_wall");
            assert_eq!(args["start"], json!([0, 0, 0]));
            Ok(json!({"element": 4}))
        };
        let mut events = Vec::new();
        let mut history = Vec::new();
        run_turn(
            &cfg,
            &mut history,
            &UserTurn::text("wall"),
            &post,
            &exec,
            &mut |e| events.push(e),
        )
        .unwrap();
        assert_eq!(events[0], ChatEvent::Delta("Draw".into()));
        assert_eq!(events[1], ChatEvent::Delta("ing.".into()));
        assert_eq!(events[2], ChatEvent::Assistant("Drawing.".into()));
        assert_eq!(
            events[3],
            ChatEvent::Usage {
                input: 12,
                output: 7
            }
        );
        assert!(matches!(&events[4], ChatEvent::ToolStart { .. }));
        assert!(matches!(&events[5], ChatEvent::Tool { ok: true, .. }));
        // Text is not repeated after a streamed answer.
        let texts = events
            .iter()
            .filter(|e| matches!(e, ChatEvent::Assistant(_)))
            .count();
        assert_eq!(texts, 2);
        assert_eq!(history[1]["content"][1]["input"]["start"], json!([0, 0, 0]));
    }

    #[test]
    fn anthropic_stream_error_event_fails_the_turn() {
        let mut acc = AnthropicStream::default();
        let e = acc.feed(
            &json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}).to_string(),
            &mut |_| {},
        );
        assert_eq!(e.unwrap_err(), "Overloaded");
        // Garbage and unknown events are skipped.
        assert!(acc.feed("not json", &mut |_| {}).is_ok());
        assert!(acc.feed("{\"type\":\"ping\"}", &mut |_| {}).is_ok());
        // A delta for a block that never started is ignored.
        assert!(acc
            .feed(&json!({"type": "content_block_delta", "index": 3, "delta": {"type": "text_delta", "text": "x"}}).to_string(), &mut |_| {})
            .is_ok());
        assert_eq!(acc.finish()["content"], json!([]));
    }

    #[test]
    fn openai_stream_joins_tool_call_fragments() {
        let mut acc = OpenAiStream::default();
        let mut deltas = Vec::new();
        for c in [
            json!({"choices": [{"delta": {"content": "Hi"}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "list_", "arguments": "{\"cat"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"name": "elements", "arguments": "egory\":\"walls\"}"}}]}}]}),
            json!({"choices": [], "usage": {"prompt_tokens": 3, "completion_tokens": 4}}),
        ] {
            acc.feed(&c.to_string(), &mut |e| deltas.push(e)).unwrap();
        }
        assert!(acc.feed("[DONE]", &mut |_| {}).is_ok());
        assert_eq!(deltas, vec![ChatEvent::Delta("Hi".into())]);
        let r = acc.finish();
        let m = &r["choices"][0]["message"];
        assert_eq!(m["content"], "Hi");
        assert_eq!(m["tool_calls"][0]["id"], "c1");
        assert_eq!(m["tool_calls"][0]["function"]["name"], "list_elements");
        assert_eq!(
            m["tool_calls"][0]["function"]["arguments"],
            "{\"category\":\"walls\"}"
        );
        assert_eq!(r["usage"]["completion_tokens"], 4);
        let mut acc = OpenAiStream::default();
        let e = acc.feed("{\"error\":{\"message\":\"model not found\"}}", &mut |_| {});
        assert_eq!(e.unwrap_err(), "model not found");
    }

    #[test]
    fn images_become_provider_content_blocks() {
        let turn = UserTurn {
            text: "what is this".into(),
            images: vec![ImagePart {
                media_type: "image/png".into(),
                data_base64: "QUJD".into(),
            }],
        };
        let a = user_message(Provider::Anthropic, &turn);
        assert_eq!(a["content"][0]["type"], "image");
        assert_eq!(a["content"][0]["source"]["media_type"], "image/png");
        assert_eq!(a["content"][0]["source"]["data"], "QUJD");
        assert_eq!(a["content"][1]["text"], "what is this");
        let o = user_message(Provider::OpenaiCompatible, &turn);
        assert_eq!(
            o["content"][0]["image_url"]["url"],
            "data:image/png;base64,QUJD"
        );
        // Text-only stays a plain string; image-only gets a prompt.
        assert_eq!(
            user_message(Provider::Anthropic, &UserTurn::text("x"))["content"],
            "x"
        );
        let only = UserTurn {
            text: " ".into(),
            ..turn.clone()
        };
        assert!(
            user_message(Provider::Anthropic, &only)["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("image")
        );
    }

    #[test]
    fn images_are_dropped_for_models_without_vision() {
        let cfg = AiSettings {
            provider: Provider::OpenaiCompatible,
            model: "llama3.1".into(),
            api_key: String::new(),
            base_url: "http://localhost:11434/v1".into(),
        };
        assert!(!sees_images(&cfg));
        assert!(sees_images(&AiSettings {
            model: "llama3.2-vision".into(),
            ..cfg.clone()
        }));
        assert!(sees_images(&AiSettings::default()));
        let post =
            |_: &str, _: &[(String, String)], body: &Value, _: &mut dyn FnMut(&str) -> bool| {
                assert!(body["messages"][1]["content"].is_string());
                Ok(Some(
                    json!({"choices": [{"message": {"role": "assistant", "content": "ok"}}]}),
                ))
            };
        let turn = UserTurn {
            text: "see".into(),
            images: vec![ImagePart {
                media_type: "image/png".into(),
                data_base64: "QQ==".into(),
            }],
        };
        run_turn(
            &cfg,
            &mut Vec::new(),
            &turn,
            &post,
            &|_: &str, _: &Value| Ok(json!({})),
            &mut |_| {},
        )
        .unwrap();
    }

    #[test]
    fn only_the_newest_images_are_resent() {
        let img = UserTurn {
            text: "a".into(),
            images: vec![ImagePart {
                media_type: "image/png".into(),
                data_base64: "QQ==".into(),
            }],
        };
        let mut h = vec![
            user_message(Provider::Anthropic, &img),
            json!({"role": "assistant", "content": "ok"}),
            json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": "x"}]}),
        ];
        forget_old_images(&mut h);
        assert_eq!(h[0]["content"][0]["text"], "[image sent earlier]");
        assert_eq!(h[0]["content"][1]["text"], "a");
        assert_eq!(h[2]["content"][0]["type"], "tool_result");
        let mut o = vec![user_message(Provider::OpenaiCompatible, &img)];
        forget_old_images(&mut o);
        assert_eq!(o[0]["content"][0]["type"], "text");
        forget_old_images(&mut []);
    }

    #[test]
    fn long_tool_results_are_cut() {
        let v = json!({"s": "x".repeat(MAX_TOOL_RESULT_CHARS + 50)});
        let t = tool_result_text(&v);
        assert!(t.ends_with("narrow the query]"));
        assert!(t.chars().count() < MAX_TOOL_RESULT_CHARS + 40);
        assert_eq!(tool_result_text(&json!({"a": 1})), "{\"a\":1}");
    }

    #[test]
    fn readiness_needs_a_key_for_anthropic_only() {
        let mut s = AiSettings::default();
        assert!(!s.is_ready());
        s.api_key = "x".into();
        assert!(s.is_ready());
        let local = AiSettings {
            provider: Provider::OpenaiCompatible,
            model: "m".into(),
            api_key: String::new(),
            base_url: "http://localhost:1234/v1".into(),
        };
        assert!(local.is_ready());
    }
}
