//! Local HTTP server for the web UI and browser workers.
//!
//! Everything binds to localhost only. Mutating API calls need the
//! `X-Manyglass: 1` header so other web pages cannot trigger them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::chat::{self, ChatMessage};
use crate::engine::simulate_with_progress;
use crate::error::{Error, Result};
use crate::inference::Model;
use crate::local;
use crate::prompt::truncate_chars;
use crate::providers::{self, CloudModel};
use crate::report::{render_markdown, render_multi_markdown};
use crate::scenario::Scenario;
use crate::score::{example_event_set, render_score_markdown, score_events, EventSet, ScoreFile};
use crate::store::{new_run_id, Store};
use crate::summary::summarize;
use crate::types::{ProgressEvent, RunResult};
use crate::worker_pool::BrowserPool;

/// One file served from memory (the UI is embedded in the binary).
#[derive(Debug, Clone, Copy)]
pub struct StaticFile {
    /// URL path, for example `/` or `/app.js`.
    pub path: &'static str,
    /// MIME type.
    pub content_type: &'static str,
    /// File contents.
    pub body: &'static str,
}

/// State of a run that is in progress or just finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Engine is working on it.
    Running,
    /// Result is saved.
    Done,
    /// Run failed; see the error field.
    Error,
}

/// Live view of one run.
#[derive(Debug, Clone, Serialize)]
pub struct JobView {
    /// Run id.
    pub id: String,
    /// Current status.
    pub status: RunStatus,
    /// Scenario title.
    pub title: String,
    /// Last finished round.
    pub round: u32,
    /// Total rounds.
    pub total_rounds: u32,
    /// Actions so far.
    pub actions: usize,
    /// Feed items so far.
    pub posts: usize,
    /// Mean view after the last round.
    pub mean_stance: f32,
    /// Error text when status is `error`.
    pub error: Option<String>,
    /// 1-based index of the seed run in progress.
    pub run_index: u32,
    /// Total number of seed runs in this job.
    pub run_count: u32,
    /// Ids of runs saved so far.
    pub run_ids: Vec<String>,
}

/// Shared server state.
pub struct AppState {
    /// Open run store.
    pub store: Mutex<Store>,
    /// Queue shared with browser workers.
    pub pool: BrowserPool,
    /// Live and finished jobs of this server session.
    pub jobs: Mutex<HashMap<String, JobView>>,
    /// Data directory (keys and database).
    pub data_dir: PathBuf,
    /// Example scenario JSON shown in the UI.
    pub example_scenario: &'static str,
    /// Files served at the root path.
    pub assets: Vec<StaticFile>,
}

impl AppState {
    /// Open the store and build the shared state.
    pub fn new(
        data_dir: impl Into<PathBuf>,
        example_scenario: &'static str,
        assets: Vec<StaticFile>,
    ) -> Result<Arc<Self>> {
        let data_dir = data_dir.into();
        let store = Store::open(&data_dir)?;
        Ok(Arc::new(Self {
            store: Mutex::new(store),
            pool: BrowserPool::new("browser-webgpu"),
            jobs: Mutex::new(HashMap::new()),
            data_dir,
            example_scenario,
            assets,
        }))
    }
}

/// Bind to `addr`, print the URL, and serve until stopped.
pub fn serve(addr: &str, state: Arc<AppState>) -> Result<()> {
    let server = Server::http(addr).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
    let shown = server
        .server_addr()
        .to_ip()
        .map(|a| a.to_string())
        .unwrap_or_else(|| addr.to_string());
    eprintln!("Manyglass web UI: http://{shown} (local only, Ctrl+C to stop)");
    serve_loop(server, state);
    Ok(())
}

/// Serve requests on an already bound server. Each request gets a thread.
pub fn serve_loop(server: Server, state: Arc<AppState>) {
    for request in server.incoming_requests() {
        let state = Arc::clone(&state);
        thread::spawn(move || handle(&state, request));
    }
}

