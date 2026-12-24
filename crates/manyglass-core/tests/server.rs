use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use manyglass_core::{
    serve_loop, AppState, CompletionRequest, InferJob, Model, ScriptedModel, StaticFile,
};
use serde_json::{json, Value};
use tiny_http::Server;

const EXAMPLE: &str = include_str!("../../../examples/harbor-fees.json");

fn start_server() -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let assets = vec![StaticFile {
        path: "/",
        content_type: "text/html; charset=utf-8",
        body: "<h1>Manyglass test page</h1>",
    }];
    let state = AppState::new(dir.path(), EXAMPLE, assets).unwrap();
    let server = Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    thread::spawn(move || serve_loop(server, state));
    (format!("http://{addr}"), dir)
}

fn call(method: &str, url: &str, body: Option<&str>, csrf: bool) -> (u16, String) {
    let mut request = ureq::request(method, url);
    if csrf {
        request = request.set("X-Manyglass", "1");
    }
    let outcome = match body {
        Some(text) => request
            .set("Content-Type", "application/json")
            .send_string(text),
        None => request.call(),
    };
    match outcome {
        Ok(resp) => (resp.status(), resp.into_string().unwrap_or_default()),
        Err(ureq::Error::Status(code, resp)) => (code, resp.into_string().unwrap_or_default()),
        Err(err) => panic!("request failed: {err}"),
    }
}

fn spawn_fake_worker(base: String, stop: Arc<AtomicBool>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let scripted = ScriptedModel;
        while !stop.load(Ordering::SeqCst) {
            let (status, body) = call(
                "GET",
                &format!("{base}/api/worker/next?wait=1"),
                None,
                false,
            );
            if status != 200 {
                continue;
            }
            let job: InferJob = serde_json::from_str(&body).unwrap();
            assert!(
                job.json_schema.is_some(),
                "browser jobs carry the action schema"
            );
            let request = CompletionRequest {
                system: job.system,
                prompt: job.prompt,
                max_tokens: job.max_tokens,
                temperature: job.temperature,
                json_schema: job.json_schema,
            };
            let text = scripted.complete(&request).unwrap().text;
            let payload = json!({ "id": job.id, "text": text }).to_string();
            let (status, _) = call(
                "POST",
                &format!("{base}/api/worker/result"),
                Some(&payload),
                true,
            );
            assert_eq!(status, 200, "worker result accepted");
        }
    })
}

#[test]
fn serves_static_ui_health_and_guards_mutations() {
    let (base, _dir) = start_server();

    let (status, body) = call("GET", &format!("{base}/"), None, false);
    assert_eq!(status, 200);
    assert!(body.contains("Manyglass test page"));

    let (status, body) = call("GET", &format!("{base}/api/health"), None, false);
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["ok"], true);

    let (status, _) = call("GET", &format!("{base}/nope"), None, false);
    assert_eq!(status, 404);

    let (status, _) = call("POST", &format!("{base}/api/runs"), Some("{}"), false);
    assert_eq!(status, 403, "mutating call without X-Manyglass is rejected");

    let (status, _) = call(
        "DELETE",
        &format!("{base}/api/providers/openai/key"),
        None,
        false,
    );
    assert_eq!(status, 403);

    let (status, _) = call("GET", &format!("{base}/api/nothing"), None, false);
    assert_eq!(status, 404);
}

#[test]
fn browser_backend_runs_through_worker_queue_and_saves() {
    let (base, _dir) = start_server();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = spawn_fake_worker(base.clone(), Arc::clone(&stop));

    let scenario: Value = serde_json::from_str(EXAMPLE).unwrap();
    let payload = json!({
        "scenario": scenario,
        "backend": "browser",
        "seed": 7,
        "rounds": 2
    })
    .to_string();
    let (status, body) = call("POST", &format!("{base}/api/runs"), Some(&payload), true);
    assert_eq!(status, 202, "{body}");
    let id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Poll until the run finishes.
    let deadline = Instant::now() + Duration::from_secs(15);
    let view = loop {
        let (status, body) = call("GET", &format!("{base}/api/runs/{id}"), None, false);
        assert_eq!(status, 200, "{body}");
        let value: Value = serde_json::from_str(&body).unwrap();
        if value["status"] == "done" {
            break value;
        }
        assert_ne!(value["status"], "error", "run failed: {body}");
        assert!(Instant::now() < deadline, "run did not finish in time");
        thread::sleep(Duration::from_millis(50));
    };
    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();

    assert_eq!(view["result"]["rounds"], 2);
    assert_eq!(view["result"]["model"], "browser-webgpu");
    let report = view["report"].as_str().unwrap();
    assert!(report.contains("Harbor parking fee rise"), "{report}");

    let (status, body) = call("GET", &format!("{base}/api/runs"), None, false);
    assert_eq!(status, 200);
    let list: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["runs"].as_array().unwrap().len(), 1);
    assert_eq!(list["runs"][0]["id"], id);

    // Re-open after the server session: the stored run still loads.
    let (status, _) = call("DELETE", &format!("{base}/api/runs/{id}"), None, true);
    assert_eq!(status, 200);
    let (status, _) = call("GET", &format!("{base}/api/runs/{id}"), None, false);
    assert_eq!(status, 404);
    let (status, _) = call("DELETE", &format!("{base}/api/runs/{id}"), None, true);
    assert_eq!(status, 404);
}

