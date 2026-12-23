use std::path::Path;

use manyglass_core::engine::outcome_index;
use manyglass_core::{render_markdown, simulate, Scenario, ScriptedModel, Store};

fn example_scenario() -> Scenario {
    let text = include_str!("../../../examples/harbor-fees.json");
    let scenario: Scenario = serde_json::from_str(text).expect("example scenario parses");
    scenario.validate().expect("example scenario is valid");
    scenario
}

#[test]
fn example_scenario_round_trips_and_validates() {
    let scenario = example_scenario();
    assert_eq!(scenario.agents.len(), 12);
    assert_eq!(scenario.options.len(), 3);
}

#[test]
fn same_seed_gives_identical_results() {
    let scenario = example_scenario();
    let model = ScriptedModel;
    let a = simulate(&scenario, 7, None, &model).unwrap();
    let b = simulate(&scenario, 7, None, &model).unwrap();
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
}

#[test]
fn different_seeds_can_differ() {
    let scenario = example_scenario();
    let model = ScriptedModel;
    let a = simulate(&scenario, 1, None, &model).unwrap();
    let b = simulate(&scenario, 2, None, &model).unwrap();
    assert!(
        a.final_mean_stance != b.final_mean_stance || a.actions != b.actions,
        "two seeds should not produce the same run by accident"
    );
}

#[test]
fn run_produces_bounded_state_and_activity() {
    let scenario = example_scenario();
    let result = simulate(&scenario, 3, Some(5), &ScriptedModel).unwrap();

    assert_eq!(result.rounds, 5);
    assert_eq!(result.timeline.len(), 6, "round 0 through round 5");
    assert!(!result.actions.is_empty());
    assert!(!result.posts.is_empty(), "the scripted crowd writes posts");

    for agent in &result.agents {
        assert!((0.0..=100.0).contains(&agent.stance_end));
        assert!((0.0..=100.0).contains(&agent.influence));
    }
    for post in &result.posts {
        assert!(post.id >= 1);
        assert!(post.round >= 1 && post.round <= 5);
        assert!(!post.text.trim().is_empty());
    }
    for action in &result.actions {
        assert!(action.delta.abs() <= 15.0);
    }

    let last = result.timeline.last().unwrap();
    assert_eq!(last.posts, result.posts.len());
    assert!(result.outcome.is_some());
    assert!(result.outcome_index.unwrap() < scenario.options.len());
}

#[test]
fn bad_scenarios_are_rejected() {
    let mut scenario = example_scenario();
    scenario.agents[0].stance = 150.0;
    assert!(simulate(&scenario, 1, None, &ScriptedModel).is_err());

    let mut scenario = example_scenario();
    scenario.agents[0].follows = vec![0];
    assert!(scenario.validate().is_err());

    let mut scenario = example_scenario();
    scenario.options.clear();
    assert!(scenario.validate().is_err());
}

#[test]
fn outcome_buckets_cover_the_range() {
    assert_eq!(outcome_index(0.0, 3), Some(0));
    assert_eq!(outcome_index(49.9, 3), Some(1));
    assert_eq!(outcome_index(100.0, 3), Some(2));
    assert_eq!(outcome_index(50.0, 0), None);
}

#[test]
fn store_saves_lists_loads_exports_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let mut store = Store::open(&data_dir).unwrap();

    let scenario = example_scenario();
    let result = simulate(&scenario, 11, Some(4), &ScriptedModel).unwrap();

    let id = store.save_run(&scenario, &result).unwrap();
    assert_eq!(store.run_count().unwrap(), 1);
    assert!(store.size_bytes().unwrap() > 0);

    let runs = store.list_runs().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, id);
    assert_eq!(runs[0].title, scenario.title);
    assert_eq!(runs[0].outcome, result.outcome);

    let loaded = store.load_run(&id).unwrap();
    assert_eq!(loaded.scenario.title, scenario.title);
    assert_eq!(loaded.result.rounds, 4);
    assert_eq!(loaded.result.actions.len(), result.actions.len());
    assert_eq!(
        serde_json::to_string(&loaded.result).unwrap(),
        serde_json::to_string(&result).unwrap()
    );

    let report = render_markdown(&loaded);
    assert!(report.contains(&scenario.title));
    assert!(report.contains("Likely outcome"));
    assert!(report.contains("Caveats"));

    let out = dir.path().join("export").join("run.json");
    store.export_run(&id, &out).unwrap();
    let exported: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(exported["format"], "manyglass.run.v1");
    assert_eq!(exported["result"]["rounds"], 4);

    assert!(store.delete_run(&id).unwrap());
    assert_eq!(store.run_count().unwrap(), 0);
    assert!(matches!(
        store.load_run(&id),
        Err(manyglass_core::Error::NotFound(_))
    ));
    assert!(!store.delete_run(&id).unwrap());

    // The data dir holds exactly one database file.
    let files: Vec<_> = std::fs::read_dir(Path::new(&data_dir))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0], "manyglass.db");
}

#[test]
fn only_one_database_file_is_created_while_running() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path()).unwrap();
    let scenario = example_scenario();
    let result = simulate(&scenario, 2, Some(2), &ScriptedModel).unwrap();
    store.save_run(&scenario, &result).unwrap();
    drop(store);
    let entries = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(entries, 1, "no WAL or journal files should remain");
}