/// Bind to an ephemeral port on 127.0.0.1 and serve in a background thread.
/// Returns the base URL, for example `http://127.0.0.1:54321`.
pub fn spawn_local_server(state: Arc<AppState>) -> Result<String> {
    let server =
        Server::http("127.0.0.1:0").map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
    let addr = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| Error::Io(std::io::Error::other("server address is missing")))?;
    thread::spawn(move || serve_loop(server, state));
    Ok(format!("http://{addr}"))
}

fn handle(state: &Arc<AppState>, mut request: Request) {
    let method = request.method().clone();
    let url = request.url().to_string();
    let (path, query) = match url.split_once('?') {
        Some((p, q)) => (p, q),
        None => (url.as_str(), ""),
    };

    // Static files.
    if method == Method::Get {
        if let Some(asset) = state.assets.iter().find(|a| a.path == path) {
            respond(request, 200, asset.content_type, asset.body.to_string());
            return;
        }
    }

    if !path.starts_with("/api/") {
        respond_json(request, 404, &json!({ "error": "not found" }));
        return;
    }

    if method == Method::Options {
        respond(request, 204, "text/plain", String::new());
        return;
    }

    // Simple CSRF guard: cross-site pages cannot add this header without a
    // CORS preflight, and we send no CORS headers.
    if method == Method::Post || method == Method::Delete {
        let ok = request.headers().iter().any(|h| {
            h.field
                .as_str()
                .as_str()
                .eq_ignore_ascii_case("x-manyglass")
        });
        if !ok {
            respond_json(
                request,
                403,
                &json!({ "error": "missing X-Manyglass header" }),
            );
            return;
        }
    }

    let mut body = String::new();
    if method == Method::Post {
        let _ = request.as_reader().read_to_string(&mut body);
    }

    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let outcome: std::result::Result<(u16, Value), Error> = match (method, parts.as_slice()) {
        (Method::Get, ["api", "health"]) => Ok((
            200,
            json!({ "ok": true, "name": "manyglass", "version": env!("CARGO_PKG_VERSION") }),
        )),
        (Method::Get, ["api", "example"]) => serde_json::from_str::<Value>(state.example_scenario)
            .map(|value| (200, value))
            .map_err(Error::from),
        (Method::Get, ["api", "runs"]) => list_runs(state),
        (Method::Post, ["api", "runs"]) => start_run(state, &body),
        (Method::Get, ["api", "runs", id]) => get_run(state, id),
        (Method::Post, ["api", "runs", id, "chat"]) => chat_with_run(state, id, &body),
        (Method::Delete, ["api", "runs", id]) => delete_run(state, id),
        (Method::Get, ["api", "scores"]) => get_scores(state),
        (Method::Post, ["api", "scores"]) => run_scores(state, &body),
        (Method::Get, ["api", "worker", "next"]) => Ok(worker_next(state, query)),
        (Method::Post, ["api", "worker", "result"]) => worker_result(state, &body),
        (Method::Get, ["api", "worker", "status"]) => Ok((
            200,
            json!({ "queued": state.pool.queued(), "pending": state.pool.pending() }),
        )),
        (Method::Get, ["api", "local"]) => Ok((200, json!({ "runtimes": local::detect() }))),
        (Method::Get, ["api", "providers"]) => list_providers(state),
        (Method::Post, ["api", "providers", id, "key"]) => save_provider_key(state, id, &body),
        (Method::Get, ["api", "providers", id, "models"]) => provider_models(state, id),
        (Method::Delete, ["api", "providers", id, "key"]) => remove_provider_key(state, id),
        _ => Ok((404, json!({ "error": "not found" }))),
    };

    match outcome {
        Ok((status, value)) => respond_json(request, status, &value),
        Err(err) => {
            let status = match &err {
                Error::Invalid(_) => 400,
                Error::NotFound(_) => 404,
                Error::Model(_) | Error::ModelHttp { .. } => 502,
                _ => 500,
            };
            respond_json(request, status, &json!({ "error": err.to_string() }));
        }
    }
}

fn respond_json(request: Request, status: u16, value: &Value) {
    if status == 204 {
        respond(request, 204, "application/json", String::new());
        return;
    }
    respond(
        request,
        status,
        "application/json; charset=utf-8",
        value.to_string(),
    );
}

