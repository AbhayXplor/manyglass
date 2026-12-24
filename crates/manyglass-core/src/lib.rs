//! Core simulation engine for Manyglass.
//!
//! Manyglass is a small, local-first scenario sandbox. A scenario describes a
//! situation, a question, possible outcomes, and a small crowd of agents. The
//! engine runs the crowd over a number of rounds. Every agent reads a short
//! feed, takes one action through a model backend, and updates its view.
//!
//! The engine is deterministic for a given seed and model outputs.

pub mod assets;
pub mod chat;
pub mod engine;
pub mod error;
pub mod fork;
pub mod inference;
pub mod local;
pub mod prompt;
pub mod providers;
pub mod report;
pub mod rng;
pub mod scenario;
pub mod score;
pub mod server;
pub mod store;
pub mod summary;
pub mod types;
pub mod worker_pool;

pub use chat::{
    build_chat_prompt, chat_with_agent, resolve_agent, ChatMessage, HISTORY_CHAR_LIMIT,
    HISTORY_LIMIT, REPLY_CHAR_LIMIT,
};
pub use engine::{simulate, simulate_with_interventions, simulate_with_progress};
pub use error::{Error, Result};
pub use fork::{
    compare_fork, render_fork_markdown, AgentShift, ForkComparison, ForkRound, Intervention,
};
pub use inference::{
    CompletionRequest, CompletionResponse, Model, OpenAiCompat, ScriptedModel, SelfConsistent,
};
pub use local::{LocalPreset, LocalRuntime, LOCAL_PRESETS};
pub use providers::{CloudModel, ProviderPreset, PRESETS};
pub use report::{render_markdown, render_multi_markdown};
pub use rng::Rng;
pub use scenario::{AgentSpec, Entity, KnowledgeMap, Relation, Scenario};
pub use score::{
    brier_score, brier_skill, calibration, example_event_set, log_loss, parse_probabilities,
    parse_scalar_probability, pool_log_odds, probability_schema, render_fork_score_markdown,
    render_score_markdown, scalar_probability_schema, score_event_forks, score_events,
    score_events_with_mode, stance_probs, top_choice, Calibration, CalibrationBin, CountingModel,
    CrowdMode, EventCase, EventScore, EventSet, ForkBenchSummary, ForkCase, ForkDirection,
    ForkEventScore, ScoreFile, ScoreSummary, Usage, CALIBRATION_BINS, EXAMPLE_EVENTS_JSON,
    LOG_FLOOR,
};
pub use server::{serve, serve_loop, spawn_local_server, AppState, StaticFile};
pub use store::Store;
pub use summary::{
    summarize, wilson_share_interval, MultiRunSummary, OutcomeShare, RunQuote, SeedOutcome,
};
pub use types::{
    ActionKind, ActionRecord, Agent, AgentFinal, GroupStat, Post, PostKind, ProgressEvent,
    RawAction, RoundSnapshot, RunResult, RunSummary, StoredRun,
};
pub use worker_pool::{BrowserPool, InferJob};
