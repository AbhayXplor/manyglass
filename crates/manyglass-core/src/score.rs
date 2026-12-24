//! Scoring: compare crowd runs with a single big agent and a base rate on
//! dated events that already happened.
//!
//! The crowd forecast for one event comes from the final mean view of each
//! run, mapped onto the ordered option anchors (0 = first option, 100 = last
//! option). This gives a graded probability even with one seed, instead of a
//! 0/100 outcome share that cannot be scored for calibration. The single big
//! agent gets one plain prompt per event and returns probabilities as JSON.
//! The base rate is a fixed pre-event reference (given in the event set) or
//! uniform.
//!
//! Metrics: multiclass Brier score (sum over options of `(p - y)^2`, lower is
//! better), log loss with a 0.001 floor, top-choice accuracy, pooled
//! reliability bins with expected calibration error (ECE), and Brier skill
//! score against the base rate (`1 - Brier / Brier_base`).

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::{simulate, simulate_with_interventions};
use crate::error::{Error, Result};
use crate::fork::Intervention;
use crate::inference::{CompletionRequest, CompletionResponse, Model};
use crate::prompt::truncate_chars;
use crate::scenario::Scenario;

/// Floor applied to the probability of the true outcome in log loss.
pub const LOG_FLOOR: f32 = 0.001;

/// Convert a mean view (0 to 100) into a probability per option.
///
/// Options are placed at evenly spaced anchors from 0 (first option) to 100
/// (last option). The view is split linearly between the two nearest anchors.
/// For two options this is just `p_last = mean / 100`. A single option always
/// gets probability 1. Views outside 0..100 are clamped.
pub fn stance_probs(mean_stance: f32, options: usize) -> Vec<f32> {
    if options == 0 {
        return Vec::new();
    }
    if options == 1 {
        return vec![1.0];
    }
    let mean = mean_stance.clamp(0.0, 100.0) / 100.0;
    let step = 1.0 / (options - 1) as f32;
    let scaled = mean / step;
    let low = (scaled.floor() as usize).min(options - 2);
    let frac = (scaled - low as f32).clamp(0.0, 1.0);
    let mut probs = vec![0.0_f32; options];
    probs[low] = 1.0 - frac;
    probs[low + 1] = frac;
    probs
}
/// Number of equal-width reliability bins for calibration.
pub const CALIBRATION_BINS: usize = 5;

/// How the crowd side computes probabilities in scoring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrowdMode {
    /// Run the multi-round feed simulation and map each run's final mean view
    /// onto the option anchors.
    #[default]
    Simulation,
    /// Ask every agent once for a probability forecast, without a feed, and
    /// pool the valid answers with a clipped log-odds mean. For two options
    /// each agent gives one number from 0 to 100 for the first option; for
    /// three or more options each agent gives a probability list.
    Poll,
}

const BIG_AGENT_SYSTEM: &str = "You are a careful, honest forecaster. You give probability estimates for real-world questions. Reply only with JSON.";
const POLL_SYSTEM: &str = "You are a careful, honest forecaster. You give probability estimates for real-world questions. Reply only with JSON.";
/// Probability floor and ceiling for log-odds pooling, to avoid infinities.
const POOL_CLIP: f32 = 0.02;

/// One dated event with a known outcome and a scenario written before it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventCase {
    /// Short id, for example `brexit-2016`.
    pub id: String,
    /// Date of the event (ISO date string).
    pub date: String,
    /// The outcome that happened. Must be one of the scenario options.
    pub outcome: String,
    /// Optional pre-event reference shares, one per option.
    #[serde(default)]
    pub base_rates: Option<Vec<f32>>,
    /// Where the base rates come from.
    #[serde(default)]
    pub base_rate_note: String,
    /// Scenario describing what was known before the outcome.
    pub scenario: Scenario,
    /// Optional counterfactual fork test for Track B reaction cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<ForkCase>,
    /// Optional case category (for example product launch, pricing, PR crisis).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// Optional source URLs for the case and its outcome.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

/// Which way a counterfactual fork should move the crowd's view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForkDirection {
    /// The fork should move the mean view toward the first option (0).
    TowardFirst,
    /// The fork should move the mean view toward the last option (100).
    TowardSecond,
}

impl ForkDirection {
    /// +1 for toward the last option, -1 for toward the first option.
    pub fn sign(self) -> f32 {
        match self {
            ForkDirection::TowardFirst => -1.0,
            ForkDirection::TowardSecond => 1.0,
        }
    }

    /// Short label for reports.
    pub fn label(self) -> &'static str {
        match self {
            ForkDirection::TowardFirst => "toward first option",
            ForkDirection::TowardSecond => "toward last option",
        }
    }
}

fn default_fork_source() -> String {
    "Counterfactual announcement".to_string()
}

/// One counterfactual fork attached to an event for Track B fork scoring.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForkCase {
    /// 1-based round where the event is injected.
    pub round: u32,
    /// Event text shown to agents (keep it short; feeds show 120 characters).
    pub text: String,
    /// Source label shown as the author.
    #[serde(default = "default_fork_source")]
    pub source: String,
    /// Direction the crowd mean view should move after the injection.
    pub expected_direction: ForkDirection,
}

impl EventCase {
    /// Check the event before scoring.
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("id is required".into());
        }
        let options = &self.scenario.options;
        if options.is_empty() {
            return Err(format!("{}: options must not be empty", self.id));
        }
        if !options.iter().any(|o| o == &self.outcome) {
            return Err(format!(
                "{}: outcome {:?} is not one of the options {:?}",
                self.id, self.outcome, options
            ));
        }
        self.scenario.validate().map_err(|e| e.to_string())?;
        if let Some(fork) = &self.fork {
            if fork.round == 0 || fork.round > self.scenario.rounds {
                return Err(format!(
                    "{}: fork round {} is outside 1..={}",
                    self.id, fork.round, self.scenario.rounds
                ));
            }
            if fork.text.trim().is_empty() {
                return Err(format!("{}: fork text is empty", self.id));
            }
            if fork.source.trim().is_empty() {
                return Err(format!("{}: fork source is empty", self.id));
            }
        }
        if let Some(rates) = &self.base_rates {
            if rates.len() != options.len() {
                return Err(format!(
                    "{}: base_rates needs {} numbers (one per option)",
                    self.id,
                    options.len()
                ));
            }
            if rates.iter().any(|r| !r.is_finite() || *r < 0.0) || rates.iter().sum::<f32>() <= 0.0
            {
                return Err(format!(
                    "{}: base_rates must be non-negative and add up to more than 0",
                    self.id
                ));
            }
        }
        Ok(())
    }
}

/// A set of dated events to score against.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventSet {
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Notes about the set and its limits.
    #[serde(default)]
    pub notes: String,
    /// The events.
    pub events: Vec<EventCase>,
}

/// The bundled sample event set (`examples/events.json`), used by the web UI.
pub const EXAMPLE_EVENTS_JSON: &str = include_str!("../../../examples/events.json");

