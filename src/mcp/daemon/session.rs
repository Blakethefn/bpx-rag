use anyhow::{Context, Result};
use serde_json::Value;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::app::RagApp;
use crate::mcp::{server, transport};

pub(super) fn serve(
    stream: UnixStream,
    project_dir: &Path,
    app: &Mutex<Option<RagApp>>,
) -> Result<()> {
    let mut writer = stream.try_clone().context("clone client socket")?;
    let mut reader = BufReader::new(stream);
    while let Some(message) = transport::read_message(&mut reader)? {
        let request: Value = serde_json::from_str(&message).context("parse MCP message")?;
        let response = {
            let mut slot = lock_app(app);
            server::dispatch(&request, project_dir, &mut slot)
        };
        if let Some(response) = response {
            transport::write_message(&mut writer, &response.to_string())?;
        }
    }
    Ok(())
}

fn lock_app(app: &Mutex<Option<RagApp>>) -> MutexGuard<'_, Option<RagApp>> {
    app.lock().unwrap_or_else(|poison| poison.into_inner())
}