fn respond(request: Request, status: u16, content_type: &str, body: String) {
    let Ok(header) = Header::from_bytes("Content-Type", content_type) else {
        return;
    };
    let mut response = Response::from_string(body)
        .with_status_code(status)
        .with_header(header);
    if let Ok(cache) = Header::from_bytes("Cache-Control", "no-store") {
        response = response.with_header(cache);
    }
    let _ = request.respond(response);
}

#[derive(Deserialize)]
struct CreateRunRequest {
    scenario: Scenario,
    #[serde(default = "default_backend")]
    backend: String,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    rounds: Option<u32>,
    #[serde(default)]
    runs: Option<u32>,
}

fn default_backend() -> String {
    "browser".to_string()
}

fn build_model(
    state: &Arc<AppState>,
    backend: &str,
    provider: Option<&str>,
    model: Option<&str>,
    base_url: Option<&str>,
) -> Result<Box<dyn Model>> {
    match backend {
        "browser" => Ok(Box::new(state.pool.clone())),
        "local" => Ok(Box::new(local::resolve_model(base_url, model)?)),
        "provider" => {
            let provider_id =
                provider.ok_or_else(|| Error::Invalid("provider is required".into()))?;
            let preset = providers::preset(provider_id)
                .ok_or_else(|| Error::Invalid(format!("unknown provider: {provider_id}")))?;
            let model_name = model
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .ok_or_else(|| Error::Invalid("model is required".into()))?;
            let key = providers::load_key(&state.data_dir, preset.id)?.ok_or_else(|| {
                Error::Invalid(format!(
                    "no API key stored for {}. Add one in the providers panel or run `manyglass connect {}`.",
                    preset.name, preset.id
                ))
            })?;
            Ok(Box::new(CloudModel::new(preset, key, model_name)))
        }
        other => Err(Error::Invalid(format!("unknown backend: {other}"))),
    }
}

fn start_run(state: &Arc<AppState>, body: &str) -> std::result::Result<(u16, Value), Error> {
    let request: CreateRunRequest =
        serde_json::from_str(body).map_err(|e| Error::Invalid(format!("bad request JSON: {e}")))?;
    let scenario = request.scenario;
    scenario.validate()?;
    let seed = request.seed.unwrap_or(1);
    let rounds = request.rounds;
    let runs = request.runs.unwrap_or(1);
    if runs == 0 || runs > 20 {
        return Err(Error::Invalid("runs must be from 1 to 20".into()));
    }
    let scenario_rounds = scenario.effective_rounds(rounds);
    let total_rounds = scenario_rounds.saturating_mul(runs);

    let model: Box<dyn Model> = build_model(
        state,
        &request.backend,
        request.provider.as_deref(),
        request.model.as_deref(),
        request.base_url.as_deref(),
    )?;

    let id = new_run_id(seed);
    state.jobs.lock().unwrap().insert(
        id.clone(),
        JobView {
            id: id.clone(),
            status: RunStatus::Running,
            title: scenario.title.clone(),
            round: 0,
            total_rounds,
            actions: 0,
            posts: 0,
            mean_stance: 0.0,
            error: None,
            run_index: 1,
            run_count: runs,
            run_ids: Vec::new(),
        },
    );

    let shared = Arc::clone(state);
    let job_id = id.clone();
    thread::spawn(move || {
        let mut results: Vec<RunResult> = Vec::with_capacity(runs as usize);
        let mut cumulative_actions = 0usize;
        let mut failure: Option<String> = None;

        for offset in 0..runs {
            let run_seed = seed + offset as u64;
            let mut run_actions = 0usize;
            let outcome = {
                let mut on_progress = |event: ProgressEvent| {
                    run_actions += event.actions;
                    if let Some(job) = shared.jobs.lock().unwrap().get_mut(&job_id) {
                        job.run_index = offset + 1;
                        job.round = offset * scenario_rounds + event.round;
                        job.total_rounds = total_rounds;
                        job.actions = cumulative_actions + run_actions;
                        job.posts = event.posts;
                        job.mean_stance = event.mean_stance;
                    }
                };
                simulate_with_progress(&scenario, run_seed, rounds, &*model, &mut on_progress)
            };
            let result = match outcome {
                Ok(result) => result,
                Err(err) => {
                    failure = Some(format!("seed {run_seed}: {err}"));
                    break;
                }
            };
            let run_id = if offset == 0 {
                job_id.clone()
            } else {
                new_run_id(run_seed)
            };
            let saved = shared
                .store
                .lock()
                .unwrap()
                .save_run_as(&run_id, &scenario, &result);
            match saved {
                Ok(()) => {
                    cumulative_actions += run_actions;
                    if let Some(job) = shared.jobs.lock().unwrap().get_mut(&job_id) {
                        job.run_ids.push(run_id);
                    }
                    results.push(result);
                }
                Err(err) => {
                    failure = Some(format!("could not save run: {err}"));
                    break;
                }
            }
        }

        let outcome = match failure {
            Some(message) => Err(message),
            None => {
                let last = results.last().expect("at least one run finished");
                Ok((last.rounds, last.posts.len(), last.final_mean_stance))
            }
        };
        if let Some(job) = shared.jobs.lock().unwrap().get_mut(&job_id) {
            match outcome {
                Ok((rounds_done, posts, mean_stance)) => {
                    job.status = RunStatus::Done;
                    job.run_index = runs;
                    job.round = rounds_done.saturating_mul(runs);
                    job.total_rounds = job.round;
                    job.posts = posts;
                    job.mean_stance = mean_stance;
                }
                Err(message) => {
                    job.status = RunStatus::Error;
                    job.error = Some(message);
                }
            }
        }
    });

    Ok((202, json!({ "id": id })))
}