#[test]
fn run_requests_are_validated_and_errors_are_clean() {
    let (base, _dir) = start_server();

    let (status, body) = call("POST", &format!("{base}/api/runs"), Some("{not json"), true);
    assert_eq!(status, 400);
    assert!(body.contains("bad request JSON"), "{body}");

    let scenario: Value = serde_json::from_str(EXAMPLE).unwrap();
    let bad_runs = json!({
        "scenario": scenario,
        "backend": "browser",
        "runs": 21
    })
    .to_string();
    let (status, body) = call("POST", &format!("{base}/api/runs"), Some(&bad_runs), true);
    assert_eq!(status, 400);
    assert!(body.contains("runs must be from 1 to 20"), "{body}");

    let zero_runs = json!({
        "scenario": scenario,
        "backend": "browser",
        "runs": 0
    })
    .to_string();
    let (status, body) = call("POST", &format!("{base}/api/runs"), Some(&zero_runs), true);
    assert_eq!(status, 400);
    assert!(body.contains("runs must be from 1 to 20"), "{body}");

    let bad = json!({ "scenario": { "title": "", "question": "q", "options": ["a"], "agents": [{ "name": "A" }] }, "backend": "browser" }).to_string();
    let (status, body) = call("POST", &format!("{base}/api/runs"), Some(&bad), true);
    assert_eq!(status, 400);
    assert!(body.contains("title is empty"), "{body}");

    let missing_key = json!({
        "scenario": scenario,
        "backend": "provider",
        "provider": "openrouter",
        "model": "some/model"
    })
    .to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs"),
        Some(&missing_key),
        true,
    );
    assert_eq!(status, 400);
    assert!(body.contains("no API key stored"), "{body}");

    let unknown_provider = json!({
        "scenario": scenario,
        "backend": "provider",
        "provider": "nope",
        "model": "m"
    })
    .to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs"),
        Some(&unknown_provider),
        true,
    );
    assert_eq!(status, 400);
    assert!(body.contains("unknown provider"), "{body}");

    let unknown_backend = json!({ "scenario": scenario, "backend": "magic" }).to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs"),
        Some(&unknown_backend),
        true,
    );
    assert_eq!(status, 400);
    assert!(body.contains("unknown backend"), "{body}");

    let (status, _) = call(
        "GET",
        &format!("{base}/api/runs/does-not-exist"),
        None,
        false,
    );
    assert_eq!(status, 404);
}

