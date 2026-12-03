use std::env;
use std::path::PathBuf;

pub fn state_dir() -> PathBuf {
    env_path("USAGEWATCH_STATE_DIR")
        .unwrap_or_else(|| xdg_dir("XDG_STATE_HOME", ".local/state").join("usagewatch"))
}

pub fn config_path() -> PathBuf {
    let dir = env_path("USAGEWATCH_CONFIG_DIR")
        .unwrap_or_else(|| xdg_dir("XDG_CONFIG_HOME", ".config").join("usagewatch"));
    dir.join("config.toml")
}

pub fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

pub fn home() -> PathBuf {
    env_path("HOME").unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg_dir(key: &str, fallback: &str) -> PathBuf {
    env_path(key).unwrap_or_else(|| home().join(fallback))
}
