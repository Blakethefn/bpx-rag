use std::path::Path;

use super::{
    config, process,
    store::{self, Job, Store},
    submit,
};
use crate::cli::AgentsAction;
use anyhow::Result;

pub fn status(id: &str) -> Result<Job> {
    Ok(get(id)?.job)
}
pub fn result(id: &str) -> Result<Job> {
    status(id)
}

pub fn list() -> Result<Vec<Job>> {
    let store = Store::open()?;
    let _lock = store.lock()?;
    reconcile(&store)?;
    Ok(store
        .list()?
        .into_iter()
        .take(50)
        .map(|record| record.job)
        .collect())
}

pub fn cancel(id: &str) -> Result<Job> {
    let store = Store::open()?;
    let _lock = store.lock()?;
    let mut record = store.load(id)?;
    if record.job.status == "running" || record.job.status == "queued" {
        record.job.status = "cancelling".into();
        record.job.error = Some("cancellation requested".into());
        store.save(&record)?;
        process::terminate_recorded(record.process_pid, record.process_started);
    }
    Ok(record.job)
}

fn get(id: &str) -> Result<store::Record> {
    let store = Store::open()?;
    let _lock = store.lock()?;
    reconcile(&store)?;
    store.load(id)
}

pub(super) fn reconcile(store: &Store) -> Result<()> {
    let config = config::load()?;
    for mut record in store.list()? {
        if !matches!(record.job.status.as_str(), "running" | "cancelling") {
            continue;
        }
        let expired = store::expired(&record.job.created_at, config.timeout_secs);
        let worker_alive = match (record.worker_pid, record.worker_started) {
            (Some(pid), Some(started)) => process::process_start(pid) == Some(started),
            (Some(pid), None) => process::process_start(pid).is_some(),
            (None, _) => false,
        };
        if record.job.status == "running" && expired {
            record.job.status = "cancelling".into();
            record.job.error = Some("worker exceeded configured timeout".into());
            process::terminate_recorded(record.process_pid, record.process_started);
            store.save(&record)?;
        } else if record.job.status == "running" && !worker_alive {
            record.job.status = "cancelling".into();
            record.job.error = Some("worker process exited before saving a result".into());
            process::terminate_recorded(record.process_pid, record.process_started);
            process::terminate_worker(record.worker_pid, record.worker_started);
            store.save(&record)?;
        } else if record.job.status == "cancelling" {
            process::terminate_recorded(record.process_pid, record.process_started);
            let group_alive = record.process_pid.is_some_and(process::group_alive);
            if !worker_alive && !group_alive {
                let timed_out =
                    record.job.error.as_deref() == Some("worker exceeded configured timeout");
                record.job.status = if timed_out
                    || record.job.error.as_deref()
                        == Some("worker process exited before saving a result")
                {
                    "failed"
                } else {
                    "cancelled"
                }
                .into();
                record.job.finished_at = Some(store::stamp());
                store.save(&record)?;
            }
        }
    }
    Ok(())
}

pub fn dispatch(action: AgentsAction, workspace: &Path) -> Result<()> {
    match action {
        AgentsAction::Submit {
            task,
            service,
            mode,
        } => println!(
            "{}",
            serde_json::to_string(&submit(&task, Some(&service), workspace, mode)?)?
        ),
        AgentsAction::Status => println!("{}", serde_json::to_string(&list()?)?),
        AgentsAction::Result { id } => println!("{}", serde_json::to_string(&result(&id)?)?),
        AgentsAction::Cancel { id } => println!("{}", serde_json::to_string(&cancel(&id)?)?),
        AgentsAction::Worker { id } => super::runner::run(&id)?,
    }
    Ok(())
}
