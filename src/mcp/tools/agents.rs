use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use super::{Invoke, Tool};

pub(super) fn definition() -> Tool {
    Tool {
        name: "bpx_agents",
        description: "Submit and inspect opt-in Claude or Codex worker jobs. The supervisor reviews the result. Usage-aware routing requires a fresh usagewatch board.",
        properties: json!({
            "action": { "type": "string", "enum": ["submit", "status", "result", "cancel"] },
            "task": { "type": "string", "description": "Bounded worker task, required for submit." },
            "workspace": { "type": "string", "description": "Absolute project directory, required for submit." },
            "service": { "type": "string", "enum": ["auto", "claude", "codex"], "description": "Worker service; auto selects based on available usage." },
            "mode": { "type": "string", "enum": ["read", "edit"], "description": "Default read; edit permits changes in the workspace." },
            "id": { "type": "string", "description": "Job ID, required for status, result, and cancel." }
        }),
        required: &["action"],
        invoke: Invoke::Agents,
    }
}

pub(super) fn call(args: &Value) -> Result<String> {
    let action = required(args, "action")?;
    let job = match action {
        "submit" => {
            let task = required(args, "task")?;
            let workspace = Path::new(required(args, "workspace")?);
            if !workspace.is_absolute() {
                bail!("workspace must be an absolute path");
            }
            let service = match args.get("service") {
                None => None,
                Some(value) => Some(value.as_str().context("service must be a string")?),
            };
            let mode = match args.get("mode") {
                None => crate::agents::Mode::Read,
                Some(Value::String(value)) if value == "read" => crate::agents::Mode::Read,
                Some(Value::String(value)) if value == "edit" => crate::agents::Mode::Edit,
                _ => bail!("mode must be read or edit"),
            };
            crate::agents::submit(task, service, workspace, mode)?
        }
        "status" => crate::agents::status(required(args, "id")?)?,
        "result" => crate::agents::result(required(args, "id")?)?,
        "cancel" => crate::agents::cancel(required(args, "id")?)?,
        _ => bail!("unknown agent action: {action}"),
    };
    Ok(serde_json::to_string(&job)?)
}

fn required<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .with_context(|| format!("{key} must be a nonempty string"))
}
