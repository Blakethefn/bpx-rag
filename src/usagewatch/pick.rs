use chrono::{DateTime, Utc};

use crate::usagewatch::board::{self, Board, Service, Status};
use crate::usagewatch::decide::Input;

pub fn destination(input: &Input<'_>, current: &str) -> Option<String> {
    eligible(
        input.board,
        input.now,
        input.stale_secs,
        input.warn_pct,
        Some(current),
    )
    .first()
    .map(|service| service.name.clone())
}

pub fn eligible<'a>(
    board: &'a Board,
    now: DateTime<Utc>,
    stale_secs: u64,
    reserve_pct: f64,
    excluded_service: Option<&str>,
) -> Vec<&'a Service> {
    let mut eligible: Vec<_> = board
        .services
        .iter()
        .filter(|service| Some(service.name.as_str()) != excluded_service)
        .filter(|service| !service.windows.is_empty())
        .filter(|service| windows_are_current(service, now))
        .filter(|service| {
            matches!(
                board::effective_status(service, now, stale_secs),
                Status::Live | Status::Cached
            )
        })
        .filter(|service| board::fullest_pct(service) < reserve_pct)
        .collect();
    eligible.sort_by(|left, right| {
        board::fullest_pct(left)
            .partial_cmp(&board::fullest_pct(right))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| board::rank(&left.name).cmp(&board::rank(&right.name)))
    });
    eligible
}

fn windows_are_current(service: &Service, now: DateTime<Utc>) -> bool {
    let Some(retrieved_at) = service
        .retrieved_at
        .as_deref()
        .and_then(|stamp| DateTime::parse_from_rfc3339(stamp).ok())
        .map(|stamp| stamp.with_timezone(&Utc))
    else {
        return false;
    };
    service.windows.iter().all(|window| {
        window.used_pct.is_finite()
            && window.used_pct >= 0.0
            && window.used_pct <= 100.0
            && window
                .resets_at
                .is_none_or(|reset| reset > now.timestamp() || retrieved_at.timestamp() >= reset)
    })
}

pub fn select<'a>(board: &'a Board, requested: Option<&str>) -> Option<&'a Service> {
    if let Some(name) = requested {
        if let Some(service) = board::find(board, name) {
            return Some(service);
        }
    }
    board.services.iter().max_by(|left, right| {
        board::fullest_pct(left)
            .partial_cmp(&board::fullest_pct(right))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| board::rank(&right.name).cmp(&board::rank(&left.name)))
    })
}

#[cfg(test)]
mod tests;