/// Parse and validate the bundled sample event set.
pub fn example_event_set() -> Result<EventSet> {
    let set: EventSet = serde_json::from_str(EXAMPLE_EVENTS_JSON)?;
    set.validate()?;
    Ok(set)
}

impl EventSet {
    /// Load an event set from a JSON file and validate it.
    pub fn from_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let set: Self = serde_json::from_str(&text)?;
        set.validate()?;
        Ok(set)
    }

    /// Validate every event.
    pub fn validate(&self) -> Result<()> {
        if self.events.is_empty() {
            return Err(Error::Invalid("the event set has no events".into()));
        }
        for (index, event) in self.events.iter().enumerate() {
            event.validate().map_err(|message| {
                if event.id.trim().is_empty() {
                    Error::Invalid(format!("event {}: {message}", index + 1))
                } else {
                    Error::Invalid(message)
                }
            })?;
        }
        Ok(())
    }
}

/// Multiclass Brier score: sum over options of `(p - y)^2`. Range 0 to 2.
pub fn brier_score(probs: &[f32], outcome_index: usize) -> f32 {
    probs
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let y = if k == outcome_index { 1.0 } else { 0.0 };
            (p - y) * (p - y)
        })
        .sum()
}

/// Negative log likelihood of the outcome, with a 0.001 floor.
pub fn log_loss(probs: &[f32], outcome_index: usize) -> f32 {
    let p = probs.get(outcome_index).copied().unwrap_or(0.0);
    -p.max(LOG_FLOOR).ln()
}

/// Index of the highest probability. Ties go to the first option.
pub fn top_choice(probs: &[f32]) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (index, &p) in probs.iter().enumerate() {
        if best.is_none_or(|(top, _)| p > top) {
            best = Some((p, index));
        }
    }
    best.map(|(_, index)| index)
}

/// Brier skill score against a reference: `1 - brier / base_brier`.
/// None when the base Brier score is zero.
pub fn brier_skill(model_brier: f32, base_brier: f32) -> Option<f32> {
    if base_brier <= 1e-9 {
        None
    } else {
        Some(1.0 - model_brier / base_brier)
    }
}

/// One reliability bin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationBin {
    /// Lower edge (inclusive).
    pub low: f32,
    /// Upper edge (exclusive, last bin inclusive).
    pub high: f32,
    /// Number of predictions in this bin.
    pub count: usize,
    /// Mean predicted probability, if any.
    pub mean_predicted: Option<f32>,
    /// Share of bins where the outcome happened, if any.
    pub observed: Option<f32>,
}

/// Pooled reliability bins and expected calibration error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    /// Equal-width bins.
    pub bins: Vec<CalibrationBin>,
    /// Expected calibration error: count-weighted mean gap between predicted
    /// and observed frequency.
    pub ece: f32,
    /// Number of (probability, happened) points.
    pub points: usize,
}

/// Pool `(probability, happened)` points into equal-width bins and compute ECE.
pub fn calibration(points: &[(f32, bool)]) -> Calibration {
    let bins_n = CALIBRATION_BINS;
    let mut counts = vec![0usize; bins_n];
    let mut sum_p = vec![0.0_f32; bins_n];
    let mut positives = vec![0usize; bins_n];
    for &(p, happened) in points {
        let p = p.clamp(0.0, 1.0);
        // Add a tiny epsilon so a value a hair below a bin edge (for example
        // 1.0 - 0.8 in f32) lands in the same bin as the exact edge value.
        let index = ((p * bins_n as f32 + 1e-4).floor() as usize).min(bins_n - 1);
        counts[index] += 1;
        sum_p[index] += p;
        if happened {
            positives[index] += 1;
        }
    }
    let total = points.len().max(1) as f32;
    let mut ece = 0.0;
    let mut bins = Vec::with_capacity(bins_n);
    for index in 0..bins_n {
        let low = index as f32 / bins_n as f32;
        let high = (index + 1) as f32 / bins_n as f32;
        if counts[index] == 0 {
            bins.push(CalibrationBin {
                low,
                high,
                count: 0,
                mean_predicted: None,
                observed: None,
            });
            continue;
        }
        let mean_predicted = sum_p[index] / counts[index] as f32;
        let observed = positives[index] as f32 / counts[index] as f32;
        ece += (counts[index] as f32 / total) * (mean_predicted - observed).abs();
        bins.push(CalibrationBin {
            low,
            high,
            count: counts[index],
            mean_predicted: Some(mean_predicted),
            observed: Some(observed),
        });
    }
    Calibration {
        bins,
        ece,
        points: points.len(),
    }
}

fn strip_code_fence(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let rest = rest.strip_prefix("json").unwrap_or(rest);
        let rest = rest.strip_prefix("JSON").unwrap_or(rest);
        return rest.trim().trim_end_matches("```").trim();
    }
    trimmed
}

fn numbers_from_value(value: &Value, expected: usize) -> Option<Vec<f32>> {
    let array: Vec<Value> = match value {
        Value::Array(items) => items.clone(),
        Value::Object(map) => {
            let found = [
                "probabilities",
                "probs",
                "probability",
                "dist",
                "distribution",
            ]
            .iter()
            .find_map(|key| map.get(*key).cloned())?;
            match found {
                Value::Array(items) => items,
                _ => return None,
            }
        }
        _ => return None,
    };
    if array.len() != expected {
        return None;
    }
    let probs: Vec<f32> = array
        .iter()
        .map(|item| match item {
            Value::Number(n) => n.as_f64().map(|v| v as f32),
            Value::String(s) => s.trim().parse::<f32>().ok(),
            _ => None,
        })
        .collect::<Option<Vec<f32>>>()?;
    sanitize_probs(probs)
}

fn sanitize_probs(probs: Vec<f32>) -> Option<Vec<f32>> {
    if probs.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let cleaned: Vec<f32> = probs.into_iter().map(|p| p.max(0.0)).collect();
    let sum: f32 = cleaned.iter().sum();
    if sum <= 0.0 {
        return None;
    }
    Some(cleaned.into_iter().map(|p| p / sum).collect())
}

