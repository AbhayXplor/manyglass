//! Chat with an agent: agent lookup, grounded prompt, reply cleanup.

use std::sync::Mutex;

use manyglass_core::{
    build_chat_prompt, chat_with_agent, resolve_agent, simulate, simulate_with_interventions,
    ChatMessage, CompletionRequest, CompletionResponse, Intervention, Model, Post, PostKind,
    ProgressEvent, Result, Scenario, ScriptedModel, StoredRun,
};

const EXAMPLE: &str = include_str!("../../../examples/harbor-fees.json");

fn sample_run() -> StoredRun {
    let scenario: Scenario = serde_json::from_str(EXAMPLE).unwrap();
    let result = simulate(&scenario, 1, Some(2), &ScriptedModel).unwrap();
    StoredRun {
        id: "r-chat".into(),
        created_at: 0,
        scenario,
        result,
    }
}

struct CaptureModel {
    reply: String,
    last: Mutex<Option<CompletionRequest>>,
}

impl CaptureModel {
    fn new(reply: impl Into<String>) -> Self {
        Self {
            reply: reply.into(),
            last: Mutex::new(None),
        }
    }

    fn take(&self) -> CompletionRequest {
        self.last.lock().unwrap().clone().expect("model was called")
    }
}

impl Model for CaptureModel {
    fn name(&self) -> &str {
        "capture-test"
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        *self.last.lock().unwrap() = Some(request.clone());
        Ok(CompletionResponse {
            text: self.reply.clone(),
        })
    }
}

#[test]
fn resolve_agent_by_number_name_part_and_errors() {
    let run = sample_run();
    let names: Vec<String> = run.result.agents.iter().map(|a| a.name.clone()).collect();
    assert!(names.len() >= 2);

    assert_eq!(resolve_agent(&run, "1").unwrap(), 0);
    assert_eq!(resolve_agent(&run, "2").unwrap(), 1);
    assert_eq!(
        resolve_agent(&run, &names[1].to_uppercase()).unwrap(),
        1,
        "name match ignores case"
    );
    // A name part that matches only one agent works; pick a unique slice.
    let part = &names[0][..3];
    let hits = names
        .iter()
        .filter(|n| n.to_lowercase().contains(&part.to_lowercase()))
        .count();
    if hits == 1 {
        assert_eq!(resolve_agent(&run, part).unwrap(), 0);
    }

    let err = resolve_agent(&run, "0").unwrap_err().to_string();
    assert!(err.contains("outside 1..="), "{err}");
    let err = resolve_agent(&run, &format!("{}", names.len() + 1))
        .unwrap_err()
        .to_string();
    assert!(err.contains("outside 1..="), "{err}");
    let err = resolve_agent(&run, "Nobody At All")
        .unwrap_err()
        .to_string();
    assert!(err.contains("no agent named Nobody At All"), "{err}");
    assert!(err.contains(&names[0]), "{err}");
    let err = resolve_agent(&run, "  ").unwrap_err().to_string();
    assert!(err.contains("agent is required"), "{err}");
}

#[test]
fn prompt_has_only_this_agents_grounding_and_events() {
    let scenario: Scenario = serde_json::from_str(EXAMPLE).unwrap();
    let mut noop = |_event: ProgressEvent| {};
    let result = simulate_with_interventions(
        &scenario,
        2,
        Some(2),
        &ScriptedModel,
        &[Intervention::new(2, "The council cancels the parking fee.").with_source("City alert")],
        &mut noop,
    )
    .unwrap();
    let mut run = StoredRun {
        id: "r-grounded".into(),
        created_at: 0,
        scenario: scenario.clone(),
        result,
    };
    let name = run.result.agents[1].name.clone();
    let group = &scenario.agents[1].group;
    let bio = &scenario.agents[1].bio;

    let prompt = build_chat_prompt(
        &run,
        1,
        &[
            ChatMessage::user("What did you think?"),
            ChatMessage::assistant("I was unsure."),
        ],
        "Why did you change your view?",
    )
    .unwrap();

    assert!(prompt.contains("NOTES ABOUT YOU"), "{prompt}");
    assert!(prompt.contains(&format!("Name: {name}")), "{prompt}");
    assert!(prompt.contains(&format!("Group: {group}")), "{prompt}");
    if !bio.trim().is_empty() {
        assert!(prompt.contains(bio.trim()), "{prompt}");
    }
    assert!(prompt.contains(&scenario.question), "{prompt}");
    assert!(prompt.contains("Your view: started at"), "{prompt}");
    assert!(prompt.contains("YOUR POSTS AND REPLIES"), "{prompt}");
    assert!(prompt.contains("YOUR ACTIONS"), "{prompt}");
    assert!(prompt.contains("EVENTS INJECTED IN THIS RUN"), "{prompt}");
    assert!(
        prompt.contains("The council cancels the parking fee."),
        "{prompt}"
    );
    assert!(prompt.contains("City alert"), "{prompt}");
    assert!(prompt.contains("EARLIER IN THIS CHAT"), "{prompt}");
    assert!(prompt.contains("Reader: What did you think?"), "{prompt}");
    assert!(
        prompt.contains(&format!("{name}: I was unsure.")),
        "{prompt}"
    );
    assert!(
        prompt.contains("NEW QUESTION FROM THE READER\nWhy did you change your view?"),
        "{prompt}"
    );

    // A post by another agent is not part of this agent's grounding.
    let other = run.scenario.agents.len() - 1;
    assert_ne!(other, 1);
    let other_post = Post {
        id: 9_999,
        round: 2,
        agent: other,
        kind: PostKind::Post,
        parent: None,
        text: "OTHER AGENT SECRET LINE".into(),
        likes: 1,
        source: None,
    };
    run.result.posts.push(other_post);
    let prompt = build_chat_prompt(&run, 1, &[], "What else?").unwrap();
    assert!(!prompt.contains("OTHER AGENT SECRET LINE"), "{prompt}");
    assert!(!prompt.contains("EARLIER IN THIS CHAT"), "{prompt}");
}