fn list_runs(state: &Arc<AppState>) -> std::result::Result<(u16, Value), Error> {
    let runs = state.store.lock().unwrap().list_runs()?;
    let active: Vec<JobView> = state
        .jobs
        .lock()
        .unwrap()
        .values()
        .filter(|j| j.status == RunStatus::Running)
        .cloned()
        .collect();
    Ok((200, json!({ "runs": runs, "active": active })))
}

fn get_run(state: &Arc<AppState>, id: &str) -> std::result::Result<(u16, Value), Error> {
    let job = state.jobs.lock().unwrap().get(id).cloned();
    if let Some(job) = job {
        match job.status {
            RunStatus::Running => {
                return Ok((
                    200,
                    json!({
                        "id": id,
                        "status": "running",
                        "progress": {
                            "title": job.title,
                            "round": job.round,
                            "total_rounds": job.total_rounds,
                            "actions": job.actions,
                            "posts": job.posts,
                            "mean_stance": job.mean_stance,
                            "run_index": job.run_index,
                            "run_count": job.run_count,
                        }
                    }),
                ));
            }
            RunStatus::Error => {
                return Ok((
                    200,
                    json!({ "id": id, "status": "error", "error": job.error }),
                ));
            }
            RunStatus::Done => {
                if job.run_count > 1 && job.run_ids.len() as u32 == job.run_count {
                    let mut loaded = Vec::new();
                    {
                        let store = state.store.lock().unwrap();
                        for run_id in &job.run_ids {
                            loaded.push(store.load_run(run_id)?);
                        }
                    }
                    let results: Vec<RunResult> =
                        loaded.iter().map(|run| run.result.clone()).collect();
                    let summary = summarize(&results)?;
                    let report = render_multi_markdown(&summary);
                    let last = loaded.last().expect("at least one loaded run");
                    return Ok((
                        200,
                        json!({
                            "id": id,
                            "status": "done",
                            "report": report,
                            "summary": summary,
                            "run_ids": job.run_ids,
                            "result": last.result,
                        }),
                    ));
                }
            }
        }
    }

    match state.store.lock().unwrap().load_run(id) {
        Ok(run) => {
            let report = render_markdown(&run);
            Ok((
                200,
                json!({ "id": id, "status": "done", "report": report, "result": run.result }),
            ))
        }
        Err(Error::NotFound(_)) => Err(Error::NotFound(id.to_string())),
        Err(err) => Err(err),
    }
}

