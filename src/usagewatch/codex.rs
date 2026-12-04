use std::path::PathBuf;

use anyhow::Result;
use chrono::{DateTime, Utc};

use crate::usagewatch::board::{self, Service, Status};
use crate::usagewatch::paths;
use crate::usagewatch::rollout;

pub fn fetch(previous: Option<&Service>, now: DateTime<Utc>, stale_secs: u64) -> Result<Service> {
    if let Some(path) = paths::env_path("USAGEWATCH_CODEX_FIXTURE") {
        return crate::usagewatch::fixture::service(&path, "codex", now);
    }
    match remote(previous, now, stale_secs) {
        Ok(service) => Ok(service),
        Err(error) => Ok(board::keep(previous, "codex", now, stale_secs, &error)),
    }
}

fn remote(
    previous: Option<&Service>,
    now: DateTime<Utc>,
    stale_secs: u64,
) -> Result<Service, String> {
    let root = codex_home().join("sessions");
    let Some(path) = rollout::newest(&root) else {
        return Ok(board::remembered(
            previous,
            "codex",
            now,
            stale_secs,
            "codex session not found",
        ));
    };
    match rollout::last_snapshot(&path).map_err(|error| error.to_string())? {
        Some(snapshot) => {
            let mut service = board::live("codex", snapshot.windows, now);
            let stale_window = i64::try_from(stale_secs).unwrap_or(i64::MAX);
            match snapshot.sampled_at {
                Some(sampled_at)
                    if sampled_at <= now
                        && now.signed_duration_since(sampled_at).num_seconds() <= stale_window =>
                {
                    service.retrieved_at = Some(board::stamp(sampled_at));
                    Ok(service)
                }
                Some(sampled_at) => {
                    service.status = Status::Stale;
                    service.retrieved_at = Some(board::stamp(sampled_at));
                    service.error = Some("Codex usage snapshot is stale or future-dated".into());
                    Ok(service)
                }
                None => {
                    service.status = Status::Stale;
                    service.retrieved_at = None;
                    service.error = Some("Codex usage snapshot has no timestamp".into());
                    Ok(service)
                }
            }
        }
        None => Ok(board::remembered(
            previous,
            "codex",
            now,
            stale_secs,
            "codex rate limits not found",
        )),
    }
}

fn codex_home() -> PathBuf {
    paths::env_path("CODEX_HOME").unwrap_or_else(|| paths::home().join(".codex"))
}
