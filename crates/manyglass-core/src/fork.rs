//! Counterfactual fork: inject one event into a replay and compare timelines.
//!
//! A fork re-runs the same scenario with the same seed. At the start of round
//! `K` (before any agent acts) one external event is added to the feed as a
//! synthetic post. Rounds before `K` replay the baseline exactly. Later rounds
//! differ because agents read and react to the event (plus normal model sampling
//! noise).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::types::RunResult;

fn default_source() -> String {
    "Breaking event".to_string()
}

/// One external event injected into a replayed run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Intervention {
    /// Round (1-based) at which the event appears, before agent turns.
    pub round: u32,
    /// Event text shown to agents.
    pub text: String,
    /// Source name shown as the author.
    #[serde(default = "default_source")]
    pub source: String,
}

impl Intervention {
    /// Create an intervention with the default source name.
    pub fn new(round: u32, text: impl Into<String>) -> Self {
        Self {
            round,
            text: text.into(),
            source: default_source(),
        }
    }

    /// Set the source name.
    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = source.into();
        self
    }
}

/// Pairwise comparison at one round of the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForkRound {
    /// Round number, starting at 0.
    pub round: u32,
    /// Mean view in the baseline run.
    pub baseline_mean: f32,
    /// Mean view in the forked run.
    pub fork_mean: f32,
    /// Fork minus baseline.
    pub diff: f32,
}

/// One agent's final view in both runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentShift {
    /// Agent name.
    pub name: String,
    /// Agent group.
    pub group: String,
    /// Final view in the baseline.
    pub baseline_end: f32,
    /// Final view in the fork.
    pub fork_end: f32,
    /// Fork minus baseline.
    pub diff: f32,
}

/// Comparison of a baseline run and a forked run of the same scenario and seed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForkComparison {
    /// Scenario title.
    pub title: String,
    /// Injected event text.
    pub event: String,
    /// Event source name.
    pub source: String,
    /// Round the event was injected.
    pub injected_round: u32,
    /// Baseline outcome option.
    pub baseline_outcome: Option<String>,
    /// Fork outcome option.
    pub fork_outcome: Option<String>,
    /// True when the outcome option changed.
    pub outcome_changed: bool,
    /// Fork minus baseline final mean view.
    pub final_diff: f32,
    /// Largest absolute mean-view gap between the two runs.
    pub max_abs_diff: f32,
    /// Round where the largest gap happened.
    pub max_abs_diff_round: u32,
    /// Round-by-round comparison.
    pub timeline: Vec<ForkRound>,
    /// Agent shifts, sorted by largest absolute change first.
    pub agents: Vec<AgentShift>,
}

/// Compare a baseline run with a forked run (same scenario, same seed).
pub fn compare_fork(baseline: &RunResult, forked: &RunResult) -> Result<ForkComparison> {
    let intervention = forked
        .interventions
        .first()
        .ok_or_else(|| Error::Invalid("fork run has no injected event".into()))?;

    let rounds = baseline.timeline.len().min(forked.timeline.len());
    let mut timeline = Vec::with_capacity(rounds);
    let mut max_abs_diff = 0.0_f32;
    let mut max_abs_diff_round = 0;
    for i in 0..rounds {
        let base = &baseline.timeline[i];
        let fork = &forked.timeline[i];
        let diff = fork.mean_stance - base.mean_stance;
        if diff.abs() > max_abs_diff {
            max_abs_diff = diff.abs();
            max_abs_diff_round = base.round;
        }
        timeline.push(ForkRound {
            round: base.round,
            baseline_mean: base.mean_stance,
            fork_mean: fork.mean_stance,
            diff,
        });
    }

    let mut agents: Vec<AgentShift> = baseline
        .agents
        .iter()
        .zip(forked.agents.iter())
        .map(|(base, fork)| AgentShift {
            name: fork.name.clone(),
            group: fork.group.clone(),
            baseline_end: base.stance_end,
            fork_end: fork.stance_end,
            diff: fork.stance_end - base.stance_end,
        })
        .collect();
    agents.sort_by(|a, b| {
        b.diff
            .abs()
            .partial_cmp(&a.diff.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(ForkComparison {
        title: baseline.title.clone(),
        event: intervention.text.clone(),
        source: intervention.source.clone(),
        injected_round: intervention.round,
        baseline_outcome: baseline.outcome.clone(),
        fork_outcome: forked.outcome.clone(),
        outcome_changed: baseline.outcome_index != forked.outcome_index,
        final_diff: forked.final_mean_stance - baseline.final_mean_stance,
        max_abs_diff,
        max_abs_diff_round,
        timeline,
        agents,
    })
}

/// Render a fork comparison as Markdown.
pub fn render_fork_markdown(comparison: &ForkComparison) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Fork: {}\n\n", comparison.title));
    out.push_str(&format!(
        "- Event injected at round {} from **{}**: \"{}\"\n",
        comparison.injected_round, comparison.source, comparison.event
    ));
    let base = comparison
        .baseline_outcome
        .as_deref()
        .unwrap_or("(no match)");
    let fork = comparison.fork_outcome.as_deref().unwrap_or("(no match)");
    let change = if comparison.outcome_changed {
        "changed"
    } else {
        "same"
    };
    out.push_str(&format!(
        "- Outcome: baseline **{}** to fork **{}** ({})\n",
        base, fork, change
    ));
    out.push_str(&format!(
        "- Final mean view: baseline {:.1} to fork {:.1} ({:+.1})\n",
        comparison
            .timeline
            .last()
            .map(|r| r.baseline_mean)
            .unwrap_or(0.0),
        comparison
            .timeline
            .last()
            .map(|r| r.fork_mean)
            .unwrap_or(0.0),
        comparison.final_diff
    ));
    out.push_str(&format!(
        "- Largest gap: {:.1} points at round {}\n\n",
        comparison.max_abs_diff, comparison.max_abs_diff_round
    ));

    out.push_str("## Timeline\n\n| Round | Baseline | Fork | Diff |\n|---:|---:|---:|---:|\n");
    for row in &comparison.timeline {
        out.push_str(&format!(
            "| {} | {:.1} | {:.1} | {:+.1} |\n",
            row.round, row.baseline_mean, row.fork_mean, row.diff
        ));
    }

    out.push_str("\n## Agents that moved most\n\n| Agent | Group | Baseline | Fork | Diff |\n|---|---|---:|---:|---:|\n");
    for agent in comparison.agents.iter().take(6) {
        out.push_str(&format!(
            "| {} | {} | {:.1} | {:.1} | {:+.1} |\n",
            agent.name, agent.group, agent.baseline_end, agent.fork_end, agent.diff
        ));
    }

    out.push_str("\n## Notes\n\n");
    out.push_str("- Same scenario and seed. Rounds before the injection match by construction.\n");
    out.push_str(
        "- After the injection, the gap comes from the event plus normal model sampling noise.\n",
    );
    out.push_str(
        "- One baseline/fork pair is one sample. Repeat with more seeds before trusting a shift.\n",
    );
    out
}