fn get_scores(state: &Arc<AppState>) -> std::result::Result<(u16, Value), Error> {
    let path = state.data_dir.join("scores.json");
    if !path.exists() {
        return Ok((
            404,
            json!({
                "error": "no scores yet. Run `manyglass score --events examples/events.json --backend ...` first."
            }),
        ));
    }
    let text = std::fs::read_to_string(&path)?;
    let value: Value = serde_json::from_str(&text)?;
    Ok((200, value))
}

/// Request body for `POST /api/scores`.
#[derive(Deserialize)]
struct ScoreRequest {
    /// Event set to score. Defaults to the bundled sample events.
    #[serde(default)]
    events: Option<EventSet>,
    #[serde(default)]
    backend: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    runs: Option<u32>,
    #[serde(default)]
    rounds: Option<u32>,
    #[serde(default)]
    price_in: Option<f32>,
    #[serde(default)]
    price_out: Option<f32>,
}

/// Run scoring on the bundled (or supplied) events, save `scores.json` and
/// `scores.md`, and return the saved file. This runs inside the request
/// thread; with the browser backend it can take minutes per event.
fn run_scores(state: &Arc<AppState>, body: &str) -> std::result::Result<(u16, Value), Error> {
    let request: ScoreRequest =
        serde_json::from_str(body).map_err(|e| Error::Invalid(format!("bad request JSON: {e}")))?;
    let events = match request.events {
        Some(set) => {
            set.validate()?;
            set
        }
        None => example_event_set()?,
    };
    let backend = request.backend.as_deref().unwrap_or("browser");
    let model = build_model(
        state,
        backend,
        request.provider.as_deref(),
        request.model.as_deref(),
        request.base_url.as_deref(),
    )?;
    let summary = score_events(
        &events,
        model.as_ref(),
        model.as_ref(),
        request.runs.unwrap_or(1),
        request.rounds,
        request.price_in,
        request.price_out,
    )?;
    let markdown = render_score_markdown(&summary);
    let file = ScoreFile {
        markdown: markdown.clone(),
        summary,
        forks: None,
    };
    std::fs::create_dir_all(&state.data_dir)?;
    std::fs::write(state.data_dir.join("scores.json"), file.to_json()?)?;
    std::fs::write(state.data_dir.join("scores.md"), &markdown)?;
    Ok((200, serde_json::to_value(&file)?))
}

/// Request body for `POST /api/runs/{id}/chat`.
#[derive(Deserialize)]
struct ChatRequest {
    /// Agent name, name part, or 1-based number (string or JSON number).
    #[serde(default)]
    agent: Value,
    #[serde(default)]
    message: String,
    #[serde(default)]
    history: Vec<ChatMessage>,
    #[serde(default)]
    backend: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
}

fn chat_with_run(
    state: &Arc<AppState>,
    id: &str,
    body: &str,
) -> std::result::Result<(u16, Value), Error> {
    let request: ChatRequest =
        serde_json::from_str(body).map_err(|e| Error::Invalid(format!("bad request JSON: {e}")))?;
    let agent_needle = match &request.agent {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    };
    if agent_needle.is_empty() {
        return Err(Error::Invalid(
            "agent is required (name or 1-based number)".into(),
        ));
    }
    if request.message.trim().is_empty() {
        return Err(Error::Invalid("message is required".into()));
    }
    let run = state.store.lock().unwrap().load_run(id)?;
    let agent_index = chat::resolve_agent(&run, &agent_needle)?;
    let history: Vec<ChatMessage> = request
        .history
        .iter()
        .rev()
        .take(chat::HISTORY_LIMIT)
        .rev()
        .map(|message| ChatMessage {
            role: if message.role == "assistant" {
                "assistant".to_string()
            } else {
                "user".to_string()
            },
            content: truncate_chars(message.content.trim(), chat::HISTORY_CHAR_LIMIT),
        })
        .collect();
    let backend = request.backend.as_deref().unwrap_or("browser");
    let model = build_model(
        state,
        backend,
        request.provider.as_deref(),
        request.model.as_deref(),
        request.base_url.as_deref(),
    )?;
    let reply = chat::chat_with_agent(
        &run,
        agent_index,
        &history,
        &request.message,
        model.as_ref(),
    )?;
    let name = run.result.agents[agent_index].name.clone();
    Ok((200, json!({ "agent": name, "reply": reply })))
}

