use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::usagewatch::board;
use crate::usagewatch::parse;

pub fn service(path: &Path, name: &str, now: DateTime<Utc>) -> Result<board::Service> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("failed to read fixture {}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("failed to parse fixture {}", path.display()))?;
    let windows = parse::service_windows(&value)
        .with_context(|| format!("fixture {} has no windows", path.display()))?;
    Ok(board::live(name, windows, now))
}
