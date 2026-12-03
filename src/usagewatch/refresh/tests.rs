use chrono::{DateTime, Duration, TimeZone, Utc};

use super::{keep_ingested, merge, service};
use crate::usagewatch::board::{self, Board, Service, Status};

const STALE_SECS: u64 = 900;
const REFRESH_SECS: u64 = 300;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0)
        .single()
        .expect("fixed timestamp")
}

fn board_with_claude_at(at: DateTime<Utc>, ingested: bool) -> Board {
    Board {
        retrieved_at: board::stamp(at),
        services: vec![Service {
            name: "claude".to_string(),
            status: Status::Live,
            error: None,
            windows: Vec::new(),
            retrieved_at: Some(board::stamp(at)),
            ingested,
        }],
    }
}

fn fake_fetch(
    _previous: Option<&Service>,
    _now: DateTime<Utc>,
    _stale_secs: u64,
) -> anyhow::Result<Service> {
    Ok(Service {
        name: "claude".to_string(),
        status: Status::Live,
        error: Some("fetched".to_string()),
        windows: Vec::new(),
        retrieved_at: None,
        ingested: false,
    })
}

#[test]
fn keeps_a_service_ingested_within_the_stale_window() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(10), true);
    assert!(keep_ingested(&board, "claude", now, STALE_SECS));
}

#[test]
fn does_not_keep_a_service_ingested_outside_the_stale_window() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(2000), true);
    assert!(!keep_ingested(&board, "claude", now, STALE_SECS));
}

#[test]
fn does_not_keep_a_service_missing_from_the_board() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(10), true);
    assert!(!keep_ingested(&board, "codex", now, STALE_SECS));
}

#[test]
fn does_not_keep_a_fresh_polled_service() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(10), false);
    assert!(!keep_ingested(&board, "claude", now, STALE_SECS));
}

#[test]
fn fetches_a_fresh_polled_service_instead_of_keeping_it() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(10), false);
    let result = service(&board, "claude", now, STALE_SECS, fake_fetch)
        .expect("fetch succeeds");
    assert_eq!(result.error.as_deref(), Some("fetched"));
}

#[test]
fn keeps_a_fresh_ingested_service_without_fetching() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(10), true);
    let result = service(&board, "claude", now, STALE_SECS, fake_fetch)
        .expect("kept service");
    assert_eq!(result.error, None);
    assert!(result.ingested);
}

#[test]
fn does_not_keep_a_stale_ingested_service() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(2000), true);
    let result = service(&board, "claude", now, STALE_SECS, fake_fetch)
        .expect("fetch succeeds");
    assert_eq!(result.error.as_deref(), Some("fetched"));
}

#[test]
fn polled_service_is_refetched_after_refresh_interval() {
    let now = now();
    let board = board_with_claude_at(now - Duration::seconds(REFRESH_SECS as i64 + 1), false);
    let result = service(&board, "claude", now, STALE_SECS, fake_fetch)
        .expect("fetch succeeds");
    assert_eq!(result.error.as_deref(), Some("fetched"));
}

#[test]
fn merge_keeps_a_manual_ingest_that_changed_within_the_same_second() {
    let at = now();
    let loaded = board_with_claude_at(at, true);
    let mut manual = board_with_claude_at(at, true);
    manual.services[0].error = Some("ingested again".to_string());
    let fetched = vec![Service {
        name: "claude".to_string(),
        status: Status::Live,
        error: Some("fetched".to_string()),
        windows: Vec::new(),
        retrieved_at: Some(board::stamp(at)),
        ingested: false,
    }];

    let merged = merge(&manual, fetched, &loaded);

    assert_eq!(merged[0].error.as_deref(), Some("ingested again"));
    assert!(merged[0].ingested);
}

#[test]
fn merge_prefers_the_fetch_when_the_board_did_not_change() {
    let at = now();
    let loaded = board_with_claude_at(at, true);
    let current = board_with_claude_at(at, true);
    let fetched = vec![Service {
        name: "claude".to_string(),
        status: Status::Live,
        error: Some("fetched".to_string()),
        windows: Vec::new(),
        retrieved_at: Some(board::stamp(at)),
        ingested: false,
    }];

    let merged = merge(&current, fetched, &loaded);

    assert_eq!(merged[0].error.as_deref(), Some("fetched"));
}

