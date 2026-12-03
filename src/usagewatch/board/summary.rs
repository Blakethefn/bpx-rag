use chrono::{DateTime, Utc};

use super::{effective_status, fullest, Board, Service, Status};

pub fn summary(board: &Board, now: DateTime<Utc>, stale_secs: u64) -> String {
    let parts: Vec<String> = board
        .services
        .iter()
        .map(|service| phrase(service, now, stale_secs))
        .collect();
    format!("{}.", parts.join("; "))
}

fn phrase(service: &Service, now: DateTime<Utc>, stale_secs: u64) -> String {
    let status = effective_status(service, now, stale_secs);
    match fullest(service) {
        Some(window) => {
            let reset = window
                .resets_at
                .map(|seconds| format!(", resets {seconds}"))
                .unwrap_or_default();
            format!(
                "{} {} is {:.1}% ({}{reset})",
                service.name,
                window.name,
                window.used_pct,
                label(status)
            )
        }
        None => format!("{} is {}", service.name, label(status)),
    }
}

fn label(status: Status) -> &'static str {
    match status {
        Status::Live => "live",
        Status::Cached => "cached",
        Status::Stale => "stale",
        Status::Unavailable => "unavailable",
    }
}
