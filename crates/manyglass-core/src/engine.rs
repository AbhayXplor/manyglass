//! The deterministic round loop.

use crate::error::{Error, Result};
use crate::fork::Intervention;
use crate::inference::Model;
use crate::prompt::{build_prompt, parse_action, select_feed};
use crate::rng::Rng;
use crate::scenario::Scenario;
use crate::types::{
    ActionKind, ActionRecord, Agent, AgentFinal, GroupStat, Post, PostKind, ProgressEvent,
    RoundSnapshot, RunResult,
};

fn mean_stance(agents: &[Agent]) -> f32 {
    if agents.is_empty() {
        return 0.0;
    }
    let sum: f32 = agents.iter().map(|a| a.stance).sum();
    sum / agents.len() as f32
}

fn group_stats(agents: &[Agent]) -> Vec<GroupStat> {
    let mut names: Vec<String> = Vec::new();
    for agent in agents {
        if !names.contains(&agent.group) {
            names.push(agent.group.clone());
        }
    }
    names.sort();
    names
        .into_iter()
        .map(|group| {
            let members: Vec<&Agent> = agents.iter().filter(|a| a.group == group).collect();
            let mean = members.iter().map(|a| a.stance).sum::<f32>() / members.len() as f32;
            GroupStat {
                group,
                count: members.len(),
                mean_stance: mean,
            }
        })
        .collect()
}

/// Outcome bucket for a mean view, on an ordered option list.
pub fn outcome_index(mean: f32, options: usize) -> Option<usize> {
    if options == 0 {
        return None;
    }
    let idx = ((mean.clamp(0.0, 100.0) / 100.0) * options as f32).floor() as usize;
    Some(idx.min(options - 1))
}

/// How strongly engagement pulls an agent toward the author's view (0..1).
pub const SOCIAL_PULL: f32 = 0.25;
/// Confidence width in view points. Larger values let distant views persuade.
pub const CONFIDENCE_SIGMA: f32 = 30.0;
/// Reach keeps this share of its value each round, so influence tracks recent attention.
pub const REACH_DECAY: f32 = 0.8;
/// Share of the model's chosen view change that is applied per action.
///
/// Small models often pick the full -15..+15 range on a single like or post.
/// Halving keeps one turn to at most -7.5..+7.5 and limits herding.
pub const MODEL_DELTA_SCALE: f32 = 0.5;

/// Pull toward the author's view from one engagement action.
///
/// A like pulls half as much as a reply or repost. Pull scales with the author's
/// influence and falls off with the squared view difference, so agents are
/// mostly moved by people whose views are not too far from their own
/// (bounded confidence). A post (no target author) gives no pull.
pub fn social_pull(
    kind: &str,
    reader_stance: f32,
    author_stance: f32,
    author_influence: f32,
) -> f32 {
    let weight = match kind {
        "like" => 0.5,
        "reply" | "repost" => 1.0,
        _ => return 0.0,
    };
    let diff = author_stance - reader_stance;
    let confidence = (-(diff * diff) / (2.0 * CONFIDENCE_SIGMA * CONFIDENCE_SIGMA)).exp();
    SOCIAL_PULL * weight * (author_influence / 100.0).clamp(0.0, 1.0) * confidence * diff
}

fn snapshot(round: u32, agents: &[Agent], posts: usize, actions: usize) -> RoundSnapshot {
    RoundSnapshot {
        round,
        mean_stance: mean_stance(agents),
        posts,
        actions,
        groups: group_stats(agents),
    }
}

/// Placeholder strings from the JSON template that weak models copy back.
/// They are not real content and must never become posts or reasons.
fn is_template_echo(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "max 15 words"
            | "max 12 words"
            | "max 22 words"
            | "a short reason"
            | "a short message"
            | "short reason"
            | "short message"
            | "your reason"
            | "your message"
    )
}

fn text_or_fallback(text: &str, why: &str) -> String {
    let trimmed = text.trim();
    if !trimmed.is_empty() && !is_template_echo(trimmed) {
        trimmed.to_string()
    } else if !why.trim().is_empty() && !is_template_echo(why) {
        why.trim().to_string()
    } else {
        "(no text)".to_string()
    }
}

/// Run one simulation of a scenario.
///
/// The run is deterministic: the same scenario, seed, rounds, and model outputs
/// always give the same result.
pub fn simulate(
    scenario: &Scenario,
    seed: u64,
    rounds_override: Option<u32>,
    model: &dyn Model,
) -> Result<RunResult> {
    let mut noop = |_event: ProgressEvent| {};
    simulate_with_interventions(scenario, seed, rounds_override, model, &[], &mut noop)
}

