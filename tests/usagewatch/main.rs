use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::{tempdir, TempDir};

mod handoff;
mod hook;
mod refresh;
mod board;
mod gate;
mod run;

struct Env {
    _temp: TempDir,
    project: PathBuf,
    state: PathBuf,
    config: PathBuf,
    xdg: PathBuf,
    marker: PathBuf,
}

fn env() -> Env {
    let temp = tempdir().expect("temp dir");
    let root = temp.path().to_path_buf();
    let env = Env {
        project: root.join("project"),
        state: root.join("state"),
        config: root.join("config"),
        xdg: root.join("xdg"),
        marker: root.join("marker"),
        _temp: temp,
    };
    fs::create_dir_all(&env.project).expect("project dir");
    fs::create_dir_all(&env.state).expect("state dir");
    fs::create_dir_all(&env.config).expect("config dir");
    env
}

fn command(env: &Env) -> Command {
    let mut command = Command::new(std::env::var("CARGO_BIN_EXE_bpx-rag").expect("bin path"));
    command
        .current_dir(&env.project)
        .env("XDG_CONFIG_HOME", env.xdg.join("config"))
        .env("XDG_DATA_HOME", env.xdg.join("data"))
        .env("XDG_CACHE_HOME", env.xdg.join("cache"))
        .env("USAGEWATCH_STATE_DIR", &env.state)
        .env("USAGEWATCH_CONFIG_DIR", &env.config)
        .env_remove("USAGEWATCH_MODE")
        .env_remove("USAGEWATCH_SERVICE")
        .env_remove("HF_HOME");
    command
}

fn run(env: &Env, args: &[&str]) -> Output {
    command(env).args(args).output().expect("run bpx-rag")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn wait_for(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    condition()
}