/// Parse a probability list from model text. Accepts a plain array, an object
/// with a `probabilities` (or similar) key, optional code fences, or a JSON
/// value inside extra prose. Returns None if no valid list of `expected`
/// numbers is found. Values are clamped to 0 and normalized to sum to 1.
pub fn parse_probabilities(text: &str, expected: usize) -> Option<Vec<f32>> {
    if expected == 0 {
        return None;
    }
    let body = strip_code_fence(text);
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(probs) = numbers_from_value(&value, expected) {
            return Some(probs);
        }
    }
    // Try the first JSON object, then the first JSON array, in prose.
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let Some(start) = body.find(open) {
            if let Some(end) = body.rfind(close) {
                if end > start {
                    if let Ok(value) = serde_json::from_str::<Value>(&body[start..=end]) {
                        if let Some(probs) = numbers_from_value(&value, expected) {
                            return Some(probs);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Token and call counts for one model wrapper.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Number of completion calls.
    pub calls: u64,
    /// Characters sent (system + prompt).
    pub prompt_chars: u64,
    /// Characters received.
    pub completion_chars: u64,
    /// Wall time inside model calls, in milliseconds.
    pub elapsed_ms: u64,
    /// Rough prompt tokens (characters / 4, rounded up).
    pub approx_prompt_tokens: u64,
    /// Rough completion tokens (characters / 4, rounded up).
    pub approx_completion_tokens: u64,
}

impl Usage {
    fn tokens(chars: u64) -> u64 {
        chars.div_ceil(4)
    }

    /// Add two usage records.
    pub fn add(&mut self, other: &Usage) {
        self.calls += other.calls;
        self.prompt_chars += other.prompt_chars;
        self.completion_chars += other.completion_chars;
        self.elapsed_ms += other.elapsed_ms;
        self.approx_prompt_tokens += other.approx_prompt_tokens;
        self.approx_completion_tokens += other.approx_completion_tokens;
    }

    fn since(before: &Usage, after: &Usage) -> Usage {
        Usage {
            calls: after.calls.saturating_sub(before.calls),
            prompt_chars: after.prompt_chars.saturating_sub(before.prompt_chars),
            completion_chars: after
                .completion_chars
                .saturating_sub(before.completion_chars),
            elapsed_ms: after.elapsed_ms.saturating_sub(before.elapsed_ms),
            approx_prompt_tokens: after
                .approx_prompt_tokens
                .saturating_sub(before.approx_prompt_tokens),
            approx_completion_tokens: after
                .approx_completion_tokens
                .saturating_sub(before.approx_completion_tokens),
        }
    }

    /// Elapsed time in seconds.
    pub fn seconds(&self) -> f32 {
        self.elapsed_ms as f32 / 1000.0
    }

    /// Estimated cost in USD for the given prices (USD per 1M tokens).
    /// None when no price is given.
    pub fn cost_usd(&self, price_in: Option<f32>, price_out: Option<f32>) -> Option<f32> {
        if price_in.is_none() && price_out.is_none() {
            return None;
        }
        let input = self.approx_prompt_tokens as f32 / 1_000_000.0 * price_in.unwrap_or(0.0);
        let output = self.approx_completion_tokens as f32 / 1_000_000.0 * price_out.unwrap_or(0.0);
        Some(input + output)
    }
}

/// Model wrapper that counts calls, characters, approximate tokens, and time.
pub struct CountingModel<M> {
    inner: M,
    calls: AtomicU64,
    prompt_chars: AtomicU64,
    completion_chars: AtomicU64,
    elapsed_ms: AtomicU64,
}

impl<M: Model> CountingModel<M> {
    /// Wrap a model.
    pub fn new(inner: M) -> Self {
        Self {
            inner,
            calls: AtomicU64::new(0),
            prompt_chars: AtomicU64::new(0),
            completion_chars: AtomicU64::new(0),
            elapsed_ms: AtomicU64::new(0),
        }
    }

    /// Usage so far.
    pub fn usage(&self) -> Usage {
        let prompt_chars = self.prompt_chars.load(Ordering::Relaxed);
        let completion_chars = self.completion_chars.load(Ordering::Relaxed);
        Usage {
            calls: self.calls.load(Ordering::Relaxed),
            prompt_chars,
            completion_chars,
            elapsed_ms: self.elapsed_ms.load(Ordering::Relaxed),
            approx_prompt_tokens: Usage::tokens(prompt_chars),
            approx_completion_tokens: Usage::tokens(completion_chars),
        }
    }
}

impl<M: Model> Model for CountingModel<M> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let started = Instant::now();
        let result = self.inner.complete(request);
        self.elapsed_ms
            .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
        self.calls.fetch_add(1, Ordering::Relaxed);
        let prompt_chars = request.system.chars().count() + request.prompt.chars().count();
        self.prompt_chars
            .fetch_add(prompt_chars as u64, Ordering::Relaxed);
        if let Ok(response) = &result {
            self.completion_chars
                .fetch_add(response.text.chars().count() as u64, Ordering::Relaxed);
        }
        result
    }
}

/// Scores for one event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventScore {
    /// Event id.
    pub id: String,
    /// Event date.
    pub date: String,
    /// Question text.
    pub question: String,
    /// The outcome that happened.
    pub outcome: String,
    /// Index of the outcome in the options.
    pub outcome_index: usize,
    /// Outcome options.
    pub options: Vec<String>,
    /// Crowd probability per option, averaged over runs from the final mean
    /// view mapped onto the option anchors.
    pub crowd_probs: Vec<f32>,
    /// Crowd top option.
    pub crowd_top: Option<String>,
    /// Did the crowd top option match the outcome?
    pub crowd_correct: bool,
    /// Crowd multiclass Brier score.
    pub crowd_brier: f32,
    /// Crowd log loss.
    pub crowd_log_loss: f32,
    /// Crowd runs used (simulation seeds or repeated poll averages).
    pub crowd_runs: u32,
    /// Agent forecast replies that could not be parsed (poll mode).
    #[serde(default)]
    pub crowd_fallbacks: u32,
    /// Single big agent probability per option.
    pub big_probs: Vec<f32>,
    /// Big agent top option.
    pub big_top: Option<String>,
    /// Did the big agent top option match the outcome?
    pub big_correct: bool,
    /// Big agent Brier score.
    pub big_brier: f32,
    /// Big agent log loss.
    pub big_log_loss: f32,
    /// True when the big agent reply could not be parsed and uniform was used.
    pub big_fallback: bool,
    /// Base rate probability per option.
    pub base_probs: Vec<f32>,
    /// Base rate top option.
    pub base_top: Option<String>,
    /// Did the base rate top option match the outcome?
    pub base_correct: bool,
    /// Base rate Brier score.
    pub base_brier: f32,
    /// Base rate log loss.
    pub base_log_loss: f32,
    /// Where the base rates come from.
    pub base_rate_note: String,
    /// Crowd skill vs base rate (None when base Brier is zero).
    pub crowd_skill: Option<f32>,
    /// Big agent skill vs base rate.
    pub big_skill: Option<f32>,
    /// Usage by the crowd model for this event.
    pub crowd_usage: Usage,
    /// Usage by the big agent for this event.
    pub big_usage: Usage,
}

/// All scores and aggregate metrics for one scoring run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreSummary {
    /// Event set name.
    pub name: String,
    /// When the scoring run was made (Unix seconds).
    pub created_at: u64,
    /// Crowd model name.
    pub model: String,
    /// How the crowd probabilities were computed.
    #[serde(default)]
    pub crowd_mode: CrowdMode,
    /// Total agent forecast replies that could not be parsed (poll mode).
    #[serde(default)]
    pub crowd_fallbacks: u32,
    /// Runs per event (seeds in simulation, repeats in poll mode).
    pub runs: u32,
    /// Round override, if any.
    pub rounds: Option<u32>,
    /// Number of events.
    pub event_count: usize,
    /// Mean crowd Brier score.
    pub crowd_brier: f32,
    /// Mean big agent Brier score.
    pub big_brier: f32,
    /// Mean base rate Brier score.
    pub base_brier: f32,
    /// Mean crowd log loss.
    pub crowd_log_loss: f32,
    /// Mean big agent log loss.
    pub big_log_loss: f32,
    /// Mean base rate log loss.
    pub base_log_loss: f32,
    /// Crowd top-choice accuracy (0 to 1).
    pub crowd_accuracy: f32,
    /// Big agent top-choice accuracy.
    pub big_accuracy: f32,
    /// Base rate top-choice accuracy.
    pub base_accuracy: f32,
    /// Mean crowd Brier skill vs base rate.
    pub crowd_skill: Option<f32>,
    /// Mean big agent Brier skill vs base rate.
    pub big_skill: Option<f32>,
    /// Crowd reliability (pooled over events and options).
    pub crowd_calibration: Calibration,
    /// Big agent reliability (pooled over events and options).
    pub big_calibration: Calibration,
    /// Total crowd usage.
    pub crowd_usage: Usage,
    /// Total big agent usage.
    pub big_usage: Usage,
    /// Price per 1M input tokens, if given.
    pub price_in: Option<f32>,
    /// Price per 1M output tokens, if given.
    pub price_out: Option<f32>,
    /// Total crowd cost in USD, if prices were given.
    pub crowd_cost_usd: Option<f32>,
    /// Total big agent cost in USD, if prices were given.
    pub big_cost_usd: Option<f32>,
    /// Notes about the event set.
    pub notes: String,
    /// Per-event scores.
    pub events: Vec<EventScore>,
}

