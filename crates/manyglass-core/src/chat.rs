//! Read-only chat with an agent from a stored run.
//!
//! The prompt is grounded only in the stored run: the agent's persona, view,
//! own posts and actions, and the events injected in that run. The agent is
//! told it is part of a simulation and must say when it does not know.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::inference::{CompletionRequest, Model};
use crate::prompt::truncate_chars;
use crate::types::{ActionRecord, AgentFinal, Post, StoredRun};

/// Character cap on one agent reply.
pub const REPLY_CHAR_LIMIT: usize = 600;
/// Character cap on one history message sent to the model.
pub const HISTORY_CHAR_LIMIT: usize = 600;
/// Most history messages kept for prompt building.
pub const HISTORY_LIMIT: usize = 20;

/// One chat turn. `role` is `user` (the reader) or `assistant` (the agent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// `user` or `assistant`.
    pub role: String,
    /// Message text.
    pub content: String,
}

impl ChatMessage {
    /// A message from the reader.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: content.into(),
        }
    }

    /// A message from the agent.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: content.into(),
        }
    }
}

fn agent_names(agents: &[AgentFinal]) -> String {
    agents
        .iter()
        .enumerate()
        .map(|(i, a)| format!("{} ({})", a.name, i + 1))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Find an agent in a run by 1-based number, exact name (any case), or a
/// name part that matches only one agent.
pub fn resolve_agent(run: &StoredRun, needle: &str) -> Result<usize> {
    let agents = &run.result.agents;
    if agents.is_empty() {
        return Err(Error::Invalid("this run has no agents".into()));
    }
    let trimmed = needle.trim();
    if trimmed.is_empty() {
        return Err(Error::Invalid(format!(
            "agent is required. Choose one of: {}",
            agent_names(agents)
        )));
    }
    if let Ok(number) = trimmed.parse::<usize>() {
        if (1..=agents.len()).contains(&number) {
            return Ok(number - 1);
        }
        return Err(Error::Invalid(format!(
            "agent number {number} is outside 1..={}. Choose one of: {}",
            agents.len(),
            agent_names(agents)
        )));
    }
    let lower = trimmed.to_lowercase();
    if let Some(index) = agents.iter().position(|a| a.name.to_lowercase() == lower) {
        return Ok(index);
    }
    let matches: Vec<usize> = agents
        .iter()
        .enumerate()
        .filter(|(_, a)| a.name.to_lowercase().contains(&lower))
        .map(|(i, _)| i)
        .collect();
    match matches.as_slice() {
        [only] => Ok(*only),
        [] => Err(Error::Invalid(format!(
            "no agent named {trimmed}. Choose one of: {}",
            agent_names(agents)
        ))),
        _ => Err(Error::Invalid(format!(
            "{trimmed} matches more than one agent: {}. Use the full name or number.",
            matches
                .iter()
                .map(|&i| agents[i].name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn chat_system(name: &str) -> String {
    format!(
        "You are {name}, one person in a Manyglass crowd simulation. This is a simulation, not a real person. Answer in the first person, in 1 to 3 short sentences of plain text. Use only the notes and earlier messages in this chat. If the notes do not cover something, say you do not know or did not see it. Do not invent facts, news, numbers, or events."
    )
}

fn action_target(record: &ActionRecord, posts: &[Post]) -> String {
    let Some(id) = record.target else {
        return String::new();
    };
    match posts.iter().find(|p| p.id == id) {
        Some(post) => {
            let author = if let Some(source) = &post.source {
                source.clone()
            } else {
                format!("agent {}", post.agent + 1)
            };
            format!(
                " on #{id} by {author} (\"{}\")",
                truncate_chars(post.text.trim(), 80)
            )
        }
        None => format!(" on #{id}"),
    }
}

/// Build the user prompt for one chat turn. Includes only this agent's own
/// persona, posts, and actions from the run, plus injected events.
pub fn build_chat_prompt(
    run: &StoredRun,
    agent_index: usize,
    history: &[ChatMessage],
    question: &str,
) -> Result<String> {
    let scenario_agent = run
        .scenario
        .agents
        .get(agent_index)
        .ok_or_else(|| Error::Invalid("agent index is outside the scenario".into()))?;
    let final_agent = run
        .result
        .agents
        .get(agent_index)
        .ok_or_else(|| Error::Invalid("agent index is outside the run result".into()))?;
    let question = question.trim();
    if question.is_empty() {
        return Err(Error::Invalid("message is required".into()));
    }
    let result = &run.result;
    let mut out = String::new();

    out.push_str("NOTES ABOUT YOU\n");
    out.push_str(&format!("Name: {}\n", scenario_agent.name));
    out.push_str(&format!("Group: {}\n", scenario_agent.group));
    if !scenario_agent.bio.trim().is_empty() {
        out.push_str(&format!(
            "Bio: {}\n",
            truncate_chars(scenario_agent.bio.trim(), 300)
        ));
    }
    out.push_str(&format!(
        "Question the crowd reacted to: {}\n",
        result.question
    ));
    let options = if result.options.is_empty() {
        "(none)".to_string()
    } else {
        result.options.join(" / ")
    };
    out.push_str(&format!(
        "Your view: started at {:.0} and ended at {:.0} on a 0 to 100 scale (0 is the first option, 100 is the last option: {}).\n",
        final_agent.stance_start, final_agent.stance_end, options
    ));
    out.push_str(&format!(
        "Your influence at the end: {:.0} out of 100.\n",
        final_agent.influence
    ));
    out.push_str(&format!(
        "The run: {} rounds, seed {}, {} agents.\n",
        result.rounds,
        result.seed,
        result.agents.len()
    ));

    let own_posts: Vec<&Post> = result
        .posts
        .iter()
        .filter(|p| {
            p.source.is_none()
                && p.agent == agent_index
                && !p.text.trim().is_empty()
                && p.text.trim() != "(no text)"
        })
        .collect();
    out.push_str("\nYOUR POSTS AND REPLIES\n");
    if own_posts.is_empty() {
        out.push_str("You did not post anything.\n");
    } else {
        let start = own_posts.len().saturating_sub(8);
        for post in &own_posts[start..] {
            let parent = post.parent.map(|p| format!(" to #{p}")).unwrap_or_default();
            out.push_str(&format!(
                "- [#{}] round {}, {}{}, {} likes: {}\n",
                post.id,
                post.round,
                post.kind.as_str(),
                parent,
                post.likes,
                truncate_chars(post.text.trim(), 160)
            ));
        }
    }

    let own_actions: Vec<&ActionRecord> = result
        .actions
        .iter()
        .filter(|a| a.agent == agent_index)
        .collect();
    out.push_str("\nYOUR ACTIONS\n");
    if own_actions.is_empty() {
        out.push_str("You took no actions.\n");
    } else {
        let start = own_actions.len().saturating_sub(12);
        for action in &own_actions[start..] {
            let target = action_target(action, &result.posts);
            let why = if action.why.trim().is_empty() {
                String::new()
            } else {
                format!(", reason: \"{}\"", truncate_chars(action.why.trim(), 80))
            };
            out.push_str(&format!(
                "- round {}: {}{} (view change {:+.1}{})\n",
                action.round, action.kind, target, action.delta, why
            ));
        }
    }

    if !result.interventions.is_empty() {
        out.push_str("\nEVENTS INJECTED IN THIS RUN\n");
        for item in &result.interventions {
            out.push_str(&format!(
                "- round {}, {}: {}\n",
                item.round,
                item.source,
                truncate_chars(item.text.trim(), 160)
            ));
        }
    }

    if !history.is_empty() {
        out.push_str("\nEARLIER IN THIS CHAT\n");
        for message in history {
            let speaker = if message.role == "assistant" {
                scenario_agent.name.as_str()
            } else {
                "Reader"
            };
            out.push_str(&format!(
                "{speaker}: {}\n",
                truncate_chars(message.content.trim(), HISTORY_CHAR_LIMIT)
            ));
        }
    }

    out.push_str(&format!(
        "\nNEW QUESTION FROM THE READER\n{question}\n\nAnswer as {} in 1 to 3 short sentences. Plain text only.\n",
        scenario_agent.name
    ));
    Ok(out)
}

const OPEN_THINK: &str = "\x3cthink\x3e";
const CLOSE_THINK: &str = "\x3c/think\x3e";

fn strip_think(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(OPEN_THINK) {
        out.push_str(&rest[..start]);
        let after = &rest[start + OPEN_THINK.len()..];
        match after.find(CLOSE_THINK) {
            Some(end) => rest = &after[end + CLOSE_THINK.len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn clean_reply(text: &str, name: &str) -> String {
    let mut reply = strip_think(text);
    let prefix = format!("{name}:");
    if let Some(head) = reply.get(..prefix.len()) {
        if head.eq_ignore_ascii_case(&prefix) {
            if let Some(rest) = reply.get(prefix.len()..) {
                reply = rest.trim().to_string();
            }
        }
    }
    reply.trim_matches('"').trim().to_string()
}

/// Ask one agent a question about the stored run and return the cleaned reply.
pub fn chat_with_agent(
    run: &StoredRun,
    agent_index: usize,
    history: &[ChatMessage],
    question: &str,
    model: &dyn Model,
) -> Result<String> {
    let prompt = build_chat_prompt(run, agent_index, history, question)?;
    let name = run
        .result
        .agents
        .get(agent_index)
        .map(|a| a.name.as_str())
        .ok_or_else(|| Error::Invalid("agent index is outside the run result".into()))?;
    let request = CompletionRequest {
        system: chat_system(name),
        prompt,
        max_tokens: 160,
        temperature: 0.4,
        json_schema: None,
    };
    let response = model.complete(&request)?;
    let reply = clean_reply(&response.text, name);
    if reply.is_empty() {
        return Err(Error::Model("the model returned an empty reply".into()));
    }
    Ok(truncate_chars(&reply, REPLY_CHAR_LIMIT))
}