#[test]
fn chat_sends_system_persona_and_cleans_the_reply() {
    let run = sample_run();
    let name = run.result.agents[0].name.clone();
    let model = CaptureModel::new(format!("  {name}: \"I thought the fee was fair.\"  "));
    let reply = chat_with_agent(
        &run,
        0,
        &[ChatMessage::user("Hello")],
        "What did you think?",
        &model,
    )
    .unwrap();
    assert_eq!(reply, "I thought the fee was fair.");

    let request = model.take();
    assert!(request.json_schema.is_none());
    assert_eq!(request.max_tokens, 160);
    assert!((request.temperature - 0.4).abs() < 0.001);
    assert!(
        request.system.contains(&format!("You are {name}")),
        "{}",
        request.system
    );
    assert!(request.system.contains("simulation, not a real person"));
    assert!(request.system.contains("say you do not know"));
    assert!(
        request.prompt.contains("Reader: Hello"),
        "{}",
        request.prompt
    );
    assert!(request.prompt.contains("What did you think?"));
    assert!(!request.prompt.contains("simulation, not a real person"));

    // A name prefix with a different case is also removed.
    let model = CaptureModel::new(format!("{}: It was fine.", name.to_lowercase()));
    let reply = chat_with_agent(&run, 0, &[], "And now?", &model).unwrap();
    assert_eq!(reply, "It was fine.");
}

#[test]
fn chat_strips_think_blocks_and_caps_long_replies() {
    let run = sample_run();

    let tagged = format!(
        "  {}The reader asks about the fee. I should keep it short.{} I thought the fee was fair.",
        "\x3cthink\x3e", "\x3c/think\x3e"
    );
    let model = CaptureModel::new(tagged);
    let reply = chat_with_agent(&run, 0, &[], "What did you think?", &model).unwrap();
    assert_eq!(reply, "I thought the fee was fair.");

    // An unclosed block is dropped, not shown to the reader.
    let model = CaptureModel::new(format!(
        "{} never closed, so nothing is shown",
        "\x3cthink\x3e"
    ));
    let reply = chat_with_agent(&run, 0, &[], "Say something", &model).unwrap_err();
    assert!(reply.to_string().contains("empty reply"));

    let model = CaptureModel::new("x".repeat(1000));
    let reply = chat_with_agent(&run, 0, &[], "Say something", &model).unwrap();
    assert!(reply.ends_with('…'), "{reply}");
    assert!(
        reply.chars().count() <= manyglass_core::REPLY_CHAR_LIMIT + 1,
        "{} chars",
        reply.chars().count()
    );
}

#[test]
fn chat_rejects_empty_questions_and_empty_replies() {
    let run = sample_run();
    let model = CaptureModel::new("");

    let err = chat_with_agent(&run, 0, &[], "   ", &model)
        .unwrap_err()
        .to_string();
    assert!(err.contains("message is required"), "{err}");
    let err = build_chat_prompt(&run, 99, &[], "Hello")
        .unwrap_err()
        .to_string();
    assert!(err.contains("outside"), "{err}");

    let err = chat_with_agent(&run, 0, &[], "Hello there", &model)
        .unwrap_err()
        .to_string();
    assert!(err.contains("empty reply"), "{err}");

    let err = resolve_agent(&run, "Nobody").unwrap_err().to_string();
    assert!(err.contains("no agent named"), "{err}");
}