/// Per-event scores saved with the Markdown report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreFile {
    /// Generated Markdown report.
    pub markdown: String,
    /// Aggregate scores.
    pub summary: ScoreSummary,
    /// Optional counterfactual fork benchmark results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forks: Option<ForkBenchSummary>,
}

impl ScoreFile {
    /// Pretty JSON for `data/scores.json` and `GET /api/scores`.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}

fn base_rates_for(event: &EventCase) -> Vec<f32> {
    let n = event.scenario.options.len();
    match &event.base_rates {
        Some(rates) if rates.len() == n && rates.iter().sum::<f32>() > 0.0 => {
            let sum: f32 = rates.iter().sum();
            rates.iter().map(|r| r / sum).collect()
        }
        _ => vec![1.0 / n as f32; n],
    }
}

fn forecast_context(event: &EventCase) -> String {
    let scenario = &event.scenario;
    let mut out = String::new();
    out.push_str(
        "Forecast one real-world question. The date and context below are from before the outcome was known. Give your honest probability for each option, as a list in option order.\n\n",
    );
    out.push_str(&format!("Date: {}\n", event.date));
    out.push_str(&format!("Question: {}\n", scenario.question));
    out.push_str(&format!(
        "Context: {}\n",
        truncate_chars(scenario.seed_text.trim(), 600)
    ));
    out.push_str("Options:\n");
    for (index, option) in scenario.options.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", index, option));
    }
    out
}

fn big_agent_prompt(event: &EventCase) -> String {
    let mut out = forecast_context(event);
    out.push_str(
        "\nReply with JSON only: {\"probabilities\": [...]} with one number from 0 to 1 per option, in option order, adding up to 1.\n",
    );
    out
}

fn poll_agent_prompt(event: &EventCase, agent: &crate::scenario::AgentSpec) -> String {
    let mut out = forecast_context(event);
    let group = agent.group.trim();
    if group.is_empty() {
        out.push_str(&format!(
            "\nYou are {}. {}\n",
            agent.name.trim(),
            agent.bio.trim()
        ));
    } else {
        out.push_str(&format!(
            "\nYou are {} ({}). {}\n",
            agent.name.trim(),
            group,
            agent.bio.trim()
        ));
    }
    out.push_str("Give your own honest forecast from the evidence in the context. Do not say what you want to happen.\n");
    out.push_str(
        "Reply with JSON only: {\"probabilities\": [...]} with one number from 0 to 1 per option, in option order, adding up to 1.\n",
    );
    out
}

/// Prompt for a two-option poll: one number from 0 to 100 for the first
/// option. This is easier for small models than a probability list.
fn binary_poll_agent_prompt(event: &EventCase, agent: &crate::scenario::AgentSpec) -> String {
    let scenario = &event.scenario;
    let first = &scenario.options[0];
    let mut out = String::new();
    out.push_str(
        "Estimate one probability for a real-world question. The date and context below are from before the outcome was known. Use any numbers, polls, odds, or forecasts in the context.\n\n",
    );
    out.push_str(&format!("Date: {}\n", event.date));
    out.push_str(&format!("Question: {}\n", scenario.question));
    out.push_str(&format!(
        "Context: {}\n",
        truncate_chars(scenario.seed_text.trim(), 600)
    ));
    out.push_str(&format!("Target outcome: {}\n", first));
    let group = agent.group.trim();
    if group.is_empty() {
        out.push_str(&format!(
            "\nYou are {}. {}\n",
            agent.name.trim(),
            agent.bio.trim()
        ));
    } else {
        out.push_str(&format!(
            "\nYou are {} ({}). {}\n",
            agent.name.trim(),
            group,
            agent.bio.trim()
        ));
    }
    out.push_str(
        "Give your own honest forecast from the evidence. Do not say what you want to happen.\n",
    );
    out.push_str(&format!(
        "Reply with JSON only: {{\"probability\": N}} where N is your probability from 0 to 100 that the outcome is {:?}.\n",
        first
    ));
    out
}

/// JSON Schema for a single probability number from 0 to 100.
pub fn scalar_probability_schema() -> String {
    r#"{
  "type": "object",
  "properties": {
    "probability": { "type": "number", "minimum": 0, "maximum": 100 }
  },
  "required": ["probability"],
  "additionalProperties": false
}"#
    .to_string()
}

/// Parse one probability from model text. Accepts JSON objects with a
/// `probability`, `prob` or `p` key, optional code fences, or JSON in prose.
/// Values above 1 are treated as percentages from 0 to 100; output is clamped
/// to 0..1.
pub fn parse_scalar_probability(text: &str) -> Option<f32> {
    let body = strip_code_fence(text).to_string();
    let mut candidates = vec![body.clone()];
    if let (Some(start), Some(end)) = (body.find('{'), body.rfind('}')) {
        if end > start {
            candidates.push(body[start..=end].to_string());
        }
    }
    for candidate in candidates {
        if let Ok(value) = serde_json::from_str::<Value>(&candidate) {
            if let Some(obj) = value.as_object() {
                for key in ["probability", "prob", "p"] {
                    let raw = match obj.get(key) {
                        Some(Value::Number(n)) => n.as_f64(),
                        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
                        _ => None,
                    };
                    if let Some(v) = raw {
                        if !v.is_finite() {
                            return None;
                        }
                        let p = if v > 1.0 { v / 100.0 } else { v };
                        return Some(p.clamp(0.0, 1.0) as f32);
                    }
                }
            }
        }
    }
    None
}

