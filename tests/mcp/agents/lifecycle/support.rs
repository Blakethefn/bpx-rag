use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use super::super::super::client::tool_text;

pub(super) fn fake_worker(path: &std::path::Path, marker: &str) -> String {
    std::fs::write(
        path,
        format!(
            "#!/bin/sh\nIFS= read -r task\ncase \"$task\" in *timeout*) exec sleep 30 ;; *ignore-term*) trap '' TERM; touch \"${{task#*ignore-term }}\"; while :; do sleep 1; done ;; *hold*) touch \"${{task#*hold }}\"; exec sleep 30 ;; esac\nprintf '%s %s\\n' '{}' \"$*\"\n",
            marker
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).unwrap();
    path.to_string_lossy().into_owned()
}

pub(super) fn toml_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(super) fn job_from(response: &serde_json::Value) -> serde_json::Value {
    let message = tool_text(response);
    assert_ne!(response["result"]["isError"], true, "{message}");
    serde_json::from_str(&message)
        .unwrap_or_else(|error| panic!("invalid job JSON: {error}: {message}"))
}

pub(super) fn poll_result(session: &mut Session, id: &mut i64, job_id: &str) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let response = session.call(*id, json!({"action":"result","id":job_id}));
        *id += 1;
        let job = job_from(&response);
        if !matches!(job["status"].as_str(), Some("running" | "cancelling"))
            || Instant::now() >= deadline
        {
            return job;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub(super) fn ingest_usage(
    home: &std::path::Path,
    config: &std::path::Path,
    state: &std::path::Path,
    service: &str,
    json: &str,
) {
    let mut child = Command::new(std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap())
        .args(["usagewatch", "ingest", "--service", service])
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", config.parent().unwrap())
        .env("XDG_STATE_HOME", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(json.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn claude_usage() -> &'static str {
    r#"{"rate_limits":{"five_hour":{"used_percentage":1,"resets_at":4102444800},"seven_day":{"used_percentage":3,"resets_at":4102444800}}}"#
}

pub(super) fn codex_usage() -> &'static str {
    r#"{"rate_limits":[{"limit_id":"codex","primary":{"used_percent":1,"window_minutes":300,"resets_at":4102444800},"secondary":{"used_percent":3,"window_minutes":10080,"resets_at":4102444800}}]}"#
}

pub(super) fn codex_high_usage() -> &'static str {
    r#"{"rate_limits":[{"limit_id":"codex","primary":{"used_percent":99,"window_minutes":300,"resets_at":4102444800},"secondary":{"used_percent":99,"window_minutes":10080,"resets_at":4102444800}}]}"#
}

pub(super) struct Session {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    _daemon: crate::harness::Daemon,
}

impl Session {
    pub(super) fn start(
        root: &std::path::Path,
        home: &std::path::Path,
        config: &std::path::Path,
        state: &std::path::Path,
    ) -> Self {
        let executable = std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap();
        let mut command = Command::new(executable);
        command
            .arg("serve")
            .current_dir(root)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", config.parent().unwrap())
            .env("XDG_STATE_HOME", state)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env_remove("HF_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let daemon = crate::harness::isolate_serve(&mut command, root);
        let mut child = command.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        Self {
            child,
            input,
            output: BufReader::new(output),
            _daemon: daemon,
        }
    }

    pub(super) fn call(&mut self, id: i64, arguments: serde_json::Value) -> serde_json::Value {
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "bpx_agents", "arguments": arguments }
        });
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
