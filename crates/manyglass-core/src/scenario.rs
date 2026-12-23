//! Scenario input: the world file the engine runs.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// A scenario: situation, question, possible outcomes, knowledge map, and agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scenario {
    /// Short title.
    pub title: String,
    /// Situation text given to agents (trimmed to a small budget in prompts).
    #[serde(default)]
    pub seed_text: String,
    /// The question the crowd is reacting to.
    pub question: String,
    /// Ordered outcome options, from lowest average support to highest.
    pub options: Vec<String>,
    /// Number of rounds to run.
    #[serde(default = "default_rounds")]
    pub rounds: u32,
    /// Compact knowledge map extracted from the seed (optional).
    #[serde(default)]
    pub map: KnowledgeMap,
    /// The crowd.
    pub agents: Vec<AgentSpec>,
}

fn default_rounds() -> u32 {
    8
}

/// One agent as written in the scenario file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSpec {
    /// Display name.
    pub name: String,
    /// Group the agent belongs to (used for group stats).
    #[serde(default)]
    pub group: String,
    /// One or two sentences about the agent.
    #[serde(default)]
    pub bio: String,
    /// Starting view from 0 (strongly against) to 100 (strongly for).
    #[serde(default = "default_stance")]
    pub stance: f32,
    /// Starting influence from 0 to 100.
    #[serde(default = "default_influence")]
    pub influence: f32,
    /// Chance to act each round, from 0 to 1.
    #[serde(default = "default_activity")]
    pub activity: f32,
    /// Indices of agents this agent follows.
    #[serde(default)]
    pub follows: Vec<usize>,
}

fn default_stance() -> f32 {
    50.0
}

fn default_influence() -> f32 {
    50.0
}

fn default_activity() -> f32 {
    0.8
}

/// Compact knowledge map: entities and relations from the seed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KnowledgeMap {
    /// People, groups, places, things.
    #[serde(default)]
    pub entities: Vec<Entity>,
    /// Links between entities.
    #[serde(default)]
    pub relations: Vec<Relation>,
}

/// An entity in the knowledge map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    /// Name.
    pub name: String,
    /// Kind, for example `person`, `group`, `place`, `event`.
    #[serde(default)]
    pub kind: String,
    /// One-line summary.
    #[serde(default)]
    pub summary: String,
}

/// A relation between two entities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    /// From entity name.
    pub from: String,
    /// Relation label, for example `criticizes` or `works_for`.
    pub label: String,
    /// To entity name.
    pub to: String,
}

impl Scenario {
    /// Load a scenario from a JSON file.
    pub fn from_file(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let scenario: Scenario = serde_json::from_str(&text)?;
        scenario.validate()?;
        Ok(scenario)
    }

    /// Check that the scenario is usable before a run starts.
    pub fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty() {
            return Err(Error::Invalid("scenario title is empty".into()));
        }
        if self.question.trim().is_empty() {
            return Err(Error::Invalid("scenario question is empty".into()));
        }
        if self.options.is_empty() {
            return Err(Error::Invalid(
                "scenario needs at least one outcome option".into(),
            ));
        }
        if self.agents.is_empty() {
            return Err(Error::Invalid("scenario needs at least one agent".into()));
        }
        for (i, agent) in self.agents.iter().enumerate() {
            if agent.name.trim().is_empty() {
                return Err(Error::Invalid(format!("agent {i} has an empty name")));
            }
            if !(0.0..=100.0).contains(&agent.stance) {
                return Err(Error::Invalid(format!(
                    "agent {i} ({}): stance must be between 0 and 100",
                    agent.name
                )));
            }
            if !(0.0..=100.0).contains(&agent.influence) {
                return Err(Error::Invalid(format!(
                    "agent {i} ({}): influence must be between 0 and 100",
                    agent.name
                )));
            }
            if !(0.0..=1.0).contains(&agent.activity) {
                return Err(Error::Invalid(format!(
                    "agent {i} ({}): activity must be between 0 and 1",
                    agent.name
                )));
            }
            for &f in &agent.follows {
                if f >= self.agents.len() || f == i {
                    return Err(Error::Invalid(format!(
                        "agent {i} ({}): follows index {f} is not another agent in the scenario",
                        agent.name
                    )));
                }
            }
        }
        Ok(())
    }

    /// Rounds to run, after an optional override.
    pub fn effective_rounds(&self, override_rounds: Option<u32>) -> u32 {
        override_rounds.unwrap_or(self.rounds)
    }
}
