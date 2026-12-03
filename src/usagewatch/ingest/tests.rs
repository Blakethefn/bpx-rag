use super::ingest;
use crate::usagewatch::board::Status;
use crate::usagewatch::store::Store;

#[test]
fn ingest_claude_rate_limits() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path()).unwrap();
    let document = r#"{"rate_limits":{"five_hour":{"used_percentage":1,"resets_at":2},"seven_day":{"used_percentage":3,"resets_at":4}}}"#;
    let board = ingest(&store, "claude", document).unwrap();
    let claude = board
        .services
        .iter()
        .find(|service| service.name == "claude")
        .unwrap();
    assert_eq!(claude.status, Status::Live);
    assert_eq!(claude.windows.len(), 2);
    assert_eq!(claude.windows[0].name, "five_hour");
    assert_eq!(claude.windows[0].used_pct, 1.0);
    assert_eq!(claude.windows[0].resets_at, Some(2));
    assert_eq!(claude.windows[0].window_minutes, Some(300));
    assert_eq!(claude.windows[1].name, "seven_day");
    assert_eq!(claude.windows[1].used_pct, 3.0);
    assert_eq!(claude.windows[1].resets_at, Some(4));
    assert_eq!(claude.windows[1].window_minutes, Some(10080));
    let codex = board
        .services
        .iter()
        .find(|service| service.name == "codex")
        .unwrap();
    assert_eq!(codex.status, Status::Unavailable);
}

#[test]
fn ingest_codex_primary_and_secondary() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path()).unwrap();
    let document = r#"{"rate_limits":[{"limit_id":"codex","primary":{"used_percent":1,"window_minutes":300,"resets_at":2},"secondary":{"used_percent":3,"window_minutes":10080,"resets_at":4}}]}"#;
    let board = ingest(&store, "codex", document).unwrap();
    let codex = board
        .services
        .iter()
        .find(|service| service.name == "codex")
        .unwrap();
    assert_eq!(codex.status, Status::Live);
    assert_eq!(codex.windows[0].name, "primary");
    assert_eq!(codex.windows[0].used_pct, 1.0);
    assert_eq!(codex.windows[0].resets_at, Some(2));
    assert_eq!(codex.windows[0].window_minutes, Some(300));
    assert_eq!(codex.windows[1].name, "secondary");
    assert_eq!(codex.windows[1].used_pct, 3.0);
    assert_eq!(codex.windows[1].resets_at, Some(4));
    assert_eq!(codex.windows[1].window_minutes, Some(10080));
}