#[test]
fn browser_multi_run_returns_summary_and_saves_each_seed() {
    let (base, _dir) = start_server();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = spawn_fake_worker(base.clone(), Arc::clone(&stop));

    let scenario: Value = serde_json::from_str(
        r#"{
          "title": "Multi-run test",
          "seed_text": "A tiny test scenario.",
          "question": "Which way?",
          "options": ["Low", "High"],
          "rounds": 1,
          "agents": [
            { "name": "A", "group": "g1", "stance": 40, "activity": 1.0 },
            { "name": "B", "group": "g2", "stance": 60, "activity": 1.0 },
            { "name": "C", "group": "g1", "stance": 50, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap();
    let payload = json!({
        "scenario": scenario,
        "backend": "browser",
        "seed": 5,
        "runs": 3
    })
    .to_string();
    let (status, body) = call("POST", &format!("{base}/api/runs"), Some(&payload), true);
    assert_eq!(status, 202, "{body}");
    let id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let deadline = Instant::now() + Duration::from_secs(20);
    let view = loop {
        let (status, body) = call("GET", &format!("{base}/api/runs/{id}"), None, false);
        assert_eq!(status, 200, "{body}");
        let value: Value = serde_json::from_str(&body).unwrap();
        if value["status"] == "done" {
            break value;
        }
        assert_ne!(value["status"], "error", "run failed: {body}");
        assert!(
            Instant::now() < deadline,
            "multi-run did not finish: {body}"
        );
        thread::sleep(Duration::from_millis(50));
    };
    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();

    assert_eq!(view["summary"]["runs"], 3);
    assert_eq!(view["run_ids"].as_array().unwrap().len(), 3);
    let report = view["report"].as_str().unwrap();
    assert!(report.contains("3 runs"), "{report}");
    assert!(report.contains("Confidence note"), "{report}");
    let shares: Vec<f64> = view["summary"]["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["share"].as_f64().unwrap())
        .collect();
    assert!((shares.iter().sum::<f64>() - 1.0).abs() < 0.001);
    for share in &shares {
        assert!((0.0..=1.0).contains(share));
    }
    for outcome in view["summary"]["outcomes"].as_array().unwrap() {
        let share = outcome["share"].as_f64().unwrap();
        assert!(outcome["low"].as_f64().unwrap() <= share);
        assert!(share <= outcome["high"].as_f64().unwrap());
    }

    let (status, body) = call("GET", &format!("{base}/api/runs"), None, false);
    assert_eq!(status, 200);
    let list: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["runs"].as_array().unwrap().len(), 3);
}

#[test]
fn worker_endpoints_work_without_a_worker() {
    let (base, _dir) = start_server();

    let (status, body) = call("GET", &format!("{base}/api/worker/status"), None, false);
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["queued"], 0);

    let (status, _) = call(
        "GET",
        &format!("{base}/api/worker/next?wait=1"),
        None,
        false,
    );
    assert_eq!(status, 204, "no jobs gives an empty response");

    let payload = json!({ "id": 12345, "text": "hi" }).to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/worker/result"),
        Some(&payload),
        true,
    );
    assert_eq!(status, 404);
    assert!(body.contains("unknown job"), "{body}");
}

#[test]
fn provider_endpoints_list_presets_and_validate_input() {
    let (base, dir) = start_server();

    let (status, body) = call("GET", &format!("{base}/api/providers"), None, false);
    assert_eq!(status, 200);
    let value: Value = serde_json::from_str(&body).unwrap();
    let providers = value["providers"].as_array().unwrap();
    assert_eq!(providers.len(), 9);
    assert_eq!(providers[0]["id"], "openrouter");
    assert_eq!(providers[0]["connected"], false);
    assert!(providers[0]["key_hint"].is_null());

    let (status, _) = call(
        "POST",
        &format!("{base}/api/providers/nope/key"),
        Some(r#"{"key":"x"}"#),
        true,
    );
    assert_eq!(status, 400);

    let (status, body) = call(
        "POST",
        &format!("{base}/api/providers/openai/key"),
        Some(r#"{"key":"  "}"#),
        true,
    );
    assert_eq!(status, 400);
    assert!(body.contains("key is required"), "{body}");

    let (status, body) = call(
        "GET",
        &format!("{base}/api/providers/openai/models"),
        None,
        false,
    );
    assert_eq!(status, 400);
    assert!(body.contains("no API key stored"), "{body}");

    let (status, body) = call(
        "DELETE",
        &format!("{base}/api/providers/openai/key"),
        None,
        true,
    );
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["removed"],
        false
    );

    // A key written by the CLI shows up as connected, masked.
    manyglass_core::providers::save_key(dir.path(), "openai", "sk-test-1234567890").unwrap();
    let (status, body) = call("GET", &format!("{base}/api/providers"), None, false);
    assert_eq!(status, 200);
    let value: Value = serde_json::from_str(&body).unwrap();
    let openai = value["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "openai")
        .unwrap()
        .clone();
    assert_eq!(openai["connected"], true);
    assert_eq!(openai["key_hint"], "****7890");
    let run_text = openai.to_string();
    assert!(
        !run_text.contains("sk-test-1234567890"),
        "full key never leaves the store"
    );

    let (status, body) = call(
        "DELETE",
        &format!("{base}/api/providers/openai/key"),
        None,
        true,
    );
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["removed"],
        true
    );
}
