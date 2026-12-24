//! Counterfactual fork: same seed replay with one injected event.

use manyglass_core::{
    compare_fork, render_fork_markdown, simulate, simulate_with_interventions, CompletionRequest,
    CompletionResponse, Intervention, Model, ProgressEvent, Result, Scenario,
};

const EVENT: &str = "EMERGENCY: the bridge is closed all week";

struct EventReactsModel;

impl Model for EventReactsModel {
    fn name(&self) -> &str {
        "event-react-test"
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let saw = request.prompt.contains(EVENT);
        let delta = if saw { -10 } else { 2 };
        let text = if saw {
            "I read that the bridge is closed."
        } else {
            "Normal day here."
        };
        Ok(CompletionResponse {
            text: format!(
                r#"{{"action":"post","target":null,"delta":{delta},"why":"routine","text":"{text}"}}"#
            ),
        })
    }
}

fn scenario() -> Scenario {
    serde_json::from_str(
        r#"{
          "title": "Bridge fork test",
          "seed_text": "A small town debates a new bridge toll.",
          "question": "Will people support the toll?",
          "options": ["No", "Yes"],
          "rounds": 4,
          "agents": [
            { "name": "A", "group": "g1", "stance": 40, "activity": 1.0 },
            { "name": "B", "group": "g1", "stance": 50, "activity": 1.0 },
            { "name": "C", "group": "g2", "stance": 60, "activity": 1.0 }
          ]
        }"#,
    )
    .unwrap()
}

#[test]
fn fork_matches_baseline_before_the_injected_round_and_moves_after() {
    let scenario = scenario();
    let baseline = simulate(&scenario, 7, None, &EventReactsModel).unwrap();
    let intervention = Intervention::new(2, EVENT).with_source("City alert");
    let mut noop = |_event: ProgressEvent| {};
    let forked = simulate_with_interventions(
        &scenario,
        7,
        None,
        &EventReactsModel,
        std::slice::from_ref(&intervention),
        &mut noop,
    )
    .unwrap();

    assert_eq!(forked.interventions, vec![intervention]);
    assert_eq!(baseline.interventions.len(), 0);
    assert_eq!(
        forked.posts.len(),
        baseline.posts.len() + 1,
        "the injected event adds one post"
    );
    let event_post = forked
        .posts
        .iter()
        .find(|p| p.source.as_deref() == Some("City alert"))
        .expect("event post is stored in the feed");
    assert_eq!(event_post.round, 2);
    assert_eq!(event_post.text, EVENT);
    assert!(baseline.posts.iter().all(|p| p.source.is_none()));

    // Rounds before the injection match the baseline exactly.
    for round in 0..=1 {
        assert!(
            (baseline.timeline[round].mean_stance - forked.timeline[round].mean_stance).abs()
                < 0.001,
            "round {round} should match"
        );
    }
    // From the injection round on, the event moves agents down.
    assert!(
        forked.timeline[2].mean_stance < baseline.timeline[2].mean_stance - 1.0,
        "baseline {} vs fork {}",
        baseline.timeline[2].mean_stance,
        forked.timeline[2].mean_stance
    );
    assert!(forked.final_mean_stance < baseline.final_mean_stance);

    let comparison = compare_fork(&baseline, &forked).unwrap();
    assert_eq!(comparison.injected_round, 2);
    assert_eq!(comparison.event, EVENT);
    assert_eq!(comparison.source, "City alert");
    assert!(comparison.timeline[0].diff.abs() < 0.001);
    assert!(comparison.timeline[1].diff.abs() < 0.001);
    assert!(comparison.timeline[2].diff < -1.0);
    assert!(comparison.final_diff < 0.0);
    assert!(comparison.max_abs_diff > 0.5);
    assert!(
        comparison.max_abs_diff_round >= 2,
        "gap can only start at the injection round"
    );
    assert_eq!(comparison.agents.len(), 3);
    assert!(comparison.agents[0].diff.abs() >= comparison.agents[1].diff.abs());
    assert!(comparison.agents[1].diff.abs() >= comparison.agents[2].diff.abs());
    assert!(comparison.agents.iter().any(|a| a.diff < -1.0));

    let report = render_fork_markdown(&comparison);
    assert!(report.contains(EVENT), "{report}");
    assert!(report.contains("City alert"), "{report}");
    assert!(report.contains("## Timeline"), "{report}");
    assert!(report.contains("## Agents that moved most"), "{report}");
    assert!(report.contains("one sample"), "{report}");
}

#[test]
fn baseline_report_mentions_an_injected_event() {
    let scenario = scenario();
    let mut noop = |_event: ProgressEvent| {};
    let forked = simulate_with_interventions(
        &scenario,
        7,
        None,
        &EventReactsModel,
        &[Intervention::new(1, EVENT)],
        &mut noop,
    )
    .unwrap();
    let stored = manyglass_core::StoredRun {
        id: "r-test".into(),
        created_at: 0,
        scenario,
        result: forked,
    };
    let report = manyglass_core::render_markdown(&stored);
    assert!(report.contains("## Counterfactual fork"), "{report}");
    assert!(report.contains("Breaking event"), "{report}");
    assert!(report.contains(EVENT), "{report}");
}

#[test]
fn liking_an_injected_event_gives_no_social_pull_or_reach() {
    struct LikesEvent;
    impl Model for LikesEvent {
        fn name(&self) -> &str {
            "likes-event-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: r#"{"action":"like","target":1,"delta":0,"why":"noted","text":""}"#.into(),
            })
        }
    }
    let scenario = scenario();
    let mut noop = |_event: ProgressEvent| {};
    let result = simulate_with_interventions(
        &scenario,
        1,
        Some(2),
        &LikesEvent,
        &[Intervention::new(1, EVENT)],
        &mut noop,
    )
    .unwrap();
    assert!(result.actions.iter().all(|a| a.kind == "like"));
    assert!(result.actions.iter().all(|a| a.delta == 0.0), "no pull");
    assert!(result
        .agents
        .iter()
        .all(|a| (a.influence - 50.0).abs() < 0.001));
    let event_post = result.posts.iter().find(|p| p.source.is_some()).unwrap();
    assert!(event_post.likes > 0, "likes still count on the post");
}

#[test]
fn interventions_must_be_inside_the_run() {
    let scenario = scenario();
    let mut noop = |_event: ProgressEvent| {};
    let err = simulate_with_interventions(
        &scenario,
        1,
        Some(2),
        &EventReactsModel,
        &[Intervention::new(0, EVENT)],
        &mut noop,
    )
    .unwrap_err();
    assert!(err.to_string().contains("outside 1..=2"), "{err}");

    let err = simulate_with_interventions(
        &scenario,
        1,
        Some(2),
        &EventReactsModel,
        &[Intervention::new(3, EVENT)],
        &mut noop,
    )
    .unwrap_err();
    assert!(err.to_string().contains("outside 1..=2"), "{err}");

    let err = simulate_with_interventions(
        &scenario,
        1,
        Some(2),
        &EventReactsModel,
        &[Intervention::new(1, "   ")],
        &mut noop,
    )
    .unwrap_err();
    assert!(err.to_string().contains("empty"), "{err}");

    // A baseline run cannot be compared as a fork.
    let baseline = simulate(&scenario, 1, Some(1), &EventReactsModel).unwrap();
    let err = compare_fork(&baseline, &baseline).unwrap_err();
    assert!(err.to_string().contains("no injected event"), "{err}");
}
