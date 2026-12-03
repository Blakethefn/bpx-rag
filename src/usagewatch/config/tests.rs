use super::mode::mode_from;
use super::{parse, Config, Mode};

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

#[test]
fn enabled_defaults_to_false_without_a_config_file() {
    let config = parse("").expect("empty config parses");
    assert!(!config.enabled);
    assert!(!Config::default().enabled);
}

#[test]
fn enabled_true_is_parsed() {
    let config = parse("enabled = true\n").expect("enabled config parses");
    assert!(config.enabled);
}

#[test]
fn enabled_false_is_parsed() {
    let config = parse("enabled = false\n").expect("disabled config parses");
    assert!(!config.enabled);
}

#[test]
fn enabled_rejects_a_non_boolean_value() {
    assert!(parse("enabled = \"yes\"\n").is_err());
}

#[test]
fn user_config_default_mode_applies_without_a_cwd_file() {
    let config = parse("default_mode = \"read\"\n").expect("config parses");
    let mode = mode_from(None, None, &config).unwrap();
    assert_eq!(mode, Mode::Read);
}

#[test]
fn legacy_cursor_move_command_is_ignored() {
    let config = parse("[move]\ncursor = [\"agent\", \"-p\"]\n").expect("legacy key still parses");
    assert_eq!(config.command("claude"), Some(&["claude".to_string(), "-p".to_string()][..]));
    assert!(config.command("cursor").is_none());
}
