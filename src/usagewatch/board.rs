use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub retrieved_at: String,
    pub services: Vec<Service>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Service {
    pub name: String,
    pub status: Status,
    pub error: Option<String>,
    #[serde(default)]
    pub windows: Vec<Window>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieved_at: Option<String>,
    /// True only for a manual `usagewatch ingest`; polled services leave it false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ingested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Live,
    Cached,
    Stale,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub name: String,
    pub used_pct: f64,
    #[serde(default)]
    pub resets_at: Option<i64>,
    #[serde(default)]
    pub window_minutes: Option<i64>,
}

pub fn stamp(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn empty(now: DateTime<Utc>) -> Board {
    Board {
        retrieved_at: stamp(now),
        services: names().into_iter().map(unavailable).collect(),
    }
}

pub use crate::usagewatch::reading::{keep, live, remembered, unavailable};

pub fn normalize(mut board: Board) -> Board {
    board
        .services
        .retain(|service| names().contains(&service.name.as_str()));
    for name in names() {
        if !board.services.iter().any(|service| service.name == name) {
            board.services.push(unavailable(name));
        }
    }
    board.services.sort_by_key(|service| rank(&service.name));
    board
}

pub fn find<'a>(board: &'a Board, name: &str) -> Option<&'a Service> {
    board.services.iter().find(|service| service.name == name)
}

pub fn upsert(board: &mut Board, service: Service) {
    if let Some(slot) = board
        .services
        .iter_mut()
        .find(|slot| slot.name == service.name)
    {
        *slot = service;
    } else {
        board.services.push(service);
    }
}

pub fn fullest(service: &Service) -> Option<&Window> {
    service.windows.iter().max_by(|left, right| {
        left.used_pct
            .partial_cmp(&right.used_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

pub fn fullest_pct(service: &Service) -> f64 {
    fullest(service)
        .map(|window| window.used_pct)
        .unwrap_or(0.0)
}

pub fn is_stale(stamp: &str, now: DateTime<Utc>, stale_secs: u64) -> bool {
    let Ok(then) = DateTime::parse_from_rfc3339(stamp) else {
        return true;
    };
    let stale_secs = i64::try_from(stale_secs).unwrap_or(i64::MAX);
    then > now || now.signed_duration_since(then).num_seconds() > stale_secs
}

pub fn effective_status(service: &Service, now: DateTime<Utc>, stale_secs: u64) -> Status {
    match service.status {
        Status::Unavailable => Status::Unavailable,
        Status::Stale => Status::Stale,
        Status::Live | Status::Cached => {
            let stale = service
                .retrieved_at
                .as_deref()
                .is_none_or(|stamp| is_stale(stamp, now, stale_secs));
            if stale {
                Status::Stale
            } else {
                service.status
            }
        }
    }
}

mod summary;

#[cfg(test)]
mod tests;

pub use summary::summary;

fn names() -> [&'static str; 2] {
    ["claude", "codex"]
}

pub(crate) fn rank(name: &str) -> usize {
    match name {
        "claude" => 0,
        "codex" => 1,
        _ => 2,
    }
}
