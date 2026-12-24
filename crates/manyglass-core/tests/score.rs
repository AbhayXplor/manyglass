//! Scoring: metrics, probability parsing, counting, and end-to-end scoring.

use manyglass_core::{
    brier_score, brier_skill, calibration, log_loss, parse_probabilities, parse_scalar_probability,
    render_fork_score_markdown, render_score_markdown, score_event_forks, score_events, top_choice,
    CompletionRequest, CompletionResponse, CountingModel, EventCase, EventSet, ForkDirection,
    Model, Result,
};

const EVENTS_EXAMPLE: &str = include_str!("../../../examples/events.json");
const TRACK_B_EVENTS: &str = include_str!("../../../examples/events-track-b.json");

#[track_caller]
fn approx(a: f32, b: f32, tol: f32) {
    assert!((a - b).abs() <= tol, "expected {b} +/- {tol}, got {a}");
}

#[test]
fn metric_formulas_match_hand_values() {
    assert_eq!(brier_score(&[1.0, 0.0], 0), 0.0);
    assert_eq!(brier_score(&[0.0, 1.0], 0), 2.0);
    approx(brier_score(&[0.5, 0.5], 0), 0.5, 1e-6);
    approx(brier_score(&[0.7, 0.2, 0.1], 1), 0.49 + 0.64 + 0.01, 1e-6);

    approx(log_loss(&[1.0, 0.0], 0), 0.0, 1e-6);
    approx(
        log_loss(&[0.0, 1.0], 0),
        -manyglass_core::LOG_FLOOR.ln(),
        1e-5,
    );
    approx(log_loss(&[0.2, 0.8], 0), -0.2_f32.ln(), 1e-5);
    approx(log_loss(&[0.2, 0.8], 1), -0.8_f32.ln(), 1e-5);

    assert_eq!(top_choice(&[0.2, 0.3, 0.3]), Some(1));
    assert_eq!(top_choice(&[0.9, 0.05, 0.05]), Some(0));
    assert_eq!(top_choice(&[]), None);

    assert_eq!(brier_skill(0.25, 0.5), Some(0.5));
    assert_eq!(brier_skill(1.0, 0.5), Some(-1.0));
    assert_eq!(brier_skill(0.0, 0.0), None);
}

#[test]
fn stance_probs_maps_views_to_option_anchors() {
    assert_eq!(manyglass_core::stance_probs(0.0, 2), vec![1.0, 0.0]);
    assert_eq!(manyglass_core::stance_probs(100.0, 2), vec![0.0, 1.0]);
    let p = manyglass_core::stance_probs(80.0, 2);
    approx(p[0], 0.2, 1e-6);
    approx(p[1], 0.8, 1e-6);
    let p = manyglass_core::stance_probs(50.0, 2);
    approx(p[0], 0.5, 1e-6);
    approx(p[1], 0.5, 1e-6);

    // Three options sit at anchors 0, 50, 100.
    let p = manyglass_core::stance_probs(25.0, 3);
    approx(p[0], 0.5, 1e-6);
    approx(p[1], 0.5, 1e-6);
    approx(p[2], 0.0, 1e-6);
    let p = manyglass_core::stance_probs(60.0, 3);
    approx(p[0], 0.0, 1e-6);
    approx(p[1], 0.8, 1e-6);
    approx(p[2], 0.2, 1e-6);
    assert_eq!(manyglass_core::stance_probs(42.0, 1), vec![1.0]);
    assert!(manyglass_core::stance_probs(42.0, 0).is_empty());
    // Out-of-range views clamp to the ends.
    assert_eq!(manyglass_core::stance_probs(-5.0, 2), vec![1.0, 0.0]);
    assert_eq!(manyglass_core::stance_probs(150.0, 2), vec![0.0, 1.0]);
}

