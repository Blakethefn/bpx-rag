use super::mode::mode_from;
use super::{Config, Mode};

#[test]
fn default_mode_is_checkpoint() {
    let config = Config::default();
    let mode = mode_from(None, None, &config).unwrap();
    assert_eq!(mode, Mode::Checkpoint);
    assert_eq!(config.warn_pct, 70.0);
    assert_eq!(config.checkpoint_pct, 85.0);
    assert_eq!(config.stale_secs, 900);
    assert_eq!(config.refresh_secs, 300);
    assert_eq!(config.codex, vec!["codex", "exec"]);
}

#[test]
fn mode_precedence() {
    let config = Config::default();
    assert_eq!(
        mode_from(Some("auto"), Some("read"), &config).unwrap(),
        Mode::Auto
    );
    assert_eq!(mode_from(None, Some("read"), &config).unwrap(), Mode::Read);
}
