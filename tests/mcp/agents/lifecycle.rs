use serde_json::json;
use std::time::{Duration, Instant};
use tempfile::tempdir;

mod support;

use super::super::client::tool_text;
use support::{
    claude_usage, codex_high_usage, codex_usage, fake_worker, ingest_usage, job_from,
    poll_result, toml_quote,
    Session,
};

#[test]
fn agents_submit_status_result_and_cancel_work_with_fake_workers() {
    let temp = tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let config = root.join("config/agents");
    let home = root.join("home");
    let state = home.join(".local/state");
    let workspace = root.join("workspace");
    let bin = root.join("bin");
    let usage_config = root.join("config/usagewatch");
    for path in [&config, &state, &home, &workspace, &bin] {
        std::fs::create_dir_all(path).unwrap();
    }
    std::fs::create_dir_all(&usage_config).unwrap();

    let claude = fake_worker(&bin.join("claude"), "CLAUDE-RESULT");
    let codex = fake_worker(&bin.join("codex"), "CODEX-RESULT");
    std::fs::write(
        config.join("config.toml"),
        format!(
            "enabled = true\nmax_parallel = 4\ntimeout_secs = 1\n\n[commands]\nclaude = [{}]\ncodex = [{}]\n",
            toml_quote(&claude),
            toml_quote(&codex)
        ),
    )
    .unwrap();
    std::fs::write(
        usage_config.join("config.toml"),
        "enabled = true\nstale_secs = 900\nrefresh_secs = 300\n",
    )
    .unwrap();
    ingest_usage(&home, &config, &state, "claude", claude_usage());
    ingest_usage(&home, &config, &state, "codex", codex_usage());

    let mut session = Session::start(&root, &home, &config, &state);
    let mut id = 1;
    for (service, marker) in [("claude", "CLAUDE-RESULT"), ("codex", "CODEX-RESULT")] {
        let submitted = session.call(
            id,
            json!({
                "action": "submit",
                "task": "report findings",
                "workspace": workspace,
                "service": service,
                "mode": "read"
            }),
        );
        id += 1;
        let job = job_from(&submitted);
        assert_eq!(job["service"], service, "{job}");
        assert_eq!(job["mode"], "read", "{job}");
        let job_id = job["id"].as_str().expect("job id");

        let status = session.call(id, json!({"action":"status","id":job_id}));
        id += 1;
        assert_eq!(job_from(&status)["id"], job_id);

        let result = poll_result(&mut session, &mut id, job_id);
        assert_eq!(result["status"], "completed", "{result}");
        assert!(
            result["result"].as_str().unwrap_or("").contains(marker),
            "{result}"
        );
    }

    ingest_usage(&home, &config, &state, "codex", codex_high_usage());
    let automatic = session.call(
        id,
        json!({
            "action": "submit",
            "task": "use the eligible service",
            "workspace": workspace,
            "service": "auto",
            "mode": "read"
        }),
    );
    id += 1;
    let automatic_job = job_from(&automatic);
    assert_eq!(automatic_job["service"], "claude", "{automatic_job}");
    let automatic_id = automatic_job["id"].as_str().unwrap();
    let automatic_result = poll_result(&mut session, &mut id, automatic_id);
    assert_eq!(automatic_result["status"], "completed", "{automatic_result}");

    let edit = session.call(
        id,
        json!({
            "action": "submit",
            "task": "inspect writable mode",
            "workspace": workspace,
            "service": "claude",
            "mode": "edit"
        }),
    );
    id += 1;
    let edit_job = job_from(&edit);
    assert_eq!(edit_job["mode"], "edit");
    let edit_id = edit_job["id"].as_str().unwrap();
    let edit_result = poll_result(&mut session, &mut id, edit_id);
    assert_eq!(edit_result["status"], "completed", "{edit_result}");
    assert!(
        edit_result["result"]
            .as_str()
            .unwrap_or("")
            .contains("acceptEdits"),
        "{edit_result}"
    );

    let marker = root.join("worker-started");
    let submitted = session.call(
        id,
        json!({
            "action": "submit",
            "task": format!("ignore-term {}", marker.display()),
            "workspace": workspace,
            "service": "claude",
            "mode": "read"
        }),
    );
    id += 1;
    let job_id = job_from(&submitted)["id"].as_str().unwrap().to_string();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !marker.exists() && Instant::now() < deadline {
        let _ = session.call(id, json!({"action":"status","id":job_id}));
        id += 1;
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(marker.exists(), "fake Claude worker never started");

    let over_limit = session.call(
        id,
        json!({
            "action": "submit",
            "task": "another worker exceeds the service limit",
            "workspace": workspace,
            "service": "claude",
            "mode": "read"
        }),
    );
    id += 1;
    let over_limit_text = tool_text(&over_limit);
    assert_eq!(over_limit["result"]["isError"], true, "{over_limit_text}");
    assert!(over_limit_text.contains("worker limit reached"), "{over_limit_text}");

    let duplicate = std::process::Command::new(std::env::var("CARGO_BIN_EXE_bpx-rag").unwrap())
        .args(["agents", "worker", &job_id])
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", config.parent().unwrap())
        .env("XDG_STATE_HOME", &state)
        .output()
        .unwrap();
    assert!(!duplicate.status.success(), "duplicate worker unexpectedly claimed job");
    let still_running = session.call(id, json!({"action":"status","id":job_id}));
    id += 1;
    assert_eq!(job_from(&still_running)["status"], "running");

    let cancelled = session.call(id, json!({"action":"cancel","id":job_id}));
    id += 1;
    assert!(
        matches!(job_from(&cancelled)["status"].as_str(), Some("cancelling" | "cancelled")),
        "{}",
        tool_text(&cancelled)
    );
    let result = poll_result(&mut session, &mut id, &job_id);
    assert_eq!(result["status"], "cancelled", "{result}");

    let timed_out = session.call(
        id,
        json!({
            "action": "submit",
            "task": "timeout this worker",
            "workspace": workspace,
            "service": "claude",
            "mode": "read"
        }),
    );
    id += 1;
    let timed_out_id = job_from(&timed_out)["id"].as_str().unwrap().to_string();
    let finished = poll_result(&mut session, &mut id, &timed_out_id);
    assert_eq!(finished["status"], "failed", "{finished}");
    assert!(
        finished["error"].as_str().unwrap_or("").contains("timeout"),
        "{finished}"
    );
}
