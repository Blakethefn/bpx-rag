use std::env;
use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use super::{Config, Mode};

#[derive(Debug, Deserialize)]
struct LocalMode {
    #[serde(default)]
    mode: Option<String>,
}

pub fn resolve_mode(config: &Config) -> Result<Mode> {
    let env_mode = env::var("USAGEWATCH_MODE").ok();
    let local = local_mode()?;
    mode_from(env_mode.as_deref(), local.as_deref(), config)
}

pub fn mode_from(
    env_mode: Option<&str>,
    local_mode: Option<&str>,
    config: &Config,
) -> Result<Mode> {
    if let Some(mode) = blank(env_mode) {
        return Mode::parse(mode);
    }
    if let Some(mode) = blank(local_mode) {
        return Mode::parse(mode);
    }
    Ok(config.default_mode)
}

pub fn requested_service() -> Result<Option<String>> {
    let Some(value) = env::var("USAGEWATCH_SERVICE").ok() else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    match value {
        "claude" | "codex" | "cursor" => Ok(Some(value.to_string())),
        other => bail!("unknown service {other}"),
    }
}

fn local_mode() -> Result<Option<String>> {
    let path = PathBuf::from(".usagewatch.toml");
    if !path.is_file() {
        return Ok(None);
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let file: LocalMode = toml::from_str(&text).context("failed to parse .usagewatch.toml")?;
    Ok(file.mode)
}

fn blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}