/// JSON Schema for a probability list with one entry per option.
pub fn probability_schema(options: usize) -> String {
    format!(
        r#"{{
  "type": "object",
  "properties": {{
    "probabilities": {{
      "type": "array",
      "items": {{ "type": "number", "minimum": 0, "maximum": 1 }},
      "minItems": {options},
      "maxItems": {options}
    }}
  }},
  "required": ["probabilities"],
  "additionalProperties": false
}}"#
    )
}

/// Pool probability lists with a clipped log-odds mean, then normalize.
pub fn pool_log_odds(samples: &[Vec<f32>], options: usize) -> Vec<f32> {
    if options == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![1.0 / options as f32; options];
    }
    let mut pooled = vec![0.0_f32; options];
    for (k, slot) in pooled.iter_mut().enumerate() {
        let mut sum = 0.0_f32;
        for sample in samples {
            let p = sample
                .get(k)
                .copied()
                .unwrap_or(0.0)
                .clamp(POOL_CLIP, 1.0 - POOL_CLIP);
            sum += (p / (1.0 - p)).ln();
        }
        let mean = sum / samples.len() as f32;
        *slot = 1.0 / (1.0 + (-mean).exp());
    }
    let total: f32 = pooled.iter().sum();
    if total <= 0.0 || !total.is_finite() {
        return vec![1.0 / options as f32; options];
    }
    pooled.into_iter().map(|p| p / total).collect()
}

struct PollOutcome {
    probs: Vec<f32>,
    fallbacks: u32,
}

/// Ask every agent once for a probability forecast and pool the valid answers.
/// Invalid replies are skipped and counted as fallbacks; if none parse, the
/// forecast falls back to uniform.
fn poll_forecast(event: &EventCase, model: &dyn Model) -> Result<PollOutcome> {
    let n = event.scenario.options.len();
    let binary = n == 2;
    let schema = if binary {
        scalar_probability_schema()
    } else {
        probability_schema(n)
    };
    let mut samples: Vec<Vec<f32>> = Vec::new();
    let mut fallbacks = 0u32;
    for agent in &event.scenario.agents {
        let prompt = if binary {
            binary_poll_agent_prompt(event, agent)
        } else {
            poll_agent_prompt(event, agent)
        };
        let response = model.complete(&CompletionRequest {
            system: POLL_SYSTEM.to_string(),
            prompt,
            max_tokens: if binary { 80 } else { 120 },
            temperature: 0.3,
            json_schema: Some(schema.clone()),
        })?;
        let parsed = if binary {
            parse_scalar_probability(&response.text).map(|p| vec![p, 1.0 - p])
        } else {
            parse_probabilities(&response.text, n)
        };
        match parsed {
            Some(probs) => samples.push(probs),
            None => fallbacks += 1,
        }
    }
    Ok(PollOutcome {
        probs: pool_log_odds(&samples, n),
        fallbacks,
    })
}

fn mean(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f32>() / values.len() as f32
}

fn mean_opt(values: &[Option<f32>]) -> Option<f32> {
    let present: Vec<f32> = values.iter().filter_map(|v| *v).collect();
    if present.is_empty() {
        None
    } else {
        Some(mean(&present))
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Score an event set with the crowd simulation and a single big agent.
/// `crowd_model` runs the crowd simulation and `big_model` answers one
/// forecast prompt per event (they can be the same model backend). `runs` is
/// the number of seeds per event.
/// One event's counterfactual fork result, averaged over seeds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForkEventScore {
    /// Event id.
    pub id: String,
    /// Question text.
    pub question: String,
    /// Expected direction of the fork shift.
    pub expected_direction: ForkDirection,
    /// Round where the fork was injected.
    pub fork_round: u32,
    /// Injected fork text.
    pub fork_text: String,
    /// Number of seeds run.
    pub runs: u32,
    /// Mean baseline view.
    pub baseline_stance: f32,
    /// Mean forked view.
    pub fork_stance: f32,
    /// Fork minus baseline, averaged over seeds.
    pub mean_shift: f32,
    /// Shift in the expected direction (positive is good), averaged over seeds.
    pub mean_expected_shift: f32,
    /// Seeds where the fork moved in the expected direction.
    pub direction_hits: u32,
    /// Seeds where the outcome bucket changed.
    pub outcome_changed_runs: u32,
}

/// Counterfactual fork benchmark over all events that carry a fork.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForkBenchSummary {
    /// Event set name.
    pub name: String,
    /// Crowd model name.
    pub model: String,
    /// Seeds per event.
    pub runs: u32,
    /// Number of events with a fork.
    pub fork_event_count: usize,
    /// Seed-event pairs that moved in the expected direction.
    pub direction_hits: u32,
    /// Total seed-event pairs.
    pub direction_pairs: u32,
    /// Share of pairs that moved in the expected direction (0 to 1).
    pub direction_accuracy: f32,
    /// Mean baseline view over events.
    pub mean_baseline_stance: f32,
    /// Mean forked view over events.
    pub mean_fork_stance: f32,
    /// Mean signed shift in the expected direction.
    pub mean_expected_shift: f32,
    /// Mean absolute shift.
    pub mean_abs_shift: f32,
    /// Per-event results.
    pub events: Vec<ForkEventScore>,
}

