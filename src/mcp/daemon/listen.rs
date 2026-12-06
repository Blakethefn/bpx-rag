use anyhow::{Context, Result};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::thread;

use super::{paths, session};
use crate::db;

pub(crate) fn listen(project_dir: &Path) -> Result<()> {
    serve_at(&paths::resolve()?, project_dir)
}

pub(crate) fn serve_at(runtime: &Path, project_dir: &Path) -> Result<()> {
    db::create_private_dir(runtime)?;
    let socket = paths::socket(runtime);
    let listener = bind_listener(&socket)?;
    let app = Arc::new(Mutex::new(None));
    let search_busy = Arc::new(AtomicBool::new(false));
    let _cleanup = SocketFile(socket);
    for incoming in listener.incoming() {
        let stream = match incoming {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("[bpx-rag] accept: {error}");
                continue;
            }
        };
        let app = Arc::clone(&app);
        let search_busy = Arc::clone(&search_busy);
        let project = project_dir.to_path_buf();
        thread::spawn(move || {
            if let Err(error) = session::serve(stream, &project, &app, &search_busy) {
                eprintln!("[bpx-rag] client: {error:#}");
            }
        });
    }
    Ok(())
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
