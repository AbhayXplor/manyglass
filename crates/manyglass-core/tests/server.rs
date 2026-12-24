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

type SeenRequests = Arc<std::sync::Mutex<Vec<CompletionRequest>>>;

fn spawn_fake_worker(
    base: String,
    stop: Arc<AtomicBool>,
) -> (thread::JoinHandle<()>, SeenRequests) {
    let seen: SeenRequests = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_worker = Arc::clone(&seen);
    let handle = thread::spawn(move || {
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
            let request = CompletionRequest {
                system: job.system,
                prompt: job.prompt,
                max_tokens: job.max_tokens,
                temperature: job.temperature,
                json_schema: job.json_schema,
            };
            let text = if request.json_schema.is_some() {
                scripted.complete(&request).unwrap().text
            } else if request.system.contains("forecaster") {
                // Big-agent scoring jobs ask for JSON probabilities (2 options).
                "{\"probabilities\":[0.25,0.75]}".to_string()
            } else {
                // Chat jobs ask for plain text.
                seen_worker.lock().unwrap().push(request);
                "I only know what I saw in this run.".to_string()
            };
            let payload = json!({ "id": job.id, "text": text }).to_string();
            let (status, _) = call(
                "POST",
                &format!("{base}/api/worker/result"),
                Some(&payload),
                true,
            );
            assert_eq!(status, 200, "worker result accepted");
        }
    });
    (handle, seen)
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
    let (worker, _seen) = spawn_fake_worker(base.clone(), Arc::clone(&stop));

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
    let (worker, _seen) = spawn_fake_worker(base.clone(), Arc::clone(&stop));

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

#[test]
fn chat_endpoint_answers_as_the_chosen_agent() {
    let (base, _dir) = start_server();
    let stop = Arc::new(AtomicBool::new(false));
    let (worker, seen) = spawn_fake_worker(base.clone(), Arc::clone(&stop));

    let scenario: Value = serde_json::from_str(
        r#"{
          "title": "Chat test",
          "seed_text": "A tiny test scenario.",
          "question": "Which way?",
          "options": ["Low", "High"],
          "rounds": 1,
          "agents": [
            { "name": "Ada", "group": "g1", "bio": "A careful person.", "stance": 40, "activity": 1.0 },
            { "name": "Bo", "group": "g2", "bio": "A bold person.", "stance": 60, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap();
    let payload = json!({
        "scenario": scenario,
        "backend": "browser",
        "seed": 3
    })
    .to_string();
    let (status, body) = call("POST", &format!("{base}/api/runs"), Some(&payload), true);
    assert_eq!(status, 202, "{body}");
    let id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let (status, body) = call("GET", &format!("{base}/api/runs/{id}"), None, false);
        assert_eq!(status, 200, "{body}");
        let value: Value = serde_json::from_str(&body).unwrap();
        if value["status"] == "done" {
            break;
        }
        assert_ne!(value["status"], "error", "run failed: {body}");
        assert!(Instant::now() < deadline, "run did not finish in time");
        thread::sleep(Duration::from_millis(50));
    }

    // Chat by 1-based number. Browser backend is the default.
    let chat = json!({"agent": 2, "message": "What did you think about the fee?"}).to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs/{id}/chat"),
        Some(&chat),
        true,
    );
    assert_eq!(status, 200, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["agent"], "Bo");
    assert_eq!(value["reply"], "I only know what I saw in this run.");
    {
        let requests = seen.lock().unwrap();
        let request = requests.last().expect("worker saw the chat prompt");
        assert!(request.json_schema.is_none(), "chat asks for plain text");
        assert!(request.system.contains("You are Bo"), "{}", request.system);
        assert!(request.system.contains("not a real person"));
        assert!(
            request.prompt.contains("Bio: A bold person."),
            "{}",
            request.prompt
        );
        assert!(request.prompt.contains("What did you think about the fee?"));
        assert!(
            request.prompt.contains("NEW QUESTION FROM THE READER"),
            "{}",
            request.prompt
        );
    }

    // Chat by name with history.
    let chat = json!({
        "agent": "Ada",
        "message": "And later?",
        "history": [
            { "role": "user", "content": "What did you think about the fee?" },
            { "role": "assistant", "content": "It was fine." }
        ]
    })
    .to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs/{id}/chat"),
        Some(&chat),
        true,
    );
    assert_eq!(status, 200, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["agent"], "Ada");
    {
        let requests = seen.lock().unwrap();
        let request = requests.last().expect("worker saw the chat prompt");
        assert!(
            request.prompt.contains("EARLIER IN THIS CHAT"),
            "{}",
            request.prompt
        );
        assert!(
            request.prompt.contains("Ada: It was fine."),
            "{}",
            request.prompt
        );
    }

    // Guards and validation.
    let (status, _) = call(
        "POST",
        &format!("{base}/api/runs/{id}/chat"),
        Some(&chat),
        false,
    );
    assert_eq!(status, 403, "chat needs the X-Manyglass header");

    let empty = json!({"agent": 1, "message": "   "}).to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs/{id}/chat"),
        Some(&empty),
        true,
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("message is required"), "{body}");

    let unknown = json!({"agent": "Nobody", "message": "Hi"}).to_string();
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs/{id}/chat"),
        Some(&unknown),
        true,
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("no agent named Nobody"), "{body}");

    let (status, _) = call(
        "POST",
        &format!("{base}/api/runs/missing-run/chat"),
        Some(&chat),
        true,
    );
    assert_eq!(status, 404);

    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();
}