/// Score counterfactual forks: replay each event with and without its fork
/// at the same seed, then check whether the fork moved the crowd in the
/// expected direction.
pub fn score_event_forks(
    events: &EventSet,
    model: &dyn Model,
    runs: u32,
    rounds_override: Option<u32>,
) -> Result<ForkBenchSummary> {
    events.validate()?;
    if runs == 0 || runs > 50 {
        return Err(Error::Invalid(
            "runs must be from 1 to 50 for fork scoring".into(),
        ));
    }
    let mut scored: Vec<ForkEventScore> = Vec::new();
    let mut total_hits = 0u32;
    let mut total_pairs = 0u32;
    let mut total_expected = 0.0_f32;
    let mut total_abs = 0.0_f32;
    let mut total_baseline = 0.0_f32;
    let mut total_fork = 0.0_f32;

    for event in &events.events {
        let Some(fork) = &event.fork else {
            continue;
        };
        let rounds = event.scenario.effective_rounds(rounds_override);
        if fork.round == 0 || fork.round > rounds {
            return Err(Error::Invalid(format!(
                "{}: fork round {} is outside 1..={rounds}",
                event.id, fork.round
            )));
        }
        let mut baseline_sum = 0.0_f32;
        let mut fork_sum = 0.0_f32;
        let mut expected_sum = 0.0_f32;
        let mut abs_sum = 0.0_f32;
        let mut hits = 0u32;
        let mut outcome_changes = 0u32;
        let mut noop = |_event: crate::types::ProgressEvent| {};

        for offset in 0..runs {
            let seed = 1 + offset as u64;
            let baseline = simulate(&event.scenario, seed, rounds_override, model)?;
            let intervention = Intervention {
                round: fork.round,
                text: fork.text.clone(),
                source: fork.source.clone(),
            };
            let forked = simulate_with_interventions(
                &event.scenario,
                seed,
                rounds_override,
                model,
                std::slice::from_ref(&intervention),
                &mut noop,
            )?;
            let diff = forked.final_mean_stance - baseline.final_mean_stance;
            let expected = diff * fork.expected_direction.sign();
            baseline_sum += baseline.final_mean_stance;
            fork_sum += forked.final_mean_stance;
            expected_sum += expected;
            abs_sum += diff.abs();
            if expected > 0.0 {
                hits += 1;
            }
            if baseline.outcome_index != forked.outcome_index {
                outcome_changes += 1;
            }
        }
        let n = runs as f32;
        let entry = ForkEventScore {
            id: event.id.clone(),
            question: event.scenario.question.clone(),
            expected_direction: fork.expected_direction,
            fork_round: fork.round,
            fork_text: fork.text.clone(),
            runs,
            baseline_stance: baseline_sum / n,
            fork_stance: fork_sum / n,
            mean_shift: (fork_sum - baseline_sum) / n,
            mean_expected_shift: expected_sum / n,
            direction_hits: hits,
            outcome_changed_runs: outcome_changes,
        };
        total_hits += hits;
        total_pairs += runs;
        total_expected += expected_sum;
        total_abs += abs_sum;
        total_baseline += baseline_sum;
        total_fork += fork_sum;
        scored.push(entry);
    }

    if scored.is_empty() {
        return Err(Error::Invalid(
            "no events in this set have a fork".to_string(),
        ));
    }
    let count = scored.len() as f32;
    let pairs = total_pairs.max(1) as f32;
    Ok(ForkBenchSummary {
        name: if events.name.trim().is_empty() {
            "Event set".to_string()
        } else {
            events.name.clone()
        },
        model: model.name().to_string(),
        runs,
        fork_event_count: scored.len(),
        direction_hits: total_hits,
        direction_pairs: total_pairs,
        direction_accuracy: total_hits as f32 / pairs,
        mean_baseline_stance: total_baseline / (count * runs as f32),
        mean_fork_stance: total_fork / (count * runs as f32),
        mean_expected_shift: total_expected / pairs,
        mean_abs_shift: total_abs / pairs,
        events: scored,
    })
}

/// Render the counterfactual fork benchmark as Markdown.
pub fn render_fork_score_markdown(summary: &ForkBenchSummary) -> String {
    let mut out = String::new();
    out.push_str("## Counterfactual forks\n\n");
    out.push_str(&format!(
        "- Model: {} | Runs per event: {} | Fork cases: {}\n",
        summary.model, summary.runs, summary.fork_event_count
    ));
    out.push_str(&format!(
        "- Direction hits: {}/{} ({:.0}%) | Mean shift in expected direction: {:+.2} | Mean absolute shift: {:.2}\n",
        summary.direction_hits,
        summary.direction_pairs,
        summary.direction_accuracy * 100.0,
        summary.mean_expected_shift,
        summary.mean_abs_shift
    ));
    out.push_str("- Each fork replays the same seed with one counterfactual announcement injected at round K. The expected direction is a test of the crowd's response, not the real historical outcome. Where the real company did not reverse, the fork is a quick apology and full reversal (expect a move toward the last option). Where the real company did reverse, the fork is a refusal to change (expect a move toward the first option).\n\n");
    out.push_str("| Event | Fork round | Expected direction | Baseline view | Fork view | Shift | Expected shift | Direction hits |\n|---|---:|---|---:|---:|---:|---:|---:|\n");
    for event in &summary.events {
        out.push_str(&format!(
            "| {} | {} | {} | {:.1} | {:.1} | {:+.1} | {:+.1} | {}/{} |\n",
            event.id,
            event.fork_round,
            event.expected_direction.label(),
            event.baseline_stance,
            event.fork_stance,
            event.mean_shift,
            event.mean_expected_shift,
            event.direction_hits,
            event.runs
        ));
    }
    out
}

pub fn score_events(
    events: &EventSet,
    crowd_model: &dyn Model,
    big_model: &dyn Model,
    runs: u32,
    rounds: Option<u32>,
    price_in: Option<f32>,
    price_out: Option<f32>,
) -> Result<ScoreSummary> {
    score_events_with_mode(
        events,
        crowd_model,
        big_model,
        runs,
        rounds,
        CrowdMode::Simulation,
        price_in,
        price_out,
    )
}

