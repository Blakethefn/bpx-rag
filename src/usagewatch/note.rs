use std::fs;
use std::path::Path;

use crate::usagewatch::decide::{Action, Decision};

pub fn message(action: Action, handoff: &Path, destination: Option<&str>, summary: &str) -> String {
    match action {
        Action::Checkpoint => format!(
            "Write {} with the goal, decisions already made, files touched, what was verified, and the single next action, then stop. Do not re-survey the repo. {summary}",
            handoff.display()
        ),
        Action::Move => format!("Move to {}. {summary}", destination.unwrap_or("another service")),
        Action::Reading | Action::Quiet => summary.to_string(),
    }
}

pub fn note_ready(path: &Path) -> bool {
    fs::read_to_string(path)
        .map(|text| !text.trim().is_empty())
        .unwrap_or(false)
}

pub fn empty(handoff: &Path) -> Decision {
    Decision {
        action: Action::Quiet,
        service: "claude".into(),
        used_pct: 0.0,
        resets_at: None,
        destination: None,
        handoff: handoff.display().to_string(),
        message: "No usage readings.".into(),
    }
}
