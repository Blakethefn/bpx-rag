use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::usagewatch::board::{self, Board, Status};
use crate::usagewatch::config::Mode;
use crate::usagewatch::note;
use crate::usagewatch::pick;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Quiet,
    Reading,
    Checkpoint,
    Move,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub action: Action,
    pub service: String,
    pub used_pct: f64,
    pub resets_at: Option<i64>,
    pub destination: Option<String>,
    pub handoff: String,
    pub message: String,
}

pub struct Input<'a> {
    pub board: &'a Board,
    pub mode: Mode,
    pub warn_pct: f64,
    pub checkpoint_pct: f64,
    pub stale_secs: u64,
    pub service: Option<&'a str>,
    pub handoff: &'a Path,
    pub now: DateTime<Utc>,
}

pub fn disabled(handoff: &Path) -> Decision {
    Decision {
        action: Action::Quiet,
        service: "claude".into(),
        used_pct: 0.0,
        resets_at: None,
        destination: None,
        handoff: handoff.display().to_string(),
        message: "usagewatch is disabled.".into(),
    }
}

pub fn decide(input: &Input<'_>) -> Decision {
    let Some(service) = pick::select(input.board, input.service) else {
        return note::empty(input.handoff);
    };
    let window = board::fullest(service);
    let used_pct = window.map(|item| item.used_pct).unwrap_or(0.0);
    let resets_at = window.and_then(|item| item.resets_at);
    let status = board::effective_status(service, input.now, input.stale_secs);
    let destination = pick::destination(input, &service.name);
    let ready = note::note_ready(input.handoff);
    let action = action_for(
        input.mode,
        status,
        used_pct,
        (input.warn_pct, input.checkpoint_pct),
        ready,
        destination.is_some(),
        service.windows.is_empty(),
    );
    let summary = board::summary(input.board, input.now, input.stale_secs);
    let message = note::message(action, input.handoff, destination.as_deref(), &summary);
    Decision {
        action,
        service: service.name.clone(),
        used_pct,
        resets_at,
        destination: if action == Action::Move {
            destination
        } else {
            None
        },
        handoff: input.handoff.display().to_string(),
        message,
    }
}

fn action_for(
    mode: Mode,
    status: Status,
    used_pct: f64,
    (warn_pct, checkpoint_pct): (f64, f64),
    note_ready: bool,
    has_destination: bool,
    no_windows: bool,
) -> Action {
    let fresh = matches!(status, Status::Live | Status::Cached);
    if !fresh {
        return if no_windows && status == Status::Unavailable {
            Action::Quiet
        } else {
            Action::Reading
        };
    }
    if used_pct < warn_pct {
        return Action::Quiet;
    }
    if used_pct < checkpoint_pct {
        return Action::Reading;
    }
    match mode {
        Mode::Read => Action::Reading,
        Mode::Checkpoint => Action::Checkpoint,
        Mode::Auto if note_ready && has_destination => Action::Move,
        Mode::Auto => Action::Checkpoint,
    }
}

#[cfg(test)]
mod tests;
