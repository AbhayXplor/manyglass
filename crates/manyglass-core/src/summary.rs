//! Multi-seed aggregation: outcome shares and spread across runs.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::types::RunResult;

/// Outcome share for one option across many seeds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeShare {
    /// Option index in the scenario.
    pub index: usize,
    /// Option text.
    pub option: String,
    /// Number of runs that ended in this bucket.
    pub count: usize,
    /// Share of runs, from 0 to 1.
    pub share: f32,
}

/// One seed's result in a multi-run summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeedOutcome {
    /// Seed used.
    pub seed: u64,
    /// Final mean view.
    pub mean_stance: f32,
    /// Outcome option index, if any.
    pub outcome_index: Option<usize>,
    /// Outcome option text, if any.
    pub outcome: Option<String>,
}

/// Aggregate view across many runs of the same scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiRunSummary {
    /// Scenario title.
    pub title: String,
    /// The question.
    pub question: String,
    /// Model backend name.
    pub model: String,
    /// Number of runs.
    pub runs: usize,
    /// Rounds per run.
    pub rounds: u32,
    /// Outcome options from the scenario.
    pub options: Vec<String>,
    /// Outcome shares, in option order.
    pub outcomes: Vec<OutcomeShare>,
    /// Mean of the final mean views.
    pub mean_stance_mean: f32,
    /// Population standard deviation of the final mean views.
    pub mean_stance_sd: f32,
    /// Lowest final mean view.
    pub mean_stance_min: f32,
    /// Highest final mean view.
    pub mean_stance_max: f32,
    /// Result per seed, in run order.
    pub per_run: Vec<SeedOutcome>,
}

/// Combine finished runs of one scenario into shares and spread.
///
/// Brackets follow the first run's option list. Shares are simple counts over
/// runs: one run is one sample, not a probability estimate for the real world.
pub fn summarize(results: &[RunResult]) -> Result<MultiRunSummary> {
    let first = results
        .first()
        .ok_or_else(|| Error::Invalid("need at least one run to summarize".into()))?;
    let runs = results.len();
    let options = first.options.clone();

    let mut counts = vec![0usize; options.len()];
    for result in results {
        if let Some(index) = result.outcome_index {
            if index < counts.len() {
                counts[index] += 1;
            }
        }
    }

    let means: Vec<f32> = results.iter().map(|r| r.final_mean_stance).collect();
    let mean = means.iter().sum::<f32>() / runs as f32;
    let variance = means.iter().map(|m| (m - mean) * (m - mean)).sum::<f32>() / runs as f32;
    let sd = variance.sqrt();
    let min = means.iter().cloned().fold(f32::INFINITY, f32::min);
    let max = means.iter().cloned().fold(f32::NEG_INFINITY, f32::max);

    let outcomes = options
        .iter()
        .enumerate()
        .map(|(index, option)| OutcomeShare {
            index,
            option: option.clone(),
            count: counts[index],
            share: counts[index] as f32 / runs as f32,
        })
        .collect();

    let per_run = results
        .iter()
        .map(|r| SeedOutcome {
            seed: r.seed,
            mean_stance: r.final_mean_stance,
            outcome_index: r.outcome_index,
            outcome: r.outcome.clone(),
        })
        .collect();

    Ok(MultiRunSummary {
        title: first.title.clone(),
        question: first.question.clone(),
        model: first.model.clone(),
        runs,
        rounds: first.rounds,
        options,
        outcomes,
        mean_stance_mean: mean,
        mean_stance_sd: sd,
        mean_stance_min: min,
        mean_stance_max: max,
        per_run,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(seed: u64, mean: f32, outcome: Option<usize>, options: &[&str]) -> RunResult {
        RunResult {
            title: "T".into(),
            question: "Q?".into(),
            seed,
            rounds: 4,
            model: "test".into(),
            final_mean_stance: mean,
            outcome_index: outcome,
            outcome: outcome.map(|i| options[i].to_string()),
            options: options.iter().map(|s| s.to_string()).collect(),
            timeline: vec![],
            groups: vec![],
            swing_groups: vec![],
            agents: vec![],
            posts: vec![],
            actions: vec![],
        }
    }

    #[test]
    fn shares_and_spread_match_the_runs() {
        let options = ["No", "Maybe", "Yes"];
        let results = vec![
            run(1, 20.0, Some(0), &options),
            run(2, 55.0, Some(1), &options),
            run(3, 58.0, Some(1), &options),
            run(4, 80.0, Some(2), &options),
        ];
        let summary = summarize(&results).unwrap();
        assert_eq!(summary.runs, 4);
        assert_eq!(
            summary.outcomes.iter().map(|o| o.count).collect::<Vec<_>>(),
            vec![1, 2, 1]
        );
        assert_eq!(
            summary.outcomes.iter().map(|o| o.share).collect::<Vec<_>>(),
            vec![0.25, 0.5, 0.25]
        );
        assert!((summary.outcomes.iter().map(|o| o.share).sum::<f32>() - 1.0).abs() < 0.0001);
        assert!((summary.mean_stance_mean - 53.25).abs() < 0.001);
        // Population sd of [20, 55, 58, 80]: mean 53.25, variance 461.6875, sd 21.487
        assert!(
            (summary.mean_stance_sd - 21.487).abs() < 0.01,
            "{}",
            summary.mean_stance_sd
        );
        assert_eq!(summary.mean_stance_min, 20.0);
        assert_eq!(summary.mean_stance_max, 80.0);
        assert_eq!(summary.per_run.len(), 4);
        assert_eq!(summary.per_run[2].seed, 3);
        assert_eq!(summary.per_run[0].outcome.as_deref(), Some("No"));
    }

    #[test]
    fn single_run_is_all_in() {
        let results = vec![run(9, 70.0, Some(1), &["No", "Yes"])];
        let summary = summarize(&results).unwrap();
        assert_eq!(summary.outcomes[0].share, 0.0);
        assert_eq!(summary.outcomes[1].share, 1.0);
        assert_eq!(summary.mean_stance_sd, 0.0);
    }

    #[test]
    fn empty_results_are_rejected() {
        assert!(summarize(&[]).is_err());
    }
}
