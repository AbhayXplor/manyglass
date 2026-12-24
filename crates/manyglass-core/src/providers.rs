//! BYOK cloud providers: presets, model listing, local key store, cloud model.
//!
//! The user picks a provider, pastes a key, and picks a model. Endpoints are
//! built into the presets so nobody has to type a base URL.
//!
//! Requests that hit a rate limit (HTTP 429) or a server error (5xx) are
//! retried with a wait from the response when present.

// ureq's error type is large. Retry closures pass it through unchanged.
#![allow(clippy::result_large_err)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::inference::{CompletionRequest, CompletionResponse, Model};
use crate::prompt::truncate_chars;

/// How a provider's HTTP API is shaped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiStyle {
    /// OpenAI-compatible: `/chat/completions` and `/models`.
    OpenAi,
    /// Anthropic Messages: `/messages` and `/models` with `x-api-key`.
    Anthropic,
    /// Google Generative Language: `:generateContent` and `/models?key=`.
    Google,
}

impl ApiStyle {
    /// Lowercase name for tables and docs.
    pub fn as_str(&self) -> &'static str {
        match self {
            ApiStyle::OpenAi => "openai-compatible",
            ApiStyle::Anthropic => "anthropic",
            ApiStyle::Google => "google",
        }
    }
}

/// A built-in provider preset.
#[derive(Debug, Clone)]
pub struct ProviderPreset {
    /// Id used in commands and the key store.
    pub id: &'static str,
    /// Human name.
    pub name: &'static str,
    /// API shape.
    pub style: ApiStyle,
    /// Base URL, without a trailing slash.
    pub base_url: &'static str,
    /// Conventional environment variable name for the key.
    pub env_var: &'static str,
    /// One-line note.
    pub note: &'static str,
}

/// All built-in providers, in display order.
pub const PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "openrouter",
        name: "OpenRouter",
        style: ApiStyle::OpenAi,
        base_url: "https://openrouter.ai/api/v1",
        env_var: "OPENROUTER_API_KEY",
        note: "Many models behind one key",
    },
    ProviderPreset {
        id: "openai",
        name: "OpenAI",
        style: ApiStyle::OpenAi,
        base_url: "https://api.openai.com/v1",
        env_var: "OPENAI_API_KEY",
        note: "GPT models",
    },
    ProviderPreset {
        id: "anthropic",
        name: "Anthropic",
        style: ApiStyle::Anthropic,
        base_url: "https://api.anthropic.com/v1",
        env_var: "ANTHROPIC_API_KEY",
        note: "Claude models",
    },
    ProviderPreset {
        id: "google",
        name: "Google Gemini",
        style: ApiStyle::Google,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        env_var: "GEMINI_API_KEY",
        note: "Gemini models",
    },
    ProviderPreset {
        id: "groq",
        name: "Groq",
        style: ApiStyle::OpenAi,
        base_url: "https://api.groq.com/openai/v1",
        env_var: "GROQ_API_KEY",
        note: "Fast open models",
    },
    ProviderPreset {
        id: "deepseek",
        name: "DeepSeek",
        style: ApiStyle::OpenAi,
        base_url: "https://api.deepseek.com/v1",
        env_var: "DEEPSEEK_API_KEY",
        note: "DeepSeek models",
    },
    ProviderPreset {
        id: "mistral",
        name: "Mistral",
        style: ApiStyle::OpenAi,
        base_url: "https://api.mistral.ai/v1",
        env_var: "MISTRAL_API_KEY",
        note: "Mistral models",
    },
    ProviderPreset {
        id: "together",
        name: "Together AI",
        style: ApiStyle::OpenAi,
        base_url: "https://api.together.xyz/v1",
        env_var: "TOGETHER_API_KEY",
        note: "Open models hosted",
    },
    ProviderPreset {
        id: "xai",
        name: "xAI",
        style: ApiStyle::OpenAi,
        base_url: "https://api.x.ai/v1",
        env_var: "XAI_API_KEY",
        note: "Grok models",
    },
];

/// Find a preset by id.
pub fn preset(id: &str) -> Option<&'static ProviderPreset> {
    PRESETS
        .iter()
        .find(|p| p.id == id.trim().to_ascii_lowercase())
}

fn http_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
}

fn read_json(
    response: std::result::Result<ureq::Response, ureq::Error>,
    what: &str,
) -> Result<Value> {
    match response {
        Ok(r) => r
            .into_json()
            .map_err(|e| Error::Model(format!("{what}: invalid response: {e}"))),
        Err(ureq::Error::Status(status, r)) => {
            let body = r.into_string().unwrap_or_default();
            Err(Error::ModelHttp {
                status,
                body: truncate_chars(body.trim(), 300),
            })
        }
        Err(e) => Err(Error::Model(format!("{what}: {e}"))),
    }
}

/// How many times a cloud request is retried after a rate limit or server error.
pub const MAX_RETRIES: u32 = 4;

const MAX_RETRY_DELAY: Duration = Duration::from_secs(90);

