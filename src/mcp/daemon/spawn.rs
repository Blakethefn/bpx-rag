use anyhow::{Context, Result};
use std::fs::OpenOptions;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use super::paths;
use super::DAEMON_ENV;

pub(super) fn detach(runtime: &Path) -> Result<()> {
    let executable = std::env::current_exe().context("locate the bpx-rag binary")?;
    let log_path = paths::log(runtime);
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("open {}", log_path.display()))?;
    let mut command = Command::new(executable);
    command.args(std::env::args_os().skip(1));
    command.env(DAEMON_ENV, "1");
    command.env("BPX_RUNTIME_DIR", runtime);
    command.stdin(Stdio::null());
    command.stdout(Stdio::null());
    command.stderr(Stdio::from(log));
    if let Ok(current) = std::env::current_dir() {
        command.current_dir(current);
    }
    // SAFETY: pre_exec runs in the forked child before exec. detach_session
    // only calls setsid, fork, and _exit, which are async-signal-safe. The
    // grandchild is reparented to init, so it is not a child of the proxy
    // and is not killed when that session closes. Stdin is null, so the
    // client closing its pipe does not reach the daemon.
    unsafe {
        command.pre_exec(detach_session);
    }
    let mut child = command.spawn().context("start the bpx-rag daemon")?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn detach_session() -> io::Result<()> {
    extern "C" {
        fn setsid() -> i32;
        fn fork() -> i32;
        fn _exit(status: i32) -> !;
    }
    // SAFETY: these three calls are async-signal-safe and run only in the
    // forked child. The intermediate process exits so the process that execs
    // the daemon is not in the proxy's process tree.
    unsafe {
        if setsid() == -1 {
            return Err(io::Error::last_os_error());
        }
        match fork() {
            0 => Ok(()),
            pid if pid > 0 => _exit(0),
            _ => Err(io::Error::last_os_error()),
        }
    }
}
