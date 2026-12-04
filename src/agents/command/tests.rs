use super::configured_command;
use crate::agents::config::Config;

#[test]
fn codex_worker_uses_empty_mcp_override_without_partial_server_entry() {
    let config = Config::default();
    let args = configured_command(&config, "codex", "read").expect("Codex command");

    assert!(args.windows(2).any(|pair| pair == ["-c", "mcp_servers={}"]));
    assert!(!args.iter().any(|arg| arg.contains("mcp_servers.bpx-rag.enabled")));
}

#[test]
fn codex_worker_keeps_sandbox_and_stdin_arguments() {
    let config = Config::default();
    let args = configured_command(&config, "codex", "edit").expect("Codex command");

    assert!(args.windows(2).any(|pair| pair == ["--sandbox", "workspace-write"]));
    assert_eq!(args.last().map(String::as_str), Some("-"));
}
