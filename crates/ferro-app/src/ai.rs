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

/// How the user connected an AI in the guided setup (stable strings in
/// `settings.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// Ferro's MCP server registered in Claude Code or Claude Desktop.
    Claude,
    /// Ferro's MCP server registered in the Codex CLI.
    Codex,
    /// A model Ferro downloaded, served by `llama-server` on this computer.
    Local,
    /// The user's own Ollama on this computer.
    Ollama,
    /// The user's own Anthropic or OpenAI-compatible API key.
    ApiKey,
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
    /// `http://localhost:11434/v1`. Empty for [`Route::Local`] until its
    /// server runs (the port changes each start).
    pub base_url: String,
    /// The route the guided setup finished with (`None`: not set up).
    #[serde(default)]
    pub route: Option<Route>,
    /// Manifest id of the downloaded model, for [`Route::Local`].
    #[serde(default)]
    pub local_model: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            provider: Provider::Anthropic,
            model: "claude-sonnet-5-5".into(),
            api_key: String::new(),
            base_url: "https://api.anthropic.com".into(),
            route: None,
            local_model: String::new(),
        }
    }
}

impl AiSettings {
    pub fn load() -> AiSettings {
        let mut s: AiSettings = crate::app_settings::read_key("ai")
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        if s.route == Some(Route::Local) {
            s.base_url.clear();
        }
        s
    }

    /// Settings for the downloaded model `model_id` (the server's URL is
    /// filled in when it runs).
    pub fn local(model_id: &str) -> AiSettings {
        AiSettings {
            provider: Provider::OpenaiCompatible,
            model: crate::local_ai::server::ALIAS.into(),
            api_key: String::new(),
            base_url: String::new(),
            route: Some(Route::Local),
            local_model: model_id.into(),
        }
    }

    /// Settings for model `model` of the user's Ollama.
    pub fn ollama(model: &str) -> AiSettings {
        AiSettings {
            provider: Provider::OpenaiCompatible,
            model: model.into(),
            api_key: String::new(),
            base_url: format!("{}/v1", crate::local_ai::server::OLLAMA_URL),
            route: Some(Route::Ollama),
            local_model: String::new(),
        }
    }

