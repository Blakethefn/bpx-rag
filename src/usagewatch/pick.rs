use crate::usagewatch::board::{self, Board, Service, Status};
use crate::usagewatch::decide::Input;

pub fn destination(input: &Input<'_>, current: &str) -> Option<String> {
    let mut best: Option<(&Service, f64)> = None;
    for service in &input.board.services {
        if service.name == current || service.windows.is_empty() {
            continue;
        }
        let status = board::effective_status(service, input.now, input.stale_secs);
        if !matches!(status, Status::Live | Status::Cached) {
            continue;
        }
        let used_pct = board::fullest_pct(service);
        if used_pct >= input.warn_pct {
            continue;
        }
        let replace = match best {
            None => true,
            Some((_, best_pct)) => used_pct < best_pct,
        };
        if replace {
            best = Some((service, used_pct));
        }
    }
    best.map(|(service, _)| service.name.clone())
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
            .then_with(|| rank(&right.name).cmp(&rank(&left.name)))
    })
}

fn rank(name: &str) -> usize {
    match name {
        "claude" => 0,
        "codex" => 1,
        "cursor" => 2,
        _ => 3,
    }
}
