use super::lane;
use serde_json::json;

fn request(tool: &str, action: Option<&str>) -> serde_json::Value {
    let mut arguments = serde_json::Map::new();
    if let Some(action) = action {
        arguments.insert("action".into(), json!(action));
    }
    json!({
        "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}
    })
}

#[test]
fn database_independent_operations_have_an_isolated_lane() {
    assert_eq!(lane(&request("bpx_relate", None)), 3);
    for action in ["status", "result", "cancel"] {
        assert_eq!(lane(&request("bpx_agents", Some(action))), 3);
    }
}

#[test]
fn database_dependent_and_mutating_operations_keep_their_lanes() {
    assert_eq!(lane(&request("bpx_search", None)), 0);
    assert_eq!(lane(&request("bpx_add", None)), 1);
    assert_eq!(lane(&request("bpx_agents", Some("submit"))), 2);
    assert_eq!(lane(&request("bpx_models", Some("download"))), 2);
}
