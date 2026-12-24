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

/// Build the JSON Schema for one crowd action, limited to the feed items the
/// agent can see.
///
/// The browser worker passes this to WebLLM as a grammar constraint, so the
/// model can only emit a valid action object with the right types, field
/// order, and a target id that is on screen. On an empty feed only `ignore`
/// and `post` are allowed and `target` must be null. Weak models can still pick
/// a poor action or echo words, but they cannot break the JSON shape.
pub fn action_schema(feed_ids: &[u64]) -> String {
    let actions = if feed_ids.is_empty() {
        "[\"ignore\", \"post\"]"
    } else {
        "[\"ignore\", \"like\", \"repost\", \"reply\", \"post\"]"
    };
    let target = if feed_ids.is_empty() {
        r#"{ "type": "null" }"#.to_string()
    } else {
        let ids: Vec<String> = feed_ids.iter().map(|id| id.to_string()).collect();
        format!(
            r#"{{ "anyOf": [{{ "type": "integer", "enum": [{}] }}, {{ "type": "null" }}] }}"#,
            ids.join(", ")
        )
    };
    format!(
        r#"{{
  "type": "object",
  "properties": {{
    "action": {{ "type": "string", "enum": {actions} }},
    "target": {target},
    "delta": {{ "type": "number", "minimum": -15, "maximum": 15 }},
    "why": {{ "type": "string", "maxLength": 120 }},
    "text": {{ "type": "string", "maxLength": 280 }}
  }},
  "required": ["action", "target", "delta", "why", "text"],
  "additionalProperties": false
}}"#
    )
}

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

/// Score one feed candidate for a reader. Higher is better.
fn feed_score(post: &Post, agents: &[Agent], reader: usize, newest_id: u64) -> f32 {
    let me = &agents[reader];
    let popularity = 0.6 * (1.0 + post.likes as f32).ln();
    let recency = if newest_id > 0 {
        0.3 * post.id as f32 / newest_id as f32
    } else {
        0.0
    };
    if post.source.is_some() {
        // Injected events are shown to everyone, like a followed news account.
        return 2.0 + popularity + 0.4 + recency;
    }
    let author = &agents[post.agent];
    let follow = if me.follows.contains(&post.agent) {
        2.0
    } else {
        0.0
    };
    let similarity = 0.8 * (1.0 - (me.stance - author.stance).abs() / 100.0);
    follow + popularity + similarity + recency
}