fn is_retryable(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

/// Parse a Retry-After value or a Google RetryInfo delay (`"47s"`, `"1.5s"`).
fn parse_retry_delay(text: &str) -> Option<Duration> {
    let secs = text.trim().strip_suffix('s').unwrap_or(text.trim());
    let value = secs.parse::<f64>().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some(Duration::from_secs_f64(value).min(MAX_RETRY_DELAY))
}

/// Wait time before a retry: Retry-After header, then Google RetryInfo in the
/// error body, then exponential backoff (1s, 2s, 4s, ...).
fn retry_delay(status: u16, retry_after: Option<&str>, body: &str, attempt: u32) -> Duration {
    if let Some(delay) = retry_after.and_then(parse_retry_delay) {
        return delay;
    }
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(details) = value["error"]["details"].as_array() {
            for detail in details {
                if let Some(delay) = detail["retryDelay"].as_str().and_then(parse_retry_delay) {
                    return delay;
                }
            }
        }
    }
    let _ = status;
    Duration::from_secs(1u64 << attempt.min(5)).min(MAX_RETRY_DELAY)
}

/// Retry a connection failure or a socket/read timeout. Bad URLs and
/// malformed protocol replies fail at once.
fn is_retryable_transport(err: &ureq::Transport) -> bool {
    matches!(
        err.kind(),
        ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Io
    )
}

/// Send a JSON request and decode the reply. HTTP 429, 5xx replies, and
/// transient transport failures (a connect timeout or a dropped socket) are
/// retried with a wait taken from the response when present. `build` is called
/// for each attempt so every retry sends a fresh request.
fn send_json_retrying<F>(mut build: F, what: &str) -> Result<Value>
where
    F: FnMut() -> std::result::Result<ureq::Response, ureq::Error>,
{
    let mut attempt = 0u32;
    loop {
        match build() {
            Ok(response) => return read_json(Ok(response), what),
            Err(ureq::Error::Status(status, response))
                if is_retryable(status) && attempt < MAX_RETRIES =>
            {
                let retry_after = response.header("retry-after").map(str::to_string);
                let body = response.into_string().unwrap_or_default();
                let delay = retry_delay(status, retry_after.as_deref(), &body, attempt);
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
                attempt += 1;
            }
            Err(ureq::Error::Transport(transport))
                if is_retryable_transport(&transport) && attempt < MAX_RETRIES =>
            {
                let delay = Duration::from_secs(1u64 << attempt.min(5)).min(MAX_RETRY_DELAY);
                std::thread::sleep(delay);
                attempt += 1;
            }
            Err(err) => return read_json(Err(err), what),
        }
    }
}