#[test]
fn parse_scalar_probability_accepts_common_shapes() {
    approx(
        parse_scalar_probability(r#"{"probability":75}"#).unwrap(),
        0.75,
        1e-6,
    );
    approx(
        parse_scalar_probability("```json\n{\"prob\": 40}\n```").unwrap(),
        0.4,
        1e-6,
    );
    approx(
        parse_scalar_probability(r#"{"probability":0.25}"#).unwrap(),
        0.25,
        1e-6,
    );
    approx(
        parse_scalar_probability(r#"{"probability":150}"#).unwrap(),
        1.0,
        1e-6,
    );
    approx(
        parse_scalar_probability(r#"{"probability":-5}"#).unwrap(),
        0.0,
        1e-6,
    );
    assert_eq!(parse_scalar_probability("not json"), None);
}

#[test]
fn calibration_bins_and_ece_match_hand_values() {
    // 0.1 -> bin 0 (0-0.2), predicted 0.1, observed 0.
    // 0.9 -> bin 4 (0.8-1.0), count 2, mean 0.9, observed 1/2.
    let cal = calibration(&[(0.9, true), (0.9, false), (0.1, false)]);
    assert_eq!(cal.points, 3);
    assert_eq!(cal.bins.len(), manyglass_core::CALIBRATION_BINS);
    assert_eq!(cal.bins[0].count, 1);
    approx(cal.bins[0].mean_predicted.unwrap(), 0.1, 1e-6);
    approx(cal.bins[0].observed.unwrap(), 0.0, 1e-6);
    // bin 1 is empty
    assert_eq!(cal.bins[1].count, 0);
    assert!(cal.bins[1].mean_predicted.is_none());
    assert_eq!(cal.bins[4].count, 2);
    approx(cal.bins[4].mean_predicted.unwrap(), 0.9, 1e-6);
    approx(cal.bins[4].observed.unwrap(), 0.5, 1e-6);
    approx(cal.ece, (1.0 / 3.0) * 0.1 + (2.0 / 3.0) * 0.4, 1e-5);

    // 1.0 lands in the last bin; empty input has ECE 0.
    let cal = calibration(&[(1.0, true)]);
    assert_eq!(cal.bins[4].count, 1);
    approx(cal.ece, 0.0, 1e-6);
    let cal = calibration(&[]);
    assert_eq!(cal.ece, 0.0);
    assert_eq!(cal.points, 0);
}

#[test]
fn parse_probabilities_accepts_common_shapes() {
    assert_eq!(
        parse_probabilities(r#"{"probabilities":[0.25,0.75]}"#, 2),
        Some(vec![0.25, 0.75])
    );
    assert_eq!(
        parse_probabilities("```json\n{\"probs\": [2, 6]}\n```", 2),
        Some(vec![0.25, 0.75])
    );
    assert_eq!(parse_probabilities("[0.4, 0.6]", 2), Some(vec![0.4, 0.6]));
    assert_eq!(
        parse_probabilities(
            "Sure, here you go: {\"probabilities\": [\"0.3\", \"0.7\"]} thanks",
            2
        ),
        Some(vec![0.3, 0.7])
    );
    // Negatives clamp to zero, then normalize.
    let probs = parse_probabilities("[3, 1]", 2).unwrap();
    approx(probs[0], 0.75, 1e-6);
    approx(probs[1], 0.25, 1e-6);
    let probs = parse_probabilities("[-1, 2]", 2).unwrap();
    approx(probs[0], 0.0, 1e-6);
    approx(probs[1], 1.0, 1e-6);

    // Rejections: wrong length, no numbers, all zero, garbage.
    assert_eq!(parse_probabilities("[0.5, 0.25, 0.25]", 2), None);
    assert_eq!(
        parse_probabilities("{\"probabilities\": [\"a\", \"b\"]}", 2),
        None
    );
    assert_eq!(parse_probabilities("[0, 0]", 2), None);
    assert_eq!(parse_probabilities("I think A will win.", 2), None);
    assert_eq!(parse_probabilities("[]", 2), None);
    assert_eq!(
        parse_probabilities("{\"probabilities\": [0.5, 0.5]}", 0),
        None
    );
}

#[test]
fn counting_model_counts_calls_chars_tokens_and_time() {
    struct Echo;
    impl Model for Echo {
        fn name(&self) -> &str {
            "echo-test"
        }
        fn complete(&self, _request: &CompletionRequest) -> Result<CompletionResponse> {
            Ok(CompletionResponse {
                text: "ok done".into(),
            })
        }
    }
    let model = CountingModel::new(Echo);
    assert_eq!(model.name(), "echo-test");
    let request = CompletionRequest {
        system: "sys".into(),
        prompt: "1234".into(),
        max_tokens: 10,
        temperature: 0.0,
        json_schema: None,
    };
    model.complete(&request).unwrap();
    model.complete(&request).unwrap();
    let usage = model.usage();
    assert_eq!(usage.calls, 2);
    assert_eq!(usage.prompt_chars, 14);
    assert_eq!(usage.completion_chars, 14);
    // 7 chars / 4 rounds up to 2 tokens per call.
    assert_eq!(usage.approx_prompt_tokens, 4);
    assert_eq!(usage.approx_completion_tokens, 4);
    assert!(usage.elapsed_ms < 60_000);
    assert_eq!(usage.cost_usd(None, None), None);
    let cost = usage.cost_usd(Some(1.0), Some(2.0)).unwrap();
    // 4 tokens * $1/M + 4 tokens * $2/M = $0.000012
    approx(cost, 0.000012, 1e-9);
}

struct CrowdModel;

impl Model for CrowdModel {
    fn name(&self) -> &str {
        "fake-crowd"
    }
    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        assert!(request.json_schema.is_some(), "crowd gets an action schema");
        Ok(CompletionResponse {
            text: r#"{"action":"post","target":null,"delta":0,"why":"stays","text":"No change from me."}"#
                .into(),
        })
    }
}

struct BigModel {
    reply: String,
}

impl Model for BigModel {
    fn name(&self) -> &str {
        "fake-big"
    }
    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        assert!(request.system.contains("forecaster"), "{}", request.system);
        assert!(request.prompt.contains("Question:"), "{}", request.prompt);
        assert!(request.prompt.contains("Options:"), "{}", request.prompt);
        assert!(request.json_schema.is_none());
        Ok(CompletionResponse {
            text: self.reply.clone(),
        })
    }
}

fn scenario_json(title: &str, outcome: &str, stance: f32) -> EventCase {
    serde_json::from_str(&format!(
        r#"{{
          "id": "{title}",
          "date": "2024-01-01",
          "outcome": "{outcome}",
          "base_rates": [0.5, 0.5],
          "base_rate_note": "even odds",
          "scenario": {{
            "title": "{title}",
            "seed_text": "A tiny test event.",
            "question": "Which option?",
            "options": ["A", "B"],
            "rounds": 1,
            "agents": [
              {{ "name": "A1", "group": "g", "stance": {stance}, "activity": 1.0 }},
              {{ "name": "A2", "group": "g", "stance": {stance}, "activity": 1.0 }},
              {{ "name": "A3", "group": "g", "stance": {stance}, "activity": 1.0 }},
              {{ "name": "A4", "group": "g", "stance": {stance}, "activity": 1.0 }}
            ]
          }}
        }}"#
    ))
    .unwrap()
}

fn two_events() -> EventSet {
    EventSet {
        name: "Test set".into(),
        notes: "Two tiny events.".into(),
        events: vec![
            scenario_json("event-a", "A", 20.0),
            // Outcome A, but agents sit at 80, so the crowd picks B.
            scenario_json("event-b", "A", 80.0),
        ],
    }
}

#[test]
fn score_events_end_to_end_with_fake_models() {
    let events = two_events();
    let crowd = CrowdModel;
    let big = BigModel {
        reply: r#"{"probabilities":[0.2,0.8]}"#.into(),
    };
    let summary = score_events(&events, &crowd, &big, 2, None, Some(1.0), Some(2.0)).unwrap();

    assert_eq!(summary.event_count, 2);
    assert_eq!(summary.model, "fake-crowd");
    assert_eq!(summary.runs, 2);

    // Event A: outcome index 0, agents stay at view 20 -> probs [0.8, 0.2].
    let a = &summary.events[0];
    assert_eq!(a.outcome_index, 0);
    let p = &a.crowd_probs;
    approx(p[0], 0.8, 1e-6);
    approx(p[1], 0.2, 1e-6);
    assert_eq!(a.crowd_top.as_deref(), Some("A"));
    assert!(a.crowd_correct);
    approx(a.crowd_brier, 0.08, 1e-5);
    approx(a.crowd_log_loss, -0.8_f32.ln(), 1e-5);
    assert_eq!(a.big_probs, vec![0.2, 0.8]);
    assert_eq!(a.big_top.as_deref(), Some("B"));
    assert!(!a.big_correct);
    assert_eq!(a.base_top.as_deref(), Some("A"));
    assert!(a.base_correct);
    assert!(!a.big_fallback);
    approx(a.big_brier, 1.28, 1e-5);
    approx(a.big_log_loss, -0.2_f32.ln(), 1e-5);
    approx(a.base_brier, 0.5, 1e-6);
    approx(a.crowd_skill.unwrap(), 0.84, 1e-5);
    approx(a.big_skill.unwrap(), 1.0 - 1.28 / 0.5, 1e-5);
    assert_eq!(a.crowd_runs, 2);
    // 4 agents * 1 round * 2 seeds = 8 crowd calls; 1 big call.
    assert_eq!(a.crowd_usage.calls, 8);
    assert_eq!(a.big_usage.calls, 1);

    // Event B: outcome index 0, agents stay at view 80 -> probs [0.2, 0.8].
    let b = &summary.events[1];
    assert_eq!(b.outcome_index, 0);
    let p = &b.crowd_probs;
    approx(p[0], 0.2, 1e-6);
    approx(p[1], 0.8, 1e-6);
    assert_eq!(b.crowd_top.as_deref(), Some("B"));
    assert!(!b.crowd_correct);
    approx(b.crowd_brier, 1.28, 1e-5);
    approx(b.crowd_log_loss, -0.2_f32.ln(), 1e-5);
    assert_eq!(b.big_top.as_deref(), Some("B"));
    assert!(!b.big_correct);
    assert!(
        b.base_correct,
        "uniform base rate ties go to the first option A"
    );
    approx(b.big_brier, 1.28, 1e-5);
    approx(b.big_log_loss, -0.2_f32.ln(), 1e-5);
    approx(b.crowd_skill.unwrap(), 1.0 - 1.28 / 0.5, 1e-5);
    approx(b.big_skill.unwrap(), 1.0 - 1.28 / 0.5, 1e-5);

    // Means over the two events.
    approx(summary.crowd_brier, 0.68, 1e-5);
    approx(summary.big_brier, 1.28, 1e-5);
    approx(summary.base_brier, 0.5, 1e-6);
    approx(
        summary.crowd_log_loss,
        (-0.8_f32.ln() - 0.2_f32.ln()) / 2.0,
        1e-5,
    );
    approx(summary.big_log_loss, -0.2_f32.ln(), 1e-5);
    approx(summary.base_log_loss, 0.5_f32.ln().abs(), 1e-5);
    approx(summary.crowd_accuracy, 0.5, 1e-6);
    approx(summary.big_accuracy, 0.0, 1e-6);
    approx(summary.base_accuracy, 1.0, 1e-6);
    approx(summary.crowd_skill.unwrap(), -0.36, 1e-5);
    approx(summary.big_skill.unwrap(), -1.56, 1e-5);

    // Calibration: the crowd gives 0.2 and 0.8, each observed half the time,
    // so both bins are off by 0.3 -> ECE 0.3. The big agent sits at 20%/80%
    // and is wrong on both events -> ECE 0.8.
    approx(summary.crowd_calibration.ece, 0.3, 1e-6);
    assert_eq!(summary.crowd_calibration.points, 4);
    approx(summary.big_calibration.ece, 0.8, 1e-5);
    assert_eq!(summary.big_calibration.points, 4);

    // Usage and cost across both events.
    assert_eq!(summary.crowd_usage.calls, 16);
    assert_eq!(summary.big_usage.calls, 2);
    assert_eq!(
        summary.crowd_usage.elapsed_ms,
        summary.events[0].crowd_usage.elapsed_ms + summary.events[1].crowd_usage.elapsed_ms
    );
    let expected_big_cost = summary.big_usage.cost_usd(Some(1.0), Some(2.0)).unwrap();
    approx(summary.big_cost_usd.unwrap(), expected_big_cost, 1e-9);
    assert!(summary.crowd_cost_usd.unwrap() > 0.0);

    let report = render_score_markdown(&summary);
    assert!(report.contains("# Manyglass score: Test set"), "{report}");
    assert!(
        report.contains("| Metric | Crowd (2 runs) | Single big agent | Base rate |"),
        "{report}"
    );
    assert!(
        report.contains("| Brier score (lower is better) | 0.680 | 1.280 | 0.500 |"),
        "{report}"
    );
    assert!(
        report.contains("| Top-choice accuracy | 50% (1/2) | 0% (0/2) | 100% (2/2) |"),
        "{report}"
    );
    assert!(
        report.contains("| Brier skill vs base rate | -36.0% | -156.0% | - |"),
        "{report}"
    );
    assert!(report.contains("Crowd ECE: 0.300"), "{report}");
    assert!(report.contains("Big agent ECE: 0.800"), "{report}");
    assert!(
        report.contains("| event-a | 2024-01-01 | A | A | 0.080 | B | 1.280 | 0.500 |"),
        "{report}"
    );
    assert!(report.contains("## Caveats"), "{report}");
    assert!(
        report.contains("Repeated seeds are not independent real events"),
        "{report}"
    );
    assert!(report.contains("| Est. cost total (USD) | $"), "{report}");
}

#[test]
fn unparsable_big_reply_falls_back_to_uniform_and_is_flagged() {
    let events = EventSet {
        name: "Fallback".into(),
        notes: String::new(),
        events: vec![scenario_json("event-a", "A", 20.0)],
    };
    let big = BigModel {
        reply: "I think option A will probably happen.".into(),
    };
    let summary = score_events(&events, &CrowdModel, &big, 1, None, None, None).unwrap();
    let score = &summary.events[0];
    assert!(score.big_fallback);
    assert_eq!(score.big_probs, vec![0.5, 0.5]);
    approx(score.big_brier, 0.5, 1e-6);
    assert_eq!(summary.crowd_cost_usd, None);
    assert_eq!(summary.big_cost_usd, None);
    let report = render_score_markdown(&summary);
    assert!(
        report.contains("| Metric | Crowd (1 run) | Single big agent | Base rate |"),
        "{report}"
    );
    assert!(report.contains("(parse fallback)"), "{report}");
    assert!(
        report.contains("| Est. cost total (USD) | n/a | n/a | - |"),
        "{report}"
    );
    assert!(report.contains("- event-a: even odds"), "{report}");
}

#[test]
fn event_set_validation_rejects_bad_input() {
    let good = scenario_json("event-a", "A", 20.0);
    let set = EventSet {
        name: String::new(),
        notes: String::new(),
        events: vec![],
    };
    assert!(set
        .validate()
        .unwrap_err()
        .to_string()
        .contains("no events"));

    let mut bad = good.clone();
    bad.outcome = "C".into();
    let err = bad.validate().unwrap_err();
    assert!(err.contains("is not one of the options"), "{err}");

    let mut bad = good.clone();
    bad.id = " ".into();
    assert!(bad.validate().unwrap_err().contains("id is required"));

    let mut bad = good.clone();
    bad.base_rates = Some(vec![0.5, 0.3, 0.2]);
    assert!(bad.validate().unwrap_err().contains("base_rates needs 2"));

    let mut bad = good.clone();
    bad.base_rates = Some(vec![0.0, 0.0]);
    assert!(bad
        .validate()
        .unwrap_err()
        .contains("add up to more than 0"));

    let mut bad = good.clone();
    bad.base_rates = Some(vec![-0.2, 1.2]);
    assert!(bad.validate().unwrap_err().contains("non-negative"));

    // Runs bounds and prices are checked before any model call.
    let events = EventSet {
        name: String::new(),
        notes: String::new(),
        events: vec![good],
    };
    let big = BigModel {
        reply: "[0.5, 0.5]".into(),
    };
    assert!(
        score_events(&events, &CrowdModel, &big, 0, None, None, None)
            .unwrap_err()
            .to_string()
            .contains("1 to 50")
    );
    assert!(
        score_events(&events, &CrowdModel, &big, 51, None, None, None)
            .unwrap_err()
            .to_string()
            .contains("1 to 50")
    );
    assert!(
        score_events(&events, &CrowdModel, &big, 1, None, Some(-1.0), None)
            .unwrap_err()
            .to_string()
            .contains("zero or more")
    );
}

#[test]
fn shipped_example_event_set_is_valid() {
    let set: EventSet = serde_json::from_str(EVENTS_EXAMPLE).unwrap();
    set.validate().unwrap();
    assert_eq!(set.events.len(), 4);
    for event in &set.events {
        assert!(
            event.date.len() == 10,
            "{} date should be YYYY-MM-DD",
            event.id
        );
        assert!(
            event.scenario.options.iter().any(|o| o == &event.outcome),
            "{} outcome must be an option",
            event.id
        );
        assert!(event.scenario.rounds >= 1);
        assert!(event.scenario.agents.len() >= 4);
        assert!(event.base_rates.is_some(), "{} has base rates", event.id);
    }
    let outcomes: Vec<&str> = set.events.iter().map(|e| e.outcome.as_str()).collect();
    assert_eq!(
        outcomes,
        vec![
            "Leave",
            "Labour Party wins most seats",
            "Argentina",
            "Manchester City"
        ]
    );

    // The bundled copy used by the web UI matches the shipped file.
    let bundled = manyglass_core::example_event_set().unwrap();
    assert_eq!(bundled.events.len(), 4);
    assert!(manyglass_core::EXAMPLE_EVENTS_JSON.contains("brexit-2016"));
}

#[test]
fn clean_2026_event_set_is_valid_and_balanced() {
    let text = include_str!("../../../examples/events-2026.json");
    let set: EventSet = serde_json::from_str(text).unwrap();
    set.validate().unwrap();
    assert_eq!(set.events.len(), 8, "eight 2026 events");

    let mut first_option = 0;
    let mut last_option = 0;
    let mut last_stance_winners = 0;
    for event in &set.events {
        assert_eq!(event.date.len(), 10, "{} date is YYYY-MM-DD", event.id);
        assert!(event.base_rates.is_some(), "{} has base rates", event.id);
        assert_eq!(
            event.scenario.options.len(),
            2,
            "{} uses two options so the view scale is direct",
            event.id
        );
        let outcome_idx = event
            .scenario
            .options
            .iter()
            .position(|o| o == &event.outcome)
            .unwrap();
        if outcome_idx == 0 {
            first_option += 1;
        } else {
            last_option += 1;
        }
        // Starting views should not leak the outcome: keep every starting mean
        // close to the middle of the scale.
        let mean = event.scenario.agents.iter().map(|a| a.stance).sum::<f32>()
            / event.scenario.agents.len() as f32;
        assert!(
            (45.0..=55.0).contains(&mean),
            "{} starting mean {mean:.1} should be near 50",
            event.id
        );
        if outcome_idx == 1 {
            last_stance_winners += 1;
        }
        assert!(event.scenario.agents.len() >= 6);
    }
    assert!(
        first_option >= 3 && last_option >= 3,
        "winners on both sides of the scale"
    );
    assert!(last_stance_winners >= 3);
    assert!(
        set.events.iter().any(|e| e.id == "us-house-2026"),
        "US House event present"
    );
}

#[test]
fn track_a_30_event_set_is_valid_and_balanced() {
    let text = include_str!("../../../examples/events-30.json");
    let set: EventSet = serde_json::from_str(text).unwrap();
    set.validate().unwrap();
    assert_eq!(set.events.len(), 30, "thirty Track A events");

    let mut ids: Vec<&str> = Vec::new();
    let mut first_option = 0;
    let mut last_option = 0;
    let mut last_stance_winners = 0;
    for event in &set.events {
        assert!(
            !ids.contains(&event.id.as_str()),
            "duplicate id {}",
            event.id
        );
        ids.push(&event.id);
        assert_eq!(event.date.len(), 10, "{} date is YYYY-MM-DD", event.id);
        assert!(event.base_rates.is_some(), "{} has base rates", event.id);
        let rates = event.base_rates.as_ref().unwrap();
        assert_eq!(rates.len(), 2, "{} has two base rates", event.id);
        assert!(
            rates.iter().all(|r| *r >= 0.0),
            "{} rates non-negative",
            event.id
        );
        assert!(
            rates.iter().sum::<f32>() > 0.0,
            "{} rates positive",
            event.id
        );
        assert_eq!(
            event.scenario.options.len(),
            2,
            "{} uses two options so the view scale is direct",
            event.id
        );
        let outcome_idx = event
            .scenario
            .options
            .iter()
            .position(|o| o == &event.outcome)
            .unwrap();
        if outcome_idx == 0 {
            first_option += 1;
        } else {
            last_option += 1;
            last_stance_winners += 1;
        }
        let mean = event.scenario.agents.iter().map(|a| a.stance).sum::<f32>()
            / event.scenario.agents.len() as f32;
        assert!(
            (45.0..=55.0).contains(&mean),
            "{} starting mean {mean:.1} should be near 50",
            event.id
        );
        assert!(event.scenario.agents.len() >= 6);
        assert!(!event.scenario.seed_text.trim().is_empty());
        assert!(!event.base_rate_note.trim().is_empty());
    }
    assert!(
        first_option >= 10 && last_option >= 10,
        "winners on both sides of the scale: {first_option}/{last_option}"
    );
    assert!(last_stance_winners >= 10);
    for id in [
        "wc-2026-final",
        "va-redistrict-2026",
        "thailand-referendum-2026",
        "brazil-runoff-2026",
        "us-house-2026",
        "us-senate-2026",
        "scotland-2026",
        "nz-election-2026",
    ] {
        assert!(ids.contains(&id), "{id} kept from the 2026 set");
    }
}

#[test]
fn pool_log_odds_combines_forecasts_and_handles_empty() {
    let high = vec![0.9, 0.1];
    let low = vec![0.1, 0.9];
    let p = manyglass_core::pool_log_odds(&[high.clone(), high.clone(), high, low], 2);
    approx(p[0], 0.75, 1e-5);
    approx(p[1], 0.25, 1e-5);
    assert_eq!(manyglass_core::pool_log_odds(&[], 2), vec![0.5, 0.5]);
    assert_eq!(
        manyglass_core::pool_log_odds(&[vec![0.9, 0.1]], 1),
        vec![1.0]
    );
    assert!(manyglass_core::pool_log_odds(&[vec![0.5, 0.5]], 2)
        .iter()
        .all(|p| p.is_finite()));
}

fn fork_scenario(direction: ForkDirection) -> EventSet {
    let direction = match direction {
        ForkDirection::TowardFirst => "toward_first",
        ForkDirection::TowardSecond => "toward_second",
    };
    serde_json::from_str(&format!(
        r#"{{
          "name": "Fork test",
          "events": [
            {{
              "id": "fork-case",
              "date": "2024-01-01",
              "outcome": "Yes",
              "base_rates": [0.5, 0.5],
              "base_rate_note": "even odds",
              "fork": {{
                "round": 2,
                "text": "Counterfactual test event: the company fully reverses its plan.",
                "expected_direction": "{direction}"
              }},
              "scenario": {{
                "title": "Fork score test",
                "seed_text": "A company announced a change and users complained.",
                "question": "Will the company reverse?",
                "options": ["No", "Yes"],
                "rounds": 2,
                "agents": [
                  {{ "name": "A1", "group": "users", "stance": 40, "activity": 1.0 }},
                  {{ "name": "A2", "group": "users", "stance": 60, "activity": 1.0 }}
                ]
              }}
            }}
          ]
        }}"#
    ))
    .unwrap()
}