/// Pick up to [`FEED_LIMIT`] feed items for an agent.
///
/// Candidates come from the newest 24 posts. Each gets a score from follows,
/// likes, view similarity, and recency. When possible, at least one item from
/// outside the agent's follow circle is included so feeds do not become closed
/// bubbles. Returned indices point into `posts` and are ordered oldest to newest.
pub fn select_feed(posts: &[Post], agents: &[Agent], agent: usize) -> Vec<usize> {
    let start = posts.len().saturating_sub(24);
    let newest_id = posts.last().map(|p| p.id).unwrap_or(0);
    let follows = &agents[agent].follows;
    let is_outside = |post: &Post| post.source.is_some() || !follows.contains(&post.agent);
    let mut candidates: Vec<(f32, usize)> = posts
        .iter()
        .enumerate()
        .skip(start)
        .filter(|(_, p)| p.source.is_some() || p.agent != agent)
        .map(|(i, p)| (feed_score(p, agents, agent, newest_id), i))
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    candidates.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.1.cmp(&a.1))
    });

    let mut chosen: Vec<usize> = candidates.iter().take(FEED_LIMIT).map(|c| c.1).collect();
    let has_outside = chosen.iter().any(|&i| is_outside(&posts[i]));
    if !has_outside {
        if let Some((_, idx)) = candidates
            .iter()
            .find(|c| is_outside(&posts[c.1]) && !chosen.contains(&c.1))
        {
            if let Some(last) = chosen.last_mut() {
                *last = *idx;
            }
        }
    }
    chosen.sort_unstable();
    chosen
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
        feed_text.push_str(
            "(empty - nothing to like, reply to, or repost yet. Choose \"post\" or \"ignore\".)",
        );
    } else {
        for post in feed {
            if let Some(source) = &post.source {
                feed_text.push_str(&format!(
                    "[#{}] {} (event): {}\n",
                    post.id,
                    source,
                    truncate_chars(&post.text, 120)
                ));
                continue;
            }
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

    let feed_ids: Vec<u64> = feed.iter().map(|p| p.id).collect();
    let json_schema = Some(action_schema(&feed_ids));

    let prompt = format!(
        "SCENARIO: {context}\n\
         QUESTION: {question}\n\n\
         YOU: {} | group: {} | {bio}\n\
         YOUR VIEW: {:.0} (0 = strongly against, 100 = strongly for)\n\
         ROUND: {round}/{total_rounds}\n\n\
         FEED:\n{feed_text}\n\n\
         TASK: Choose ONE action: \"ignore\", \"like\", \"repost\", \"reply\" (needs a target id), or \"post\".\n\
         Change your view by -15 to +15 based on what you read.\n\
         Reply with JSON only. Keys in order: action, target, delta, why, text.",
        agent.name,
        if agent.group.is_empty() { "general" } else { &agent.group },
        agent.stance
    );

    CompletionRequest {
        system,
        prompt,
        max_tokens: 128,
        temperature: 0.7,
        json_schema,
    }
}

fn target_from_value(value: Option<&serde_json::Value>) -> Option<u64> {
    match value? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().trim_start_matches('#').parse().ok(),
        _ => None,
    }
}

fn action_from_name(name: &str) -> ActionKind {
    match name.trim().to_lowercase().as_str() {
        "post" => ActionKind::Post,
        "like" => ActionKind::Like,
        "reply" => ActionKind::Reply,
        "repost" => ActionKind::Repost,
        _ => ActionKind::Ignore,
    }
}

