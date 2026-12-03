use std::fs::{self, File, OpenOptions};
use std::path::Path;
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
    let parent = parent_pid();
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

fn parent_pid() -> u32 {
    let Ok(text) = fs::read_to_string("/proc/self/status") else {
        return 1;
    };
    text.lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .and_then(|rest| rest.trim().parse().ok())
        .unwrap_or(1)
}

fn parent_alive(pid: u32) -> bool {
    pid > 1 && Path::new(&format!("/proc/{pid}")).exists()
}

fn sleep_parent(parent: u32, total: Duration) -> bool {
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
