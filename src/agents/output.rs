use std::io::Read;

use anyhow::Result;

use super::store::{self, Store};

pub(super) fn finish(
    store: &Store,
    id: &str,
    success: bool,
    cancelled: bool,
    timed_out: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
) -> Result<()> {
    let _lock = store.lock()?;
    let mut record = store.load(id)?;
    if matches!(record.job.status.as_str(), "running" | "cancelling") {
        record.job.status = if cancelled {
            "cancelled"
        } else if timed_out {
            "failed"
        } else if success {
            "completed"
        } else {
            "failed"
        }
        .into();
        record.job.finished_at = Some(store::stamp());
        if success {
            record.job.result = Some(result_text(&stdout));
        }
        if timed_out {
            record.job.error = Some("worker exceeded configured timeout".into());
        } else if !success && record.job.error.as_deref().is_none_or(str::is_empty) {
            record.job.error = Some(error_text(&stderr));
        }
        record.process_pid = None;
        record.process_started = None;
        store.save(&record)?;
    }
    Ok(())
}

fn result_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes).trim().to_string();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
        if let Some(result) = value.get("result").and_then(|item| item.as_str()) {
            return result.to_string();
        }
    }
    let messages: Vec<String> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|event| {
            let item = event.get("item")?;
            (item.get("type")?.as_str()? == "agent_message")
                .then(|| item.get("text")?.as_str().map(str::to_string))
                .flatten()
        })
        .collect();
    if !messages.is_empty() {
        return messages.join("\n");
    }
    text.chars().take(100_000).collect()
}

fn error_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .take(10_000)
        .collect()
}

pub(super) fn read_limited(mut reader: impl Read, limit: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(size) => {
                let remaining = limit.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..size.min(remaining)]);
            }
        }
    }
    kept
}
