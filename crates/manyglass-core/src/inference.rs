//! Model backends.
//!
//! Every backend implements the same [`Model`] trait. The engine never cares
//! which one it talks to.

use std::time::Duration;

use serde_json::json;

use crate::error::{Error, Result};
use crate::prompt::{parse_action, truncate_chars};
use crate::rng::Rng;
use crate::types::{ActionKind, RawAction};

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

impl<T: Model + ?Sized> Model for Box<T> {
    fn name(&self) -> &str {
        (**self).name()
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        (**self).complete(request)
    }
}

impl<T: Model + ?Sized> Model for &T {
    fn name(&self) -> &str {
        (**self).name()
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        (**self).complete(request)
    }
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
        // Chat mode asks for plain text, not a JSON action.
        if request.json_schema.is_none() && request.system.contains("crowd simulation") {
            return Ok(CompletionResponse {
                text: "I only know what happened in this simulation, and I answered from my notes."
                    .into(),
            });
        }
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

/// Ask a model several times and keep the majority action with the median delta.
///
/// Small local models are noisy on one sample. This wrapper samples the same
/// request `samples` times, takes the most common action (the first sample
/// wins a tie), and returns the median view change among samples that chose
/// that action. Text, target, and reason come from the sample closest to the
/// median. Cost scales with `samples`.
#[derive(Debug)]
pub struct SelfConsistent<M> {
    inner: M,
    samples: usize,
}

impl<M> SelfConsistent<M> {
    /// Wrap a model. Values below 1 are treated as 1.
    pub fn new(inner: M, samples: usize) -> Self {
        Self {
            inner,
            samples: samples.max(1),
        }
    }
}

impl<M: Model> Model for SelfConsistent<M> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        if self.samples <= 1 {
            return self.inner.complete(request);
        }
        let mut raws: Vec<RawAction> = Vec::with_capacity(self.samples);
        for _ in 0..self.samples {
            let response = self.inner.complete(request)?;
            raws.push(parse_action(&response.text));
        }

        // Majority action; ties go to the action seen first.
        let mut counts: Vec<(ActionKind, usize)> = Vec::new();
        for raw in &raws {
            match counts.iter_mut().find(|(kind, _)| *kind == raw.action) {
                Some((_, count)) => *count += 1,
                None => counts.push((raw.action, 1)),
            }
        }
        let mut winner = counts[0].0;
        let mut best = counts[0].1;
        for (kind, count) in &counts[1..] {
            if *count > best {
                winner = *kind;
                best = *count;
            }
        }

        let mut chosen: Vec<&RawAction> = raws.iter().filter(|r| r.action == winner).collect();
        chosen.sort_by(|a, b| {
            a.delta
                .partial_cmp(&b.delta)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let median = chosen[chosen.len() / 2];
        let text = if median.text.trim().is_empty() {
            chosen
                .iter()
                .map(|r| r.text.trim())
                .find(|t| !t.is_empty())
                .unwrap_or("")
                .to_string()
        } else {
            median.text.clone()
        };
        let value = json!({
            "action": winner.as_str(),
            "target": median.target,
            "delta": median.delta,
            "why": median.why,
            "text": text,
        });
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
    fn self_consistent_takes_majority_action_and_median_delta() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        struct Flaky;
        impl Model for Flaky {
            fn name(&self) -> &str {
                "flaky-test"
            }
            fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
                let replies = [
                    r#"{"action":"reply","target":2,"delta":4,"why":"near","text":"reply text"}"#,
                    r#"{"action":"like","target":1,"delta":-9,"why":"other","text":""}"#,
                    r#"{"action":"reply","target":2,"delta":-6,"why":"low","text":"low text"}"#,
                    r#"{"action":"reply","target":2,"delta":10,"why":"high","text":"high text"}"#,
                ];
                let i = NEXT.fetch_add(1, Ordering::SeqCst) % replies.len();
                Ok(CompletionResponse {
                    text: replies[i].to_string(),
                })
            }
        }

        let request = CompletionRequest {
            system: "s".into(),
            prompt: "p".into(),
            max_tokens: 50,
            temperature: 0.7,
            json_schema: None,
        };
        NEXT.store(0, Ordering::SeqCst);
        let wrapped = SelfConsistent::new(Flaky, 4);
        let text = wrapped.complete(&request).unwrap().text;
        let raw = parse_action(&text);
        assert_eq!(raw.action, ActionKind::Reply, "majority action wins");
        assert_eq!(raw.delta, 4.0, "median of -6, 4, 10");
        assert_eq!(raw.target, Some(2));
        assert_eq!(raw.text, "reply text", "fields come from the median sample");

        // One sample passes the reply through untouched.
        NEXT.store(0, Ordering::SeqCst);
        let single = SelfConsistent::new(Flaky, 1)
            .complete(&request)
            .unwrap()
            .text;
        assert!(single.contains("\"action\":\"reply\""), "{single}");
        assert!(single.contains("\"near\""), "{single}");
    }

    #[test]
    fn parses_prompt_fields() {
        let prompt = "YOUR VIEW: 35 (0 = against)\n\nFEED:\n[#4] Bo (view 62): hello\n[#9] Cy (view 48): hi\n\nTASK: x";
        assert_eq!(parse_own_view(prompt), 35.0);
        assert_eq!(parse_feed_lines(prompt), vec![(4, 62.0), (9, 48.0)]);
    }
}
