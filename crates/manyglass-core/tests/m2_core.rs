use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use manyglass_core::store::new_run_id;
use manyglass_core::{
    simulate, simulate_with_progress, BrowserPool, Model, ProgressEvent, Scenario, ScriptedModel,
    Store,
};

fn example_scenario() -> Scenario {
    serde_json::from_str(include_str!("../../../examples/harbor-fees.json")).unwrap()
}

#[test]
fn progress_events_cover_every_round() {
    let scenario = example_scenario();
    let mut events: Vec<ProgressEvent> = Vec::new();
    let result = simulate_with_progress(&scenario, 5, Some(4), &ScriptedModel, &mut |e| {
        events.push(e)
    })
    .unwrap();

    assert_eq!(events.len(), 4, "one event per round");
    assert_eq!(
        events.iter().map(|e| e.round).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert!(events.iter().all(|e| e.total_rounds == 4));
    assert_eq!(events.last().unwrap().posts, result.posts.len());
    assert!((events.last().unwrap().mean_stance - result.final_mean_stance).abs() < 0.001);
    assert_eq!(
        events.last().unwrap().actions,
        result.actions.iter().filter(|a| a.round == 4).count()
    );
}

#[test]
fn simulate_wrapper_matches_progress_version() {
    let scenario = example_scenario();
    let plain = simulate(&scenario, 9, Some(3), &ScriptedModel).unwrap();
    let mut count = 0;
    let with_progress =
        simulate_with_progress(&scenario, 9, Some(3), &ScriptedModel, &mut |_| count += 1).unwrap();
    assert_eq!(count, 3);
    assert_eq!(
        serde_json::to_string(&plain).unwrap(),
        serde_json::to_string(&with_progress).unwrap()
    );
}

#[test]
fn save_run_as_uses_the_given_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let scenario = example_scenario();
    let result = simulate(&scenario, 4, Some(2), &ScriptedModel).unwrap();

    let id = new_run_id(4);
    store.save_run_as(&id, &scenario, &result).unwrap();
    let loaded = store.load_run(&id).unwrap();
    assert_eq!(loaded.id, id);
    assert_eq!(loaded.result.rounds, 2);

    // Saving twice under the same id must fail, not overwrite.
    assert!(store.save_run_as(&id, &scenario, &result).is_err());
}

#[test]
fn engine_runs_end_to_end_on_the_browser_pool() {
    let scenario: Scenario = serde_json::from_str(
        r#"{
          "title": "Pool test",
          "seed_text": "A small test scenario.",
          "question": "What will people say?",
          "options": ["Against", "For"],
          "rounds": 2,
          "agents": [
            { "name": "A", "group": "g1", "stance": 40, "activity": 1.0 },
            { "name": "B", "group": "g2", "stance": 60, "activity": 1.0 },
            { "name": "C", "group": "g1", "stance": 50, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap();

    let pool = BrowserPool::with_timeout("browser-test-model", Duration::from_secs(5));
    let stop = Arc::new(AtomicBool::new(false));
    let worker_pool = pool.clone();
    let worker_stop = stop.clone();
    let worker = std::thread::spawn(move || {
        let scripted = ScriptedModel;
        while !worker_stop.load(Ordering::SeqCst) {
            let Some(job) = worker_pool.next_job(Duration::from_millis(100)) else {
                continue;
            };
            let request = manyglass_core::CompletionRequest {
                system: job.system.clone(),
                prompt: job.prompt.clone(),
                max_tokens: job.max_tokens,
                temperature: job.temperature,
                json_schema: job.json_schema.clone(),
            };
            let reply = scripted.complete(&request).unwrap().text;
            worker_pool.submit_result(job.id, Ok(reply));
        }
    });

    let result = simulate(&scenario, 1, None, &pool).unwrap();
    stop.store(true, Ordering::SeqCst);
    worker.join().unwrap();

    assert_eq!(result.rounds, 2);
    assert_eq!(result.model, "browser-test-model");
    assert!(!result.actions.is_empty());
    assert_eq!(pool.queued(), 0);
    assert_eq!(pool.pending(), 0);
}
