use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::Value;

use crate::usagewatch::board::{self, Board, Service};
use crate::usagewatch::parse;
use crate::usagewatch::store::Store;

pub fn ingest(store: &Store, service: &str, document: &str) -> Result<Board> {
    let value: Value = serde_json::from_str(document).context("invalid usage json")?;
    let windows = match service {
        "claude" => parse::claude_windows(&value)?,
        "codex" => parse::codex_windows(&value)?,
        "cursor" => parse::cursor_windows(&value)?,
        other => anyhow::bail!("unknown service {other}"),
    };
    let now = Utc::now();
    let mut board = store.load()?;
    let entry = Service {
        name: service.to_string(),
        status: board::Status::Live,
        error: None,
        windows,
        retrieved_at: Some(board::stamp(now)),
    };
    board::upsert(&mut board, entry);
    board.retrieved_at = board::stamp(now);
    board = board::normalize(board);
    store.save(&board)?;
    Ok(board)
}

#[cfg(test)]
mod tests;
