//! In-process async job store for non-blocking MCP tools.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static JOB_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Error,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Error => "error",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Error)
    }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub status: JobStatus,
    pub created_unix_ms: u64,
    pub updated_unix_ms: u64,
    pub result: Option<Value>,
    pub error: Option<String>,
}

impl Job {
    pub fn to_json(&self) -> Value {
        json!({
            "ok": self.status != JobStatus::Error,
            "job_id": self.id,
            "name": self.name,
            "status": self.status.as_str(),
            "created_unix_ms": self.created_unix_ms,
            "updated_unix_ms": self.updated_unix_ms,
            "result": self.result,
            "error": self.error,
            "done": self.status.is_terminal(),
        })
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone, Default)]
pub struct JobStore {
    inner: Arc<Mutex<HashMap<String, Job>>>,
}

impl JobStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a blocking job on a dedicated thread. Returns the queued job JSON immediately.
    pub fn start<F>(&self, name: impl Into<String>, work: F) -> Value
    where
        F: FnOnce() -> Result<Value, String> + Send + 'static,
    {
        let id = format!("job-{}", JOB_SEQ.fetch_add(1, Ordering::Relaxed));
        let name = name.into();
        let ts = now_ms();
        let job = Job {
            id: id.clone(),
            name: name.clone(),
            status: JobStatus::Queued,
            created_unix_ms: ts,
            updated_unix_ms: ts,
            result: None,
            error: None,
        };
        {
            let mut map = self.inner.lock().expect("job store lock");
            map.insert(id.clone(), job.clone());
        }

        let store = self.clone();
        let job_id = id.clone();
        thread::Builder::new()
            .name(format!("ha-job-{name}"))
            .spawn(move || {
                store.set_status(&job_id, JobStatus::Running, None, None);
                match work() {
                    Ok(v) => store.set_status(&job_id, JobStatus::Done, Some(v), None),
                    Err(e) => store.set_status(&job_id, JobStatus::Error, None, Some(e)),
                }
            })
            .expect("spawn ha job thread");

        job.to_json()
    }

    fn set_status(
        &self,
        id: &str,
        status: JobStatus,
        result: Option<Value>,
        error: Option<String>,
    ) {
        let mut map = self.inner.lock().expect("job store lock");
        if let Some(job) = map.get_mut(id) {
            job.status = status;
            job.updated_unix_ms = now_ms();
            if result.is_some() {
                job.result = result;
            }
            if error.is_some() {
                job.error = error;
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<Job> {
        self.inner.lock().expect("job store lock").get(id).cloned()
    }

    pub fn list(&self) -> Vec<Job> {
        let mut jobs: Vec<_> = self
            .inner
            .lock()
            .expect("job store lock")
            .values()
            .cloned()
            .collect();
        jobs.sort_by_key(|job| std::cmp::Reverse(job.created_unix_ms));
        jobs
    }

    /// Block until terminal or timeout. Returns latest job snapshot.
    pub fn await_job(&self, id: &str, timeout_ms: u64, poll_ms: u64) -> Result<Job, String> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1));
        let poll = Duration::from_millis(poll_ms.clamp(50, 5_000));
        loop {
            let Some(job) = self.get(id) else {
                return Err(format!("unknown job_id: {id}"));
            };
            if job.status.is_terminal() {
                return Ok(job);
            }
            if Instant::now() >= deadline {
                return Ok(job); // still running — caller sees status
            }
            thread::sleep(poll);
        }
    }
}
