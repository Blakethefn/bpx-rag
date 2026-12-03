use std::path::PathBuf;

use anyhow::Result;
use chrono::{DateTime, Utc};

use crate::usagewatch::board::{self, Service};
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
    match rollout::last_windows(&path).map_err(|error| error.to_string())? {
        Some(windows) => Ok(board::live("codex", windows, now)),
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
