//! Browser worker pool: let browser tabs run the small crowd model.
//!
//! The engine calls [`Model::complete`] like with any other backend. This
//! backend puts the request in a queue. Browser workers (WebGPU tabs) pick
//! jobs with [`BrowserPool::next_job`] and post results with
//! [`BrowserPool::submit_result`]. The engine thread waits for the result.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::inference::{CompletionRequest, CompletionResponse, Model};

/// One inference job for a browser worker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferJob {
    /// Job id.
    pub id: u64,
    /// System prompt.
    pub system: String,
    /// User prompt.
    pub prompt: String,
    /// Output token limit.
    pub max_tokens: u32,
    /// Sampling temperature.
    pub temperature: f32,
    /// Optional JSON Schema for grammar-constrained output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_schema: Option<String>,
}

struct Inner {
    queue: Mutex<VecDeque<InferJob>>,
    waiter: Condvar,
    pending: Mutex<HashMap<u64, Sender<std::result::Result<String, String>>>>,
    next_id: AtomicU64,
}

/// Queue and result channels shared by the engine and browser workers.
#[derive(Clone)]
pub struct BrowserPool {
    inner: Arc<Inner>,
    label: String,
    timeout: Duration,
}

impl BrowserPool {
    /// Create a pool with the default five-minute per-call timeout.
    pub fn new(label: impl Into<String>) -> Self {
        Self::with_timeout(label, Duration::from_secs(300))
    }

    /// Create a pool with a custom per-call timeout.
    pub fn with_timeout(label: impl Into<String>, timeout: Duration) -> Self {
        Self {
            inner: Arc::new(Inner {
                queue: Mutex::new(VecDeque::new()),
                waiter: Condvar::new(),
                pending: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(0),
            }),
            label: label.into(),
            timeout,
        }
    }

    /// Wait up to `wait` for the next job. Returns `None` on timeout.
    pub fn next_job(&self, wait: Duration) -> Option<InferJob> {
        let deadline = Instant::now() + wait;
        let mut queue = self.inner.queue.lock().unwrap();
        loop {
            if let Some(job) = queue.pop_front() {
                return Some(job);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (guard, _) = self
                .inner
                .waiter
                .wait_timeout(queue, deadline - now)
                .unwrap();
            queue = guard;
        }
    }

    /// Deliver a worker result for a job. Returns false for unknown job ids.
    pub fn submit_result(&self, id: u64, result: std::result::Result<String, String>) -> bool {
        let sender = self.inner.pending.lock().unwrap().remove(&id);
        match sender {
            Some(tx) => tx.send(result).is_ok(),
            None => false,
        }
    }

    /// Jobs waiting for a worker.
    pub fn queued(&self) -> usize {
        self.inner.queue.lock().unwrap().len()
    }

    /// Jobs a worker is working on right now.
    pub fn pending(&self) -> usize {
        self.inner.pending.lock().unwrap().len()
    }
}

impl Model for BrowserPool {
    fn name(&self) -> &str {
        &self.label
    }

    fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx): (Sender<std::result::Result<String, String>>, Receiver<_>) = mpsc::channel();
        self.inner.pending.lock().unwrap().insert(id, tx);

        let job = InferJob {
            id,
            system: request.system.clone(),
            prompt: request.prompt.clone(),
            max_tokens: request.max_tokens,
            temperature: request.temperature,
            json_schema: request.json_schema.clone(),
        };
        self.inner.queue.lock().unwrap().push_back(job);
        self.inner.waiter.notify_all();

        match rx.recv_timeout(self.timeout) {
            Ok(Ok(text)) => Ok(CompletionResponse { text }),
            Ok(Err(message)) => Err(Error::Model(message)),
            Err(RecvTimeoutError::Timeout) => {
                self.inner.pending.lock().unwrap().remove(&id);
                Err(Error::Model(format!(
                    "browser worker timed out after {} seconds",
                    self.timeout.as_secs()
                )))
            }
            Err(RecvTimeoutError::Disconnected) => {
                Err(Error::Model("browser worker channel closed".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> CompletionRequest {
        CompletionRequest {
            system: "sys".into(),
            prompt: text.into(),
            max_tokens: 50,
            temperature: 0.5,
            json_schema: None,
        }
    }

    #[test]
    fn times_out_when_no_worker_answers() {
        let pool = BrowserPool::with_timeout("test-pool", Duration::from_millis(80));
        let err = pool.complete(&request("hello")).unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
        assert_eq!(pool.pending(), 0, "timed-out jobs are cleaned up");
    }

    #[test]
    fn worker_receives_jobs_and_returns_results() {
        let pool = BrowserPool::with_timeout("test-pool", Duration::from_secs(5));
        let worker_pool = pool.clone();
        let worker = std::thread::spawn(move || {
            while let Some(job) = worker_pool.next_job(Duration::from_millis(300)) {
                let reply = format!("echo:{}:{}", job.id, job.prompt);
                assert!(worker_pool.submit_result(job.id, Ok(reply)));
            }
        });

        let a = pool.complete(&request("one")).unwrap();
        let b = pool.complete(&request("two")).unwrap();
        assert_eq!(a.text, "echo:1:one");
        assert_eq!(b.text, "echo:2:two");
        assert_eq!(pool.queued(), 0);
        assert_eq!(pool.pending(), 0);

        drop(pool);
        worker.join().unwrap();
    }

    #[test]
    fn worker_error_becomes_model_error() {
        let pool = BrowserPool::with_timeout("test-pool", Duration::from_secs(5));
        let worker_pool = pool.clone();
        let worker = std::thread::spawn(move || {
            if let Some(job) = worker_pool.next_job(Duration::from_secs(2)) {
                worker_pool.submit_result(job.id, Err("WebGPU device lost".into()));
            }
        });
        let err = pool.complete(&request("boom")).unwrap_err();
        assert!(err.to_string().contains("WebGPU device lost"), "{err}");
        worker.join().unwrap();
    }

    #[test]
    fn jobs_carry_the_json_schema() {
        let pool = BrowserPool::with_timeout("test-pool", Duration::from_secs(5));
        let worker_pool = pool.clone();
        let worker = std::thread::spawn(move || {
            let job = worker_pool.next_job(Duration::from_secs(2)).unwrap();
            assert_eq!(job.json_schema.as_deref(), Some("{\"type\":\"object\"}"));
            worker_pool.submit_result(job.id, Ok("done".into()));
        });
        let mut req = request("schema");
        req.json_schema = Some("{\"type\":\"object\"}".into());
        pool.complete(&req).unwrap();
        worker.join().unwrap();

        // Jobs without a schema leave the field out of the JSON.
        let plain = InferJob {
            id: 1,
            system: "s".into(),
            prompt: "p".into(),
            max_tokens: 10,
            temperature: 0.1,
            json_schema: None,
        };
        let encoded = serde_json::to_value(&plain).unwrap();
        assert!(encoded.get("json_schema").is_none());
    }

    #[test]
    fn unknown_job_ids_are_rejected() {
        let pool = BrowserPool::new("test-pool");
        assert!(!pool.submit_result(999, Ok("x".into())));
        assert!(pool.next_job(Duration::from_millis(10)).is_none());
    }
}