    /// Whether the model runs on this computer (a small model: fewer
    /// tools per request, thinking off).
    pub fn is_small_local(&self) -> bool {
        matches!(self.route, Some(Route::Local | Route::Ollama))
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

    /// Whether the in-app chat can send: a model, a key for Anthropic, and
    /// an endpoint (a local server that runs).
    pub fn is_ready(&self) -> bool {
        !self.model.trim().is_empty()
            && !self.base_url.trim().is_empty()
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

/// Added to [`SYSTEM`] for a small local model, which otherwise asks for
/// coordinates or guesses ids (a level id as `wall_type`) and wanders.
const SMALL_MODEL_SYSTEM: &str = " Act at once with sensible defaults; never ask the user for \
positions or for confirmation: put new elements at the origin [0, 0, 0] going along +X; a \"5 m wall\" \
(\"tường 5 m\") is 5 m long (end 5000 mm from start) with the default height. Pass only the arguments you need; the defaults fill the rest. \
Do one thing per request, then stop and say what you did.";

/// The system prompt for `cfg`.
fn system_prompt(cfg: &AiSettings) -> String {
    if cfg.is_small_local() {
        format!("{SYSTEM}{SMALL_MODEL_SYSTEM}")
    } else {
        SYSTEM.to_string()
    }
}

/// Most model ↔ tool round trips per user message.
const MAX_STEPS: usize = 24;
/// Longest tool result sent back to the model, in characters.
pub const MAX_TOOL_RESULT_CHARS: usize = 12_000;
/// Most answer tokens per request.
const MAX_TOKENS: u32 = 4096;

/// Sampling temperature for a small local model.
const SMALL_MODEL_TEMPERATURE: f64 = 0.3;

/// Tools sent to a small local model per user message.
pub const SMALL_MODEL_TOOLS: usize = 16;

/// Tools a small model always gets: looking, selecting, undoing.
const CORE_TOOLS: [&str; 6] = [
    "list_elements",
    "get_element",
    "get_selection",
    "select_elements",
    "delete_elements",
    "undo",
];

/// Vietnamese words mapped to the English words of tool names.
const VI_WORDS: [(&str, &str); 44] = [
    ("cửa sổ", "window opening"),
    ("cầu thang", "stair"),
    ("lan can", "railing"),
    ("cao độ", "level elevation"),
    ("vật liệu", "material"),
    ("di chuyển", "move"),
    ("sao chép", "copy"),
    ("đối xứng", "mirror"),
    ("kích thước", "dimension"),
    ("ghi chú", "text note"),
    ("hình chữ nhật", "rectangle"),
    ("hình tròn", "circle"),
    ("hoàn tác", "undo"),
    ("làm lại", "redo"),
    ("khung nhìn", "view"),
    ("góc nhìn", "view"),
    ("phương án", "design option"),
    ("loại tường", "wall type"),
    ("tường", "wall"),
    ("cửa", "door family opening"),
    ("sàn", "floor"),
    ("mái", "roof"),
    ("cột", "column"),
    ("dầm", "beam"),
    ("tầng", "level"),
    ("phòng", "room"),
    ("trần", "ceiling"),
    ("lưới", "grid"),
    ("trục", "grid"),
    ("xóa", "delete"),
    ("xoá", "delete"),
    ("dời", "move"),
    ("xoay", "rotate"),
    ("chép", "copy"),
    ("gương", "mirror"),
    ("căn", "align"),
    ("khối", "box form"),
    ("hộp", "box"),
    ("chọn", "select selection"),
    ("xuất", "export"),
    ("lưu", "save"),
    ("đo", "dimension"),
    ("pha", "phase"),
    ("tên", "name"),
];

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2)
        .map(|w| w.trim_end_matches('s').to_string())
        .collect()
}

/// The tools most relevant to `text` (English or Vietnamese), at most
/// `k`, from `(name, description)` pairs: the core tools, then tools whose
/// name words appear in the text, then description matches, then the
/// common creation tools. Names keep the order of the input.
pub fn select_tools(text: &str, tools: &[(String, String)], k: usize) -> Vec<String> {
    let mut t = text.to_lowercase();
    for (vi, en) in VI_WORDS {
        if t.contains(vi) {
            t = t.replace(vi, &format!(" {en} "));
        }
    }
    let query = words(&t);
    let mut scored: Vec<(usize, usize)> = tools
        .iter()
        .enumerate()
        .map(|(i, (name, desc))| {
            if CORE_TOOLS.contains(&name.as_str()) {
                return (i, usize::MAX);
            }
            let nw = words(&name.replace('_', " "));
            let dw = words(&desc.to_lowercase());
            let score = query
                .iter()
                .map(|q| {
                    3 * nw.iter().filter(|w| *w == q).count()
                        + usize::from(dw.iter().take(40).any(|w| w == q))
                })
                .sum::<usize>();
            let common = [
                "create_wall",
                "create_level",
                "create_floor",
                "create_box",
                "move_elements",
            ]
            .contains(&name.as_str());
            (i, score * 2 + usize::from(common))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut keep: Vec<usize> = scored
        .into_iter()
        .take(k)
        .filter(|(_, s)| *s > 0)
        .map(|(i, _)| i)
        .collect();
    keep.sort_unstable();
    keep.into_iter().map(|i| tools[i].0.clone()).collect()
}

/// Every tool's schema (MCP tools and `run_python`).
fn all_tools() -> Vec<Value> {
    let mut tools = ferro_tools::list();
    tools.push(ferro_mcp::python::tool());
    tools
}

/// `schema` without its optional id arguments (an integer, or a list of
/// integers, that is not required). A small model fills them with
/// guesses (a level id as `wall_type`, `top_level: 0`) and then wanders;
/// without them the tool uses its defaults.
pub fn without_optional_ids(mut schema: Value) -> Value {
    let required: Vec<String> = schema["required"]
        .as_array()
        .map(|r| {
            r.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if let Some(props) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.retain(|k, v| {
            let is_id =
                v["type"] == "integer" || (v["type"] == "array" && v["items"]["type"] == "integer");
            !is_id || required.contains(k)
        });
    }
    schema
}

/// Tool definitions in the provider's format; `only` limits them by name
/// and `small` (a small local model) drops optional ids
/// ([`without_optional_ids`]).
fn tool_defs(provider: Provider, only: Option<&[String]>, small: bool) -> Vec<Value> {
    all_tools()
        .into_iter()
        .filter(|t| only.is_none_or(|o| o.iter().any(|n| t["name"] == n.as_str())))
        .map(|mut t| {
            if small {
                t["inputSchema"] = without_optional_ids(t["inputSchema"].take());
            }
            t
        })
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

/// The same failing tool call (name and arguments) this many times in one
/// user message ends the turn.
const MAX_SAME_FAILURES: usize = 3;

/// Failing tool calls of one turn by name and arguments: a model that
/// repeats one (a small model at low temperature can, until the step
/// limit) is told so, then stopped.
#[derive(Default)]
struct Repeats {
    failed: Vec<(String, usize)>,
    stop: Option<String>,
}

impl Repeats {
    /// The result text to send back for `name(args)`; a repeated failure
    /// gets a note, and the [`MAX_SAME_FAILURES`]th sets `stop`.
    fn result_text(&mut self, name: &str, args: &Value, ok: bool, out: &Value) -> String {
        let mut text = tool_result_text(out);
        if ok {
            return text;
        }
        let key = format!("{name} {args}");
        let n = match self.failed.iter_mut().find(|(k, _)| *k == key) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                self.failed.push((key, 1));
                1
            }
        };
        if n >= 2 {
            text.push_str(
                "\n(This exact call already failed: change the arguments, or tell the user what is missing.)",
            );
        }
        if n >= MAX_SAME_FAILURES && self.stop.is_none() {
            let why = out["error"].as_str().unwrap_or("it fails");
            self.stop = Some(format!(
                "Stopped: the AI repeated a step that fails ({name}: {why}). Rephrase the request, or choose a larger model."
            ));
        }
        text
    }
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
    let mut repeats = Repeats::default();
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
                    "tools": tool_defs(Provider::Anthropic, None, false), "messages": history,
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
                            let text = repeats.result_text(name, &block["input"], ok, &out);
                            results.push(json!({
                                "type": "tool_result", "tool_use_id": block["id"],
                                "content": text, "is_error": !ok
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
                if let Some(m) = repeats.stop.take() {
                    return Err(m);
                }
            }
        }
        Provider::OpenaiCompatible => {
            if history.is_empty() {
                history.push(json!({"role": "system", "content": system_prompt(cfg)}));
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
            let small = cfg.is_small_local();
            let mut only: Option<Vec<String>> = small.then(|| {
                let tools: Vec<(String, String)> = all_tools()
                    .iter()
                    .map(|t| {
                        (
                            t["name"].as_str().unwrap_or("").to_string(),
                            t["description"].as_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect();
                select_tools(&turn.text, &tools, SMALL_MODEL_TOOLS)
            });
            for _ in 0..MAX_STEPS {
                let mut body = json!({
                    "model": cfg.model, "messages": history, "stream": true,
                    "tools": tool_defs(Provider::OpenaiCompatible, only.as_deref(), small),
                });
                if cfg.route == Some(Route::Local) {
                    body["chat_template_kwargs"] = json!({"enable_thinking": false});
                }
                if small {
                    // Steadier tool calls than the server default (0.8).
                    body["temperature"] = json!(SMALL_MODEL_TEMPERATURE);
                }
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
                let mut msg = r["choices"][0]["message"].clone();
                if msg.is_null() {
                    return Err("the endpoint returned no message".into());
                }
                if small {
                    text_calls_to_structured(&mut msg, emit);
                }
                history.push(msg.clone());
                if let Some(t) = msg["content"].as_str().map(str::trim) {
                    if !t.is_empty() {
                        emit(ChatEvent::Assistant(t.to_string()));
                    }
                }
                let calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
                if let Some(o) = only.as_mut() {
                    for n in calls.iter().filter_map(|c| c["function"]["name"].as_str()) {
                        if !o.iter().any(|x| x == n) {
                            o.push(n.to_string());
                        }
                    }
                }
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
                    let (ok, out) = call_tool(exec, emit, name, &args);
                    let text = repeats.result_text(name, &args, ok, &out);
                    history.push(json!({"role": "tool", "tool_call_id": c["id"], "content": text}));
                }
                if let Some(m) = repeats.stop.take() {
                    return Err(m);
                }
            }
        }
    }
    Err(format!(
        "stopped after {MAX_STEPS} steps; say \"continue\" to go on"
    ))
}

/// When a small model wrote its tool calls (or `<think>` text) into the
/// answer instead of structured calls, move them to `tool_calls` and
/// replace the streamed text with what is left.
fn text_calls_to_structured(msg: &mut Value, emit: &mut dyn FnMut(ChatEvent)) {
    if msg["tool_calls"].as_array().is_some_and(|a| !a.is_empty()) {
        return;
    }
    let Some(text) = msg["content"].as_str().map(str::to_string) else {
        return;
    };
    let (rest, calls) = parse_text_tool_calls(&text);
    if calls.is_empty() && rest == text.trim() {
        return;
    }
    msg["content"] = Value::String(rest.clone());
    if !calls.is_empty() {
        msg["tool_calls"] = Value::Array(
            calls
                .into_iter()
                .enumerate()
                .map(|(i, (name, args))| {
                    json!({
                        "id": format!("call_text_{i}"), "type": "function",
                        "function": {"name": name, "arguments": args.to_string()}
                    })
                })
                .collect(),
        );
    }
    if rest.is_empty() {
        emit(ChatEvent::Assistant(String::new()));
    }
}

/// Tool calls a local model wrote as text instead of structured calls:
/// Hermes JSON (`<tool_call>{"name": ..., "arguments": {...}}</tool_call>`)
/// or Qwen3-Coder XML (`<tool_call><function=NAME><parameter=KEY>VALUE
/// </parameter></function></tool_call>`). Returns the text without them
/// (and without `<think>` blocks) and the calls found, in order.
pub fn parse_text_tool_calls(text: &str) -> (String, Vec<(String, Value)>) {
    let mut rest = String::new();
    let mut calls = Vec::new();
    let mut s = text;
    loop {
        let think = s.find("<think>");
        let call = s.find("<tool_call>");
        let (start, open, close) = match (think, call) {
            (Some(a), Some(b)) if a < b => (a, "<think>", "</think>"),
            (Some(a), None) => (a, "<think>", "</think>"),
            (_, Some(b)) => (b, "<tool_call>", "</tool_call>"),
            (None, None) => break,
        };
        rest.push_str(&s[..start]);
        let after = &s[start + open.len()..];
        let (inner, next) = match after.find(close) {
            Some(e) => (&after[..e], &after[e + close.len()..]),
            None => (after, ""),
        };
        if open == "<tool_call>" {
            if let Some(c) = parse_one_call(inner) {
                calls.push(c);
            }
        }
        s = next;
    }
    rest.push_str(s);
    let rest = rest.replace("</think>", "");
    (rest.trim().to_string(), calls)
}

fn parse_one_call(inner: &str) -> Option<(String, Value)> {
    let inner = inner.trim();
    if inner.starts_with('{') {
        let v: Value = serde_json::from_str(inner).ok()?;
        let name = v["name"].as_str()?.to_string();
        let args = match &v["arguments"] {
            Value::String(s) => serde_json::from_str(s).unwrap_or(json!({})),
            Value::Null => json!({}),
            a => a.clone(),
        };
        return Some((name, args));
    }
    let f = inner.strip_prefix("<function=")?;
    let end = f.find('>')?;
    let name = f[..end].trim().to_string();
    let mut args = serde_json::Map::new();
    let mut body = &f[end + 1..];
    while let Some(p) = body.find("<parameter=") {
        let b = &body[p + "<parameter=".len()..];
        let Some(e) = b.find('>') else { break };
        let key = b[..e].trim().to_string();
        let v = &b[e + 1..];
        let (raw, next) = match v.find("</parameter>") {
            Some(x) => (&v[..x], &v[x + "</parameter>".len()..]),
            None => (v, ""),
        };
        let raw = raw.trim();
        let val = serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()));
        args.insert(key, val);
        body = next;
    }
    (!name.is_empty()).then_some((name, Value::Object(args)))
}

/// A one-line request that checks a connection works, with no tools:
/// URL, headers and body.
pub fn ping_request(cfg: &AiSettings) -> (String, Vec<(String, String)>, Value) {
    let base = cfg.base_url.trim_end_matches('/');
    let ask = json!({"role": "user", "content": "Reply with the single word OK."});
    match cfg.provider {
        Provider::Anthropic => (
            format!("{base}/v1/messages"),
            vec![
                ("x-api-key".to_string(), cfg.api_key.clone()),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
            ],
            json!({"model": cfg.model, "max_tokens": 16, "messages": [ask]}),
        ),
        Provider::OpenaiCompatible => {
            let mut headers = Vec::new();
            if !cfg.api_key.trim().is_empty() {
                headers.push((
                    "authorization".to_string(),
                    format!("Bearer {}", cfg.api_key.trim()),
                ));
            }
            let mut body = json!({"model": cfg.model, "max_tokens": 64, "messages": [ask]});
            if cfg.route == Some(Route::Local) {
                body["chat_template_kwargs"] = json!({"enable_thinking": false});
            }
            (format!("{base}/chat/completions"), headers, body)
        }
    }
}

/// Send [`ping_request`] with `post`; Ok carries the model's reply.
pub fn ping(cfg: &AiSettings, post: &Post) -> Result<String, String> {
    let (url, headers, body) = ping_request(cfg);
    let r = post(&url, &headers, &body, &mut |_| true)?
        .ok_or_else(|| "the endpoint answered with a stream".to_string())?;
    if let Some(e) = api_error(&r) {
        return Err(e);
    }
    let text = match cfg.provider {
        Provider::Anthropic => r["content"][0]["text"].as_str(),
        Provider::OpenaiCompatible => r["choices"][0]["message"]["content"].as_str(),
    };
    match text {
        Some(t) => Ok(parse_text_tool_calls(t).0),
        None if r["choices"][0]["message"].is_object() => Ok(String::new()),
        None => Err(format!(
            "unexpected answer: {}",
            r.to_string().chars().take(200).collect::<String>()
        )),
    }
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
            ..Default::default()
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
            ..Default::default()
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
            ..Default::default()
        };
        assert!(local.is_ready());
        // A local route is not ready until its server has a URL.
        let mut l = AiSettings::local("qwen3.5-4b-q4km");
        assert!(l.is_small_local() && !l.is_ready());
        l.base_url = "http://127.0.0.1:5000/v1".into();
        assert!(l.is_ready());
        let o = AiSettings::ollama("qwen3.5:9b");
        assert!(o.is_ready() && o.is_small_local());
        assert!(!AiSettings::default().is_small_local());
    }

    #[test]
    fn old_settings_files_still_load() {
        let v = json!({"provider": "anthropic", "model": "m", "api_key": "k", "base_url": "u"});
        let s: AiSettings = serde_json::from_value(v).unwrap();
        assert_eq!(s.route, None);
        assert!(s.local_model.is_empty());
        let v = serde_json::to_value(AiSettings::local("x")).unwrap();
        assert_eq!(v["route"], "local");
    }

    fn catalogue() -> Vec<(String, String)> {
        all_tools()
            .iter()
            .map(|t| {
                (
                    t["name"].as_str().unwrap().to_string(),
                    t["description"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn small_models_get_relevant_tools() {
        let tools = catalogue();
        let en = select_tools("draw four walls 3m high", &tools, SMALL_MODEL_TOOLS);
        assert!(en.len() <= SMALL_MODEL_TOOLS);
        assert!(en.contains(&"create_wall".to_string()));
        assert!(en.contains(&"list_elements".to_string()));
        let vi = select_tools(
            "Tạo cầu thang và lan can cho tầng 2",
            &tools,
            SMALL_MODEL_TOOLS,
        );
        for want in ["create_stair", "create_railing", "create_level"] {
            assert!(vi.contains(&want.to_string()), "{want} missing from {vi:?}");
        }
        let roof = select_tools("thêm mái", &tools, SMALL_MODEL_TOOLS);
        assert!(roof.contains(&"create_roof".to_string()), "{roof:?}");
        // Nothing relevant: the core and common tools, never empty.
        let none = select_tools("xin chào", &tools, SMALL_MODEL_TOOLS);
        assert!(none.contains(&"create_wall".to_string()));
        // Degenerate k.
        assert!(select_tools("wall", &tools, 0).is_empty());
    }

    #[test]
    fn text_tool_calls_are_recovered() {
        let hermes = "Sure.\n<tool_call>\n{\"name\": \"create_wall\", \"arguments\": {\"start\": [0,0,0], \"end\": [\"4m\",0,0]}}\n</tool_call>";
        let (rest, calls) = parse_text_tool_calls(hermes);
        assert_eq!(rest, "Sure.");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "create_wall");
        assert_eq!(calls[0].1["end"][0], "4m");
        let xml = "<think>plan</think><tool_call>\n<function=create_level>\n<parameter=name>\nLevel 2\n</parameter>\n<parameter=elevation>\n3000\n</parameter>\n</function>\n</tool_call><tool_call>{\"name\":\"undo\",\"arguments\":\"{}\"}</tool_call>";
        let (rest, calls) = parse_text_tool_calls(xml);
        assert_eq!(rest, "");
        assert_eq!(calls[0].0, "create_level");
        assert_eq!(calls[0].1["name"], "Level 2");
        assert_eq!(calls[0].1["elevation"], 3000);
        assert_eq!(calls[1], ("undo".to_string(), json!({})));
        // Plain text and broken calls.
        assert_eq!(parse_text_tool_calls("hello").0, "hello");
        let (rest, calls) = parse_text_tool_calls("a <tool_call>{oops</tool_call> b");
        assert_eq!((rest.as_str(), calls.len()), ("a  b", 0));
        let (_, calls) = parse_text_tool_calls("<tool_call>{\"name\":\"undo\"}");
        assert_eq!(calls.len(), 1, "an unclosed call still counts");
    }

    #[test]
    fn a_repeated_failing_call_ends_the_turn() {
        let mut cfg = AiSettings::local("qwen3.5-2b-q4km");
        cfg.base_url = "http://127.0.0.1:9/v1".into();
        let sent = RefCell::new(Vec::new());
        let post = |_: &str,
                    _: &[(String, String)],
                    body: &Value,
                    _: &mut dyn FnMut(&str) -> bool| {
            sent.borrow_mut().push(body["messages"].clone());
            Ok(Some(
                json!({"choices": [{"message": {"role": "assistant", "content": null,
                "tool_calls": [{"id": "c", "type": "function", "function": {"name": "create_walls", "arguments": "{\"points\": [\"0,0,0\"]}"}}]}}]}),
            ))
        };
        let exec =
            |_: &str, _: &Value| Err(json!({"error": "cannot read length \"0,0,0\" for points"}));
        let mut history = Vec::new();
        let r = run_turn(
            &cfg,
            &mut history,
            &UserTurn::text("Tạo tường 5 m"),
            &post,
            &exec,
            &mut |_| {},
        );
        let m = r.unwrap_err();
        assert!(m.contains("repeated") && m.contains("create_walls"), "{m}");
        assert_eq!(sent.borrow().len(), MAX_SAME_FAILURES);
        // The second failure was flagged to the model.
        let second = sent.borrow()[2].as_array().unwrap().last().unwrap().clone();
        assert!(second["content"]
            .as_str()
            .unwrap()
            .contains("already failed"));
        // History stays well formed: the turn ends with an assistant note.
        assert_eq!(history.last().unwrap()["role"], "assistant");
    }

    #[test]
    fn optional_ids_are_dropped_required_ids_kept() {
        let s = without_optional_ids(json!({
            "type": "object",
            "properties": {
                "wall": {"type": "integer"}, "level": {"type": "integer"},
                "elements": {"type": "array", "items": {"type": "integer"}},
                "points": {"type": "array", "items": {"type": "array"}},
                "height": {"type": ["number", "string"]}
            },
            "required": ["wall"]
        }));
        let mut keys: Vec<_> = s["properties"].as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, ["height", "points", "wall"]);
        // No properties or no required list: unchanged or all ids dropped.
        assert_eq!(without_optional_ids(json!({})), json!({}));
        let s = without_optional_ids(json!({"properties": {"a": {"type": "integer"}}}));
        assert_eq!(s["properties"], json!({}));
    }

    #[test]
    fn local_turns_send_few_tools_without_thinking_and_parse_text_calls() {
        let mut cfg = AiSettings::local("qwen3.5-4b-q4km");
        cfg.base_url = "http://127.0.0.1:9/v1".into();
        let calls = RefCell::new(0);
        let post = |_: &str,
                    _: &[(String, String)],
                    body: &Value,
                    _: &mut dyn FnMut(&str) -> bool| {
            assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
            let n_tools = body["tools"].as_array().unwrap().len();
            assert!(n_tools <= SMALL_MODEL_TOOLS + 1, "{n_tools}");
            assert_eq!(body["temperature"], SMALL_MODEL_TEMPERATURE);
            let wall = body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["function"]["name"] == "create_wall")
                .unwrap();
            let props = &wall["function"]["parameters"]["properties"];
            assert!(props["start"].is_object() && props["height"].is_object());
            assert!(props["wall_type"].is_null() && props["level"].is_null());
            let mut n = calls.borrow_mut();
            *n += 1;
            Ok(Some(if *n == 1 {
                json!({"choices": [{"message": {"role": "assistant", "content": "<tool_call>{\"name\": \"create_wall\", \"arguments\": {\"start\": [0,0,0]}}</tool_call>"}}]})
            } else {
                json!({"choices": [{"message": {"role": "assistant", "content": "Done."}}]})
            }))
        };
        let ran = RefCell::new(Vec::new());
        let exec = |name: &str, args: &Value| {
            ran.borrow_mut().push((name.to_string(), args.clone()));
            Ok(json!({"created": [1]}))
        };
        let mut events = Vec::new();
        let mut history = Vec::new();
        run_turn(
            &cfg,
            &mut history,
            &UserTurn::text("vẽ tường"),
            &post,
            &exec,
            &mut |e| events.push(e),
        )
        .unwrap();
        assert_eq!(ran.borrow()[0].0, "create_wall");
        assert_eq!(history[2]["tool_calls"][0]["id"], "call_text_0");
        assert_eq!(history[3]["role"], "tool");
        assert!(events.contains(&ChatEvent::Assistant(String::new())));
        assert_eq!(events.last(), Some(&ChatEvent::Done));
    }

    #[test]
    fn ping_checks_the_connection() {
        let cfg = AiSettings {
            api_key: "k".into(),
            ..Default::default()
        };
        let (url, headers, body) = ping_request(&cfg);
        assert_eq!(url, "https://api.anthropic.com/v1/messages");
        assert!(headers.iter().any(|(k, _)| k == "x-api-key"));
        assert!(body.get("tools").is_none());
        let ok = |_: &str, _: &[(String, String)], _: &Value, _: &mut dyn FnMut(&str) -> bool| {
            Ok(Some(json!({"content": [{"type": "text", "text": "OK"}]})))
        };
        assert_eq!(ping(&cfg, &ok).unwrap(), "OK");
        let bad = |_: &str, _: &[(String, String)], _: &Value, _: &mut dyn FnMut(&str) -> bool| {
            Ok(Some(json!({"error": {"message": "invalid x-api-key"}})))
        };
        assert_eq!(ping(&cfg, &bad).unwrap_err(), "invalid x-api-key");
        let down = |_: &str, _: &[(String, String)], _: &Value, _: &mut dyn FnMut(&str) -> bool| {
            Err("connection refused".to_string())
        };
        assert!(ping(&cfg, &down).is_err());
        let mut local = AiSettings::local("m");
        local.base_url = "http://127.0.0.1:7/v1/".into();
        let (url, headers, body) = ping_request(&local);
        assert_eq!(url, "http://127.0.0.1:7/v1/chat/completions");
        assert!(headers.is_empty());
        assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
        let think =
            |_: &str, _: &[(String, String)], _: &Value, _: &mut dyn FnMut(&str) -> bool| {
                Ok(Some(
                    json!({"choices": [{"message": {"content": "<think>hm</think>OK"}}]}),
                ))
            };
        assert_eq!(ping(&local, &think).unwrap(), "OK");
    }
}
