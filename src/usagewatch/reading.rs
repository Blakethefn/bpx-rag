use chrono::{DateTime, Utc};

use crate::usagewatch::board::{self, Service, Status, Window};

pub fn unavailable(name: &str) -> Service {
    Service {
        name: name.to_string(),
        status: Status::Unavailable,
        error: None,
        windows: Vec::new(),
        retrieved_at: None,
        ingested: false,
    }
}

pub fn live(name: &str, windows: Vec<Window>, now: DateTime<Utc>) -> Service {
    Service {
        name: name.to_string(),
        status: Status::Live,
        error: None,
        windows,
        retrieved_at: Some(board::stamp(now)),
        ingested: false,
    }
}

pub fn remembered(
    previous: Option<&Service>,
    name: &str,
    now: DateTime<Utc>,
    stale_secs: u64,
    error: &str,
) -> Service {
    if previous
        .and_then(|service| service.retrieved_at.as_ref())
        .is_some()
    {
        keep(previous, name, now, stale_secs, error)
    } else {
        unavailable(name)
    }
}

pub fn keep(
    previous: Option<&Service>,
    name: &str,
    now: DateTime<Utc>,
    stale_secs: u64,
    error: &str,
) -> Service {
    let Some(previous) = previous.filter(|service| service.retrieved_at.is_some()) else {
        return Service {
            name: name.to_string(),
            status: Status::Unavailable,
            error: Some(error.to_string()),
            windows: Vec::new(),
            retrieved_at: None,
            ingested: false,
        };
    };
    let stale = previous
        .retrieved_at
        .as_deref()
        .is_some_and(|stamp| board::is_stale(stamp, now, stale_secs));
    Service {
        name: name.to_string(),
        status: if stale { Status::Stale } else { Status::Cached },
        error: Some(error.to_string()),
        windows: previous.windows.clone(),
        retrieved_at: previous.retrieved_at.clone(),
        ingested: false,
    }
}
