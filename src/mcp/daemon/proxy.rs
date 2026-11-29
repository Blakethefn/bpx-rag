use anyhow::{Context, Result};
use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use super::{forward, paths, spawn};
use crate::db;
use crate::knowledge::lock::FileLock;

const START_WAIT: Duration = Duration::from_secs(10);
const START_POLL: Duration = Duration::from_millis(20);
/// Linux `ENOTSOCK`. A leftover non-socket file is not a live daemon.
const ENOTSOCK: i32 = 88;

pub(crate) fn run(_project_dir: &Path) -> Result<()> {
    let runtime = paths::resolve()?;
    let stream = connect_or_start(&runtime, || spawn::detach(&runtime))?;
    forward::bridge(std::io::stdin(), std::io::stdout(), stream)
}

pub(crate) fn connect_or_start(
    runtime: &Path,
    spawn: impl Fn() -> Result<()>,
) -> Result<UnixStream> {
    db::create_private_dir(runtime)?;
    let socket = paths::socket(runtime);
    if let Some(stream) = connect_live(&socket)? {
        return Ok(stream);
    }
    let _lock = FileLock::acquire(&paths::lock(runtime))?;
    if let Some(stream) = connect_live(&socket)? {
        return Ok(stream);
    }
    replace_stale(&socket)?;
    spawn()?;
    wait_for(&socket)
}

fn connect_live(path: &Path) -> Result<Option<UnixStream>> {
    match UnixStream::connect(path) {
        Ok(stream) => Ok(Some(stream)),
        Err(error) if not_listening(&error) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("connect {}", path.display())),
    }
}

fn replace_stale(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("remove stale socket {}", path.display())),
    }
}

fn wait_for(path: &Path) -> Result<UnixStream> {
    let deadline = Instant::now() + START_WAIT;
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => return Ok(stream),
            Err(error) if not_listening(&error) && Instant::now() < deadline => {
                thread::sleep(START_POLL);
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("daemon did not accept {}", path.display()));
            }
        }
    }
}

fn not_listening(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound
            | ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::AddrNotAvailable
    ) || error.raw_os_error() == Some(ENOTSOCK)
}
