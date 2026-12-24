//! Model backends.
//!
//! Every backend implements the same [`Model`] trait. The engine never cares
//! which one it talks to.

use std::time::Duration;

use serde_json::json;

use crate::error::{Error, Result};
use crate::prompt::truncate_chars;
use crate::rng::Rng;

/// One request to a model.
#[derive(Debug, Clone)]
pub struct CompletionRequest {
    /// System prompt.
    pub system: String,
    /// User prompt.
    pub prompt: String,
    /// Output token limit.
    pub max_tokens: u32,
    /// Sampling temperature.
    pub temperature: f32,
    /// Optional JSON Schema the reply should match. Backends that support
    /// constrained decoding (the browser WebGPU worker) enforce it; other
    /// backends ignore it.
    pub json_schema: Option<String>,
}

/// One reply from a model.
#[derive(Debug, Clone)]
pub struct CompletionResponse {
    /// Raw text returned by the model.
    pub text: String,
}

/// A model backend.
pub trait Model: Send + Sync {
    /// Short name shown in run records.
    fn name(&self) -> &str;

    /// Run one completion.
    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse>;
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn parse_own_view(prompt: &str) -> f32 {
    prompt
        .lines()
        .find_map(|line| line.strip_prefix("YOUR VIEW: "))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|number| number.parse::<f32>().ok())
        .unwrap_or(50.0)
}

fn parse_feed_lines(prompt: &str) -> Vec<(u64, f32)> {
    let mut items = Vec::new();
    let mut in_feed = false;
    for line in prompt.lines() {
        if line.starts_with("FEED:") {
            in_feed = true;
            continue;
        }
        if in_feed && (line.starts_with("TASK:") || line.trim().is_empty()) {
            break;
        }
        if !in_feed {
            continue;
        }
        let Some(rest) = line.strip_prefix("[#") else {
            continue;
        };
        let Some((id_part, after_id)) = rest.split_once(']') else {
            continue;
        };
        let Ok(id) = id_part.parse::<u64>() else {
            continue;
        };
        let Some((_, after_view)) = after_id.split_once("(view ") else {
            continue;
        };
        let Some((view_part, _)) = after_view.split_once(')') else {
            continue;
        };
        let Ok(view) = view_part.parse::<f32>() else {
            continue;
        };
        items.push((id, view));
    }
    items
}

/// Scripted backend for tests. It reads the prompt and picks a simple action.
///
/// It is **not** a language model and must never be used in shipped flows.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScriptedModel;

impl Model for ScriptedModel {
    fn name(&self) -> &str {
        "scripted-test"
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let own = parse_own_view(&request.prompt);
        let feed = parse_feed_lines(&request.prompt);
        let mut rng = Rng::new(fnv1a(request.prompt.as_bytes()));

        let value = if feed.is_empty() || rng.next_u64() % 10 < 2 {
            let delta = ((50.0 - own) / 8.0).clamp(-6.0, 6.0);
            json!({
                "action": "post",
                "target": null,
                "text": "My take: this affects all of us, and we should talk about it.",
                "delta": delta,
                "why": "wants to speak"
            })
        } else {
            let (id, view) = feed[(rng.next_u64() as usize) % feed.len()];
            let delta = ((view - own) / 4.0).clamp(-8.0, 8.0);
            match rng.next_u64() % 10 {
                0..=4 => json!({
                    "action": "like",
                    "target": id,
                    "text": "",
                    "delta": delta * 0.5,
                    "why": "agrees with the post"
                }),
                5..=7 => json!({
                    "action": "reply",
                    "target": id,
                    "text": "I see it differently, but you have a point.",
                    "delta": delta,
                    "why": "wants to respond"
                }),
                _ => json!({
                    "action": "repost",
                    "target": id,
                    "text": "",
                    "delta": delta * 0.75,
                    "why": "worth sharing"
                }),
            }
        };

        Ok(CompletionResponse {
            text: value.to_string(),
        })
    }
}

/// Backend for any OpenAI-compatible chat completions endpoint.
#[derive(Debug)]
pub struct OpenAiCompat {
    base_url: String,
    api_key: String,
    model_name: String,
    agent: ureq::Agent,
}

impl OpenAiCompat {
    /// Create a backend. `base_url` is the part before `/chat/completions`,
    /// for example `https://openrouter.ai/api/v1`.
    pub fn new(base_url: &str, api_key: impl Into<String>, model: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(120))
            .build();
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            model_name: model.to_string(),
            agent,
        }
    }
}

impl Model for OpenAiCompat {
    fn name(&self) -> &str {
        &self.model_name
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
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

        let response = match response {
            Ok(r) => r,
            Err(ureq::Error::Status(status, r)) => {
                let text = r.into_string().unwrap_or_default();
                return Err(Error::ModelHttp {
                    status,
                    body: truncate_chars(&text, 300),
                });
            }
            Err(err) => return Err(Error::Model(err.to_string())),
        };

        let value: serde_json::Value = response
            .into_json()
            .map_err(|err| Error::Model(format!("invalid response: {err}")))?;

        let text = value["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| {
                Error::Model(format!(
                    "unexpected response shape: {}",
                    truncate_chars(&value.to_string(), 200)
                ))
            })?;

        Ok(CompletionResponse {
            text: text.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripted_backend_is_deterministic_and_parseable() {
        let request = CompletionRequest {
            system: "s".into(),
            prompt: "YOUR VIEW: 40 (0 = against)\n\nFEED:\n[#2] Ana (view 70): We should do it.\n\nTASK: ...".into(),
            max_tokens: 100,
            temperature: 0.7,
            json_schema: None,
        };
        let model = ScriptedModel;
        let a = model.complete(&request).unwrap().text;
        let b = model.complete(&request).unwrap().text;
        assert_eq!(a, b);
        let raw = crate::prompt::parse_action(&a);
        assert!(matches!(
            raw.action,
            crate::types::ActionKind::Post
                | crate::types::ActionKind::Like
                | crate::types::ActionKind::Reply
                | crate::types::ActionKind::Repost
        ));
    }

    #[test]
    fn parses_prompt_fields() {
        let prompt = "YOUR VIEW: 35 (0 = against)\n\nFEED:\n[#4] Bo (view 62): hello\n[#9] Cy (view 48): hi\n\nTASK: x";
        assert_eq!(parse_own_view(prompt), 35.0);
        assert_eq!(parse_feed_lines(prompt), vec![(4, 62.0), (9, 48.0)]);
    }
}
