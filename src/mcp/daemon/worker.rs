pub(super) mod pool;
mod process;

use anyhow::{Context, Result};
use serde_json::Value;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::mcp::{server, transport};

pub(crate) fn run(socket: &Path) -> Result<()> {
    let stream = UnixStream::connect(socket)
        .with_context(|| format!("connect MCP worker socket {}", socket.display()))?;
    let mut writer = stream.try_clone().context("clone worker socket")?;
    let mut reader = BufReader::new(stream);
    let mut app = None;
    while let Some(message) = transport::read_message(&mut reader)? {
        let request: Value = serde_json::from_str(&message).context("parse worker request")?;
        let reset_app = request["method"].as_str() == Some("tools/call")
            && request["params"]["name"] == "bpx_models"
            && request["params"]["arguments"]["action"] == "download";
        let response = server::dispatch(&request, Path::new("."), &mut app);
        if let Some(response) = response {
            transport::write_message(&mut writer, &response.to_string())
                .context("write worker response")?;
        }
        if reset_app {
            app = None;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