/// Run one simulation and report progress after every round.
pub fn simulate_with_progress(
    scenario: &Scenario,
    seed: u64,
    rounds_override: Option<u32>,
    model: &dyn Model,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<RunResult> {
    simulate_with_interventions(scenario, seed, rounds_override, model, &[], on_progress)
}

/// Run one simulation with external events injected at chosen rounds.
///
/// Each intervention adds a synthetic feed post at the start of its round,
/// before any agent acts. The run is deterministic for a given seed and model.
pub fn simulate_with_interventions(
    scenario: &Scenario,
    seed: u64,
    rounds_override: Option<u32>,
    model: &dyn Model,
    interventions: &[Intervention],
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<RunResult> {
    scenario.validate()?;
    let rounds = scenario.effective_rounds(rounds_override);
    if rounds == 0 {
        return Err(Error::Invalid("rounds must be at least 1".into()));
    }
    if rounds > 200 {
        return Err(Error::Invalid("rounds must be 200 or fewer".into()));
    }
    for intervention in interventions {
        if intervention.text.trim().is_empty() {
            return Err(Error::Invalid("intervention event text is empty".into()));
        }
        if intervention.round == 0 || intervention.round > rounds {
            return Err(Error::Invalid(format!(
                "intervention round {} is outside 1..={rounds}",
                intervention.round
            )));
        }
    }

    let mut rng = Rng::new(seed);

    let mut agents: Vec<Agent> = scenario
        .agents
        .iter()
        .enumerate()
        .map(|(i, s)| Agent {
            id: i,
            name: s.name.trim().to_string(),
            group: if s.group.trim().is_empty() {
                "general".to_string()
            } else {
                s.group.trim().to_string()
            },
            bio: s.bio.trim().to_string(),
            stance: s.stance,
            initial_stance: s.stance,
            influence: s.influence,
            activity: s.activity,
            follows: s.follows.clone(),
        })
        .collect();

    let mut posts: Vec<Post> = Vec::new();
    let mut actions: Vec<ActionRecord> = Vec::new();
    let mut reach: Vec<f32> = vec![0.0; agents.len()];
    let mut next_post_id: u64 = 1;
    let mut timeline = vec![snapshot(0, &agents, 0, 0)];

    for round in 1..=rounds {
        let mut order: Vec<usize> = (0..agents.len()).collect();
        rng.shuffle(&mut order);

        let mut round_actions = 0usize;
        for event in interventions.iter().filter(|e| e.round == round) {
            posts.push(Post {
                id: next_post_id,
                round,
                agent: 0,
                kind: PostKind::Post,
                parent: None,
                text: event.text.trim().to_string(),
                likes: 0,
                source: Some(event.source.clone()),
            });
            next_post_id += 1;
        }
        for agent_idx in order {
            if rng.next_f64() >= agents[agent_idx].activity as f64 {
                continue;
            }

            let feed_indices = select_feed(&posts, &agents, agent_idx);
            let feed: Vec<&Post> = feed_indices.iter().map(|&i| &posts[i]).collect();
            // Small models often choose like/reply/repost but leave target as
            // null. In that case they react to the newest item in their feed.
            // An explicit but unknown target id is still treated as a miss.
            let fallback_target = feed.last().map(|p| p.id);
            let request = build_prompt(scenario, &agents, agent_idx, &feed, round, rounds);
            let response = model.complete(&request)?;
            let raw = parse_action(&response.text);

            let mut record = ActionRecord {
                seq: actions.len() as u64 + 1,
                round,
                agent: agent_idx,
                kind: "ignore".to_string(),
                target: raw.target,
                text: raw.text.trim().to_string(),
                delta: 0.0,
                why: raw.why.trim().to_string(),
            };
            // Author of the post this agent engaged with, for the social pull.
            let mut target_author: Option<usize> = None;

            // On an empty feed there is nothing to like, reply to, or repost.
            // If a model picks one of those anyway and gives real text, treat it
            // as a new post so the discussion can start. This avoids a dead
            // feed where round after round nobody can engage with anything.
            let action = if feed.is_empty()
                && matches!(
                    raw.action,
                    ActionKind::Like | ActionKind::Reply | ActionKind::Repost
                )
                && !raw.text.trim().is_empty()
                && !is_template_echo(&raw.text)
            {
                ActionKind::Post
            } else {
                raw.action
            };

            match action {
                ActionKind::Post => {
                    let text = text_or_fallback(&raw.text, &raw.why);
                    posts.push(Post {
                        id: next_post_id,
                        round,
                        agent: agent_idx,
                        kind: PostKind::Post,
                        parent: None,
                        text,
                        likes: 0,
                        source: None,
                    });
                    next_post_id += 1;
                    record.kind = "post".to_string();
                }
                ActionKind::Like => {
                    let target_id = raw.target.or(fallback_target);
                    let target_post = target_id.and_then(|t| posts.iter_mut().find(|p| p.id == t));
                    match target_post {
                        Some(post) => {
                            post.likes += 1;
                            let author = post.source.is_none().then_some(post.agent);
                            record.kind = "like".to_string();
                            record.target = Some(post.id);
                            if let Some(author) = author {
                                reach[author] += 1.0;
                                target_author = Some(author);
                            }
                        }
                        None => {
                            record.kind = "ignore".to_string();
                            record.why = "missing target".to_string();
                        }
                    }
                }
                ActionKind::Reply => {
                    let target = raw.target.or(fallback_target).and_then(|t| {
                        posts
                            .iter()
                            .find(|p| p.id == t)
                            .map(|p| (p.id, p.source.is_none().then_some(p.agent)))
                    });
                    match target {
                        Some((parent_id, author)) => {
                            if let Some(author) = author {
                                reach[author] += 2.0;
                                target_author = Some(author);
                            }
                            let text = text_or_fallback(&raw.text, &raw.why);
                            posts.push(Post {
                                id: next_post_id,
                                round,
                                agent: agent_idx,
                                kind: PostKind::Reply,
                                parent: Some(parent_id),
                                text,
                                likes: 0,
                                source: None,
                            });
                            next_post_id += 1;
                            record.kind = "reply".to_string();
                            record.target = Some(parent_id);
                        }
                        None => {
                            record.kind = "ignore".to_string();
                            record.why = "missing target".to_string();
                        }
                    }
                }
                ActionKind::Repost => {
                    let target = raw.target.or(fallback_target).and_then(|t| {
                        posts
                            .iter()
                            .find(|p| p.id == t)
                            .map(|p| (p.id, p.source.is_none().then_some(p.agent), p.text.clone()))
                    });
                    match target {
                        Some((parent_id, author, original)) => {
                            if let Some(author) = author {
                                reach[author] += 2.0;
                                target_author = Some(author);
                            }
                            let text = if raw.text.trim().is_empty() {
                                format!("RT: {}", crate::prompt::truncate_chars(&original, 100))
                            } else {
                                raw.text.trim().to_string()
                            };
                            posts.push(Post {
                                id: next_post_id,
                                round,
                                agent: agent_idx,
                                kind: PostKind::Repost,
                                parent: Some(parent_id),
                                text,
                                likes: 0,
                                source: None,
                            });
                            next_post_id += 1;
                            record.kind = "repost".to_string();
                            record.target = Some(parent_id);
                        }
                        None => {
                            record.kind = "ignore".to_string();
                            record.why = "missing target".to_string();
                        }
                    }
                }
                ActionKind::Ignore => {
                    record.kind = "ignore".to_string();
                }
            }

            let applied_delta = if record.kind == "ignore" {
                0.0
            } else {
                let model_delta = raw.delta.clamp(-15.0, 15.0) * MODEL_DELTA_SCALE;
                let pull = match target_author {
                    Some(author) if author != agent_idx => social_pull(
                        &record.kind,
                        agents[agent_idx].stance,
                        agents[author].stance,
                        agents[author].influence,
                    ),
                    _ => 0.0,
                };
                model_delta + pull
            };
            agents[agent_idx].stance = (agents[agent_idx].stance + applied_delta).clamp(0.0, 100.0);
            record.delta = applied_delta;

            actions.push(record);
            round_actions += 1;
        }

        for (i, agent) in agents.iter_mut().enumerate() {
            let base = scenario.agents[i].influence;
            reach[i] *= REACH_DECAY;
            agent.influence = (base + 4.0 * reach[i].sqrt()).clamp(0.0, 100.0);
        }

        timeline.push(snapshot(round, &agents, posts.len(), round_actions));
        on_progress(ProgressEvent {
            round,
            total_rounds: rounds,
            actions: round_actions,
            posts: posts.len(),
            mean_stance: agents.iter().map(|a| a.stance).sum::<f32>() / agents.len() as f32,
        });
    }

    let final_mean = mean_stance(&agents);
    let outcome_idx = outcome_index(final_mean, scenario.options.len());
    let outcome = outcome_idx.and_then(|i| scenario.options.get(i).cloned());
    let groups = group_stats(&agents);

    let start_groups = &timeline[0].groups;
    let mut swing_groups: Vec<(f32, GroupStat)> = groups
        .iter()
        .map(|g| {
            let start = start_groups
                .iter()
                .find(|s| s.group == g.group)
                .map(|s| s.mean_stance)
                .unwrap_or(g.mean_stance);
            ((g.mean_stance - start).abs(), g.clone())
        })
        .collect();
    swing_groups.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let swing_groups: Vec<GroupStat> = swing_groups.into_iter().map(|(_, g)| g).collect();

    let agents_final: Vec<AgentFinal> = agents
        .iter()
        .map(|a| AgentFinal {
            name: a.name.clone(),
            group: a.group.clone(),
            stance_start: a.initial_stance,
            stance_end: a.stance,
            influence: a.influence,
        })
        .collect();

    Ok(RunResult {
        title: scenario.title.clone(),
        question: scenario.question.clone(),
        seed,
        rounds,
        model: model.name().to_string(),
        final_mean_stance: final_mean,
        outcome_index: outcome_idx,
        outcome,
        options: scenario.options.clone(),
        timeline,
        groups,
        swing_groups,
        agents: agents_final,
        posts,
        actions,
        interventions: interventions.to_vec(),
    })
}
