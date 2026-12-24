//! BYOK cloud providers: presets, model listing, local key store, cloud model.
//!
//! The user picks a provider, pastes a key, and picks a model. Endpoints are
//! built into the presets so nobody has to type a base URL.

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

fn get_with_auth(url: &str, header: &str, value: &str, what: &str) -> Result<Value> {
    let response = http_agent(30).get(url).set(header, value).call();
    read_json(response, what)
}

/// Fetch the model list for a provider with the given key.
///
/// The provider's API validates the key, so this doubles as a key check.
pub fn list_models(preset: &ProviderPreset, api_key: &str) -> Result<Vec<String>> {
    let what = format!("{} model list", preset.name);
    let mut ids: Vec<String> = match preset.style {
        ApiStyle::OpenAi => {
            let url = format!("{}/models", preset.base_url);
            let value = get_with_auth(&url, "Authorization", &format!("Bearer {api_key}"), &what)?;
            value["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect()
        }
        ApiStyle::Anthropic => {
            let url = format!("{}/models?limit=1000", preset.base_url);
            let response = http_agent(30)
                .get(&url)
                .set("x-api-key", api_key)
                .set("anthropic-version", "2023-06-01")
                .call();
            let value = read_json(response, &what)?;
            value["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect()
        }
        ApiStyle::Google => {
            let url = format!("{}/models?key={api_key}&pageSize=1000", preset.base_url);
            let response = http_agent(30).get(&url).call();
            let value = read_json(response, &what)?;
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
}

impl CloudModel {
    /// Create a cloud model from a preset, key, and model name.
    pub fn new(preset: &ProviderPreset, api_key: impl Into<String>, model: &str) -> Self {
        Self {
            style: preset.style,
            provider_name: preset.name.to_string(),
            base_url: preset.base_url.trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            model_name: model.trim().to_string(),
            agent: http_agent(120),
        }
    }

    fn complete_openai(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = json!({
            "model": self.model_name,
            "messages": [
                { "role": "system", "content": request.system },
                { "role": "user", "content": request.prompt }
            ],
            "temperature": request.temperature,
            "max_tokens": request.max_tokens
        });
        let response = self
            .agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.api_key))
            .set("Content-Type", "application/json")
            .send_json(body);
        let value = read_json(response, &format!("{} chat", self.provider_name))?;
        let text = value["choices"][0]["message"]["content"]
            .as_str()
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
        let response = self
            .agent
            .post(&url)
            .set("x-api-key", &self.api_key)
            .set("anthropic-version", "2023-06-01")
            .set("Content-Type", "application/json")
            .send_json(body);
        let value = read_json(response, &format!("{} chat", self.provider_name))?;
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

    fn complete_google(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let url = format!(
            "{}/models/{}:generateContent?key={}",
            self.base_url, self.model_name, self.api_key
        );
        let body = json!({
            "system_instruction": { "parts": [{ "text": request.system }] },
            "contents": [
                { "role": "user", "parts": [{ "text": request.prompt }] }
            ],
            "generationConfig": {
                "maxOutputTokens": request.max_tokens,
                "temperature": request.temperature
            }
        });
        let response = self
            .agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_json(body);
        let value = read_json(response, &format!("{} chat", self.provider_name))?;
        let text = value["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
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

    /// Tiny single-request HTTP server. Returns (base_url, captured_request).
    fn mock_server(response_body: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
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
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
            String::from_utf8_lossy(&buffer).to_string()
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
        assert!(
            captured.starts_with("POST /v1beta/models/gemini-small:generateContent?key=AIza-test ")
        );
        assert!(captured.contains("system_instruction"));

        let (base, handle) =
            mock_server(r#"{"models":[{"name":"models/gemini-b"},{"name":"models/gemini-a"}]}"#);
        let preset = test_preset(ApiStyle::Google, &format!("{base}/v1beta"));
        let ids = list_models(&preset, "AIza-test").unwrap();
        assert_eq!(ids, vec!["gemini-a".to_string(), "gemini-b".to_string()]);
        let captured = handle.join().unwrap();
        assert!(captured.contains("GET /v1beta/models?key=AIza-test"));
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