struct ForkReactsModel;

impl Model for ForkReactsModel {
    fn name(&self) -> &str {
        "fork-reacts-test"
    }
    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let delta = if request.prompt.contains("Counterfactual test event") {
            10
        } else {
            0
        };
        Ok(CompletionResponse {
            text: format!(
                r#"{{"action":"post","target":null,"delta":{delta},"why":"test","text":"A test post."}}"#
            ),
        })
    }
}

#[test]
fn fork_benchmark_scores_direction_and_reports() {
    let set = fork_scenario(ForkDirection::TowardSecond);
    let summary = score_event_forks(&set, &ForkReactsModel, 2, None).unwrap();
    assert_eq!(summary.fork_event_count, 1);
    assert_eq!(summary.direction_pairs, 2);
    assert_eq!(summary.direction_hits, 2);
    approx(summary.direction_accuracy, 1.0, 1e-6);
    // Raw model deltas use the engine's 0.5 scale: +10 becomes +5.
    approx(summary.mean_expected_shift, 5.0, 0.01);
    approx(summary.mean_abs_shift, 5.0, 0.01);
    let event = &summary.events[0];
    approx(event.baseline_stance, 50.0, 0.01);
    approx(event.fork_stance, 55.0, 0.01);
    assert_eq!(event.expected_direction, ForkDirection::TowardSecond);

    let report = render_fork_score_markdown(&summary);
    assert!(report.contains("## Counterfactual forks"), "{report}");
    assert!(report.contains("Direction hits: 2/2"), "{report}");
    assert!(report.contains("fork-case"), "{report}");

    // The same positive shift misses when the fork is expected to move the other way.
    let wrong_way = fork_scenario(ForkDirection::TowardFirst);
    let summary = score_event_forks(&wrong_way, &ForkReactsModel, 2, None).unwrap();
    assert_eq!(summary.direction_hits, 0);
    approx(summary.mean_expected_shift, -5.0, 0.01);
}

