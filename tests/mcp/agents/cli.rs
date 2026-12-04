use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::tempdir;

#[test]
fn cli_worker_survives_submitter_process_group_exit() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let home = root.join("home");
    let config = root.join("config");
    let state = root.join("state");
    let workspace = root.join("workspace");
    let bin = root.join("bin");
    for path in [&home, &config, &state, &workspace, &bin] {
        std::fs::create_dir_all(path).unwrap();
    }
    let provider = bin.join("claude");
    std::fs::write(
        &provider,
        "#!/bin/sh\nIFS= read -r task\nprintf started > \"$BPX_TEST_MARKER\"\nsleep 1\nprintf 'CLI-WORKER-RESULT\\n'\n",
    )
    .unwrap();
    let marker = root.join("provider-started");
    let mut permissions = std::fs::metadata(&provider).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(0o755);
    std::fs::set_permissions(&provider, permissions).unwrap();

    std::fs::create_dir_all(config.join("agents")).unwrap();
    std::fs::write(
        config.join("agents/config.toml"),
        format!(
            "enabled = true\ntimeout_secs = 10\n\n[commands]\nclaude = [{}]\n",
            toml_quote(&provider.to_string_lossy())
        ),
    )
    .unwrap();
    std::fs::create_dir_all(config.join("usagewatch")).unwrap();
    std::fs::write(
        config.join("usagewatch/config.toml"),
        "enabled = true\nstale_secs = 900\n",
    )
    .unwrap();
    ingest(&home, &config, &state);

    let executable = std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap();
    let mut command = Command::new(executable);
    command
        .args([
            "agents",
            "submit",
            "--task",
            "read README and report its first heading",
            "--service",
            "claude",
            "--mode",
            "read",
        ])
        .current_dir(&workspace)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_STATE_HOME", &state)
        .env("BPX_TEST_MARKER", &marker)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.process_group(0);
    let submitter = command.spawn().unwrap();
    let submitter_pid = submitter.id();
    let output = submitter.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let submitted: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let job_id = submitted["id"].as_str().expect("job ID");
    let start_deadline = Instant::now() + Duration::from_secs(5);
    while !marker.exists() && Instant::now() < start_deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(marker.exists(), "fake provider did not start before group cleanup");

    let group = format!("-{submitter_pid}");
    let _ = Command::new("/bin/kill")
        .args(["-TERM", "--", &group])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let result = Command::new("env")
            .arg(format!("HOME={}", home.display()))
            .arg(format!("XDG_CONFIG_HOME={}", config.display()))
            .arg(format!("XDG_STATE_HOME={}", state.display()))
            .arg(std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap())
            .args(["agents", "result", job_id])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let job: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        if job["status"] != "running" && job["status"] != "cancelling" {
            assert_eq!(job["status"], "completed", "{job}");
            assert_eq!(job["result"], "CLI-WORKER-RESULT", "{job}");
            return;
        }
        assert!(Instant::now() < deadline, "worker did not complete: {job}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn ingest(home: &std::path::Path, config: &std::path::Path, state: &std::path::Path) {
    let fixture = r#"{"rate_limits":{"five_hour":{"used_percentage":1,"resets_at":4102444800},"seven_day":{"used_percentage":3,"resets_at":4102444800}}}"#;
    let mut child = Command::new(std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap())
        .args(["usagewatch", "ingest", "--service", "claude"])
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_STATE_HOME", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.take().unwrap().write_all(fixture.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn toml_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}
