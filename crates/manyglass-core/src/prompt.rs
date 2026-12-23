//! Prompt building and action parsing.
//!
//! Prompts are deliberately small: crowd models get a short persona line, the
//! question, and at most three feed items. That is what makes many rounds on
//! small local models practical.

use crate::inference::CompletionRequest;
use crate::scenario::Scenario;
use crate::types::{ActionKind, Agent, Post, RawAction};

/// Hard limit on feed items shown to an agent.
pub const FEED_LIMIT: usize = 3;

/// Trim text to at most `max` characters without splitting a character.
pub fn truncate_chars(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Pick up to [`FEED_LIMIT`] feed items for an agent.
///
/// Posts from followed agents come first, then the newest other posts.
/// Returned indices point into `posts` and are ordered oldest to newest.
pub fn select_feed(posts: &[Post], agent: usize, follows: &[usize]) -> Vec<usize> {
    let start = posts.len().saturating_sub(24);
    let mut candidates: Vec<(bool, usize)> = posts
        .iter()
        .enumerate()
        .skip(start)
        .filter(|(_, p)| p.agent != agent)
        .map(|(i, p)| (follows.contains(&p.agent), i))
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    candidates.truncate(FEED_LIMIT);
    candidates.sort_by_key(|c| c.1);
    candidates.into_iter().map(|c| c.1).collect()
}

/// Build the model request for one agent in one round.
pub fn build_prompt(
    scenario: &Scenario,
    agents: &[Agent],
    agent_idx: usize,
    feed: &[&Post],
    round: u32,
    total_rounds: u32,
) -> CompletionRequest {
    let agent = &agents[agent_idx];
    let system = "You are one person inside a simulated social feed. Stay in character. Reply with one JSON object and nothing else.".to_string();

    let context = truncate_chars(&scenario.seed_text, 500);
    let question = truncate_chars(&scenario.question, 200);
    let bio = truncate_chars(&agent.bio, 160);

    let mut feed_text = String::new();
    if feed.is_empty() {
        feed_text.push_str("(empty)");
    } else {
        for post in feed {
            let author = &agents[post.agent];
            feed_text.push_str(&format!(
                "[#{}] {} (view {:.0}): {}\n",
                post.id,
                author.name,
                author.stance,
                truncate_chars(&post.text, 120)
            ));
        }
        feed_text.pop();
    }

    let prompt = format!(
        "SCENARIO: {context}\n\
         QUESTION: {question}\n\n\
         YOU: {} | group: {} | {bio}\n\
         YOUR VIEW: {:.0} (0 = strongly against, 100 = strongly for)\n\
         ROUND: {round}/{total_rounds}\n\n\
         FEED:\n{feed_text}\n\n\
         TASK: Choose ONE action: \"ignore\", \"like\", \"repost\", \"reply\" (needs a target id), or \"post\".\n\
         Change your view by -15 to +15 based on what you read.\n\
         Reply with JSON only: {{\"action\":\"...\",\"target\":null,\"text\":\"max 22 words\",\"delta\":0,\"why\":\"max 12 words\"}}",
        agent.name,
        if agent.group.is_empty() { "general" } else { &agent.group },
        agent.stance
    );

    CompletionRequest {
        system,
        prompt,
        max_tokens: 120,
        temperature: 0.7,
    }
}

fn target_from_value(value: Option<&serde_json::Value>) -> Option<u64> {
    match value? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().trim_start_matches('#').parse().ok(),
        _ => None,
    }
}

/// Parse a model reply into a safe action.
///
/// Models sometimes wrap JSON in code fences or add a sentence around it. We
/// take the first `{` to the last `}`. Anything unusable becomes `ignore`.
pub fn parse_action(text: &str) -> RawAction {
    let Some(start) = text.find('{') else {
        return RawAction::ignore("no json");
    };
    let Some(end) = text.rfind('}') else {
        return RawAction::ignore("no json");
    };
    if end <= start {
        return RawAction::ignore("no json");
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text[start..=end]) else {
        return RawAction::ignore("bad json");
    };

    let action = match value
        .get("action")
        .and_then(|a| a.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase()
        .as_str()
    {
        "post" => ActionKind::Post,
        "like" => ActionKind::Like,
        "reply" => ActionKind::Reply,
        "repost" => ActionKind::Repost,
        _ => ActionKind::Ignore,
    };

    let target = target_from_value(value.get("target"));
    let post_text: String = value
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(280)
        .collect();
    let delta =
        (value.get("delta").and_then(|d| d.as_f64()).unwrap_or(0.0) as f32).clamp(-15.0, 15.0);
    let why: String = value
        .get("why")
        .and_then(|w| w.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(120)
        .collect();

    RawAction {
        action,
        target,
        text: post_text,
        delta,
        why,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_json() {
        let raw = parse_action(
            r#"{"action":"reply","target":3,"text":"I disagree with this.","delta":-7,"why":"too costly"}"#,
        );
        assert_eq!(raw.action, ActionKind::Reply);
        assert_eq!(raw.target, Some(3));
        assert_eq!(raw.delta, -7.0);
        assert_eq!(raw.text, "I disagree with this.");
    }

    #[test]
    fn parses_fenced_json_with_noise() {
        let raw = parse_action(
            "Sure, here you go:\n```json\n{\"action\":\"like\",\"target\":\"#12\",\"delta\":99}\n```\nDone.",
        );
        assert_eq!(raw.action, ActionKind::Like);
        assert_eq!(raw.target, Some(12));
        assert_eq!(raw.delta, 15.0, "delta is clamped");
    }

    #[test]
    fn junk_becomes_ignore() {
        assert_eq!(parse_action("no idea").action, ActionKind::Ignore);
        assert_eq!(parse_action("{broken").action, ActionKind::Ignore);
        let unknown = parse_action(r#"{"action":"dance"}"#);
        assert_eq!(unknown.action, ActionKind::Ignore);
    }

    #[test]
    fn truncate_keeps_utf8() {
        assert_eq!(truncate_chars("abcdef", 3), "abc…");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(truncate_chars("héllo wörld", 5), "héllo…");
    }
}