#[test]
fn fork_benchmark_rejects_a_round_outside_the_run() {
    let set = fork_scenario(ForkDirection::TowardSecond);
    let err = score_event_forks(&set, &ForkReactsModel, 1, Some(1)).unwrap_err();
    assert!(err.to_string().contains("fork round 2 is outside"), "{err}");
}

#[test]
fn track_b_event_set_is_valid_balanced_and_sourced() {
    let set: EventSet = serde_json::from_str(TRACK_B_EVENTS).unwrap();
    set.validate().unwrap();
    assert!(set.events.len() >= 15, "at least 15 real cases");
    let mut ids = Vec::new();
    let mut yes = 0;
    let mut no = 0;
    let mut categories = std::collections::BTreeMap::new();
    for event in &set.events {
        assert!(
            !ids.contains(&event.id.as_str()),
            "duplicate id {}",
            event.id
        );
        ids.push(event.id.as_str());
        assert!(event.date.len() == 10, "{} date is YYYY-MM-DD", event.id);
        assert!(
            !event.category.trim().is_empty(),
            "{} has a category",
            event.id
        );
        *categories.entry(event.category.as_str()).or_insert(0) += 1;
        assert!(
            event.sources.len() >= 2 && event.sources.iter().all(|s| s.starts_with("https://")),
            "{} has at least two https sources",
            event.id
        );
        assert_eq!(
            event.scenario.options.len(),
            2,
            "{} has two options",
            event.id
        );
        assert_eq!(
            event.scenario.agents.len(),
            6,
            "{} has six agents",
            event.id
        );
        assert!(
            event.scenario.agents.iter().map(|a| a.stance).sum::<f32>() / 6.0 == 50.0,
            "{} starting stance mean is 50",
            event.id
        );
        let outcome_idx = event
            .scenario
            .options
            .iter()
            .position(|o| o == &event.outcome)
            .unwrap();
        let fork = event
            .fork
            .as_ref()
            .unwrap_or_else(|| panic!("{} has a fork", event.id));
        assert!(fork.round >= 1 && fork.round <= event.scenario.rounds);
        assert!(
            fork.text.chars().count() <= 120,
            "{} fork text fits the feed event cut",
            event.id
        );
        assert!(!fork.source.trim().is_empty());
        if outcome_idx == 1 {
            yes += 1;
            assert_eq!(fork.expected_direction, ForkDirection::TowardFirst);
        } else {
            no += 1;
            assert_eq!(fork.expected_direction, ForkDirection::TowardSecond);
        }
        let map = &event.scenario.map;
        assert!(map.entities.len() >= 4, "{} has a knowledge map", event.id);
        assert!(map.relations.len() >= 4, "{} has map relations", event.id);
        for relation in &map.relations {
            assert!(
                map.entities.iter().any(|e| e.name == relation.from),
                "{} relation from {} is an entity",
                event.id,
                relation.from
            );
            assert!(
                map.entities.iter().any(|e| e.name == relation.to),
                "{} relation to {} is an entity",
                event.id,
                relation.to
            );
        }
        let rates = event.base_rates.as_ref().expect("base rates");
        assert_eq!(rates, &vec![0.5, 0.5]);
        assert!(!event.base_rate_note.trim().is_empty());
        assert!(!event.scenario.seed_text.trim().is_empty());
    }
    assert_eq!((yes, no), (9, 9), "balanced outcomes");
    assert_eq!(categories.get("pricing"), Some(&8));
    assert_eq!(categories.get("product launch"), Some(&4));
    assert_eq!(categories.get("PR crisis"), Some(&6));
}

