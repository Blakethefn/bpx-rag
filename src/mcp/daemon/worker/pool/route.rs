use serde_json::Value;
use std::time::Duration;

pub(super) fn deadline(request: &Value) -> Duration {
    let tool = request["params"]["name"].as_str().unwrap_or("");
    match tool {
        "bpx_search" => Duration::from_secs(120),
        "bpx_models" if request["params"]["arguments"]["action"] == "download" => {
            Duration::from_secs(3600)
        }
        "bpx_agents" if request["params"]["arguments"]["action"] == "submit" => {
            Duration::from_secs(3600)
        }
        "bpx_add" | "bpx_sync" | "bpx_remove" | "bpx_embed" => Duration::from_secs(1800),
        _ => Duration::from_secs(120),
    }
}

pub(super) fn lane(request: &Value) -> usize {
    let tool = request["params"]["name"].as_str().unwrap_or("");
    let action = request["params"]["arguments"]["action"]
        .as_str()
        .unwrap_or("");
    match (tool, action) {
        ("bpx_models", "download") | ("bpx_agents", "submit") => 2,
        ("bpx_relate", _) | ("bpx_agents", _) => 3,
        ("bpx_add" | "bpx_sync" | "bpx_remove" | "bpx_embed", _) => 1,
        ("bpx_watch", "on" | "off") => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests;
