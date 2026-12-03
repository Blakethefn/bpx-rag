use std::fs;
use std::process::Output;

use serde_json::Value;
use tempfile::{tempdir, TempDir};

use super::{command, env, text, Env};

const CORRUPT_BOARD: &str = "{not json";

fn refresh(env: &Env, home: &TempDir) -> Output {
    command(env)
        .env("HOME", home.path())
        .args(["usagewatch", "refresh"])
        .output()
        .expect("run usagewatch refresh")
}

fn board_path(env: &Env) -> std::path::PathBuf {
    env.state.join("board.json")
}

#[test]
fn refresh_replaces_an_unreadable_board_with_a_fresh_one() {
    let env = env();
    let home = tempdir().expect("home dir");
    fs::write(board_path(&env), CORRUPT_BOARD).expect("write corrupt board");

    let output = refresh(&env, &home);

    assert!(output.status.success(), "{}", text(&output));
    let saved = fs::read_to_string(board_path(&env)).expect("read board");
    let board: Value = serde_json::from_str(&saved)
        .unwrap_or_else(|err| panic!("board.json is not JSON: {err}: {saved}"));
    let services = board["services"]
        .as_array()
        .unwrap_or_else(|| panic!("board.json has no services array: {saved}"));
    assert_eq!(services.len(), 2, "{saved}");
}

#[cfg(unix)]
#[test]
fn refresh_writes_the_board_with_owner_only_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let env = env();
    let home = tempdir().expect("home dir");
    fs::write(board_path(&env), CORRUPT_BOARD).expect("write corrupt board");

    let output = refresh(&env, &home);

    assert!(output.status.success(), "{}", text(&output));
    let mode = fs::metadata(board_path(&env))
        .expect("stat board")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "board.json mode was {:o}",
        mode & 0o777
    );
}
