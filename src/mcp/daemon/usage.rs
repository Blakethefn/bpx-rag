use anyhow::{Context, Result};
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use super::paths;

pub(crate) fn start_usagewatch() {
    let loaded = crate::usagewatch::config::load();
    if let Err(error) = &loaded {
        eprintln!("[bpx-rag] usagewatch: {error:#}");
    }
    if !enabled_at_start(loaded) {
        return;
    }
    let executable = match std::env::current_exe().context("locate the bpx-rag binary") {
        Ok(path) => path,
        Err(error) => {
            eprintln!("[bpx-rag] usagewatch: {error:#}");
            return;
        }
    };
    let log_path = match resolved_log() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("[bpx-rag] usagewatch: {error:#}");
            return;
        }
    };
    if let Err(error) = spawn(&executable, &log_path) {
        eprintln!("[bpx-rag] usagewatch: {error:#}");
    }
}

pub(super) fn enabled_at_start(loaded: Result<crate::usagewatch::config::Config>) -> bool {
    matches!(loaded, Ok(config) if config.enabled)
}

fn resolved_log() -> Result<PathBuf> {
    Ok(log_path(&paths::resolve()?))
}

fn log_path(runtime: &Path) -> PathBuf {
    paths::log(runtime).with_file_name("usagewatch.log")
}

fn spawn(executable: &Path, log_path: &Path) -> Result<()> {
    let stdout = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .with_context(|| format!("open {}", log_path.display()))?;
    let stderr = stdout.try_clone().context("duplicate the usagewatch log")?;
    let mut child = Command::new(executable)
        .args(["usagewatch", "run"])
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .with_context(|| format!("start {}", executable.display()))?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests;
