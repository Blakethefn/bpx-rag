use std::fs::{self, OpenOptions};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::{command, env, text, wait_for, Env};

const MAX_STDIN: usize = 1_048_576;
const CLAUDE: &str = r#"{"rate_limits":{"five_hour":{"used_percentage":1,"resets_at":2},"seven_day":{"used_percentage":3,"resets_at":4}}}"#;
const CODEX: &str = r#"{"rate_limits":[{"limit_id":"codex","primary":{"used_percent":1,"window_minutes":300,"resets_at":2},"secondary":{"used_percent":3,"window_minutes":10080,"resets_at":4}}]}"#;

fn board_path(env: &Env) -> PathBuf {
    env.state.join("board.json")
}

fn lock_path(env: &Env) -> PathBuf {
    env.state.join("board.lock")
}

fn spawn_ingest(env: &Env, service: &str, document: Vec<u8>) -> Child {
    let mut child = command(env)
        .args(["usagewatch", "ingest", "--service", service])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn usagewatch ingest");
    let mut stdin = child.stdin.take().expect("ingest stdin");
    // The child may exit before consuming an oversized document, so write errors are expected.
    thread::spawn(move || {
        use std::io::Write;
        let _ = stdin.write_all(&document);
    });
    child
}

fn read_board(env: &Env) -> Value {
    let text = fs::read_to_string(board_path(env)).expect("read board.json");
    serde_json::from_str(&text).expect("board.json is valid json")
}

fn service_status(board: &Value, name: &str) -> Option<String> {
    board["services"]
        .as_array()?
        .iter()
        .find(|service| service["name"].as_str() == Some(name))
        .and_then(|service| service["status"].as_str().map(str::to_owned))
}

#[test]
fn ingest_waits_for_the_board_lock_before_writing() {
    let env = env();
    let holder = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(lock_path(&env))
        .expect("open board.lock");
    holder.try_lock().expect("hold board.lock from the test");

    let child = spawn_ingest(&env, "codex", CODEX.as_bytes().to_vec());
    thread::sleep(Duration::from_millis(500));
    assert!(
        !board_path(&env).exists(),
        "ingest wrote board.json while board.lock was held"
    );

    drop(holder);
    assert!(
        wait_for(Duration::from_secs(10), || board_path(&env).exists()),
        "ingest did not write board.json after board.lock was released"
    );
    let output = child.wait_with_output().expect("wait for ingest");
    assert!(output.status.success(), "{}", text(&output));
    assert_eq!(service_status(&read_board(&env), "codex").as_deref(), Some("live"));
}

#[test]
fn concurrent_ingests_keep_both_services() {
    let env = env();
    let claude = spawn_ingest(&env, "claude", CLAUDE.as_bytes().to_vec());
    let codex = spawn_ingest(&env, "codex", CODEX.as_bytes().to_vec());
    let claude = claude.wait_with_output().expect("wait for claude ingest");
    let codex = codex.wait_with_output().expect("wait for codex ingest");
    assert!(claude.status.success(), "{}", text(&claude));
    assert!(codex.status.success(), "{}", text(&codex));

    let board = read_board(&env);
    assert_eq!(service_status(&board, "claude").as_deref(), Some("live"));
    assert_eq!(service_status(&board, "codex").as_deref(), Some("live"));
}

#[test]
fn ingest_rejects_stdin_over_one_mebibyte() {
    let env = env();
    let child = spawn_ingest(&env, "claude", vec![b'a'; MAX_STDIN + 1]);
    let output = child.wait_with_output().expect("wait for ingest");

    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("too large"), "{}", text(&output));
    assert!(!board_path(&env).exists(), "oversized ingest wrote board.json");
}

#[test]
fn ingest_accepts_stdin_at_exactly_one_mebibyte_for_the_size_check() {
    // 1 MiB of 'a' is not valid JSON, so the failure must come from parsing, not the cap.
    let env = env();
    let child = spawn_ingest(&env, "claude", vec![b'a'; MAX_STDIN]);
    let output = child.wait_with_output().expect("wait for ingest");

    assert!(!text(&output).contains("too large"), "{}", text(&output));
    assert!(!board_path(&env).exists(), "invalid ingest wrote board.json");
}

#[test]
fn ingest_rejects_the_retired_cursor_service() {
    let env = env();
    let output = spawn_ingest(&env, "cursor", b"{}".to_vec())
        .wait_with_output()
        .expect("ingest output");

    assert!(!output.status.success());
    assert!(
        text(&output).contains("unknown service cursor"),
        "{}",
        text(&output)
    );
    assert!(!board_path(&env).exists());
}
