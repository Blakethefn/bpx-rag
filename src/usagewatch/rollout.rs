use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::usagewatch::board::Window;
use crate::usagewatch::parse;

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub windows: Vec<Window>,
    pub sampled_at: Option<DateTime<Utc>>,
}

pub fn newest(root: &Path) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(path);
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with("rollout-") && name.ends_with(".jsonl")) {
                continue;
            }
            let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
                continue;
            };
            let replace = best
                .as_ref()
                .map(|(time, _)| modified > *time)
                .unwrap_or(true);
            if replace {
                best = Some((modified, path));
            }
        }
    }
    best.map(|(_, path)| path)
}

pub fn last_snapshot(path: &Path) -> Result<Option<Snapshot>> {
    let mut file =
        File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let mut pos = file.metadata()?.len();
    let mut pending = Vec::new();
    loop {
        let start = pos.saturating_sub(65_536);
        let mut chunk = vec![0; (pos - start) as usize];
        if !chunk.is_empty() {
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut chunk)?;
        }
        chunk.append(&mut pending);
        if start > 0 && !chunk.contains(&b'\n') {
            if chunk.len() > 8_000_000 {
                bail!("codex rate limit line is too large");
            }
            pending = chunk;
            pos = start;
            continue;
        }
        let split = if start == 0 {
            0
        } else {
            chunk.iter().position(|byte| *byte == b'\n').unwrap_or(0)
        };
        pending = chunk[..split].to_vec();
        if let Some(snapshot) = snapshot_in_bytes(&chunk[split..]) {
            return Ok(Some(snapshot));
        }
        if start == 0 {
            return Ok(None);
        }
        pos = start;
    }
}

fn snapshot_in_bytes(bytes: &[u8]) -> Option<Snapshot> {
    bytes
        .split(|byte| *byte == b'\n')
        .rev()
        .filter(|line| !line.is_empty())
        .find_map(snapshot_in_line)
}

fn snapshot_in_line(line: &[u8]) -> Option<Snapshot> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let limits = find_limits(&value)?;
    Some(Snapshot {
        windows: parse::snapshot(limits)?,
        sampled_at: timestamp(&value),
    })
}

fn timestamp(value: &Value) -> Option<DateTime<Utc>> {
    let candidate = value.get("timestamp").or_else(|| {
        value
            .get("payload")
            .and_then(|payload| payload.get("timestamp"))
    })?;
    DateTime::from_timestamp(parse::as_unix(candidate)?, 0)
}

fn find_limits(value: &Value) -> Option<&Value> {
    match value {
        Value::Object(map) => {
            if let Some(limits) = map.get("rate_limits") {
                if parse::snapshot(limits).is_some() {
                    return Some(limits);
                }
            }
            map.values().find_map(find_limits)
        }
        Value::Array(items) => items.iter().find_map(find_limits),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
