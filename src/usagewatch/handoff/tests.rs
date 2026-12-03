use super::*;

#[test]
fn positional_prefixes_a_leading_dash_with_a_space() {
    assert_eq!(positional("- a markdown bullet"), " - a markdown bullet");
}

#[test]
fn positional_prefixes_a_double_dash_flag_lookalike() {
    assert_eq!(positional("--dangerously-skip"), " --dangerously-skip");
}

#[test]
fn positional_leaves_plain_text_unchanged() {
    assert_eq!(positional("plain handoff"), "plain handoff");
}

#[test]
fn positional_leaves_empty_text_unchanged() {
    assert_eq!(positional(""), "");
}
