use std::net::Shutdown;
use std::time::Duration;

use super::queue::Call;
use crate::mcp::transport;
use serde_json::Value;

const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn success(call: &Call, response: &Value) {
    write(call, response);
}

pub(super) fn failure(call: &Call) {
    let tool = call.request["params"]["name"].as_str().unwrap_or("");
    let action = call.request["params"]["arguments"]["action"].as_str().unwrap_or("");
    let message = match (tool, action) {
        ("bpx_search", _) => "search exceeded its deadline or its worker stopped; retry the search",
        ("bpx_add", _) => "add worker stopped; retry the identical add to resume an uncommitted initial sync, or inspect the source first",
        ("bpx_models", "download") => "model download worker stopped; check model status, then retry the download to resume",
        ("bpx_agents", "submit") => "agent submission outcome is unknown; inspect job status before retrying",
        _ => "tool worker stopped; its operation may have partially or fully completed. Check current state before retrying",
    };
    error(call, message);
}

pub(super) fn error(call: &Call, message: &str) {
    let response = serde_json::json!({
        "jsonrpc": "2.0",
        "id": call.request.get("id"),
        "result": {"content": [{"type": "text", "text": format!("Error: {message}")}], "isError": true}
    });
    write(call, &response);
}

fn write(call: &Call, response: &Value) {
    let mut writer = call
        .writer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = writer.set_write_timeout(Some(WRITE_TIMEOUT));
    if let Err(error) = transport::write_message(&mut *writer, &response.to_string()) {
        eprintln!("[bpx-rag] MCP client response write failed: {error}");
        let _ = writer.shutdown(Shutdown::Both);
    }
}
