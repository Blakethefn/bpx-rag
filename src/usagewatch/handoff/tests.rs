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

#[test]
fn lock_name_is_the_sha256_hex_digest_of_the_text() {
    assert_eq!(
        lock_name("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn lock_name_is_the_sha256_of_empty_text_for_empty_input() {
    assert_eq!(
        lock_name(""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn lock_name_is_64_lowercase_hex_characters() {
    let name = lock_name("# Handoff\n\nGoal: finish the port.\n");

    assert_eq!(name.len(), 64, "unexpected length: {name}");
    assert!(
        name.bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "not lowercase hex: {name}"
    );
}

#[test]
fn lock_name_differs_for_different_text() {
    assert_ne!(lock_name("a"), lock_name("b"));
}