/// Fetch the model list for a provider with the given key.
///
/// The provider's API validates the key, so this doubles as a key check.
pub fn list_models(preset: &ProviderPreset, api_key: &str) -> Result<Vec<String>> {
    let what = format!("{} model list", preset.name);
    let mut ids: Vec<String> = match preset.style {
        ApiStyle::OpenAi => {
            let url = format!("{}/models", preset.base_url);
            let value = send_json_retrying(
                || {
                    http_agent(30)
                        .get(&url)
                        .set("Authorization", &format!("Bearer {api_key}"))
                        .call()
                },
                &what,
            )?;
            value["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect()
        }
        ApiStyle::Anthropic => {
            let url = format!("{}/models?limit=1000", preset.base_url);
            let value = send_json_retrying(
                || {
                    http_agent(30)
                        .get(&url)
                        .set("x-api-key", api_key)
                        .set("anthropic-version", "2023-06-01")
                        .call()
                },
                &what,
            )?;
            value["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect()
        }
        ApiStyle::Google => {
            let url = format!("{}/models?pageSize=1000", preset.base_url);
            let value = send_json_retrying(
                || {
                    http_agent(30)
                        .get(&url)
                        .set("x-goog-api-key", api_key)
                        .call()
                },
                &what,
            )?;
            value["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["name"].as_str())
                .map(|name| name.strip_prefix("models/").unwrap_or(name).to_string())
                .collect()
        }
    };
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// A model served by a cloud provider, called with the user's own key.
#[derive(Debug)]
pub struct CloudModel {
    style: ApiStyle,
    provider_name: String,
    base_url: String,
    api_key: String,
    model_name: String,
    agent: ureq::Agent,
    /// True for local runtimes that accept a per-prompt action JSON schema.
    structured_output: bool,
}

impl CloudModel {
    /// Create a cloud model from a preset, key, and model name.
    pub fn new(preset: &ProviderPreset, api_key: impl Into<String>, model: &str) -> Self {
        Self::with_style(preset.style, preset.name, preset.base_url, api_key, model)
    }

    /// Create an OpenAI-compatible model for a named endpoint. An empty key
    /// sends no Authorization header, which is what local runtimes expect.
    pub fn openai_compatible(
        name: &str,
        base_url: &str,
        api_key: impl Into<String>,
        model: &str,
    ) -> Self {
        Self::with_style(ApiStyle::OpenAi, name, base_url, api_key, model)
    }

    fn with_style(
        style: ApiStyle,
        provider_name: &str,
        base_url: &str,
        api_key: impl Into<String>,
        model: &str,
    ) -> Self {
        Self {
            style,
            provider_name: provider_name.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            model_name: model.trim().to_string(),
            agent: http_agent(120),
            structured_output: false,
        }
    }

    /// Ask the endpoint for constrained JSON on prompts that carry a schema.
    /// Used by the local runtime path. If a runtime rejects the field, the
    /// request is retried once without it.
    pub fn with_structured_output(mut self) -> Self {
        self.structured_output = true;
        self
    }

    fn openai_body(&self, request: &CompletionRequest) -> Value {
        let mut body = json!({
            "model": self.model_name,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.prompt }
            ],
            "temperature": request.temperature,
            "max_tokens": request.max_tokens
        });
        if self.structured_output {
            if let Some(schema) = request
                .json_schema
                .as_deref()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
            {
                body["response_format"] = json!({
                    "type": "json_schema",
                    "json_schema": { "name": "manyglass_action", "schema": schema }
                });
            }
            // Local reasoning models can spend the whole output budget on
            // hidden reasoning and return an empty content field. Crowd turns
            // need a short direct action, so ask for no thinking by default.
            if is_thinking_model(&self.model_name) {
                body["reasoning_effort"] = json!("none");
            }
        }
        body
    }

    fn post_openai(&self, url: &str, body: &Value, what: &str) -> Result<Value> {
        send_json_retrying(
            || {
                let mut request = self.agent.post(url).set("Content-Type", "application/json");
                if !self.api_key.is_empty() {
                    request = request.set("Authorization", &format!("Bearer {}", self.api_key));
                }
                request.send_json(body)
            },
            what,
        )
    }

    fn complete_openai(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let url = format!("{}/chat/completions", self.base_url);
        let what = format!("{} chat", self.provider_name);
        let body = self.openai_body(request);
        let value = match self.post_openai(&url, &body, &what) {
            Ok(value) => value,
            // Some runtimes reject response_format. Retry once as plain JSON;
            // the engine parses model replies leniently either way.
            Err(Error::ModelHttp {
                status: 400,
                body: err_body,
            }) if body.get("response_format").is_some() && schema_rejected(&err_body) => {
                let mut plain = body.clone();
                if let Some(map) = plain.as_object_mut() {
                    map.remove("response_format");
                }
                self.post_openai(&url, &plain, &what)?
            }
            Err(err) => return Err(err),
        };
        let message = &value["choices"][0]["message"];
        let text = message["content"].as_str().ok_or_else(|| {
            Error::Model(format!(
                "{}: unexpected response shape: {}",
                self.provider_name,
                truncate_chars(&value.to_string(), 200)
            ))
        })?;
        if text.trim().is_empty() && message["reasoning"].is_string() {
            return Err(Error::Model(format!(
                "{} ({}) returned only reasoning and no reply; thinking could not be disabled",
                self.provider_name, self.model_name
            )));
        }
        Ok(CompletionResponse {
            text: text.to_string(),
        })
    }

    fn complete_anthropic(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let url = format!("{}/messages", self.base_url);
        let body = json!({
            "model": self.model_name,
            "max_tokens": request.max_tokens,
            "temperature": request.temperature,
            "system": request.system,
            "messages": [
                { "role": "user", "content": request.prompt }
            ]
        });
        let what = format!("{} chat", self.provider_name);
        let value = send_json_retrying(
            || {
                self.agent
                    .post(&url)
                    .set("x-api-key", &self.api_key)
                    .set("anthropic-version", "2023-06-01")
                    .set("Content-Type", "application/json")
                    .send_json(&body)
            },
            &what,
        )?;
        let text = value["content"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|part| {
                if part["type"].as_str() == Some("text") || part["text"].is_string() {
                    part["text"].as_str()
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                Error::Model(format!(
                    "{}: unexpected response shape: {}",
                    self.provider_name,
                    truncate_chars(&value.to_string(), 200)
                ))
            })?;
        Ok(CompletionResponse {
            text: text.to_string(),
        })
    }

    fn google_body(&self, request: &CompletionRequest, with_schema: bool) -> Value {
        let mut generation = json!({
            "maxOutputTokens": google_output_budget(request.max_tokens),
            "temperature": request.temperature
        });
        if let Some(thinking) = google_thinking(&self.model_name) {
            generation["thinkingConfig"] = thinking;
        }
        if with_schema {
            if let Some(schema) = request
                .json_schema
                .as_deref()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
            {
                generation["responseFormat"] = json!({
                    "text": { "mimeType": "APPLICATION_JSON", "schema": schema }
                });
            }
        }
        json!({
            "system_instruction": { "parts": [{ "text": request.system }] },
            "contents": [
                { "role": "user", "parts": [{ "text": request.prompt }] }
            ],
            "generationConfig": generation
        })
    }

    fn post_google(&self, url: &str, body: &Value, what: &str) -> Result<Value> {
        send_json_retrying(
            || {
                self.agent
                    .post(url)
                    .set("x-goog-api-key", &self.api_key)
                    .set("Content-Type", "application/json")
                    .send_json(body)
            },
            what,
        )
    }

    fn google_reply_text(&self, value: &Value) -> Result<String> {
        if let Some(reason) = value["promptFeedback"]["blockReason"].as_str() {
            return Err(Error::Model(format!(
                "{} blocked the prompt ({reason})",
                self.provider_name
            )));
        }
        let Some(candidate) = value["candidates"].get(0) else {
            return Err(Error::Model(format!(
                "{}: no candidates in reply: {}",
                self.provider_name,
                truncate_chars(&value.to_string(), 200)
            )));
        };
        let mut text = String::new();
        if let Some(parts) = candidate["content"]["parts"].as_array() {
            for part in parts {
                if part["thought"].as_bool() == Some(true) {
                    continue;
                }
                if let Some(chunk) = part["text"].as_str() {
                    text.push_str(chunk);
                }
            }
        }
        let text = text.trim();
        if text.is_empty() {
            let reason = candidate["finishReason"].as_str().unwrap_or("no text");
            return Err(Error::Model(format!(
                "{}: empty reply ({reason})",
                self.provider_name
            )));
        }
        Ok(text.to_string())
    }

    fn complete_google(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let url = format!(
            "{}/models/{}:generateContent",
            self.base_url, self.model_name
        );
        let what = format!("{} chat", self.provider_name);
        let has_schema = request
            .json_schema
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .is_some();
        let body = self.google_body(request, has_schema);
        let value = match self.post_google(&url, &body, &what) {
            Ok(value) => value,
            // Some models reject structured output. Fall back to a plain reply
            // once; the engine parses JSON leniently either way.
            Err(Error::ModelHttp { status: 400, body }) if has_schema && schema_rejected(&body) => {
                let plain = self.google_body(request, false);
                self.post_google(&url, &plain, &what)?
            }
            Err(err) => return Err(err),
        };
        let text = self.google_reply_text(&value)?;
        Ok(CompletionResponse { text })
    }
}

/// Output cap for Google requests. Gemini 3 models count internal thinking
/// against `maxOutputTokens`, so a small visible-reply budget (128 for crowd
/// actions, 160 for chat) can run out before any text appears. The extra room
/// is only a cap; it does not force the model to write a longer reply.
fn google_output_budget(max_tokens: u32) -> u32 {
    max_tokens.saturating_add(512)
}

/// Thinking setting for Gemini models that think by default. Lite models
/// already default to minimal thinking; other Gemini 3 models accept
/// `thinkingLevel`. Older models and unknown names keep the API default.
fn google_thinking(model: &str) -> Option<Value> {
    let name = model.to_ascii_lowercase();
    if name.starts_with("gemini-3") && !name.contains("lite") {
        Some(json!({ "thinkingLevel": "LOW" }))
    } else {
        None
    }
}

/// True when an HTTP 400 looks like a structured-output rejection.
fn schema_rejected(body: &str) -> bool {
    let lower = body.to_lowercase();
    lower.contains("response_format")
        || lower.contains("responseformat")
        || lower.contains("response_mime_type")
        || lower.contains("response_schema")
        || lower.contains("json_schema")
        || lower.contains("structured output")
}

/// True for local models that reason by default and accept
/// `reasoning_effort: "none"` (Ollama and recent llama.cpp builds).
fn is_thinking_model(model: &str) -> bool {
    let name = model.to_ascii_lowercase();
    [
        "qwen3",
        "qwq",
        "deepseek-r1",
        "gpt-oss",
        "magistral",
        "reasoning",
        "thinking",
    ]
    .iter()
    .any(|marker| name.contains(marker))
}

impl Model for CloudModel {
    fn name(&self) -> &str {
        &self.model_name
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        match self.style {
            ApiStyle::OpenAi => self.complete_openai(request),
            ApiStyle::Anthropic => self.complete_anthropic(request),
            ApiStyle::Google => self.complete_google(request),
        }
    }
}

/// Path of the local key store inside a data directory.
pub fn keys_path(data_dir: &Path) -> PathBuf {
    data_dir.join("keys.json")
}

/// Mask a key for display: keep only the last four characters.
pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 4 {
        return "****".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("****{tail}")
}

/// Load all stored keys. A missing file means no keys.
pub fn load_all_keys(data_dir: &Path) -> Result<BTreeMap<String, String>> {
    let path = keys_path(data_dir);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = std::fs::read_to_string(&path)?;
    let keys: BTreeMap<String, String> = serde_json::from_str(&text)?;
    Ok(keys)
}

/// Load the key for one provider, if any.
pub fn load_key(data_dir: &Path, provider_id: &str) -> Result<Option<String>> {
    Ok(load_all_keys(data_dir)?.get(provider_id).cloned())
}

fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Save a key for a provider in the local key store.
pub fn save_key(data_dir: &Path, provider_id: &str, api_key: &str) -> Result<()> {
    let Some(preset) = preset(provider_id) else {
        return Err(Error::Invalid(format!("unknown provider: {provider_id}")));
    };
    if api_key.trim().is_empty() {
        return Err(Error::Invalid("API key is empty".into()));
    }
    std::fs::create_dir_all(data_dir)?;
    let mut keys = load_all_keys(data_dir)?;
    keys.insert(preset.id.to_string(), api_key.trim().to_string());
    let path = keys_path(data_dir);
    std::fs::write(&path, serde_json::to_string_pretty(&keys)?)?;
    restrict_permissions(&path);
    Ok(())
}

/// Remove a stored key. Returns true if a key was removed.
pub fn remove_key(data_dir: &Path, provider_id: &str) -> Result<bool> {
    let mut keys = load_all_keys(data_dir)?;
    let removed = keys.remove(provider_id.trim()).is_some();
    if removed {
        let path = keys_path(data_dir);
        std::fs::write(&path, serde_json::to_string_pretty(&keys)?)?;
        restrict_permissions(&path);
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn test_preset(style: ApiStyle, base_url: &str) -> ProviderPreset {
        ProviderPreset {
            id: "test",
            name: "Test Provider",
            style,
            base_url: Box::leak(base_url.to_string().into_boxed_str()),
            env_var: "TEST_API_KEY",
            note: "test",
        }
    }

    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut header_end = None;
        loop {
            let n = stream.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                break;
            }
        }
        let header_end = header_end.unwrap_or(buffer.len());
        let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
        let content_length = headers
            .lines()
            .find_map(|line| {
                let lower = line.to_lowercase();
                lower
                    .strip_prefix("content-length:")
                    .and_then(|v| v.trim().parse::<usize>().ok())
            })
            .unwrap_or(0);
        while buffer.len() < header_end + content_length {
            let n = stream.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..n]);
        }
        String::from_utf8_lossy(&buffer).to_string()
    }

    fn write_reply(
        stream: &mut std::net::TcpStream,
        status: u16,
        headers: &[(&str, &str)],
        body: &str,
    ) {
        let reason = if status == 200 { "OK" } else { "Error" };
        let mut response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in headers {
            response.push_str(&format!("{name}: {value}\r\n"));
        }
        response.push_str("\r\n");
        response.push_str(body);
        stream.write_all(response.as_bytes()).unwrap();
        stream.flush().unwrap();
    }

    /// Tiny single-request HTTP server. Returns (base_url, captured_request).
    fn mock_server(response_body: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let captured = read_request(&mut stream);
            write_reply(&mut stream, 200, &[], response_body);
            captured
        });
        (format!("http://{}", addr), handle)
    }

    /// One response for [`sequence_server`]: status, extra headers, body.
    type FakeResponse = (u16, Vec<(&'static str, &'static str)>, String);

    /// HTTP server that answers the next requests with the given status, extra
    /// headers, and body. Returns (base_url, captured_requests).
    fn sequence_server(responses: Vec<FakeResponse>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut captured = Vec::new();
            for (status, headers, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                captured.push(read_request(&mut stream));
                write_reply(&mut stream, status, &headers, &body);
            }
            captured
        });
        (format!("http://{}", addr), handle)
    }

    fn sample_request() -> CompletionRequest {
        CompletionRequest {
            system: "sys".into(),
            prompt: "hello".into(),
            max_tokens: 100,
            temperature: 0.5,
            json_schema: None,
        }
    }

    #[test]
    fn presets_are_unique_and_https() {
        let mut ids: Vec<&str> = PRESETS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), PRESETS.len());
        for p in PRESETS {
            assert!(p.base_url.starts_with("https://"), "{}", p.id);
            assert!(!p.base_url.ends_with('/'), "{}", p.id);
            assert!(p.env_var.ends_with("_API_KEY"), "{}", p.id);
            assert!(preset(p.id).is_some());
        }
        assert!(preset("nope").is_none());
        assert!(preset("OPENROUTER").is_some());
    }

    #[test]
    fn masks_keys() {
        assert_eq!(mask_key("sk-or-1234567890abcd"), "****abcd");
        assert_eq!(mask_key("abc"), "****");
    }

    #[test]
    fn key_store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_key(dir.path(), "openrouter").unwrap().is_none());
        save_key(dir.path(), "openrouter", "  sk-or-secret-1234  ").unwrap();
        save_key(dir.path(), "anthropic", "sk-ant-secret-5678").unwrap();
        assert_eq!(
            load_key(dir.path(), "openrouter").unwrap().as_deref(),
            Some("sk-or-secret-1234")
        );
        assert_eq!(load_all_keys(dir.path()).unwrap().len(), 2);
        assert!(remove_key(dir.path(), "openrouter").unwrap());
        assert!(!remove_key(dir.path(), "openrouter").unwrap());
        assert!(load_key(dir.path(), "anthropic").unwrap().is_some());
        assert!(save_key(dir.path(), "unknown", "x").is_err());
        assert!(save_key(dir.path(), "openai", "   ").is_err());
    }

    #[test]
    fn openai_style_chat_and_models() {
        let body =
            r#"{"choices":[{"message":{"role":"assistant","content":"{\"action\":\"ignore\"}"}}]}"#;
        let (base, handle) = mock_server(body);
        let preset = test_preset(ApiStyle::OpenAi, &format!("{base}/v1"));
        let model = CloudModel::new(&preset, "sk-test", "gpt-small");
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, r#"{"action":"ignore"}"#);
        let captured = handle.join().unwrap();
        assert!(captured.starts_with("POST /v1/chat/completions "));
        assert!(captured.contains("Authorization: Bearer sk-test"));
        assert!(captured.contains("\"model\":\"gpt-small\""));
        assert!(captured.contains("\"system\""));

        let (base, handle) = mock_server(r#"{"data":[{"id":"b-model"},{"id":"a-model"}]}"#);
        let preset = test_preset(ApiStyle::OpenAi, &format!("{base}/v1"));
        let ids = list_models(&preset, "sk-test").unwrap();
        assert_eq!(ids, vec!["a-model".to_string(), "b-model".to_string()]);
        let captured = handle.join().unwrap();
        assert!(captured.starts_with("GET /v1/models "));
    }

    #[test]
    fn anthropic_style_chat_and_models() {
        let body = r#"{"content":[{"type":"text","text":"hello from claude"}]}"#;
        let (base, handle) = mock_server(body);
        let preset = test_preset(ApiStyle::Anthropic, &format!("{base}/v1"));
        let model = CloudModel::new(&preset, "sk-ant-test", "claude-small");
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, "hello from claude");
        let captured = handle.join().unwrap();
        assert!(captured.starts_with("POST /v1/messages "));
        assert!(captured.contains("x-api-key: sk-ant-test"));
        assert!(captured.contains("anthropic-version: 2023-06-01"));
        assert!(captured.contains("\"system\":\"sys\""));

        let (base, handle) = mock_server(r#"{"data":[{"id":"claude-a"},{"id":"claude-b"}]}"#);
        let preset = test_preset(ApiStyle::Anthropic, &format!("{base}/v1"));
        let ids = list_models(&preset, "sk-ant-test").unwrap();
        assert_eq!(ids.len(), 2);
        let captured = handle.join().unwrap();
        assert!(captured.starts_with("GET /v1/models?limit=1000 "));
    }

    #[test]
    fn google_style_chat_and_models() {
        let body = r#"{"candidates":[{"content":{"parts":[{"text":"hello from gemini"}]}}]}"#;
        let (base, handle) = mock_server(body);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, "hello from gemini");
        let captured = handle.join().unwrap();
        assert!(captured.starts_with("POST /v1beta/models/gemini-small:generateContent "));
        assert!(captured.contains("x-goog-api-key: AIza-test"));
        assert!(
            !captured.contains("key=AIza-test") && !captured.contains("key=AIza"),
            "the key must not go in the URL"
        );
        assert!(captured.contains("system_instruction"));

        let (base, handle) =
            mock_server(r#"{"models":[{"name":"models/gemini-b"},{"name":"models/gemini-a"}]}"#);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let ids = list_models(&preset, "AIza-test").unwrap();
        assert_eq!(ids, vec!["gemini-a".to_string(), "gemini-b".to_string()]);
        let captured = handle.join().unwrap();
        assert!(captured.contains("GET /v1beta/models?pageSize=1000 "));
        assert!(captured.contains("x-goog-api-key: AIza-test"));
    }

    #[test]
    fn google_sends_action_schema_as_structured_output() {
        let body = r#"{"candidates":[{"content":{"parts":[{"text":"{\"action\":\"ignore\"}"}]}}]}"#;
        let (base, handle) = mock_server(body);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let mut request = sample_request();
        request.json_schema = Some(
            r#"{"type":"object","properties":{"action":{"type":"string"}},"required":["action"],"additionalProperties":false}"#
                .to_string(),
        );
        let reply = model.complete(&request).unwrap();
        assert_eq!(reply.text, r#"{"action":"ignore"}"#);
        let captured = handle.join().unwrap();
        assert!(captured.contains("\"responseFormat\""), "{captured}");
        assert!(captured.contains("\"APPLICATION_JSON\""), "{captured}");
        assert!(captured.contains("\"schema\""), "{captured}");
        assert!(
            captured.contains("\"additionalProperties\":false"),
            "{captured}"
        );
    }

    #[test]
    fn google_thinking_models_get_headroom_and_low_thinking() {
        let preset = test_preset(ApiStyle::Google, "https://example.test/v1beta");
        let mut request = sample_request();

        let flash = CloudModel::new(&preset, "AIza-test", "gemini-3.8-flash");
        let body = flash.google_body(&request, false);
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 612);
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "LOW"
        );

        let lite = CloudModel::new(&preset, "AIza-test", "gemini-3.5-flash-lite");
        let body = lite.google_body(&request, false);
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 612);
        assert!(
            body["generationConfig"].get("thinkingConfig").is_none(),
            "lite models already default to minimal thinking"
        );

        let old = CloudModel::new(&preset, "AIza-test", "gemini-2.5-pro");
        let body = old.google_body(&request, false);
        assert!(body["generationConfig"].get("thinkingConfig").is_none());
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 612);

        request.max_tokens = 4000;
        let body = flash.google_body(&request, false);
        assert_eq!(
            body["generationConfig"]["maxOutputTokens"], 4512,
            "headroom scales with the request"
        );
    }

    #[test]
    fn google_retries_without_structured_output_when_rejected() {
        let rejection = r#"{"error":{"code":400,"message":"Invalid value at generation_config.response_format","status":"INVALID_ARGUMENT"}}"#.to_string();
        let ok = r#"{"candidates":[{"content":{"parts":[{"text":"{\"action\":\"ignore\"}"}]}}]}"#
            .to_string();
        let (base, handle) = sequence_server(vec![(400, vec![], rejection), (200, vec![], ok)]);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let mut request = sample_request();
        request.json_schema = Some(r#"{"type":"object"}"#.to_string());
        let reply = model.complete(&request).unwrap();
        assert_eq!(reply.text, r#"{"action":"ignore"}"#);
        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 2);
        assert!(captured[0].contains("responseFormat"));
        assert!(!captured[1].contains("responseFormat"));
    }

    #[test]
    fn google_skips_thought_parts_and_joins_text() {
        let body = r#"{"candidates":[{"content":{"parts":[{"text":"thinking out loud","thought":true},{"text":"{\"action\":"},{"text":"\"ignore\"}"}]},"finishReason":"STOP"}]}"#;
        let (base, handle) = mock_server(body);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, r#"{"action":"ignore"}"#);
        handle.join().unwrap();
    }

    #[test]
    fn google_reports_blocked_prompts_and_empty_replies() {
        let (base, handle) = mock_server(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let err = model.complete(&sample_request()).unwrap_err().to_string();
        assert!(
            err.contains("blocked the prompt") && err.contains("SAFETY"),
            "{err}"
        );
        handle.join().unwrap();

        let (base, handle) = mock_server(
            r#"{"candidates":[{"content":{"parts":[{"text":"thinking","thought":true}]},"finishReason":"MAX_TOKENS"}]}"#,
        );
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let err = model.complete(&sample_request()).unwrap_err().to_string();
        assert!(
            err.contains("empty reply") && err.contains("MAX_TOKENS"),
            "{err}"
        );
        handle.join().unwrap();
    }

    #[test]
    fn retries_after_429_and_honors_retry_delay() {
        let limited = r#"{"error":{"code":429,"message":"quota exceeded","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"0s"}]}}"#.to_string();
        let ok = r#"{"candidates":[{"content":{"parts":[{"text":"after wait"}]}}]}"#.to_string();
        let (base, handle) = sequence_server(vec![(429, vec![], limited), (200, vec![], ok)]);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, "after wait");
        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 2);
        assert!(captured[0].contains("x-goog-api-key: AIza-test"));
        assert!(captured[1].contains("x-goog-api-key: AIza-test"));
    }

    #[test]
    fn retries_stop_after_the_limit() {
        let limited =
            r#"{"error":{"code":429,"message":"quota exceeded","status":"RESOURCE_EXHAUSTED"}}"#
                .to_string();
        let responses =
            vec![(429, vec![("Retry-After", "0")], limited); (MAX_RETRIES + 1) as usize];
        let (base, handle) = sequence_server(responses);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let model = CloudModel::new(&preset, "AIza-test", "gemini-small");
        let err = model.complete(&sample_request()).unwrap_err();
        assert!(matches!(err, Error::ModelHttp { status: 429, .. }), "{err}");
        assert_eq!(handle.join().unwrap().len(), (MAX_RETRIES + 1) as usize);
    }

    #[test]
    fn local_structured_output_sends_schema_and_disables_thinking() {
        let body =
            r#"{"choices":[{"message":{"role":"assistant","content":"{\"action\":\"ignore\"}"}}]}"#;
        let (base, handle) = mock_server(body);
        let model =
            CloudModel::openai_compatible("Ollama", &format!("{base}/v1"), "", "qwen3:0.6b")
                .with_structured_output();
        let mut request = sample_request();
        request.json_schema = Some(
            r#"{"type":"object","properties":{"action":{"type":"string"}},"required":["action"],"additionalProperties":false}"#
                .to_string(),
        );
        let reply = model.complete(&request).unwrap();
        assert_eq!(reply.text, r#"{"action":"ignore"}"#);
        let captured = handle.join().unwrap();
        assert!(captured.contains("\"response_format\""), "{captured}");
        assert!(captured.contains("\"json_schema\""), "{captured}");
        assert!(
            captured.contains("\"additionalProperties\":false"),
            "{captured}"
        );
        assert!(
            captured.contains("\"reasoning_effort\":\"none\""),
            "thinking models ask for no hidden reasoning: {captured}"
        );

        let body = r#"{"choices":[{"message":{"role":"assistant","content":"hi"}}]}"#;
        let (base, handle) = mock_server(body);
        let model =
            CloudModel::openai_compatible("Ollama", &format!("{base}/v1"), "", "llama3.2:1b")
                .with_structured_output();
        model.complete(&sample_request()).unwrap();
        let captured = handle.join().unwrap();
        assert!(
            !captured.contains("reasoning_effort"),
            "ordinary models get no extra field: {captured}"
        );
    }

    #[test]
    fn local_structured_output_falls_back_when_schema_is_rejected() {
        let rejection = r#"{"error":"response_format json_schema is not supported"}"#.to_string();
        let ok = r#"{"choices":[{"message":{"role":"assistant","content":"plain"}}]}"#.to_string();
        let (base, handle) = sequence_server(vec![(400, vec![], rejection), (200, vec![], ok)]);
        let model =
            CloudModel::openai_compatible("Ollama", &format!("{base}/v1"), "", "small-model")
                .with_structured_output();
        let mut request = sample_request();
        request.json_schema = Some(r#"{"type":"object"}"#.to_string());
        let reply = model.complete(&request).unwrap();
        assert_eq!(reply.text, "plain");
        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 2);
        assert!(captured[0].contains("response_format"));
        assert!(!captured[1].contains("response_format"));
    }

    #[test]
    fn empty_reply_with_reasoning_is_an_error_not_a_blank_action() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"","reasoning":"thinking..."},"finish_reason":"length"}]}"#;
        let (base, handle) = mock_server(body);
        let model = CloudModel::openai_compatible(
            "Ollama",
            &format!("{base}/v1"),
            "",
            "some-thinking-model",
        );
        let err = model.complete(&sample_request()).unwrap_err().to_string();
        assert!(err.contains("returned only reasoning"), "{err}");
        handle.join().unwrap();
    }

    #[test]
    fn parses_retry_delays() {
        assert_eq!(parse_retry_delay("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_delay("1.5s"), Some(Duration::from_millis(1500)));
        assert_eq!(parse_retry_delay("500s"), Some(MAX_RETRY_DELAY));
        assert_eq!(parse_retry_delay("soon"), None);
        let info = r#"{"error":{"details":[{"retryDelay":"7s"}]}}"#;
        assert_eq!(
            retry_delay(429, None, info, 0),
            Duration::from_secs(7),
            "Google RetryInfo is used when the header is missing"
        );
        assert_eq!(retry_delay(503, None, "oops", 1), Duration::from_secs(2));
    }

    #[test]
    fn retries_a_dropped_connection_then_succeeds() {
        let body =
            r#"{"choices":[{"message":{"role":"assistant","content":"second try"}}]}"#.to_string();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            // First attempt: accept and close without a reply (a dropped socket).
            let (mut first, _) = listener.accept().unwrap();
            let _ = read_request(&mut first);
            drop(first);
            // Second attempt: answer normally.
            let (mut second, _) = listener.accept().unwrap();
            let mut captured = read_request(&mut second);
            write_reply(&mut second, 200, &[], &body);
            captured.push('#');
            captured
        });
        let preset = test_preset(ApiStyle::OpenAi, &format!("http://{addr}/v1"));
        let model = CloudModel::new(&preset, "sk-test", "small-model");
        // Backoff is 1s on the first retry; keep the test short by using the
        // retry helper directly with the same code path.
        let started = std::time::Instant::now();
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, "second try");
        assert!(
            started.elapsed() >= Duration::from_millis(900),
            "the retry waits before a second attempt"
        );
        let captured = handle.join().unwrap();
        assert!(captured.matches("POST /v1/chat/completions").count() == 1);
    }

    #[test]
    fn empty_key_omits_authorization_header() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"hi"}}]}"#;
        let (base, handle) = mock_server(body);
        let model =
            CloudModel::openai_compatible("Ollama", &format!("{base}/v1"), "", "qwen2.5:0.5b");
        assert_eq!(model.name(), "qwen2.5:0.5b");
        let reply = model.complete(&sample_request()).unwrap();
        assert_eq!(reply.text, "hi");
        let captured = handle.join().unwrap();
        assert!(captured.starts_with("POST /v1/chat/completions "));
        assert!(
            !captured.to_lowercase().contains("authorization"),
            "local runtimes need no key: {captured}"
        );
    }

    #[test]
    fn provider_errors_are_readable() {
        assert!(matches!(
            read_json(
                Err(ureq::Error::Status(
                    401,
                    ureq::Response::new(401, "Unauthorized", "invalid key").unwrap()
                )),
                "test"
            ),
            Err(Error::ModelHttp { status: 401, .. })
        ));
    }
}
