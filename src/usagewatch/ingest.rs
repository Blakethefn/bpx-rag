use std::io::Read;

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::Value;

use crate::usagewatch::board::{self, Board, Service};
use crate::usagewatch::parse;
use crate::usagewatch::store::Store;

const MAX_DOCUMENT_BYTES: usize = 1_048_576;

pub fn ingest(store: &Store, service: &str, document: &str) -> Result<Board> {
    let value: Value = serde_json::from_str(document).context("invalid usage json")?;
    let windows = match service {
        "claude" => parse::claude_windows(&value)?,
        "codex" => parse::codex_windows(&value)?,
        "cursor" => parse::cursor_windows(&value)?,
        other => anyhow::bail!("unknown service {other}"),
    };
    let lock = store.lock()?;
    let now = Utc::now();
    let mut board = lock.load()?;
    let entry = Service {
        name: service.to_string(),
        status: board::Status::Live,
        error: None,
        windows,
        retrieved_at: Some(board::stamp(now)),
        ingested: true,
    };
    board::upsert(&mut board, entry);
    board.retrieved_at = board::stamp(now);
    board = board::normalize(board);
    lock.save(&board)?;
    Ok(board)
}

/// Reads at most 1 MiB; anything longer is rejected before it reaches the board.
pub(crate) fn read_limited(reader: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_DOCUMENT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .context("failed to read usage json")?;
    anyhow::ensure!(
        bytes.len() <= MAX_DOCUMENT_BYTES,
        "usage json is too large (limit is {MAX_DOCUMENT_BYTES} bytes)"
    );
    String::from_utf8(bytes).context("usage json is not valid utf-8")
}

#[cfg(test)]
mod tests;
