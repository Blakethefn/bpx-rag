use anyhow::{bail, Context, Result};

use super::config;

pub(super) fn configured_command(
    config: &config::Config,
    service: &str,
    mode: &str,
) -> Result<Vec<String>> {
    let mut argv = config
        .command(service)
        .context("unknown worker service")?
        .to_vec();
    match service {
        "claude" => {
            argv.extend([
                "--permission-mode".into(),
                if mode == "edit" {
                    "acceptEdits"
                } else {
                    "plan"
                }
                .into(),
            ]);
            argv.extend([
                "--tools".into(),
                if mode == "edit" {
                    "Read,Glob,Grep,Edit,Write"
                } else {
                    "Read,Glob,Grep"
                }
                .into(),
            ]);
        }
        "codex" => {
            argv.extend(["-c".into(), "mcp_servers.bpx-rag.enabled=false".into()]);
            argv.extend([
                "--sandbox".into(),
                if mode == "edit" {
                    "workspace-write"
                } else {
                    "read-only"
                }
                .into(),
            ]);
            argv.push("-".into());
        }
        _ => bail!("unsupported worker service {service}"),
    }
    Ok(argv)
}
