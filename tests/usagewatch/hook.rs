use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::{tempdir, TempDir};

use super::text;

const HOOK_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/usagewatch/claude");
const FAKE_DECIDE_OUTPUT: &str = "[1,2]";

fn write_executable(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().expect("parent dir")).expect("create dirs");
    fs::write(path, body).expect("write script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
}

/// Lays out a fake checkout: the hook at scripts/usagewatch/claude and a
/// bpx-rag stand-in at target/release/bpx-rag that prints a JSON array.
fn fake_checkout() -> (TempDir, PathBuf) {
    let temp = tempdir().expect("temp dir");
    let repo = temp.path().to_path_buf();
    let hook = repo.join("scripts/usagewatch/claude");
    let hook_body = fs::read_to_string(HOOK_SOURCE).expect("read hook source");
    write_executable(&hook, &hook_body);
    write_executable(
        &repo.join("target/release/bpx-rag"),
        &format!("#!/bin/sh\necho '{FAKE_DECIDE_OUTPUT}'\n"),
    );
    (temp, hook)
}

#[cfg(unix)]
#[test]
fn claude_hook_stays_silent_and_successful_when_decide_prints_a_json_array() {
    let (_temp, hook) = fake_checkout();

    let output = Command::new("sh")
        .arg(&hook)
        .output()
        .expect("run claude hook");

    assert!(output.status.success(), "{}", text(&output));
    assert!(
        output.stdout.is_empty(),
        "hook printed unexpected output: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}