#[test]
fn scores_endpoint_returns_404_until_a_score_file_exists_then_serves_it() {
    let (base, dir) = start_server();

    let (status, body) = call("GET", &format!("{base}/api/scores"), None, false);
    assert_eq!(status, 404, "{body}");
    assert!(body.contains("no scores yet"), "{body}");
    assert!(
        !body.contains("run not found"),
        "clean hint without the run prefix: {body}"
    );

    let file = json!({
        "markdown": "# Manyglass score: test\n\n| Brier score | 0.250 |",
        "summary": { "event_count": 1, "crowd_brier": 0.25 }
    });
    std::fs::write(
        dir.path().join("scores.json"),
        serde_json::to_string_pretty(&file).unwrap(),
    )
    .unwrap();

    let (status, body) = call("GET", &format!("{base}/api/scores"), None, false);
    assert_eq!(status, 200, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["event_count"], 1);
    assert!(
        value["markdown"]
            .as_str()
            .unwrap()
            .contains("Manyglass score: test"),
        "{body}"
    );
}

#[test]
fn scores_api_runs_scoring_through_the_worker_and_saves() {
    let (base, _dir) = start_server();
    let stop = Arc::new(AtomicBool::new(false));
    let (worker, _seen) = spawn_fake_worker(base.clone(), Arc::clone(&stop));

    // Inline event set: 2 agents at view 80, outcome B, so the crowd is right
    // and the fake forecaster gives [0.25, 0.75].
    let payload = json!({
        "events": {
            "name": "API score test",
            "events": [{
                "id": "api-event",
                "date": "2024-05-01",
                "outcome": "B",
                "base_rates": [0.5, 0.5],
                "base_rate_note": "even odds",
                "scenario": {
                    "title": "API event",
                    "seed_text": "A small test event.",
                    "question": "A or B?",
                    "options": ["A", "B"],
                    "rounds": 1,
                    "agents": [
                        { "name": "A1", "group": "g", "stance": 80, "activity": 1.0 },
                        { "name": "A2", "group": "g", "stance": 80, "activity": 1.0 }
                    ]
                }
            }]
        },
        "backend": "browser",
        "runs": 1
    })
    .to_string();
    let (status, body) = call("POST", &format!("{base}/api/scores"), Some(&payload), true);
    assert_eq!(status, 200, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["event_count"], 1);
    assert_eq!(value["summary"]["runs"], 1);
    let event = &value["summary"]["events"][0];
    assert_eq!(event["outcome_index"], 1);
    let crowd_probs = event["crowd_probs"].as_array().unwrap();
    assert_eq!(crowd_probs.len(), 2);
    let p0 = crowd_probs[0].as_f64().unwrap();
    let p1 = crowd_probs[1].as_f64().unwrap();
    assert!(
        (p0 + p1 - 1.0).abs() < 1e-4,
        "crowd probs sum to 1: {p0}, {p1}"
    );
    assert!(
        p0 > 0.0 && p0 < 0.5,
        "view near 80 means a graded chance: {p0}"
    );
    assert!(
        p1 > 0.5 && p1 < 1.0,
        "view near 80 means a graded chance: {p1}"
    );
    assert_eq!(event["crowd_correct"], true);
    assert!(event["crowd_brier"].as_f64().unwrap() > 0.0);
    assert!(event["crowd_brier"].as_f64().unwrap() < 0.2);
    assert_eq!(event["big_probs"], json!([0.25, 0.75]));
    assert_eq!(event["big_fallback"], false);
    assert_eq!(event["big_brier"], 0.125);
    assert_eq!(event["crowd_usage"]["calls"], 2);
    assert_eq!(event["big_usage"]["calls"], 1);
    let markdown = value["markdown"].as_str().unwrap();
    assert!(
        markdown.contains("Manyglass score: API score test"),
        "{markdown}"
    );
    assert!(markdown.contains("## Calibration"), "{markdown}");

    // Saved and served by GET /api/scores.
    let (status, saved) = call("GET", &format!("{base}/api/scores"), None, false);
    assert_eq!(status, 200, "{saved}");
    let saved_value: Value = serde_json::from_str(&saved).unwrap();
    let saved_brier = saved_value["summary"]["crowd_brier"].as_f64().unwrap();
    let live_brier = value["summary"]["crowd_brier"].as_f64().unwrap();
    assert!(
        (saved_brier - live_brier).abs() < 1e-6,
        "saved score matches the live score"
    );
    assert!(saved_value["markdown"]
        .as_str()
        .unwrap()
        .contains("API score test"));

    // Guards and validation.
    let (status, _) = call("POST", &format!("{base}/api/scores"), Some(&payload), false);
    assert_eq!(status, 403);

    let (status, body) = call(
        "POST",
        &format!("{base}/api/scores"),
        Some(r#"{ "runs": 0 }"#),
        true,
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("1 to 50"), "{body}");

    let (status, body) = call(
        "POST",
        &format!("{base}/api/scores"),
        Some(r#"{ "backend": "provider", "provider": "openai", "model": "x" }"#),
        true,
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("no API key stored"), "{body}");

    let (status, body) = call("POST", &format!("{base}/api/scores"), Some("{bad"), true);
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("bad request JSON"), "{body}");

    // Empty body fields default to the bundled sample events, browser backend, 1 seed.
    let (status, body) = call("POST", &format!("{base}/api/scores"), Some("{}"), true);
    assert_eq!(status, 200, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(value["summary"]["event_count"], 4);
    assert_eq!(value["summary"]["runs"], 1);
    assert_eq!(value["summary"]["events"].as_array().unwrap().len(), 4);
    assert_eq!(value["summary"]["events"][0]["id"], "brexit-2016");

    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();
}

/// Fake local OpenAI-compatible runtime (Ollama-style) for the local backend.
fn spawn_fake_local(stop: Arc<AtomicBool>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        match std::io::Read::read(&mut stream, &mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                        }
                        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                            let text = String::from_utf8_lossy(&buffer[..pos]).to_lowercase();
                            let len = text
                                .lines()
                                .find_map(|l| {
                                    l.strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                            if buffer.len() >= pos + 4 + len {
                                break;
                            }
                        }
                    }
                    let request = String::from_utf8_lossy(&buffer).to_string();
                    let response = if request.starts_with("GET /v1/models ") {
                        r#"{"object":"list","data":[{"id":"fake-local","object":"model"}]}"#
                            .to_string()
                    } else {
                        let content = r#"{"action":"post","target":null,"delta":1,"why":"local test","text":"hello from the local runtime"}"#;
                        json!({
                            "choices": [{ "message": { "role": "assistant", "content": content } }]
                        })
                        .to_string()
                    };
                    let out = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        response.len(),
                        response
                    );
                    let _ = std::io::Write::write_all(&mut stream, out.as_bytes());
                    let _ = std::io::Write::flush(&mut stream);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    format!("http://{addr}/v1")
}

#[test]
fn local_backend_detects_and_runs_through_a_local_runtime() {
    let (base, _dir) = start_server();
    let stop = Arc::new(AtomicBool::new(false));
    let local_url = spawn_fake_local(Arc::clone(&stop));

    // The scan endpoint always returns a runtimes array.
    let (status, body) = call("GET", &format!("{base}/api/local"), None, false);
    assert_eq!(status, 200, "{body}");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert!(value["runtimes"].is_array(), "{body}");

    let scenario = json!({
        "title": "Local backend test",
        "seed_text": "A tiny local test.",
        "question": "Which way?",
        "options": ["No", "Yes"],
        "rounds": 1,
        "agents": [
            { "name": "A", "bio": "tester", "stance": 50, "activity": 1.0 },
            { "name": "B", "bio": "tester", "stance": 50, "activity": 1.0 }
        ]
    });
    let payload = json!({
        "scenario": scenario.clone(),
        "backend": "local",
        "base_url": local_url,
        "model": "fake-local",
        "seed": 1
    });
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs"),
        Some(&payload.to_string()),
        true,
    );
    assert_eq!(status, 202, "{body}");
    let id = serde_json::from_str::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let (status, body) = call("GET", &format!("{base}/api/runs/{id}"), None, false);
        assert_eq!(status, 200, "{body}");
        let value: Value = serde_json::from_str(&body).unwrap();
        if value["status"] == "done" {
            last = value;
            break;
        }
        assert_ne!(value["status"], "error", "{body}");
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(last["status"], "done", "run finished");
    assert_eq!(last["result"]["model"], "fake-local");
    let report = last["report"].as_str().unwrap();
    assert!(report.contains("Local backend test"), "{report}");
    let actions = last["result"]["actions"].as_array().unwrap();
    assert!(
        actions
            .iter()
            .any(|a| a["text"] == "hello from the local runtime"),
        "{actions:?}"
    );

    // Non-loopback local URLs are rejected.
    let payload = json!({
        "scenario": scenario,
        "backend": "local",
        "base_url": "http://example.com/v1",
        "model": "m"
    });
    let (status, body) = call(
        "POST",
        &format!("{base}/api/runs"),
        Some(&payload.to_string()),
        true,
    );
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("only talks to this machine"), "{body}");

    stop.store(true, Ordering::SeqCst);
}

#[test]
fn spawn_local_server_binds_an_ephemeral_port_and_serves_health() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::new(dir.path(), EXAMPLE, Vec::new()).unwrap();
    let base = manyglass_core::spawn_local_server(state).unwrap();
    assert!(base.starts_with("http://127.0.0.1:"), "{base}");
    let (status, body) = call("GET", &format!("{base}/api/health"), None, false);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"ok\":true"), "{body}");
}
