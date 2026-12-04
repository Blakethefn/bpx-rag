use std::{env, fs, path::PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct Config {
    pub enabled: bool,
    pub max_parallel: usize,
    pub per_service_max: usize,
    pub timeout_secs: u64,
    pub claude: Vec<String>,
    pub codex: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            max_parallel: 4,
            per_service_max: 1,
            timeout_secs: 1800,
            claude: vec![
                "claude".into(),
                "-p".into(),
                "--restricted".into(),
                "--strict-mcp-config".into(),
                "--mcp-config".into(),
                r#"{"mcpServers":{}}"#.into(),
                "--disallowedTools".into(),
                "Agent".into(),
            ],
            codex: vec![
                "codex".into(),
                "exec".into(),
                "--ignore-user-config".into(),
                "--disable".into(),
                "multi_agent".into(),
                "-c".into(),
                "mcp_servers={}".into(),
            ],
        }
    }
}

impl Config {
    pub fn command(&self, service: &str) -> Option<&[String]> {
        match service {
            "claude" => Some(&self.claude),
            "codex" => Some(&self.codex),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct FileConfig {
    enabled: Option<bool>,
    max_parallel: Option<usize>,
    per_service_max: Option<usize>,
    timeout_secs: Option<u64>,
    commands: Option<Commands>,
}

#[derive(Deserialize)]
struct Commands {
    claude: Option<Vec<String>>,
    codex: Option<Vec<String>>,
}

pub fn load() -> Result<Config> {
    let path = config_path();
    if !path.is_file() {
        return Ok(Config::default());
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Config> {
    let file: FileConfig = toml::from_str(text).context("failed to parse agents config")?;
    let mut config = Config::default();
    config.enabled = file.enabled.unwrap_or(config.enabled);
    config.max_parallel = file.max_parallel.unwrap_or(config.max_parallel);
    config.per_service_max = file.per_service_max.unwrap_or(config.per_service_max);
    config.timeout_secs = file.timeout_secs.unwrap_or(config.timeout_secs);
    if let Some(commands) = file.commands {
        if let Some(argv) = commands.claude {
            config.claude = argv;
        }
        if let Some(argv) = commands.codex {
            config.codex = argv;
        }
    }
    if config.max_parallel == 0 || config.per_service_max == 0 || config.timeout_secs == 0 {
        bail!("agents limits must be greater than zero");
    }
    for (service, argv) in [("claude", &config.claude), ("codex", &config.codex)] {
        if argv.is_empty() || argv.iter().any(|arg| arg.is_empty()) {
            bail!("agents command for {service} must contain non-empty arguments");
        }
    }
    Ok(config)
}

pub fn config_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"))
                .join(".config")
        })
        .join("agents")
        .join("config.toml")
}
