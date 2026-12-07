use super::{append_syscall, truncate};
use std::fs;

#[test]
fn syscall_capture_keeps_number_and_discards_arguments() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("syscall");
    fs::write(&path, "257 0xsecret-pointer 0xother-secret\n").unwrap();
    let mut report = String::new();
    append_syscall(&mut report, "syscall", path.to_str().unwrap());
    assert!(report.contains("number=257"));
    assert!(!report.contains("secret"));
}

#[test]
fn truncate_respects_utf8_boundaries() {
    let mut text = "ab€cd".to_owned();
    truncate(&mut text, 4);
    assert_eq!(text, "ab");
}
