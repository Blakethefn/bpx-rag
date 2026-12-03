use std::fs;
use std::thread;
use std::time::Duration;

use chrono::Utc;

use super::{env, run, stdout, text, wait_for, Env};

const MOVE_MARKER_LINE: &str = "moved\n";

fn write_fixture(env: &Env, mode: &str) {
    let config = format!(
        "default_mode = \"{mode}\"\n\n[move]\nclaude = [\"sh\", \"-c\", \"echo moved >> '{}'\"]\n",
        env.marker.display()
    );
    fs::write(env.config.join("config.toml"), config).expect("write config");

    let now = Utc::now().to_rfc3339();
    let board = format!(
        concat!(
            "{{\"retrieved_at\":\"{now}\",\"services\":[",
            "{{\"name\":\"claude\",\"status\":\"live\",\"error\":null,",
            "\"retrieved_at\":\"{now}\",\"windows\":[{{\"name\":\"5h\",\"used_pct\":10.0}}]}},",
            "{{\"name\":\"codex\",\"status\":\"live\",\"error\":null,",
            "\"retrieved_at\":\"{now}\",\"windows\":[{{\"name\":\"5h\",\"used_pct\":90.0}}]}},",
            "{{\"name\":\"cursor\",\"status\":\"unavailable\",\"error\":null,\"windows\":[]}}",
            "]}}"
        ),
        now = now
    );
    fs::write(env.state.join("board.json"), board).expect("write board");
    fs::write(
        env.state.join("handoff.md"),
        "# Handoff\n\nGoal: finish the port.\nNext action: run the tests.\n",
    )
    .expect("write handoff");
}

fn marker_text(env: &Env) -> String {
    fs::read_to_string(&env.marker).unwrap_or_default()
}

#[test]
fn read_mode_never_spawns_the_move_command() {
    let env = env();
    write_fixture(&env, "read");

    let output = run(&env, &["usagewatch", "move"]);

    assert!(output.status.success(), "{}", text(&output));
    assert!(stdout(&output).trim().is_empty(), "{}", stdout(&output));
    thread::sleep(Duration::from_secs(1));
    assert!(!env.marker.exists(), "read mode spawned a move command");
}

#[test]
fn checkpoint_mode_never_spawns_the_move_command() {
    let env = env();
    write_fixture(&env, "checkpoint");

    let output = run(&env, &["usagewatch", "move"]);

    assert!(output.status.success(), "{}", text(&output));
    assert!(stdout(&output).trim().is_empty(), "{}", stdout(&output));
    thread::sleep(Duration::from_secs(1));
    assert!(
        !env.marker.exists(),
        "checkpoint mode spawned a move command"
    );
}

#[test]
fn auto_mode_spawns_once_for_a_ready_handoff() {
    let env = env();
    write_fixture(&env, "auto");

    let first = run(&env, &["usagewatch", "move"]);

    assert!(first.status.success(), "{}", text(&first));
    assert!(
        stdout(&first).starts_with("claude "),
        "first move should report the claude destination: {}",
        text(&first)
    );
    let moved = wait_for(Duration::from_secs(5), || {
        marker_text(&env) == MOVE_MARKER_LINE
    });
    assert!(moved, "marker: {:?}", marker_text(&env));

    let second = run(&env, &["usagewatch", "move"]);

    assert!(second.status.success(), "{}", text(&second));
    assert!(
        stdout(&second).trim().is_empty(),
        "second move must not spawn again: {}",
        stdout(&second)
    );
    thread::sleep(Duration::from_secs(1));
    assert_eq!(marker_text(&env), MOVE_MARKER_LINE);
}