fn delete_run(state: &Arc<AppState>, id: &str) -> std::result::Result<(u16, Value), Error> {
    let removed = state.store.lock().unwrap().delete_run(id)?;
    state.jobs.lock().unwrap().remove(id);
    if removed {
        Ok((200, json!({ "deleted": true })))
    } else {
        Err(Error::NotFound(id.to_string()))
    }
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then_some(v)
    })
}

fn worker_next(state: &Arc<AppState>, query: &str) -> (u16, Value) {
    let wait = query_value(query, "wait")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(25)
        .clamp(1, 60);
    match state.pool.next_job(Duration::from_secs(wait)) {
        Some(job) => (200, serde_json::to_value(job).unwrap_or(Value::Null)),
        None => (204, Value::Null),
    }
}

#[derive(Deserialize)]
struct WorkerResult {
    id: u64,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

fn worker_result(state: &Arc<AppState>, body: &str) -> std::result::Result<(u16, Value), Error> {
    let result: WorkerResult =
        serde_json::from_str(body).map_err(|e| Error::Invalid(format!("bad result JSON: {e}")))?;
    let accepted = match result.error {
        Some(message) => state.pool.submit_result(result.id, Err(message)),
        None => state
            .pool
            .submit_result(result.id, Ok(result.text.unwrap_or_default())),
    };
    if accepted {
        Ok((200, json!({ "ok": true })))
    } else {
        Err(Error::NotFound(format!("unknown job {}", result.id)))
    }
}

fn list_providers(state: &Arc<AppState>) -> std::result::Result<(u16, Value), Error> {
    let keys = providers::load_all_keys(&state.data_dir)?;
    let list: Vec<Value> = providers::PRESETS
        .iter()
        .map(|p| {
            let key = keys.get(p.id);
            json!({
                "id": p.id,
                "name": p.name,
                "style": p.style.as_str(),
                "note": p.note,
                "env_var": p.env_var,
                "connected": key.is_some(),
                "key_hint": key.map(|k| providers::mask_key(k)),
            })
        })
        .collect();
    Ok((200, json!({ "providers": list })))
}

fn find_preset(id: &str) -> std::result::Result<&'static providers::ProviderPreset, Error> {
    providers::preset(id).ok_or_else(|| Error::Invalid(format!("unknown provider: {id}")))
}

fn save_provider_key(
    state: &Arc<AppState>,
    id: &str,
    body: &str,
) -> std::result::Result<(u16, Value), Error> {
    let preset = find_preset(id)?;
    let value: Value =
        serde_json::from_str(body).map_err(|e| Error::Invalid(format!("bad request JSON: {e}")))?;
    let key = value
        .get("key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| Error::Invalid("key is required".into()))?;
    let models = providers::list_models(preset, key)?;
    providers::save_key(&state.data_dir, preset.id, key)?;
    Ok((
        200,
        json!({
            "id": preset.id,
            "connected": true,
            "key_hint": providers::mask_key(key),
            "models": models,
        }),
    ))
}

fn provider_models(state: &Arc<AppState>, id: &str) -> std::result::Result<(u16, Value), Error> {
    let preset = find_preset(id)?;
    let key = providers::load_key(&state.data_dir, preset.id)?
        .ok_or_else(|| Error::Invalid(format!("no API key stored for {}", preset.name)))?;
    let models = providers::list_models(preset, &key)?;
    Ok((200, json!({ "id": preset.id, "models": models })))
}

fn remove_provider_key(
    state: &Arc<AppState>,
    id: &str,
) -> std::result::Result<(u16, Value), Error> {
    let preset = find_preset(id)?;
    let removed = providers::remove_key(&state.data_dir, preset.id)?;
    Ok((200, json!({ "id": preset.id, "removed": removed })))
}
