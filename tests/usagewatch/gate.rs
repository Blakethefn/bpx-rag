use std::fs;
use std::process::{Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use serde_json::Value;

use super::{command, env, run, stdout, text, wait_for, Env};

const HANDOFF: &str = "# Handoff\n\nGoal: finish the port.\nNext action: run the tests.\n";
const RUN_DEADLINE: Duration = Duration::from_secs(3);

fn write_board(env: &Env, claude_pct: f64, codex_pct: f64) {
    let now = Utc::now().to_rfc3339();
    let board = format!(
        concat!(
            "{{\"retrieved_at\":\"{now}\",\"services\":[",
            "{{\"name\":\"claude\",\"status\":\"live\",\"error\":null,",
            "\"retrieved_at\":\"{now}\",\"windows\":[{{\"name\":\"5h\",\"used_pct\":{claude_pct:.1}}}]}},",
            "{{\"name\":\"codex\",\"status\":\"live\",\"error\":null,",
            "\"retrieved_at\":\"{now}\",\"windows\":[{{\"name\":\"5h\",\"used_pct\":{codex_pct:.1}}}]}},",
            "{{\"name\":\"cursor\",\"status\":\"unavailable\",\"error\":null,\"windows\":[]}}",
            "]}}"
        ),
        now = now,
        claude_pct = claude_pct,
        codex_pct = codex_pct
    );
    fs::write(env.state.join("board.json"), board).expect("write board");
}

fn write_config(env: &Env, body: &str) {
    fs::write(env.config.join("config.toml"), body).expect("write config");
}

fn write_handoff(env: &Env) {
    fs::write(env.state.join("handoff.md"), HANDOFF).expect("write handoff");
}

fn move_config(env: &Env, extra: &str) -> String {
    format!(
        "{extra}\n[move]\nclaude = [\"sh\", \"-c\", \"echo moved >> '{}'\"]\n",
        env.marker.display()
    )
}

fn decision(env: &Env) -> Value {
    let output = run(env, &["usagewatch", "decide"]);
    assert!(output.status.success(), "{}", text(&output));
    serde_json::from_str(&stdout(&output)).expect("decide prints JSON")
}

fn action(env: &Env) -> String {
    decision(env)["action"]
        .as_str()
        .expect("decision has a string action")
        .to_string()
}

fn run_bounded(env: &Env, args: &[&str]) -> Option<Output> {
    let mut child = command(env)
        .env("HOME", env.xdg.join("home"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn bpx-rag");
    let deadline = Instant::now() + RUN_DEADLINE;
    loop {
        if child.try_wait().expect("poll bpx-rag").is_some() {
            return Some(child.wait_with_output().expect("collect bpx-rag output"));
        }
        if Instant::now() >= deadline {
            child.kill().expect("kill bpx-rag");
            child.wait().expect("reap bpx-rag");
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn decide_is_quiet_by_default_even_at_checkpoint_level() {
    let env = env();
    write_board(&env, 90.0, 10.0);

    assert_eq!(action(&env), "quiet");
}

#[test]
fn decide_is_quiet_when_config_disables_usagewatch() {
    let env = env();
    write_config(&env, "enabled = false\n");
    write_board(&env, 90.0, 10.0);

    assert_eq!(action(&env), "quiet");
}

#[test]
fn decide_returns_checkpoint_when_config_enables_usagewatch() {
    let env = env();
    write_config(&env, "enabled = true\n");
    write_board(&env, 90.0, 10.0);

    assert_eq!(action(&env), "checkpoint");
}

#[test]
fn run_exits_without_polling_when_disabled() {
    let env = env();
    write_board(&env, 90.0, 10.0);
    let before = fs::read(env.state.join("board.json")).expect("read board");

    let output = run_bounded(&env, &["usagewatch", "run"])
        .expect("usagewatch run must exit promptly when disabled");

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let after = fs::read(env.state.join("board.json")).expect("read board");
    assert_eq!(after, before, "disabled run rewrote board.json");
}

#[test]
fn move_does_not_spawn_when_disabled() {
    let env = env();
    write_config(&env, &move_config(&env, "default_mode = \"auto\""));
    write_handoff(&env);
    write_board(&env, 10.0, 90.0);

    let output = run(&env, &["usagewatch", "move"]);

    assert!(output.status.success(), "{}", text(&output));
    thread::sleep(Duration::from_secs(1));
    assert!(!env.marker.exists(), "disabled move spawned a command");
}

#[test]
fn move_spawns_when_config_enables_usagewatch() {
    let env = env();
    write_config(&env, &move_config(&env, "enabled = true\ndefault_mode = \"auto\""));
    write_handoff(&env);
    write_board(&env, 10.0, 90.0);

    let output = run(&env, &["usagewatch", "move"]);

    assert!(output.status.success(), "{}", text(&output));
    let moved = wait_for(Duration::from_secs(5), || env.marker.exists());
    assert!(moved, "enabled move did not spawn the claude command");
}

#[test]
fn repo_local_usagewatch_toml_is_ignored_for_mode() {
    let env = env();
    write_config(&env, "enabled = true\n");
    fs::write(env.project.join(".usagewatch.toml"), "mode = \"auto\"\n").expect("write local");
    write_handoff(&env);
    write_board(&env, 10.0, 90.0);

    assert_eq!(action(&env), "checkpoint");
}

#[test]
fn repo_local_usagewatch_toml_does_not_override_config_default_mode() {
    let env = env();
    write_config(&env, "enabled = true\ndefault_mode = \"read\"\n");
    fs::write(env.project.join(".usagewatch.toml"), "mode = \"auto\"\n").expect("write local");
    write_handoff(&env);
    write_board(&env, 10.0, 90.0);

    assert_eq!(action(&env), "reading");
}
