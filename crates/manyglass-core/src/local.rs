//! Local OpenAI-compatible model runtimes: Ollama, LM Studio, and llama.cpp server.
//!
//! Local runtimes need no API key. The app probes their usual localhost ports,
//! lists the models they serve, and talks to them through the same
//! OpenAI-compatible backend used for cloud providers.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::providers::CloudModel;

/// A built-in local runtime preset.
#[derive(Debug, Clone, Copy)]
pub struct LocalPreset {
    /// Id used in commands and the UI.
    pub id: &'static str,
    /// Human name.
    pub name: &'static str,
    /// OpenAI-compatible base URL on this machine.
    pub base_url: &'static str,
    /// One-line note.
    pub note: &'static str,
}

/// Local runtime presets, in probe order.
pub const LOCAL_PRESETS: &[LocalPreset] = &[
    LocalPreset {
        id: "ollama",
        name: "Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        note: "Ollama local models",
    },
    LocalPreset {
        id: "llamacpp",
        name: "llama.cpp server",
        base_url: "http://127.0.0.1:8080/v1",
        note: "llama-server OpenAI-compatible endpoint",
    },
    LocalPreset {
        id: "lmstudio",
        name: "LM Studio",
        base_url: "http://127.0.0.1:1234/v1",
        note: "LM Studio local server",
    },
];

/// One detected local runtime and the models it serves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalRuntime {
    /// Short id (`ollama`, `llamacpp`, `lmstudio`).
    pub id: String,
    /// Human name.
    pub name: String,
    /// Base URL, without a trailing slash.
    pub base_url: String,
    /// Model ids reported by the runtime.
    pub models: Vec<String>,
}

/// Ask one base URL for its models. Returns `None` when nothing answers.
pub fn probe_models(base_url: &str) -> Option<Vec<String>> {
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_millis(1500))
        .build();
    let response = agent.get(&url).call().ok()?;
    let value: Value = response.into_json().ok()?;
    let mut models: Vec<String> = value["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().map(String::from))
        .collect();
    models.sort();
    models.dedup();
    Some(models)
}

/// True when the URL host is this machine (localhost, 127.0.0.1, or ::1).
///
/// Userinfo is rejected: `http://127.0.0.1@other-host/` points at
/// `other-host`, not this machine.
pub fn is_loopback_url(base_url: &str) -> bool {
    let Some(rest) = base_url
        .strip_prefix("http://")
        .or_else(|| base_url.strip_prefix("https://"))
    else {
        return false;
    };
    let Some(authority) = rest.split(['/', '?', '#']).next() else {
        return false;
    };
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(bracketed) => match bracketed.split_once(']') {
            Some((host, after)) if after.is_empty() || after.starts_with(':') => host,
            _ => return false,
        },
        None => authority.split(':').next().unwrap_or(""),
    };
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

/// Probe the built-in local runtime addresses on this machine.
pub fn detect() -> Vec<LocalRuntime> {
    let targets: Vec<(String, String, String)> = LOCAL_PRESETS
        .iter()
        .map(|p| (p.id.to_string(), p.name.to_string(), p.base_url.to_string()))
        .collect();
    detect_at(&targets)
}

