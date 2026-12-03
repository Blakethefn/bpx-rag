use std::fs;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

mod mode;

#[cfg(test)]
mod tests;

pub use mode::{requested_service, resolve_mode};

use crate::usagewatch::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Read,
    Checkpoint,
    Auto,
}

impl Mode {
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim() {
            "read" => Ok(Self::Read),
            "checkpoint" => Ok(Self::Checkpoint),
            "auto" => Ok(Self::Auto),
            other => bail!("unknown mode {other}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub default_mode: Mode,
    pub warn_pct: f64,
    pub checkpoint_pct: f64,
    pub stale_secs: u64,
    pub refresh_secs: u64,
    pub claude: Vec<String>,
    pub codex: Vec<String>,
    pub cursor: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            default_mode: Mode::Checkpoint,
            warn_pct: 70.0,
            checkpoint_pct: 85.0,
            stale_secs: 900,
            refresh_secs: 300,
            claude: args(&["claude", "-p"]),
            codex: args(&["codex", "exec"]),
            cursor: args(&["agent", "-p"]),
        }
    }
}

impl Config {
    pub fn command(&self, service: &str) -> Option<&[String]> {
        match service {
            "claude" => Some(&self.claude),
            "codex" => Some(&self.codex),
            "cursor" => Some(&self.cursor),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct FileConfig {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    default_mode: Option<String>,
    #[serde(default)]
    warn_pct: Option<f64>,
    #[serde(default)]
    checkpoint_pct: Option<f64>,
    #[serde(default)]
    stale_secs: Option<u64>,
    #[serde(default)]
    refresh_secs: Option<u64>,
    #[serde(default, rename = "move")]
    commands: Option<MoveFile>,
}

#[derive(Debug, Deserialize)]
struct MoveFile {
    #[serde(default)]
    claude: Option<Vec<String>>,
    #[serde(default)]
    codex: Option<Vec<String>>,
    #[serde(default)]
    cursor: Option<Vec<String>>,
}

pub fn load() -> Result<Config> {
    let path = paths::config_path();
    if !path.is_file() {
        return Ok(Config::default());
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Config> {
    let file: FileConfig = toml::from_str(text).context("failed to parse usagewatch config")?;
    let mut config = Config::default();
    if let Some(value) = file.enabled {
        config.enabled = value;
    }
    if let Some(mode) = file.default_mode {
        config.default_mode = Mode::parse(&mode)?;
    }
    if let Some(value) = file.warn_pct {
        config.warn_pct = value;
    }
    if let Some(value) = file.checkpoint_pct {
        config.checkpoint_pct = value;
    }
    if let Some(value) = file.stale_secs {
        config.stale_secs = value;
    }
    if let Some(value) = file.refresh_secs {
        config.refresh_secs = value;
    }
    if let Some(commands) = file.commands {
        if let Some(argv) = commands.claude {
            config.claude = argv;
        }
        if let Some(argv) = commands.codex {
            config.codex = argv;
        }
        if let Some(argv) = commands.cursor {
            config.cursor = argv;
        }
    }
    Ok(config)
}

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}