/// Score an event set with the chosen crowd mode.
#[allow(clippy::too_many_arguments)]
pub fn score_events_with_mode(
    events: &EventSet,
    crowd_model: &dyn Model,
    big_model: &dyn Model,
    runs: u32,
    rounds: Option<u32>,
    mode: CrowdMode,
    price_in: Option<f32>,
    price_out: Option<f32>,
) -> Result<ScoreSummary> {
    events.validate()?;
    if runs == 0 || runs > 50 {
        return Err(Error::Invalid(
            "runs must be from 1 to 50 for scoring".into(),
        ));
    }
    if price_in.is_some_and(|p| !p.is_finite() || p < 0.0)
        || price_out.is_some_and(|p| !p.is_finite() || p < 0.0)
    {
        return Err(Error::Invalid("prices must be zero or more".into()));
    }
    let crowd = CountingModel::new(crowd_model);
    let big = CountingModel::new(big_model);
    let mut scores: Vec<EventScore> = Vec::with_capacity(events.events.len());
    let mut total_fallbacks = 0u32;

    for event in &events.events {
        let options = &event.scenario.options;
        let n = options.len();
        let outcome_index = options
            .iter()
            .position(|o| o == &event.outcome)
            .ok_or_else(|| Error::Invalid(format!("{}: outcome not in options", event.id)))?;
        let base_probs = base_rates_for(event);

        // Crowd: either run the feed simulation over seeds, or ask each agent
        // once for an independent probability forecast.
        let before = crowd.usage();
        let (crowd_probs, crowd_fallbacks): (Vec<f32>, u32) = match mode {
            CrowdMode::Simulation => {
                let mut prob_sum = vec![0.0_f32; n];
                for offset in 0..runs {
                    let result = simulate(&event.scenario, 1 + offset as u64, rounds, &crowd)?;
                    for (slot, p) in prob_sum
                        .iter_mut()
                        .zip(stance_probs(result.final_mean_stance, n))
                    {
                        *slot += p;
                    }
                }
                (
                    prob_sum.into_iter().map(|p| p / runs as f32).collect(),
                    0u32,
                )
            }
            CrowdMode::Poll => {
                let mut prob_sum = vec![0.0_f32; n];
                let mut fallbacks = 0u32;
                for _ in 0..runs {
                    let poll = poll_forecast(event, &crowd)?;
                    for (slot, p) in prob_sum.iter_mut().zip(poll.probs) {
                        *slot += p;
                    }
                    fallbacks += poll.fallbacks;
                }
                (
                    prob_sum.into_iter().map(|p| p / runs as f32).collect(),
                    fallbacks,
                )
            }
        };
        let crowd_usage = Usage::since(&before, &crowd.usage());
        total_fallbacks += crowd_fallbacks;

        // Big agent: one prompt per event.
        let before = big.usage();
        let response = big.complete(&CompletionRequest {
            system: BIG_AGENT_SYSTEM.to_string(),
            prompt: big_agent_prompt(event),
            max_tokens: 100,
            temperature: 0.2,
            json_schema: None,
        })?;
        let big_usage = Usage::since(&before, &big.usage());
        let (big_probs, big_fallback) = match parse_probabilities(&response.text, n) {
            Some(probs) => (probs, false),
            None => (vec![1.0 / n as f32; n], true),
        };

        let crowd_top = top_choice(&crowd_probs);
        let big_top = top_choice(&big_probs);
        let base_top = top_choice(&base_probs);
        let crowd_brier = brier_score(&crowd_probs, outcome_index);
        let big_brier = brier_score(&big_probs, outcome_index);
        let base_brier = brier_score(&base_probs, outcome_index);
        scores.push(EventScore {
            id: event.id.clone(),
            date: event.date.clone(),
            question: event.scenario.question.clone(),
            outcome: event.outcome.clone(),
            outcome_index,
            options: options.clone(),
            crowd_top: crowd_top.map(|i| options[i].clone()),
            crowd_correct: crowd_top == Some(outcome_index),
            crowd_brier,
            crowd_log_loss: log_loss(&crowd_probs, outcome_index),
            crowd_runs: runs,
            crowd_fallbacks,
            big_top: big_top.map(|i| options[i].clone()),
            big_correct: big_top == Some(outcome_index),
            big_brier,
            big_log_loss: log_loss(&big_probs, outcome_index),
            big_fallback,
            base_top: base_top.map(|i| options[i].clone()),
            base_correct: base_top == Some(outcome_index),
            base_brier,
            base_log_loss: log_loss(&base_probs, outcome_index),
            base_rate_note: event.base_rate_note.clone(),
            crowd_skill: brier_skill(crowd_brier, base_brier),
            big_skill: brier_skill(big_brier, base_brier),
            crowd_usage,
            big_usage,
            crowd_probs,
            big_probs,
            base_probs,
        });
    }

    let event_count = scores.len();
    let crowd_brier = mean(&scores.iter().map(|e| e.crowd_brier).collect::<Vec<_>>());
    let big_brier = mean(&scores.iter().map(|e| e.big_brier).collect::<Vec<_>>());
    let base_brier = mean(&scores.iter().map(|e| e.base_brier).collect::<Vec<_>>());
    let crowd_log_loss = mean(&scores.iter().map(|e| e.crowd_log_loss).collect::<Vec<_>>());
    let big_log_loss = mean(&scores.iter().map(|e| e.big_log_loss).collect::<Vec<_>>());
    let base_log_loss = mean(&scores.iter().map(|e| e.base_log_loss).collect::<Vec<_>>());
    let share = |count: usize| count as f32 / event_count as f32;
    let crowd_accuracy = share(scores.iter().filter(|e| e.crowd_correct).count());
    let big_accuracy = share(scores.iter().filter(|e| e.big_correct).count());
    let base_accuracy = share(scores.iter().filter(|e| e.base_correct).count());
    let crowd_skill = mean_opt(&scores.iter().map(|e| e.crowd_skill).collect::<Vec<_>>());
    let big_skill = mean_opt(&scores.iter().map(|e| e.big_skill).collect::<Vec<_>>());

    let mut crowd_points = Vec::new();
    let mut big_points = Vec::new();
    for event in &scores {
        for (k, &p) in event.crowd_probs.iter().enumerate() {
            crowd_points.push((p, k == event.outcome_index));
        }
        for (k, &p) in event.big_probs.iter().enumerate() {
            big_points.push((p, k == event.outcome_index));
        }
    }
    let crowd_usage = crowd.usage();
    let big_usage = big.usage();
    let crowd_cost_usd = crowd_usage.cost_usd(price_in, price_out);
    let big_cost_usd = big_usage.cost_usd(price_in, price_out);

    Ok(ScoreSummary {
        name: if events.name.trim().is_empty() {
            "Event set".to_string()
        } else {
            events.name.clone()
        },
        created_at: now_unix(),
        model: crowd_model.name().to_string(),
        crowd_mode: mode,
        crowd_fallbacks: total_fallbacks,
        runs,
        rounds,
        event_count,
        crowd_brier,
        big_brier,
        base_brier,
        crowd_log_loss,
        big_log_loss,
        base_log_loss,
        crowd_accuracy,
        big_accuracy,
        base_accuracy,
        crowd_skill,
        big_skill,
        crowd_calibration: calibration(&crowd_points),
        big_calibration: calibration(&big_points),
        crowd_usage,
        big_usage,
        price_in,
        price_out,
        crowd_cost_usd,
        big_cost_usd,
        notes: events.notes.clone(),
        events: scores,
    })
}

fn fmt_cost(cost: Option<f32>) -> String {
    match cost {
        Some(value) => format!("${value:.4}"),
        None => "n/a".to_string(),
    }
}

fn fmt_skill(skill: Option<f32>) -> String {
    match skill {
        Some(value) => format!(
            "{}{:.1}%",
            if value >= 0.0 { "+" } else { "" },
            value * 100.0
        ),
        None => "-".to_string(),
    }
}

fn fmt_probs(options: &[String], probs: &[f32]) -> String {
    options
        .iter()
        .zip(probs.iter())
        .map(|(option, p)| format!("{option} {:.0}%", p * 100.0))
        .collect::<Vec<_>>()
        .join(", ")
}

fn calibration_table(calibration: &Calibration) -> String {
    let mut out = String::from("| Predicted bin | Predictions | Mean predicted | Outcome happened |\n|---:|---:|---:|---:|\n");
    for bin in &calibration.bins {
        if let (Some(predicted), Some(observed)) = (bin.mean_predicted, bin.observed) {
            out.push_str(&format!(
                "| {:.0}-{:.0}% | {} | {:.0}% | {:.0}% |\n",
                bin.low * 100.0,
                bin.high * 100.0,
                bin.count,
                predicted * 100.0,
                observed * 100.0
            ));
        }
    }
    out
}

