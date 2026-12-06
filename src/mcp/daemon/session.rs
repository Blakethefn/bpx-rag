use anyhow::{Context, Result};
use serde_json::Value;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::worker::pool::{SubmitError, WorkerPool};
use crate::mcp::{server, transport};

const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn serve(
    stream: UnixStream,
    project_dir: &Path,
    workers: &Arc<WorkerPool>,
) -> Result<()> {
    let writer = Arc::new(Mutex::new(stream.try_clone().context("clone client socket")?));
    writer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .set_write_timeout(Some(WRITE_TIMEOUT))?;
    let mut reader = BufReader::new(stream);
    while let Some(message) = transport::read_message(&mut reader)? {
        let request: Value = serde_json::from_str(&message).context("parse MCP message")?;
        if request["method"].as_str() == Some("tools/call") {
            if let Err(error) = workers.submit(request.clone(), Arc::clone(&writer)) {
                let message = match error {
                    SubmitError::Full => "tool worker queue is full; retry the request",
                    SubmitError::Stopped => "tool workers have stopped; retry the request",
                };
                write_response(&writer, &tool_error(&request, message))?;
            }
            continue;
        }
        if let Some(response) = server::dispatch(&request, project_dir, &mut None) {
            write_response(&writer, &response)?;
        }
    }
    Ok(())
}

fn write_response(writer: &Arc<Mutex<UnixStream>>, response: &Value) -> Result<()> {
    let mut writer = writer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    transport::write_message(&mut *writer, &response.to_string())
        .context("write MCP client response")
}

fn tool_error(request: &Value, message: &str) -> Value {
    serde_json::json!({
        "jsonrpc":"2.0",
        "id":request.get("id"),
        "result":{"content":[{"type":"text","text":format!("Error: {message}")}],"isError":true}
    })
}

#[cfg(test)]
mod tests;