fn from_value(value: &serde_json::Value) -> RawAction {
    let action = action_from_name(value.get("action").and_then(|a| a.as_str()).unwrap_or(""));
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

/// Text right after `"name":` in a broken or cut-off JSON reply.
fn field_rest<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("\"{name}\"");
    let at = source.find(&needle)?;
    let rest = source[at + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    Some(rest)
}

fn partial_string(source: &str, name: &str) -> Option<String> {
    let rest = field_rest(source, name)?;
    let after = rest.strip_prefix('"')?;
    let end = after.find('"').unwrap_or(after.len());
    Some(after[..end].to_string())
}

fn partial_number(source: &str, name: &str) -> Option<f64> {
    let rest = field_rest(source, name)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.')))
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<f64>().ok()
}

fn partial_target(source: &str) -> Option<u64> {
    if let Some(text) = partial_string(source, "target") {
        return text.trim().trim_start_matches('#').parse().ok();
    }
    partial_number(source, "target").map(|n| n.max(0.0) as u64)
}

/// Recover fields when a small model cuts the JSON off or breaks it.
///
/// Small models often run out of tokens in the middle of a long `text` value.
/// The key fields (`action`, `target`, `delta`, `why`) come first, so we can
/// still read them instead of dropping the whole turn as `ignore`.
fn from_partial(source: &str) -> RawAction {
    let action_name = partial_string(source, "action").unwrap_or_default();
    let action = action_from_name(&action_name);
    let delta = partial_number(source, "delta")
        .unwrap_or(0.0)
        .clamp(-15.0, 15.0) as f32;
    let why: String = partial_string(source, "why")
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect();
    let text: String = partial_string(source, "text")
        .unwrap_or_default()
        .chars()
        .take(280)
        .collect();
    RawAction {
        action,
        target: partial_target(source),
        text: text.trim().to_string(),
        delta,
        why: why.trim().to_string(),
    }
}

/// Parse a model reply into a safe action.
///
/// Models sometimes wrap JSON in code fences, add a sentence around it, or cut
/// it off at the token limit. We take the first `{` to the last `}`, and when
/// that is not valid JSON we recover the leading fields from the broken text.
/// Anything unusable becomes `ignore`.
pub fn parse_action(text: &str) -> RawAction {
    let Some(start) = text.find('{') else {
        return RawAction::ignore("no json");
    };
    if let Some(end) = text.rfind('}') {
        if end > start {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text[start..=end]) {
                return from_value(&value);
            }
        }
    }
    let recovered = from_partial(&text[start..]);
    if recovered.action == ActionKind::Ignore
        && recovered.why.is_empty()
        && recovered.text.is_empty()
        && recovered.delta == 0.0
    {
        return RawAction::ignore("bad json");
    }
    recovered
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
    fn recovers_cut_off_json() {
        let raw = parse_action(
            "{\"action\":\"reply\",\"target\":\"#3\",\"delta\":-7,\"why\":\"too costly\",\"text\":\"This plan costs too much for",
        );
        assert_eq!(raw.action, ActionKind::Reply);
        assert_eq!(raw.target, Some(3));
        assert_eq!(raw.delta, -7.0);
        assert_eq!(raw.why, "too costly");
        assert_eq!(raw.text, "This plan costs too much for");
    }

    #[test]
    fn recovers_fields_from_broken_json() {
        let raw =
            parse_action(r#"{"action" "post", "delta": 99, "why": "good point", "text": "hello"}"#);
        assert_eq!(
            raw.action,
            ActionKind::Ignore,
            "missing colon is unreadable"
        );
        assert_eq!(
            raw.why, "good point",
            "later readable fields still come through"
        );
        assert_eq!(raw.delta, 15.0, "delta is clamped");

        let raw = parse_action(
            r#"{"action":"post","target":null,"delta":6,"why":"good point","text":"hello""#,
        );
        assert_eq!(raw.action, ActionKind::Post);
        assert_eq!(raw.delta, 6.0);
        assert_eq!(raw.why, "good point");
        assert_eq!(raw.text, "hello");
        assert_eq!(raw.target, None);
    }

    #[test]
    fn broken_json_with_no_fields_is_ignore() {
        let raw = parse_action("{broken");
        assert_eq!(raw.action, ActionKind::Ignore);
        assert_eq!(raw.why, "bad json");
    }

    fn feed_agent(id: usize, stance: f32, follows: Vec<usize>) -> Agent {
        Agent {
            id,
            name: format!("Agent {id}"),
            group: "test".into(),
            bio: String::new(),
            stance,
            initial_stance: stance,
            influence: 50.0,
            activity: 1.0,
            follows,
        }
    }

    fn feed_post(id: u64, agent: usize, likes: u32) -> Post {
        Post {
            id,
            round: 1,
            agent,
            kind: crate::types::PostKind::Post,
            parent: None,
            text: format!("post {id}"),
            likes,
            source: None,
        }
    }

    #[test]
    fn feed_prefers_popular_similar_posts_over_distant_ones() {
        // Reader (0) follows agent 1, whose view is far away. Agent 3 is close
        // in view and popular. Agents 2 and 4 are not followed and add little.
        let agents = vec![
            feed_agent(0, 70.0, vec![1]),
            feed_agent(1, 5.0, vec![]),
            feed_agent(2, 5.0, vec![]),
            feed_agent(3, 68.0, vec![]),
            feed_agent(4, 40.0, vec![]),
        ];
        let posts = vec![
            feed_post(1, 1, 0),
            feed_post(2, 2, 0),
            feed_post(3, 3, 5),
            feed_post(4, 4, 0),
        ];
        let chosen = select_feed(&posts, &agents, 0);
        assert_eq!(
            chosen,
            vec![0, 2, 3],
            "followed post, popular similar post, mid post"
        );
        assert!(
            !chosen.contains(&1),
            "unfollowed distant post with no likes is dropped"
        );
    }

    #[test]
    fn feed_keeps_one_post_from_outside_the_follow_circle() {
        let agents = vec![
            feed_agent(0, 70.0, vec![1, 2, 3]),
            feed_agent(1, 70.0, vec![]),
            feed_agent(2, 70.0, vec![]),
            feed_agent(3, 70.0, vec![]),
            feed_agent(4, 65.0, vec![]),
        ];
        let posts = vec![
            feed_post(1, 1, 0),
            feed_post(2, 2, 0),
            feed_post(3, 3, 0),
            feed_post(4, 4, 10),
        ];
        let chosen = select_feed(&posts, &agents, 0);
        assert_eq!(chosen.len(), FEED_LIMIT);
        assert!(chosen.contains(&3), "outside post is included: {chosen:?}");
        assert!(chosen.windows(2).all(|w| w[0] < w[1]), "oldest to newest");
    }

    #[test]
    fn feed_skips_own_posts_and_handles_empty() {
        let agents = vec![feed_agent(0, 50.0, vec![]), feed_agent(1, 50.0, vec![])];
        assert!(select_feed(&[], &agents, 0).is_empty());
        let own = vec![feed_post(1, 0, 3)];
        assert!(select_feed(&own, &agents, 0).is_empty());
    }

    #[test]
    fn prompt_carries_the_action_schema_without_template_placeholders() {
        let scenario: Scenario = serde_json::from_str(
            r#"{
              "title": "Prompt test",
              "seed_text": "Tiny test.",
              "question": "Which way?",
              "options": ["Low", "High"],
              "rounds": 1,
              "agents": [{ "name": "A", "stance": 50, "activity": 1.0 }]
            }"#,
        )
        .unwrap();
        let agents = vec![feed_agent(0, 50.0, vec![]), feed_agent(1, 60.0, vec![])];
        // Empty feed: only ignore/post, and target must be null.
        let request = build_prompt(&scenario, &agents, 0, &[], 1, 1);
        let schema: serde_json::Value =
            serde_json::from_str(request.json_schema.as_deref().unwrap()).unwrap();
        assert_eq!(
            schema["properties"]["action"]["enum"],
            serde_json::json!(["ignore", "post"])
        );
        assert_eq!(schema["properties"]["target"]["type"], "null");
        assert_eq!(schema["required"].as_array().unwrap().len(), 5);
        assert_eq!(schema["additionalProperties"], false);

        assert!(!request.prompt.contains("field order"));
        assert!(request
            .prompt
            .contains("Keys in order: action, target, delta, why, text."));
        assert!(
            !request.prompt.contains("max 15 words") && !request.prompt.contains("max 12 words"),
            "placeholder values must not be in the prompt: {}",
            request.prompt
        );
        assert!(
            !request.prompt.contains("a short reason")
                && !request.prompt.contains("a short message"),
            "descriptive placeholders get echoed by tiny models: {}",
            request.prompt
        );
        assert!(
            !request.prompt.contains("\"action\":\"...\""),
            "no JSON template to echo"
        );

        // Non-empty feed: target can be a shown feed id or null.
        let post = feed_post(7, 1, 0);
        let request = build_prompt(&scenario, &agents, 0, &[&post], 2, 2);
        let schema: serde_json::Value =
            serde_json::from_str(request.json_schema.as_deref().unwrap()).unwrap();
        assert_eq!(
            schema["properties"]["action"]["enum"],
            serde_json::json!(["ignore", "like", "repost", "reply", "post"])
        );
        assert_eq!(
            schema["properties"]["target"]["anyOf"][0]["enum"],
            serde_json::json!([7])
        );
        assert_eq!(schema["properties"]["target"]["anyOf"][1]["type"], "null");
    }

    #[test]
    fn truncate_keeps_utf8() {
        assert_eq!(truncate_chars("abcdef", 3), "abc…");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(truncate_chars("héllo wörld", 5), "héllo…");
    }
}
