//! Compact local storage: one SQLite file per data directory.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{Error, Result};
use crate::rng::Rng;
use crate::scenario::Scenario;
use crate::types::{RunResult, RunSummary, StoredRun};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    title TEXT NOT NULL,
    question TEXT NOT NULL,
    seed INTEGER NOT NULL,
    rounds INTEGER NOT NULL,
    model TEXT NOT NULL,
    final_mean REAL NOT NULL,
    outcome TEXT,
    scenario_z BLOB NOT NULL,
    result_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS actions (
    run_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    round INTEGER NOT NULL,
    agent TEXT NOT NULL,
    kind TEXT NOT NULL,
    target INTEGER,
    text TEXT NOT NULL,
    delta REAL NOT NULL,
    why TEXT NOT NULL,
    PRIMARY KEY (run_id, seq)
);
CREATE TABLE IF NOT EXISTS posts (
    run_id TEXT NOT NULL,
    id INTEGER NOT NULL,
    round INTEGER NOT NULL,
    agent TEXT NOT NULL,
    kind TEXT NOT NULL,
    parent INTEGER,
    text TEXT NOT NULL,
    likes INTEGER NOT NULL,
    PRIMARY KEY (run_id, id)
);
CREATE TABLE IF NOT EXISTS snapshots (
    run_id TEXT NOT NULL,
    round INTEGER NOT NULL,
    mean_stance REAL NOT NULL,
    posts INTEGER NOT NULL,
    actions INTEGER NOT NULL,
    groups_json TEXT NOT NULL,
    PRIMARY KEY (run_id, round)
);
"#;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Make a new run id from the current time and a seed.
pub fn new_run_id(seed: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut rng = Rng::new(nanos ^ seed.rotate_left(17));
    format!("r-{:012x}", rng.next_u64() & 0xffff_ffff_ffff)
}

/// Local store for runs. Everything lives in `<data_dir>/manyglass.db`.
pub struct Store {
    conn: Connection,
    path: PathBuf,
}

impl Store {
    /// Open (or create) the store in a data directory.
    pub fn open(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        let path = data_dir.join("manyglass.db");
        let conn = Connection::open(&path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=DELETE; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
        )?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn, path })
    }

    /// Path of the database file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Save a completed run. Returns the new run id.
    pub fn save_run(&mut self, scenario: &Scenario, result: &RunResult) -> Result<String> {
        let id = new_run_id(result.seed);
        self.save_run_as(&id, scenario, result)?;
        Ok(id)
    }

    /// Save a completed run under a caller-chosen id.
    pub fn save_run_as(&mut self, id: &str, scenario: &Scenario, result: &RunResult) -> Result<()> {
        let id = id.to_string();
        let created_at = now_unix();

        let scenario_json = serde_json::to_vec(scenario)?;
        let scenario_z = zstd::stream::encode_all(&scenario_json[..], 3)
            .map_err(|e| Error::Io(std::io::Error::other(e)))?;
        let result_json = serde_json::to_string(result)?;
        let rounds = result.rounds as i64;
        let seed = result.seed as i64;

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO runs (id, created_at, title, question, seed, rounds, model, final_mean, outcome, scenario_z, result_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                created_at as i64,
                result.title,
                result.question,
                seed,
                rounds,
                result.model,
                result.final_mean_stance as f64,
                result.outcome,
                scenario_z,
                result_json
            ],
        )?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO actions (run_id, seq, round, agent, kind, target, text, delta, why)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for action in &result.actions {
                let agent = result
                    .agents
                    .get(action.agent)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| format!("agent-{}", action.agent));
                stmt.execute(params![
                    id,
                    action.seq as i64,
                    action.round as i64,
                    agent,
                    action.kind,
                    action.target.map(|t| t as i64),
                    action.text,
                    action.delta as f64,
                    action.why
                ])?;
            }
        }

        {
            let mut stmt = tx.prepare(
                "INSERT INTO posts (run_id, id, round, agent, kind, parent, text, likes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for post in &result.posts {
                let agent = result
                    .agents
                    .get(post.agent)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| format!("agent-{}", post.agent));
                stmt.execute(params![
                    id,
                    post.id as i64,
                    post.round as i64,
                    agent,
                    post.kind.as_str(),
                    post.parent.map(|p| p as i64),
                    post.text,
                    post.likes as i64
                ])?;
            }
        }

        {
            let mut stmt = tx.prepare(
                "INSERT INTO snapshots (run_id, round, mean_stance, posts, actions, groups_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for snap in &result.timeline {
                stmt.execute(params![
                    id,
                    snap.round as i64,
                    snap.mean_stance as f64,
                    snap.posts as i64,
                    snap.actions as i64,
                    serde_json::to_string(&snap.groups)?
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// List runs, newest first.
    pub fn list_runs(&self) -> Result<Vec<RunSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, title, seed, rounds, model, final_mean, outcome
             FROM runs ORDER BY created_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(RunSummary {
                id: row.get(0)?,
                created_at: row.get::<_, i64>(1)? as u64,
                title: row.get(2)?,
                seed: row.get::<_, i64>(3)? as u64,
                rounds: row.get::<_, i64>(4)? as u32,
                model: row.get(5)?,
                final_mean_stance: row.get::<_, f64>(6)? as f32,
                outcome: row.get(7)?,
            })
        })?;
        let mut runs = Vec::new();
        for row in rows {
            runs.push(row?);
        }
        Ok(runs)
    }

    /// Load one full run.
    pub fn load_run(&self, run_id: &str) -> Result<StoredRun> {
        let row = self
            .conn
            .query_row(
                "SELECT id, created_at, scenario_z, result_json FROM runs WHERE id = ?1",
                params![run_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)? as u64,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;

        let Some((id, created_at, scenario_z, result_json)) = row else {
            return Err(Error::NotFound(run_id.to_string()));
        };

        let scenario_json = zstd::stream::decode_all(&scenario_z[..])
            .map_err(|e| Error::Io(std::io::Error::other(e)))?;
        let scenario: Scenario = serde_json::from_slice(&scenario_json)?;
        let result: RunResult = serde_json::from_str(&result_json)?;
        Ok(StoredRun {
            id,
            created_at,
            scenario,
            result,
        })
    }

    /// Delete one run and return space to the file.
    pub fn delete_run(&mut self, run_id: &str) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let mut removed = 0usize;
        for table in ["actions", "posts", "snapshots"] {
            removed += tx.execute(
                &format!("DELETE FROM {table} WHERE run_id = ?1"),
                params![run_id],
            )?;
        }
        let deleted = tx.execute("DELETE FROM runs WHERE id = ?1", params![run_id])?;
        tx.commit()?;
        let _ = removed;
        if deleted > 0 {
            self.conn.execute_batch("VACUUM")?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Export one run as a portable JSON file.
    pub fn export_run(&self, run_id: &str, out_path: &Path) -> Result<()> {
        let run = self.load_run(run_id)?;
        let doc = serde_json::json!({
            "format": "manyglass.run.v1",
            "id": run.id,
            "created_at": run.created_at,
            "scenario": run.scenario,
            "result": run.result,
        });
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(out_path, serde_json::to_string_pretty(&doc)?)?;
        Ok(())
    }

    /// Number of stored runs.
    pub fn run_count(&self) -> Result<u64> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM runs", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    /// Size of the database file on disk, in bytes.
    pub fn size_bytes(&self) -> Result<u64> {
        Ok(std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0))
    }
}