/// Render the scoring summary as Markdown.
pub fn render_score_markdown(summary: &ScoreSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Manyglass score: {}\n\n", summary.name));
    out.push_str(&format!(
        "- Crowd model: {} | Runs per event: {} | Rounds: {}\n",
        summary.model,
        summary.runs,
        summary
            .rounds
            .map(|r| r.to_string())
            .unwrap_or_else(|| "scenario default".to_string())
    ));
    match summary.crowd_mode {
        CrowdMode::Simulation => {
            out.push_str("- Crowd mode: feed simulation. Probabilities come from each run's final mean view mapped onto the option anchors (0 = first option, 100 = last option), averaged over seeds.\n");
        }
        CrowdMode::Poll => {
            out.push_str(&format!("- Crowd mode: independent agent forecast poll (one prompt per agent per run, averaged over runs; two options use one 0-100 number for the first option, more options use a probability list; clipped log-odds mean). Parse fallbacks: {}.\n", summary.crowd_fallbacks));
        }
    }
    out.push_str(&format!("- Events: {}\n", summary.event_count));
    if !summary.notes.trim().is_empty() {
        out.push_str(&format!("- Set notes: {}\n", summary.notes.trim()));
    }
    out.push('\n');

    let total = summary.event_count.max(1);
    let crowd_correct = (summary.crowd_accuracy * total as f32).round() as usize;
    let big_correct = (summary.big_accuracy * total as f32).round() as usize;
    let base_correct = (summary.base_accuracy * total as f32).round() as usize;
    let per_event = |calls: u64| calls as f32 / total as f32;
    let cost_per_event = |cost: Option<f32>| cost.map(|c| c / total as f32);

    out.push_str("## Headline (means over events)\n\n");
    let run_word = if summary.runs == 1 { "run" } else { "runs" };
    out.push_str(&format!(
        "| Metric | Crowd ({} {}) | Single big agent | Base rate |\n|---|---:|---:|---:|\n",
        summary.runs, run_word
    ));
    out.push_str(&format!(
        "| Brier score (lower is better) | {:.3} | {:.3} | {:.3} |\n",
        summary.crowd_brier, summary.big_brier, summary.base_brier
    ));
    out.push_str(&format!(
        "| Log loss (lower is better) | {:.3} | {:.3} | {:.3} |\n",
        summary.crowd_log_loss, summary.big_log_loss, summary.base_log_loss
    ));
    out.push_str(&format!(
        "| Top-choice accuracy | {:.0}% ({}/{}) | {:.0}% ({}/{}) | {:.0}% ({}/{}) |\n",
        summary.crowd_accuracy * 100.0,
        crowd_correct,
        total,
        summary.big_accuracy * 100.0,
        big_correct,
        total,
        summary.base_accuracy * 100.0,
        base_correct,
        total
    ));
    out.push_str(&format!(
        "| Brier skill vs base rate | {} | {} | - |\n",
        fmt_skill(summary.crowd_skill),
        fmt_skill(summary.big_skill)
    ));
    out.push_str(&format!(
        "| Model calls | {} | {} | - |\n",
        summary.crowd_usage.calls, summary.big_usage.calls
    ));
    out.push_str(&format!(
        "| Calls per event | {:.1} | {:.1} | - |\n",
        per_event(summary.crowd_usage.calls),
        per_event(summary.big_usage.calls)
    ));
    out.push_str(&format!(
        "| Time total | {:.1} s | {:.1} s | - |\n",
        summary.crowd_usage.seconds(),
        summary.big_usage.seconds()
    ));
    out.push_str(&format!(
        "| Time per event | {:.2} s | {:.2} s | - |\n",
        summary.crowd_usage.seconds() / total as f32,
        summary.big_usage.seconds() / total as f32
    ));
    out.push_str(&format!(
        "| Est. cost total (USD) | {} | {} | - |\n",
        fmt_cost(summary.crowd_cost_usd),
        fmt_cost(summary.big_cost_usd)
    ));
    out.push_str(&format!(
        "| Est. cost per event (USD) | {} | {} | - |\n",
        fmt_cost(cost_per_event(summary.crowd_cost_usd)),
        fmt_cost(cost_per_event(summary.big_cost_usd))
    ));

    out.push_str("\n## Events\n\n");
    out.push_str("| Event | Date | Outcome | Crowd pick | Crowd Brier | Big agent pick | Big Brier | Base Brier |\n|---|---|---|---|---:|---|---:|---:|\n");
    for event in &summary.events {
        let big_pick = match &event.big_top {
            Some(pick) if event.big_fallback => format!("{pick} (parse fallback)"),
            Some(pick) => pick.clone(),
            None => "-".to_string(),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {:.3} | {} | {:.3} | {:.3} |\n",
            event.id,
            event.date,
            event.outcome,
            event.crowd_top.as_deref().unwrap_or("-"),
            event.crowd_brier,
            big_pick,
            event.big_brier,
            event.base_brier
        ));
    }

    out.push_str("\n### Per-event probabilities\n\n");
    for event in &summary.events {
        out.push_str(&format!(
            "- **{}** ({}): crowd {} | big {} | base {}\n",
            event.id,
            event.question,
            fmt_probs(&event.options, &event.crowd_probs),
            fmt_probs(&event.options, &event.big_probs),
            fmt_probs(&event.options, &event.base_probs)
        ));
    }

    out.push_str(&format!(
        "\n## Calibration (pooled over events and options)\n\nCrowd ECE: {:.3} over {} predictions.\n\n",
        summary.crowd_calibration.ece, summary.crowd_calibration.points
    ));
    out.push_str(&calibration_table(&summary.crowd_calibration));
    out.push_str(&format!(
        "\nBig agent ECE: {:.3} over {} predictions.\n\n",
        summary.big_calibration.ece, summary.big_calibration.points
    ));
    out.push_str(&calibration_table(&summary.big_calibration));

    out.push_str("\n## Base rates\n\n");
    for event in &summary.events {
        let note = if event.base_rate_note.trim().is_empty() {
            "uniform (no base rate given)"
        } else {
            event.base_rate_note.trim()
        };
        out.push_str(&format!("- {}: {}\n", event.id, note));
    }

    out.push_str("\n## Caveats\n\n");
    out.push_str("- Brier score is the multiclass sum over options of (p - y)^2, from 0 to 2. Log loss uses a 0.001 floor. Lower is better for both.\n");
    out.push_str("- Brier skill vs base rate is 1 - Brier / Brier_base. Positive means better than the base rate; negative means worse.\n");
    out.push_str("- ECE is computed from pooled predictions; with few events the bins are coarse, so read it with the event count and the per-event table.\n");
    out.push_str("- Repeated seeds are not independent real events. One pair of runs is one sample; use more events and more seeds before trusting small gaps.\n");
    out.push_str("- Option order matters: views are mapped linearly from the first option (0) to the last (100). Shuffled option order can change the mapping for three or more options.\n");
    out.push_str("- Poll mode asks agents for independent forecasts and pools log-odds. It has no feed dynamics, so it is a comparison baseline for the simulation, not a replacement.\n");
    out.push_str("- The single big agent gets one prompt per event and has no crowd dynamics. It can be stronger or weaker than the crowd.\n");
    out.push_str("- Cost uses --price-in and --price-out (USD per 1M tokens) with approximate tokens (characters / 4). Local browser models and the scripted test backend have no API fee.\n");
    out
}