/// Probe the given (id, name, base_url) targets in parallel and return those
/// that answer, in target order.
pub fn detect_at(targets: &[(String, String, String)]) -> Vec<LocalRuntime> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = targets
            .iter()
            .map(|(id, name, base_url)| {
                scope.spawn(move || {
                    probe_models(base_url).map(|models| LocalRuntime {
                        id: id.clone(),
                        name: name.clone(),
                        base_url: base_url.trim_end_matches('/').to_string(),
                        models,
                    })
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect()
    })
}

/// Build a model that talks to a local runtime.
///
/// `base_url` defaults to the first detected runtime (Ollama, then llama.cpp,
/// then LM Studio). `model` defaults to the only model when there is exactly
/// one. Local endpoints must be loopback addresses; use [`crate::OpenAiCompat`]
/// directly for other servers.
pub fn resolve_model(base_url: Option<&str>, model: Option<&str>) -> Result<CloudModel> {
    let (name, base, models) = match base_url.map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => {
            if !is_loopback_url(url) {
                return Err(Error::Invalid(format!(
                    "the local backend only talks to this machine (localhost, 127.0.0.1, or ::1). Got: {url}"
                )));
            }
            let base = url.trim_end_matches('/').to_string();
            let name = LOCAL_PRESETS
                .iter()
                .find(|p| p.base_url == base)
                .map(|p| p.name.to_string())
                .unwrap_or_else(|| "Local model".to_string());
            let models = probe_models(&base).ok_or_else(|| {
                Error::Model(format!(
                    "no local model runtime answered at {base}. Start Ollama, LM Studio, or llama.cpp server first."
                ))
            })?;
            (name, base, models)
        }
        None => {
            let runtime = detect().into_iter().next().ok_or_else(|| {
                Error::Invalid(
                    "no local model runtime found on the usual ports (Ollama 11434, llama.cpp 8080, LM Studio 1234). Start one or pass --base-url."
                        .to_string(),
                )
            })?;
            (runtime.name, runtime.base_url, runtime.models)
        }
    };
    let model = match model.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => m.to_string(),
        None if models.len() == 1 => models[0].clone(),
        None => {
            let list = if models.is_empty() {
                "none yet - pull or load a model in the runtime first".to_string()
            } else {
                models.join(", ")
            };
            return Err(Error::Invalid(format!(
                "pick a model for {name}. Available: {list}. Example: --model {}",
                models.first().map(String::as_str).unwrap_or("MODEL")
            )));
        }
    };
    Ok(CloudModel::openai_compatible(&name, &base, "", &model).with_structured_output())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inference::Model;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    /// Fake OpenAI-compatible model list server. Returns (base_url, handle).
    fn fake_models_server(models: &[&str], requests: usize) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = serde_json::json!({
            "object": "list",
            "data": models.iter().map(|m| serde_json::json!({"id": m, "object": "model"})).collect::<Vec<_>>(),
        })
        .to_string();
        let handle = thread::spawn(move || {
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 4096];
                let _ = stream.read(&mut buffer);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}/v1"), handle)
    }

    #[test]
    fn loopback_check_accepts_local_hosts_only() {
        assert!(is_loopback_url("http://127.0.0.1:11434/v1"));
        assert!(is_loopback_url("http://localhost:8080/v1"));
        assert!(is_loopback_url("http://[::1]:1234/v1"));
        assert!(is_loopback_url("https://LOCALHOST/v1"));
        assert!(!is_loopback_url("http://example.com/v1"));
        assert!(!is_loopback_url("http://127.0.0.1.example.com/v1"));
        assert!(!is_loopback_url("http://192.168.1.20:11434/v1"));
        assert!(!is_loopback_url("file:///tmp/x"));
        assert!(!is_loopback_url(""));
        assert!(
            !is_loopback_url("http://127.0.0.1:11434@10.255.255.1:9/v1"),
            "userinfo must not hide a remote host"
        );
        assert!(!is_loopback_url("http://localhost@example.com/v1"));
        assert!(!is_loopback_url("http://127.0.0.1:11434@example.com/v1"));
        assert!(!is_loopback_url("http://[::1]@example.com/v1"));
        assert!(!is_loopback_url("http://[::1]suffix/v1"));
        assert!(!is_loopback_url("http://127.0.0.1.evil.test/v1"));
    }

    #[test]
    fn rejects_userinfo_endpoint_before_any_network_call() {
        let err = resolve_model(
            Some("http://127.0.0.1:11434@10.255.255.1:9/v1"),
            Some("qwen2.5:0.5b"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("only talks to this machine"), "{err}");
    }

    #[test]
    fn detects_a_runtime_and_its_models() {
        let (base, handle) =
            fake_models_server(&["qwen2.5:0.5b", "llama3.2:1b", "qwen2.5:0.5b"], 1);
        let targets = vec![("ollama".to_string(), "Ollama".to_string(), base.clone())];
        let found = detect_at(&targets);
        handle.join().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "ollama");
        assert_eq!(found[0].name, "Ollama");
        assert_eq!(found[0].base_url, base);
        assert_eq!(
            found[0].models,
            vec!["llama3.2:1b".to_string(), "qwen2.5:0.5b".to_string()],
            "sorted and deduplicated"
        );
    }

    #[test]
    fn ignores_a_runtime_that_does_not_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = listener.local_addr().unwrap();
        drop(listener);
        let targets = vec![(
            "dead".to_string(),
            "Dead".to_string(),
            format!("http://{closed}/v1"),
        )];
        assert!(detect_at(&targets).is_empty());
    }

    #[test]
    fn resolves_the_only_model_when_none_is_given() {
        let (base, handle) = fake_models_server(&["qwen2.5:0.5b"], 1);
        let model = resolve_model(Some(&base), None).unwrap();
        handle.join().unwrap();
        assert_eq!(model.name(), "qwen2.5:0.5b");
    }

    #[test]
    fn asks_for_a_model_when_several_exist() {
        let (base, handle) = fake_models_server(&["a-model", "b-model"], 1);
        let err = resolve_model(Some(&base), None).unwrap_err().to_string();
        handle.join().unwrap();
        assert!(err.contains("pick a model"), "{err}");
        assert!(err.contains("a-model, b-model"), "{err}");

        let (base, handle) = fake_models_server(&["a-model", "b-model"], 1);
        let model = resolve_model(Some(&base), Some("b-model")).unwrap();
        handle.join().unwrap();
        assert_eq!(model.name(), "b-model");
    }

    #[test]
    fn rejects_non_loopback_and_silent_endpoints() {
        let err = resolve_model(Some("http://example.com/v1"), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("only talks to this machine"), "{err}");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = listener.local_addr().unwrap();
        drop(listener);
        let err = resolve_model(Some(&format!("http://{closed}/v1")), Some("m"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("no local model runtime answered"), "{err}");
    }
}
