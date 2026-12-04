use serde_json::json;
use tempfile::tempdir;

use super::client::{call, tool_text};

mod lifecycle;
mod cli;

#[test]
fn agents_is_listed_but_submission_is_disabled_by_default() {
    let temp = tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();

    let responses = call(
        temp.path(),
        &[
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "bpx_agents",
                    "arguments": {
                        "action": "submit",
                        "task": "Inspect the project and report findings.",
                        "workspace": workspace,
                        "service": "auto",
                        "mode": "read"
                    }
                }
            }),
        ],
    );

    let tools = responses[0]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "bpx_agents"));

    let message = tool_text(&responses[1]);
    assert_eq!(responses[1]["result"]["isError"], true, "{message}");
    assert!(message.to_lowercase().contains("disabled"), "{message}");
}
