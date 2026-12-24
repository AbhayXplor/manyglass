//! Runtime data types: agents, feed posts, actions, results.

use serde::{Deserialize, Serialize};

use crate::fork::Intervention;
use crate::scenario::Scenario;

/// Agent state during a run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    /// Index in the scenario.
    pub id: usize,
    /// Display name.
    pub name: String,
    /// Group name.
    pub group: String,
    /// Persona line.
    pub bio: String,
    /// Current view, 0 to 100.
    pub stance: f32,
    /// View at the start of the run.
    pub initial_stance: f32,
    /// Current influence, 0 to 100.
    pub influence: f32,
    /// Chance to act each round, 0 to 1.
    pub activity: f32,
    /// Indices this agent follows.
    pub follows: Vec<usize>,
}

/// Kind of feed item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostKind {
    /// New top-level post.
    Post,
    /// Reply to another post.
    Reply,
    /// Repost of another post.
    Repost,
}

impl PostKind {
    /// Lowercase name.
    pub fn as_str(&self) -> &'static str {
        match self {
            PostKind::Post => "post",
            PostKind::Reply => "reply",
            PostKind::Repost => "repost",
        }
    }
}

/// One item on the shared feed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Post {
    /// Feed id, starting at 1.
    pub id: u64,
    /// Round it was created in.
    pub round: u32,
    /// Author agent index.
    pub agent: usize,
    /// Kind of item.
    pub kind: PostKind,
    /// Id of the post this replies to or reposts.
    pub parent: Option<u64>,
    /// Text.
    pub text: String,
    /// Number of likes.
    pub likes: u32,
    /// Synthetic source name for injected events. When set, `agent` is unused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Action an agent chose in this round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Do nothing this round.
    Ignore,
    /// Like a post.
    Like,
    /// Reply to a post.
    Reply,
    /// Repost a post.
    Repost,
    /// Publish a new post.
    Post,
}

impl ActionKind {
    /// Lowercase name used in actions and JSON.
    pub fn as_str(&self) -> &'static str {
        match self {
            ActionKind::Ignore => "ignore",
            ActionKind::Like => "like",
            ActionKind::Reply => "reply",
            ActionKind::Repost => "repost",
            ActionKind::Post => "post",
        }
    }
}

/// What an agent decided, as produced by a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawAction {
    /// Chosen action.
    pub action: ActionKind,
    /// Target post id for like/reply/repost.
    #[serde(default)]
    pub target: Option<u64>,
    /// Short text for post/reply/repost.
    #[serde(default)]
    pub text: String,
    /// View change from -15 to +15.
    #[serde(default)]
    pub delta: f32,
    /// Short reason.
    #[serde(default)]
    pub why: String,
}

impl RawAction {
    /// A safe "do nothing" action with a reason for the log.
    pub fn ignore(why: &str) -> Self {
        Self {
            action: ActionKind::Ignore,
            target: None,
            text: String::new(),
            delta: 0.0,
            why: why.to_string(),
        }
    }
}

/// One logged action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionRecord {
    /// Global sequence number, starting at 1.
    pub seq: u64,
    /// Round number, starting at 1.
    pub round: u32,
    /// Agent index.
    pub agent: usize,
    /// Effective action name: `post`, `reply`, `like`, `repost`, or `ignore`.
    pub kind: String,
    /// Target post id, if any.
    pub target: Option<u64>,
    /// Text written, if any.
    pub text: String,
    /// Applied view change.
    pub delta: f32,
    /// Short reason from the model.
    pub why: String,
}

/// Progress of a run, emitted after each round.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    /// Round just finished.
    pub round: u32,
    /// Total rounds in the run.
    pub total_rounds: u32,
    /// Actions taken in this round.
    pub actions: usize,
    /// Feed items so far.
    pub posts: usize,
    /// Mean view so far.
    pub mean_stance: f32,
}

/// Mean view for one group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupStat {
    /// Group name.
    pub group: String,
    /// Number of agents.
    pub count: usize,
    /// Mean current view.
    pub mean_stance: f32,
}

/// State at the end of one round.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundSnapshot {
    /// Round number. Round 0 is the start.
    pub round: u32,
    /// Mean view of all agents.
    pub mean_stance: f32,
    /// Total feed items so far.
    pub posts: usize,
    /// Actions taken in this round.
    pub actions: usize,
    /// Mean view per group.
    pub groups: Vec<GroupStat>,
}

/// Final state of one agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentFinal {
    /// Display name.
    pub name: String,
    /// Group name.
    pub group: String,
    /// View at the start.
    pub stance_start: f32,
    /// View at the end.
    pub stance_end: f32,
    /// Influence at the end.
    pub influence: f32,
}

/// Complete result of one run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunResult {
    /// Scenario title.
    pub title: String,
    /// The question.
    pub question: String,
    /// Seed used.
    pub seed: u64,
    /// Rounds run.
    pub rounds: u32,
    /// Name of the model backend.
    pub model: String,
    /// Mean view at the end, 0 to 100.
    pub final_mean_stance: f32,
    /// Index of the outcome option that matches the final mean view.
    pub outcome_index: Option<usize>,
    /// Outcome option text.
    pub outcome: Option<String>,
    /// Outcome options from the scenario.
    pub options: Vec<String>,
    /// Per-round snapshots, starting at round 0.
    pub timeline: Vec<RoundSnapshot>,
    /// Final stats per group.
    pub groups: Vec<GroupStat>,
    /// Groups sorted by how much their view moved.
    pub swing_groups: Vec<GroupStat>,
    /// Final state of every agent.
    pub agents: Vec<AgentFinal>,
    /// Every feed item created.
    pub posts: Vec<Post>,
    /// Every logged action.
    pub actions: Vec<ActionRecord>,
    /// External events injected into this run (counterfactual fork).
    #[serde(default)]
    pub interventions: Vec<Intervention>,
}

impl RunResult {
    /// The most-liked feed items, newest first on a tie.
    pub fn top_posts(&self, limit: usize) -> Vec<&Post> {
        let mut sorted: Vec<&Post> = self.posts.iter().collect();
        sorted.sort_by(|a, b| b.likes.cmp(&a.likes).then(b.id.cmp(&a.id)));
        sorted.truncate(limit);
        sorted
    }
}

/// A run as kept in the store.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRun {
    /// Run id.
    pub id: String,
    /// Creation time, seconds since the Unix epoch.
    pub created_at: u64,
    /// Scenario used.
    pub scenario: Scenario,
    /// Result.
    pub result: RunResult,
}

/// Short row for run lists.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    /// Run id.
    pub id: String,
    /// Creation time, seconds since the Unix epoch.
    pub created_at: u64,
    /// Scenario title.
    pub title: String,
    /// Seed.
    pub seed: u64,
    /// Rounds.
    pub rounds: u32,
    /// Model backend name.
    pub model: String,
    /// Final mean view.
    pub final_mean_stance: f32,
    /// Outcome option text.
    pub outcome: Option<String>,
}
