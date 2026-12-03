use std::fs;

use chrono::{Duration, Utc};

use super::{decide, Action, Input};
use crate::usagewatch::board::{self, Board, Service, Status, Window};
use crate::usagewatch::config::Mode;

#[test]
fn quiet_reading_and_checkpoint() {
    let quiet = at(69.0, Status::Live, Mode::Checkpoint, false);
    assert_eq!(quiet.action, Action::Quiet);

    let reading = at(70.0, Status::Live, Mode::Checkpoint, false);
    assert_eq!(reading.action, Action::Reading);
    assert!(reading.message.contains("70.0%"));

    let checkpoint = at(85.0, Status::Live, Mode::Checkpoint, false);
    assert_eq!(checkpoint.action, Action::Checkpoint);
    assert!(checkpoint.destination.is_none());
    assert!(checkpoint.message.contains("goal"));
    assert!(checkpoint.message.contains("decisions already made"));
    assert!(checkpoint.message.contains("files touched"));
    assert!(checkpoint.message.contains("what was verified"));
    assert!(checkpoint.message.contains("single next action"));
    assert!(checkpoint.message.contains("Do not re-survey the repo"));
    assert!(checkpoint.message.contains("85.0%"));
    assert!(checkpoint.handoff.ends_with("handoff.md"));
}

#[test]
fn stale_reading_does_not_checkpoint_or_move() {
    let marked = at(96.0, Status::Stale, Mode::Auto, true);
    assert_eq!(marked.action, Action::Reading);
    assert!(marked.destination.is_none());

    let now = Utc::now();
    let old = now - Duration::seconds(901);
    let board = Board {
        retrieved_at: board::stamp(old),
        services: vec![
            aged("claude", 96.0, Status::Live, old),
            aged("codex", 10.0, Status::Live, old),
            board::unavailable("cursor"),
        ],
    };
    let decision = run(&board, Mode::Auto, None, true);
    assert_eq!(decision.action, Action::Reading);
    assert!(decision.destination.is_none());
}

#[test]
fn auto_without_handoff_returns_checkpoint() {
    let decision = at(90.0, Status::Live, Mode::Auto, false);
    assert_eq!(decision.action, Action::Checkpoint);
    assert!(decision.destination.is_none());
}

#[test]
fn auto_with_handoff_moves_to_lower_service() {
    let now = Utc::now();
    let board = Board {
        retrieved_at: board::stamp(now),
        services: vec![
            fresh("claude", "five_hour", 90.0, now),
            fresh("codex", "primary", 40.0, now),
            fresh("cursor", "billing_cycle", 15.0, now),
        ],
    };
    let decision = run(&board, Mode::Auto, None, true);
    assert_eq!(decision.service, "claude");
    assert_eq!(decision.action, Action::Move);
    assert_eq!(decision.destination.as_deref(), Some("cursor"));
    assert_eq!(decision.used_pct, 90.0);
}

fn at(used_pct: f64, status: Status, mode: Mode, note: bool) -> super::Decision {
    let now = Utc::now();
    let mut claude = fresh("claude", "five_hour", used_pct, now);
    claude.status = status;
    let board = Board {
        retrieved_at: board::stamp(now),
        services: vec![
            claude,
            fresh("codex", "primary", 10.0, now),
            board::unavailable("cursor"),
        ],
    };
    run(&board, mode, Some("claude"), note)
}

fn run(board: &Board, mode: Mode, service: Option<&str>, note: bool) -> super::Decision {
    let dir = tempfile::tempdir().unwrap();
    let handoff = dir.path().join("handoff.md");
    if note {
        fs::write(&handoff, "goal\n").unwrap();
    }
    decide(&Input {
        board,
        mode,
        warn_pct: 70.0,
        checkpoint_pct: 85.0,
        stale_secs: 900,
        service,
        handoff: &handoff,
        now: Utc::now(),
    })
}

fn fresh(name: &str, window: &str, used_pct: f64, now: chrono::DateTime<Utc>) -> Service {
    aged(name, used_pct, Status::Live, now).rename(window)
}

fn aged(name: &str, used_pct: f64, status: Status, now: chrono::DateTime<Utc>) -> Service {
    let mut service = board::live(
        name,
        vec![Window {
            name: "five_hour".into(),
            used_pct,
            resets_at: Some(1_700_000_000),
            window_minutes: Some(300),
        }],
        now,
    );
    service.status = status;
    service
}

trait Rename {
    fn rename(self, window: &str) -> Self;
}

impl Rename for Service {
    fn rename(mut self, window: &str) -> Self {
        if let Some(item) = self.windows.first_mut() {
            item.name = window.to_string();
        }
        self
    }
}
