use std::path::Path;
use std::process::{Command, Output};

pub fn run_cli(
    project_dir: &Path,
    config_home: &Path,
    data_home: &Path,
    cache_home: &Path,
    args: &[&str],
) -> Output {
    Command::new(std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap())
        .args(args)
        .current_dir(project_dir)
        .env("XDG_CONFIG_HOME", config_home)
        .env("XDG_DATA_HOME", data_home)
        .env("XDG_CACHE_HOME", cache_home)
        .env_remove("HF_HOME")
        .output()
        .unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// Keeps a `serve` child away from the user's real daemon, runtime files, home
/// directory, and usage credentials. Returns a guard that stops the daemon the
/// child started when it is dropped.
#[allow(dead_code)]
pub fn isolate_serve(command: &mut Command, root: &Path) -> Daemon {
    let runtime = root.join("runtime");
    let home = root.join("home");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    command
        .env("BPX_RUNTIME_DIR", &runtime)
        .env("HOME", &home)
        .env_remove("XDG_STATE_HOME")
        .env_remove("CODEX_HOME");
    Daemon { runtime }
}

/// Stops the daemon started for one isolated runtime directory. The daemon is
/// detached and never exits on its own, so tests must stop it.
#[allow(dead_code)]
pub struct Daemon {
    runtime: std::path::PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let runtime = format!("BPX_RUNTIME_DIR={}", self.runtime.display());
        let Ok(entries) = std::fs::read_dir("/proc") else {
            eprintln!(
                "warning: cannot read /proc, so the test daemon in {} was not stopped",
                self.runtime.display()
            );
            return;
        };
        for entry in entries.flatten() {
            let Some(pid) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if pid.parse::<u32>().is_err() {
                continue;
            }
            let Ok(environ) = std::fs::read(entry.path().join("environ")) else {
                continue;
            };
            let vars: Vec<&[u8]> = environ.split(|byte| *byte == 0).collect();
            let ours = vars.contains(&runtime.as_bytes())
                && vars.contains(&b"BPX_RAG_DAEMON=1".as_slice());
            if ours {
                let _ = Command::new("kill").arg(&pid).status();
            }
        }
    }
}
