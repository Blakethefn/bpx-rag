use anyhow::{Context, Result};
use std::fs;
use std::io::BufReader;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::pool::WorkerProcess;

mod diagnostics;
mod io;

const START_TIMEOUT: Duration = Duration::from_secs(10);
const KILL_REAP_GRACE: Duration = Duration::from_millis(500);
const POLL: Duration = Duration::from_millis(10);
const WORKER_ENV: &str = "BPX_RAG_MCP_WORKER";
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

pub(super) struct Process {
    child: Child,
    reader: Option<BufReader<UnixStream>>,
    writer: Option<UnixStream>,
    socket: PathBuf,
    terminated: bool,
    startup_error: Option<String>,
    runtime: PathBuf,
}

impl Process {
    pub(super) fn spawn(project_dir: &Path) -> Result<Box<dyn WorkerProcess>> {
        let runtime = super::super::paths::resolve()?;
        let executable = std::env::current_exe().context("locate bpx-rag executable")?;
        Ok(Box::new(Self::spawn_at(
            project_dir,
            &runtime,
            &executable,
            &[],
        )?))
    }

    pub(crate) fn spawn_at(
        project_dir: &Path,
        runtime: &Path,
        executable: &Path,
        envs: &[(std::ffi::OsString, std::ffi::OsString)],
    ) -> Result<Self> {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let socket = runtime.join(format!("bpx-rag-worker-{}-{id}.sock", std::process::id()));
        let mut socket_cleanup = SocketCleanup(Some(socket.clone()));
        let listener = UnixListener::bind(&socket)
            .with_context(|| format!("bind worker socket {}", socket.display()))?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let child = Command::new(executable)
            .env(WORKER_ENV, &socket)
            .env("BPX_RUNTIME_DIR", runtime)
            .envs(envs.iter().cloned())
            .current_dir(project_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .context("start MCP tool worker")?;
        let deadline = Instant::now() + START_TIMEOUT;
        let mut child = child;
        let mut startup_error = None;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break Some(stream),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    match child.try_wait() {
                        Ok(Some(_)) => {
                            startup_error = Some("MCP tool worker exited during startup".into());
                            break None;
                        }
                        Err(error) => {
                            startup_error = Some(format!("check MCP worker startup: {error}"));
                            break None;
                        }
                        Ok(None) => {}
                    }
                    if Instant::now() >= deadline {
                        startup_error =
                            Some("MCP tool worker did not connect within 10 seconds".into());
                        break None;
                    }
                    thread::sleep(POLL);
                }
                Err(error) => {
                    startup_error = Some(format!("accept MCP tool worker: {error}"));
                    break None;
                }
            }
        };
        let (reader, writer) = match stream {
            Some(stream) => match stream.try_clone() {
                Ok(writer) => {
                    socket_cleanup.disarm();
                    (Some(BufReader::new(stream)), Some(writer))
                }
                Err(error) => {
                    startup_error = Some(format!("clone worker socket: {error}"));
                    (None, None)
                }
            },
            None => (None, None),
        };
        Ok(Self {
            child,
            reader,
            writer,
            socket,
            terminated: false,
            startup_error,
            runtime: runtime.to_path_buf(),
        })
    }

    #[cfg(test)]
    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    fn reap(&mut self) -> bool {
        match self.child.try_wait() {
            Ok(Some(_)) => {
                self.cleanup();
                true
            }
            Ok(None) => false,
            Err(error) => {
                eprintln!("[bpx-rag] MCP worker reap check failed: {error}");
                false
            }
        }
    }

    fn cleanup(&mut self) {
        let _ = fs::remove_file(&self.socket);
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.terminate();
        let deadline = Instant::now() + KILL_REAP_GRACE;
        while Instant::now() < deadline {
            if self.reap() {
                return;
            }
            thread::sleep(POLL);
        }
        self.cleanup();
    }
}

impl Process {
    pub(super) fn diagnose(&self, context: String) {
        diagnostics::capture_async(&self.runtime, self.child.id(), context);
    }
}

#[cfg(test)]
mod tests;

struct SocketCleanup(Option<PathBuf>);

impl SocketCleanup {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}
