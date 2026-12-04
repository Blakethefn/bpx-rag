mod command;
mod child;
mod config;
mod jobs;
mod output;
mod process;
mod runner;
mod store;

use std::thread;
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::cli::AgentsMode;
use anyhow::{bail, Context, Result};
use chrono::Utc;
use store::{Job, Record, Store};

pub use jobs::{cancel, dispatch, result, status};

pub type Mode = AgentsMode;
const MAX_TASK_BYTES: usize = 65_536;
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

pub fn submit(task: &str, service: Option<&str>, workspace: &Path, mode: Mode) -> Result<Job> {
    if std::env::var_os("BPX_RAG_AGENT_WORKER").is_some() {
        bail!("agent workers cannot submit nested jobs");
    }
    let config = config::load()?;
    if !config.enabled {
        bail!(
            "agent delegation is disabled; enable it in agents/config.toml and restart the daemon"
        );
    }
    let task = task.trim();
    if task.is_empty() || task.len() > MAX_TASK_BYTES {
        bail!("task must contain 1 to {MAX_TASK_BYTES} bytes");
    }
    if !workspace.is_absolute() || !workspace.is_dir() {
        bail!("workspace must be an existing absolute directory");
    }
    let workspace = workspace.canonicalize().context("resolve workspace")?;
    let eligible = crate::usagewatch::eligible_services(None)?;
    let store = Store::open()?;
    let _lock = store.lock()?;
    let now = Utc::now();
    jobs::reconcile(&store)?;
    let active: Vec<_> = store
        .list()?
        .into_iter()
        .filter(|record| matches!(record.job.status.as_str(), "running" | "cancelling"))
        .collect();
    if active.len() >= config.max_parallel {
        bail!(
            "global agent worker limit reached ({})",
            config.max_parallel
        );
    }
    let explicit = service.filter(|name| *name != "auto");
    if let Some(name) = explicit {
        if !eligible.iter().any(|candidate| candidate == name) {
            bail!("service {name} has stale, unavailable, or insufficient usage headroom");
        }
    }
    let selected = match explicit {
        Some(name) => name.to_string(),
        None => eligible
            .iter()
            .min_by_key(|candidate| {
                let service = candidate.as_str();
                (
                    active
                        .iter()
                        .filter(|job| job.job.service == service)
                        .count(),
                    eligible
                        .iter()
                        .position(|name| name == service)
                        .unwrap_or(usize::MAX),
                )
            })
            .cloned()
            .context("no eligible worker service")?,
    };
    let provider_active = active
        .iter()
        .filter(|job| job.job.service == selected)
        .count();
    if provider_active >= config.per_service_max {
        bail!(
            "{selected} worker limit reached ({})",
            config.per_service_max
        );
    }
    if mode == Mode::Edit
        && active
            .iter()
            .any(|job| job.job.mode == "edit" && job.workspace == workspace)
    {
        bail!("an edit worker is already active in this workspace");
    }
    let id = id(now.timestamp_millis());
    let job = Job {
        id: id.clone(),
        service: selected.clone(),
        mode: mode_name(mode).into(),
        status: "running".into(),
        created_at: now.to_rfc3339(),
        finished_at: None,
        result: None,
        error: None,
    };
    let mut record = Record {
        job,
        task: task.to_string(),
        workspace,
        worker_pid: None,
        worker_started: None,
        process_pid: None,
        process_started: None,
    };
    store.save(&record)?;
    let executable = std::env::current_exe().context("locate bpx-rag executable")?;
    let mut worker = Command::new(executable);
    worker
        .args(["agents", "worker", &id])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    process::detach(&mut worker);
    match worker.spawn() {
        Ok(mut worker) => {
            record.worker_pid = Some(worker.id());
            record.worker_started = process::process_start(worker.id());
            store.save(&record)?;
            thread::spawn(move || {
                let _ = worker.wait();
            });
        }
        Err(error) => {
            record.job.status = "failed".into();
            record.job.finished_at = Some(store::stamp());
            record.job.error = Some(format!("failed to start worker process: {error}"));
            store.save(&record)?;
            return Err(error).context("start agent worker process");
        }
    }
    Ok(record.job)
}

fn id(now: i64) -> String {
    format!(
        "{}-{}-{}",
        now,
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Read => "read",
        Mode::Edit => "edit",
    }
}
