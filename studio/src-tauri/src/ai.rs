//! The assistant's chat provider. Any OpenAI-compatible endpoint works: the user
//! sets a base URL, a model and a key, and the key never leaves this process.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::Manager;

const TIMEOUT_SECS: u64 = 180;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AiFile {
    base_url: String,
    model: String,
    api_key: String,
    /// Extra request headers as a JSON object, e.g. an app name a gateway wants.
    headers: String,
}

/// What the form shows. The key is replaced by a flag: it is never read back.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
    pub headers: String,
}

/// One streamed delta: the visible answer, or the model's reasoning. Sent to the
/// webview while the completion runs so the chat paints as it arrives.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDelta {
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<String>,
}

/// A tool call assembled from its streamed pieces.
#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}

impl AiFile {
    fn view(&self) -> AiConfig {
        AiConfig {
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            has_key: !self.api_key.is_empty(),
            headers: self.headers.clone(),
        }
    }
}

fn path(app: &tauri::AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("ai.json"))
        .unwrap_or_else(|_| PathBuf::from("ai.json"))
}

fn read(path: &Path) -> Result<AiFile, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("{} is not valid JSON: {e}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(AiFile::default()),
        Err(err) => Err(format!("cannot read {}: {err}", path.display())),
    }
}

/// Write beside the file, then rename; the key inside makes it private.
// shortcut: same helper as store.rs, duplicate until a third caller wants it.
fn write(path: &Path, file: &AiFile) -> Result<(), String> {
    let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text).map_err(|e| format!("cannot write {}: {e}", temp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot protect {}: {e}", temp.display()))?;
    }
    std::fs::rename(&temp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

#[tauri::command]
pub fn ai_config(app: tauri::AppHandle) -> Result<AiConfig, String> {
    Ok(read(&path(&app))?.view())
}

/// An empty key keeps the stored one, so saving the form twice is harmless.
#[tauri::command]
pub fn set_ai_config(
    app: tauri::AppHandle,
    base_url: String,
    model: String,
    api_key: String,
    headers: String,
) -> Result<AiConfig, String> {
    let file = path(&app);
    let mut config = read(&file)?;
    let base = base_url.trim().trim_end_matches('/').to_owned();
    if !base.is_empty() && !base.starts_with("http://") && !base.starts_with("https://") {
        return Err("The base URL must start with http:// or https://.".to_owned());
    }
    config.base_url = base;
    config.model = model.trim().to_owned();
    if !api_key.trim().is_empty() {
        config.api_key = api_key.trim().to_owned();
    }
    config.headers = headers.trim().to_owned();
    write(&file, &config)?;
    Ok(config.view())
}

/// One streamed chat completion. The body is the provider's own JSON; only the
/// endpoint, the key and the extra headers are ours to add. `stream` is forced
/// on so the deltas reach `channel`; the assembled message is returned as the
/// non-streaming response would have been.
#[tauri::command]
pub async fn ai_chat(
    app: tauri::AppHandle,
    body: Value,
    channel: tauri::ipc::Channel<AiDelta>,
) -> Result<Value, String> {
    let config = read(&path(&app))?;
    if config.base_url.is_empty() || config.model.is_empty() {
        return Err("Set the provider's base URL and model first.".to_owned());
    }
    let url = if config.base_url.ends_with("/chat/completions") {
        config.base_url.clone()
    } else {
        format!("{}/chat/completions", config.base_url)
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client
        .post(&url)
        .header(reqwest::header::CONTENT_TYPE, "application/json");
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    if !config.headers.is_empty() {
        let extra: Map<String, Value> = serde_json::from_str(&config.headers)
            .map_err(|e| format!("Extra headers is not a JSON object: {e}"))?;
        for (name, value) in extra {
            if let Some(value) = value.as_str() {
                request = request.header(name, value);
            }
        }
    }

    let mut body = body;
    if let Some(map) = body.as_object_mut() {
        map.insert("stream".to_owned(), Value::Bool(true));
    }
    let mut response = request
        .body(serde_json::to_vec(&body).map_err(|e| e.to_string())?)
        .send()
        .await
        .map_err(|e| format!("Cannot reach the provider: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.map_err(|e| e.to_string())?;
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text));
        let message = parsed
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| parsed.as_str())
            .unwrap_or("no detail");
        return Err(format!(
            "{} {}: {}",
            status.as_u16(),
            status.canonical_reason().unwrap_or("error"),
            truncate(message, 400)
        ));
    }

    // A gateway that ignores `stream` answers with one JSON body; keep that path.
    let sse = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/event-stream"));
    if !sse {
        let text = response.text().await.map_err(|e| e.to_string())?;
        return Ok(serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text)));
    }

    let mut content = String::new();
    let mut reasoning = String::new();
    let mut calls: Vec<Call> = Vec::new();
    let mut buffer = String::new();
    'stream: while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("The provider stream failed: {e}"))?
    {
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(at) = buffer.find('\n') {
            let line = buffer[..at].trim_end_matches('\r').to_owned();
            buffer.drain(..=at);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                break 'stream;
            }
            let Ok(event) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(message) = event.pointer("/error/message").and_then(Value::as_str) {
                return Err(format!(
                    "The provider refused the request: {}",
                    truncate(message, 400)
                ));
            }
            let Some(choice) = event.pointer("/choices/0") else {
                continue;
            };
            let Some(part) = choice.get("delta").or_else(|| choice.get("message")) else {
                continue;
            };

            let text = part
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !text.is_empty() {
                content.push_str(text);
                let _ = channel.send(AiDelta {
                    content: Some(text.to_owned()),
                    reasoning: None,
                });
            }
            // DeepSeek and Moonshot say `reasoning_content`; OpenRouter says `reasoning`.
            let thought = part
                .get("reasoning_content")
                .or_else(|| part.get("reasoning"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !thought.is_empty() {
                reasoning.push_str(thought);
                let _ = channel.send(AiDelta {
                    content: None,
                    reasoning: Some(thought.to_owned()),
                });
            }
            if let Some(list) = part.get("tool_calls").and_then(Value::as_array) {
                for piece in list {
                    let index = piece
                        .get("index")
                        .and_then(Value::as_u64)
                        .unwrap_or(calls.len() as u64) as usize;
                    while calls.len() <= index {
                        calls.push(Call::default());
                    }
                    let call = &mut calls[index];
                    if let Some(id) = piece.get("id").and_then(Value::as_str) {
                        call.id = id.to_owned();
                    }
                    if let Some(function) = piece.get("function") {
                        if let Some(name) = function.get("name").and_then(Value::as_str) {
                            // The name arrives whole in one delta; arguments arrive in pieces.
                            call.name = name.to_owned();
                        }
                        if let Some(args) = function.get("arguments").and_then(Value::as_str) {
                            call.arguments.push_str(args);
                        }
                    }
                }
            }
        }
    }

    let mut message = Map::new();
    message.insert(
        "content".to_owned(),
        if content.is_empty() {
            Value::Null
        } else {
            Value::String(content)
        },
    );
    if !reasoning.is_empty() {
        message.insert("reasoning_content".to_owned(), Value::String(reasoning));
    }
    if !calls.is_empty() {
        let list = calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                serde_json::json!({
                    "id": if call.id.is_empty() {
                        format!("call_{index}")
                    } else {
                        call.id.clone()
                    },
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments },
                })
            })
            .collect::<Vec<_>>();
        message.insert("tool_calls".to_owned(), Value::Array(list));
    }
    Ok(serde_json::json!({
        "choices": [ { "message": Value::Object(message) } ]
    }))
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max).collect::<String>() + "…"
}
