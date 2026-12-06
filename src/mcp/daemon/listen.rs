use anyhow::{Context, Result};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

use super::{paths, session, worker::pool::WorkerPool};
use crate::db;

pub(crate) fn listen(project_dir: &Path) -> Result<()> {
    serve_at(&paths::resolve()?, project_dir)
}

pub(crate) fn serve_at(runtime: &Path, project_dir: &Path) -> Result<()> {
    db::create_private_dir(runtime)?;
    let socket = paths::socket(runtime);
    let listener = bind_listener(&socket)?;
    let workers = Arc::new(WorkerPool::start(project_dir));
    let sessions = Arc::new(AtomicUsize::new(0));
    let _cleanup = SocketFile(socket);
    for incoming in listener.incoming() {
        let stream = match incoming {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("[bpx-rag] accept: {error}");
                continue;
            }
        };
        if !reserve_session(&sessions) {
            eprintln!("[bpx-rag] client limit reached; rejecting connection");
            continue;
        }
        let workers = Arc::clone(&workers);
        let sessions = Arc::clone(&sessions);
        let project = project_dir.to_path_buf();
        thread::spawn(move || {
            let _session = SessionCount(sessions);
            if let Err(error) = session::serve(stream, &project, &workers) {
                eprintln!("[bpx-rag] client: {error:#}");
            }
        });
    }
    Ok(())
}

const MAX_SESSIONS: usize = 64;

fn reserve_session(sessions: &AtomicUsize) -> bool {
    sessions
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
            (current < MAX_SESSIONS).then_some(current + 1)
        })
        .is_ok()
}

struct SessionCount(Arc<AtomicUsize>);

impl Drop for SessionCount {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn bind_listener(path: &Path) -> Result<UnixListener> {
    if let Some(listener) = try_bind(path)? {
        return Ok(listener);
    }
    if UnixStream::connect(path).is_ok() {
        anyhow::bail!("bpx-rag daemon is already listening on {}", path.display());
    }
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("remove stale socket {}", path.display()));
        }
    }
    try_bind(path)?.with_context(|| format!("bind {}", path.display()))
}

fn try_bind(path: &Path) -> Result<Option<UnixListener>> {
    match UnixListener::bind(path) {
        Ok(listener) => {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                .with_context(|| format!("restrict {}", path.display()))?;
            Ok(Some(listener))
        }
        Err(error) if error.kind() == ErrorKind::AddrInUse => Ok(None),
        Err(error) => Err(error).with_context(|| format!("bind {}", path.display())),
    }
}

struct SocketFile(PathBuf);

impl Drop for SocketFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
