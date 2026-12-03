use std::env;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use chrono::Utc;

use crate::usagewatch::board;
use crate::usagewatch::config;
use crate::usagewatch::decide::{self, Action};
use crate::usagewatch::store::Store;

pub fn move_task() -> Result<()> {
    let config = config::load()?;
    let mode = config::resolve_mode(&config)?;
    let store = Store::open()?;
    let now = Utc::now();
    let board = store.load()?;
    if board::is_stale(&board.retrieved_at, now, config.stale_secs) {
        bail!("board is stale");
    }
    let service = config::requested_service()?;
    let handoff = store.handoff();
    let decision = decide::decide(&decide::Input {
        board: &board,
        mode,
        warn_pct: config.warn_pct,
        checkpoint_pct: config.checkpoint_pct,
        stale_secs: config.stale_secs,
        service: service.as_deref(),
        handoff: &handoff,
        now,
    });
    if decision.action != Action::Move {
        return Ok(());
    }
    let destination = decision.destination.context("move destination missing")?;
    let argv = config
        .command(&destination)
        .context("no move command")?
        .to_vec();
    let program = argv.first().context("move command is empty")?;
    if !command_exists(program) {
        bail!("destination binary {program} is missing");
    }
    let text = fs::read_to_string(&handoff)
        .with_context(|| format!("failed to read {}", handoff.display()))?;
    if text.trim().is_empty() {
        bail!("handoff note is empty");
    }
    let Some(lock_path) = take_lock(&store, &text)? else {
        return Ok(());
    };
    spawn(&argv, &text, &destination, &lock_path)
}

fn spawn(argv: &[String], text: &str, destination: &str, lock_path: &Path) -> Result<()> {
    let mut command = Command::new(&argv[0]);
    if argv.len() > 1 {
        command.args(&argv[1..]);
    }
    command.arg(positional(text));
    command.stdin(Stdio::null());
    command.stdout(Stdio::null());
    command.stderr(Stdio::null());
    match command.spawn() {
        Ok(child) => {
            println!("{destination} {}", child.id());
            Ok(())
        }
        Err(error) => {
            let _ = fs::remove_file(lock_path);
            Err(error).with_context(|| format!("failed to spawn {}", argv[0]))
        }
    }
}

/// A handoff that starts with `-` would be read by the destination CLI as an option.
/// A leading space keeps it a positional argument.
pub(crate) fn positional(text: &str) -> String {
    if text.starts_with('-') {
        format!(" {text}")
    } else {
        text.to_string()
    }
}

fn take_lock(store: &Store, contents: &str) -> Result<Option<PathBuf>> {
    let dir = store.move_locks();
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let path = dir.join(contents_hash(contents.as_bytes()));
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            let _ = file.write_all(b"1\n");
            Ok(Some(path))
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(error).context("failed to lock handoff"),
    }
}

fn command_exists(argv0: &str) -> bool {
    let path = Path::new(argv0);
    if argv0.contains('/') {
        return path.is_file();
    }
    let Ok(paths) = env::var("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| dir.join(argv0).is_file())
}

fn contents_hash(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests;
