use chrono::{Duration, Utc};

use super::eligible;
use crate::usagewatch::board::{self, Board, Service, Status, Window};

#[test]
fn only_fresh_services_below_reserve_are_candidates() {
    let now = Utc::now();
    let old = now - Duration::seconds(901);
    let board = Board {
        retrieved_at: board::stamp(now),
        services: vec![
            service("claude", 25.0, now, Status::Live, true),
            service("codex", 10.0, old, Status::Live, true),
            service("stale", 5.0, now, Status::Stale, true),
            service("empty", 0.0, now, Status::Live, false),
            service("high", 80.0, now, Status::Live, true),
        ],
    };

    let selected = eligible(&board, now, 900, 70.0, None);

    assert_eq!(
        selected
            .iter()
            .map(|service| service.name.as_str())
            .collect::<Vec<_>>(),
        vec!["claude"]
    );
}

#[test]
fn candidates_are_ordered_by_usage_then_service_name() {
    let now = Utc::now();
    let board = Board {
        retrieved_at: board::stamp(now),
        services: vec![
            service("codex", 30.0, now, Status::Live, true),
            service("claude", 30.0, now, Status::Live, true),
        ],
    };

    let selected = eligible(&board, now, 900, 70.0, Some("codex"));

    assert_eq!(selected[0].name, "claude");
}

#[test]
fn future_samples_invalid_usage_and_pre_reset_samples_are_rejected() {
    let now = Utc::now();
    let prior_reset = now.timestamp() - 1;
    let board = Board {
        retrieved_at: board::stamp(now),
        services: vec![
            service_with_window("future", 1.0, now + Duration::seconds(1), None),
            service_with_window("negative", -1.0, now, None),
            service_with_window("overfull", 101.0, now, None),
            service_with_window("nan", f64::NAN, now, None),
            service_with_window(
                "before_reset",
                1.0,
                now - Duration::seconds(2),
                Some(prior_reset),
            ),
        ],
    };

    assert!(eligible(&board, now, 900, 150.0, None).is_empty());
}

fn service(
    name: &str,
    used_pct: f64,
    at: chrono::DateTime<Utc>,
    status: Status,
    has_windows: bool,
) -> Service {
    Service {
        name: name.into(),
        status,
        error: None,
        windows: if has_windows {
            vec![Window {
                name: "primary".into(),
                used_pct,
                resets_at: None,
                window_minutes: Some(300),
            }]
        } else {
            Vec::new()
        },
        retrieved_at: Some(board::stamp(at)),
        ingested: false,
    }
}

fn service_with_window(
    name: &str,
    used_pct: f64,
    at: chrono::DateTime<Utc>,
    resets_at: Option<i64>,
) -> Service {
    Service {
        name: name.into(),
        status: Status::Live,
        error: None,
        windows: vec![Window {
            name: "primary".into(),
            used_pct,
            resets_at,
            window_minutes: Some(300),
        }],
        retrieved_at: Some(board::stamp(at)),
        ingested: false,
    }
}