struct PollModel {
    bad_fourth: bool,
}

impl Model for PollModel {
    fn name(&self) -> &str {
        "fake-poll"
    }
    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let schema = request
            .json_schema
            .as_deref()
            .expect("poll asks for a schema");
        assert!(schema.contains("\"probability\""), "{schema}");
        assert!(
            request.prompt.contains("from 0 to 100"),
            "{}",
            request.prompt
        );
        assert!(
            request.prompt.contains("Target outcome: A"),
            "{}",
            request.prompt
        );
        let text = if request.prompt.contains("You are A4") {
            if self.bad_fourth {
                "not json".to_string()
            } else {
                r#"{"probability":10}"#.to_string()
            }
        } else {
            assert!(
                request.prompt.contains("You are A1 (g).")
                    || request.prompt.contains("You are A2 (g).")
                    || request.prompt.contains("You are A3 (g)."),
                "{}",
                request.prompt
            );
            assert!(request
                .prompt
                .contains("Do not say what you want to happen."));
            r#"{"probability":90}"#.to_string()
        };
        Ok(CompletionResponse { text })
    }
}

#[test]
fn score_poll_mode_pools_agent_forecasts_and_counts_fallbacks() {
    let events = EventSet {
        name: "Poll set".into(),
        notes: String::new(),
        events: vec![scenario_json("event-a", "A", 20.0)],
    };
    let big = BigModel {
        reply: r#"{"probabilities":[0.5,0.5]}"#.into(),
    };

    // Three agents say [0.9, 0.1], one says [0.1, 0.9] in every run. Log-odds
    // pooling gives [0.75, 0.25]; three runs repeat the poll and average it.
    let poll = PollModel { bad_fourth: false };
    let summary = manyglass_core::score_events_with_mode(
        &events,
        &poll,
        &big,
        3,
        None,
        manyglass_core::CrowdMode::Poll,
        None,
        None,
    )
    .unwrap();
    assert_eq!(summary.crowd_mode, manyglass_core::CrowdMode::Poll);
    assert_eq!(summary.crowd_fallbacks, 0);
    assert_eq!(summary.runs, 3);
    let a = &summary.events[0];
    approx(a.crowd_probs[0], 0.75, 1e-5);
    approx(a.crowd_probs[1], 0.25, 1e-5);
    assert_eq!(a.crowd_top.as_deref(), Some("A"));
    assert!(a.crowd_correct);
    approx(a.crowd_brier, 0.125, 1e-5);
    assert_eq!(a.crowd_runs, 3, "poll runs are averaged per event");
    assert_eq!(a.crowd_fallbacks, 0);
    assert_eq!(
        a.crowd_usage.calls, 12,
        "four agents x three independent poll runs"
    );
    assert_eq!(a.big_usage.calls, 1);
    let report = render_score_markdown(&summary);
    assert!(
        report.contains("Crowd mode: independent agent forecast poll"),
        "{report}"
    );
    assert!(report.contains("Parse fallbacks: 0"), "{report}");

    // A bad reply is skipped and counted; the three valid [0.9, 0.1] forecasts
    // pool to [0.9, 0.1].
    let poll = PollModel { bad_fourth: true };
    let summary = manyglass_core::score_events_with_mode(
        &events,
        &poll,
        &big,
        1,
        None,
        manyglass_core::CrowdMode::Poll,
        None,
        None,
    )
    .unwrap();
    assert_eq!(summary.crowd_fallbacks, 1);
    let a = &summary.events[0];
    approx(a.crowd_probs[0], 0.9, 1e-5);
    approx(a.crowd_probs[1], 0.1, 1e-5);
    approx(a.crowd_brier, 0.02, 1e-5);
    assert_eq!(a.crowd_fallbacks, 1);
    assert!(render_score_markdown(&summary).contains("Parse fallbacks: 1"));
}
