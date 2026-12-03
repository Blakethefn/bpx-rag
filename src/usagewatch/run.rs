use std::fs::{self, File, OpenOptions};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::usagewatch::config;
use crate::usagewatch::refresh;
use crate::usagewatch::store::Store;

const DEFAULT_REFRESH: Duration = Duration::from_secs(300);
const MIN_REFRESH: Duration = Duration::from_secs(60);

pub fn run() -> Result<()> {
    let store = Store::open()?;
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(store.run_lock())
        .with_context(|| format!("failed to open {}", store.run_lock().display()))?;
    if !try_lock(&file)? {
        return Ok(());
    }
    let parent = match parent_process() {
        Ok(parent) => parent,
        Err(error) => {
            eprintln!("[usagewatch] cannot read the parent process, exiting: {error:#}");
            return Ok(());
        }
    };
    while parent_alive(parent) {
        if let Err(error) = refresh::refresh() {
            eprintln!("[usagewatch] refresh failed: {error:#}");
        }
        if !sleep_parent(parent, refresh_delay()) {
            break;
        }
    }
    Ok(())
}

fn try_lock(file: &File) -> Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(std::fs::TryLockError::WouldBlock) => Ok(false),
        Err(std::fs::TryLockError::Error(error)) => Err(error).context("failed to lock run.lock"),
    }
}

fn refresh_delay() -> Duration {
    match config::load() {
        Ok(loaded) => Duration::from_secs(loaded.refresh_secs).max(MIN_REFRESH),
        Err(error) => {
            eprintln!("[usagewatch] using the default refresh interval: {error:#}");
            DEFAULT_REFRESH
        }
    }
}

#[derive(Clone, Copy)]
struct Parent {
    pid: u32,
    started_at: u64,
}

fn parent_process() -> Result<Parent> {
    let pid = parent_pid()?;
    let started_at = start_time(pid)?;
    Ok(Parent { pid, started_at })
}

fn parent_pid() -> Result<u32> {
    let text = fs::read_to_string("/proc/self/status")
        .context("failed to read /proc/self/status")?;
    text.lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .and_then(|rest| rest.trim().parse().ok())
        .context("failed to parse PPid from /proc/self/status")
}

fn start_time(pid: u32) -> Result<u64> {
    let path = format!("/proc/{pid}/stat");
    let line = fs::read_to_string(&path).with_context(|| format!("failed to read {path}"))?;
    let fields = fields_after_comm(&line).unwrap_or_default();
    start_field(&fields).with_context(|| format!("failed to parse starttime in {path}"))
}

fn parent_alive(parent: Parent) -> bool {
    parent.pid > 1
        && fs::read_to_string(format!("/proc/{}/stat", parent.pid))
            .is_ok_and(|line| parent_stat_alive(&line, parent.started_at))
}

/// starttime is field 22 of /proc/<pid>/stat. Field 3 (state) is index 0 after the comm.
const STARTTIME_INDEX: usize = 19;

/// The comm is wrapped in parens and may contain ')', so split at the last one.
fn fields_after_comm(stat_line: &str) -> Option<Vec<&str>> {
    let (_, rest) = stat_line.rsplit_once(')')?;
    Some(rest.split_whitespace().collect())
}

fn start_field(fields: &[&str]) -> Option<u64> {
    fields.get(STARTTIME_INDEX)?.parse().ok()
}

pub(crate) fn parent_stat_alive(stat_line: &str, started_at: u64) -> bool {
    let Some(fields) = fields_after_comm(stat_line) else {
        return false;
    };
    let exited = matches!(fields.first(), Some(&("Z" | "X")));
    !exited && start_field(&fields) == Some(started_at)
}

fn sleep_parent(parent: Parent, total: Duration) -> bool {
    let step = Duration::from_millis(200);
    let mut left = total;
    loop {
        if !parent_alive(parent) {
            return false;
        }
        if left.is_zero() {
            return true;
        }
        let slice = if left < step { left } else { step };
        thread::sleep(slice);
        left = left.saturating_sub(slice);
    }
}

#[cfg(test)]
mod tests;
