use anyhow::Result;
use chrono::{DateTime, Utc};

use crate::usagewatch::board::{self, Board, Service};
use crate::usagewatch::claude;
use crate::usagewatch::codex;
use crate::usagewatch::config;
use crate::usagewatch::cursor;
use crate::usagewatch::store::Store;

type Fetch = fn(Option<&Service>, DateTime<Utc>, u64) -> Result<Service>;

/// Network fetches run without the board lock, so a manual ingest is never blocked
/// behind them. The lock is taken again only to merge and save.
pub fn refresh() -> Result<()> {
    let config = config::load()?;
    let store = Store::open()?;
    let (loaded, readable) = load_board(&store, Utc::now())?;
    let fetched = fetch_services(&loaded, Utc::now(), config.stale_secs)?;
    let lock = store.lock()?;
    let saved = Utc::now();
    let current = match lock.load() {
        Ok(board) => board,
        // The board was readable at load and is not now: saving over it could drop a
        // manual ingest that landed during the fetch, so abort instead.
        Err(error) if readable => {
            return Err(error.context("board became unreadable during refresh; not saving"))
        }
        Err(_) => board::empty(saved),
    };
    let services = merge(&current, fetched, &loaded);
    lock.save(&Board {
        retrieved_at: board::stamp(saved),
        services,
    })
}

/// Returns the board and whether it was readable. An unreadable board is replaced
/// rather than failing the refresh.
fn load_board(store: &Store, now: DateTime<Utc>) -> Result<(Board, bool)> {
    let lock = store.lock()?;
    Ok(match lock.load() {
        Ok(board) => (board, true),
        Err(error) => {
            eprintln!("[usagewatch] ignoring unreadable board: {error:#}");
            (board::empty(now), false)
        }
    })
}

fn fetch_services(existing: &Board, now: DateTime<Utc>, stale_secs: u64) -> Result<Vec<Service>> {
    Ok(vec![
        service(existing, "claude", now, stale_secs, claude::fetch)?,
        service(existing, "codex", now, stale_secs, codex::fetch)?,
        service(existing, "cursor", now, stale_secs, cursor::fetch)?,
    ])
}

/// Keeps a fresh manual ingest as-is; otherwise fetches the service anew.
fn service(
    existing: &Board,
    name: &str,
    now: DateTime<Utc>,
    stale_secs: u64,
    fetch: Fetch,
) -> Result<Service> {
    match board::find(existing, name) {
        Some(kept) if keep_ingested(existing, name, now, stale_secs) => Ok(kept.clone()),
        previous => fetch(previous, now, stale_secs),
    }
}

/// Prefers a manual ingest that changed after `loaded` was read over the fetched
/// result, so the fetch never overwrites newer user data. Changes are detected by
/// comparing the whole entry, not timestamps, so two writes in the same second count.
fn merge(current: &Board, fetched: Vec<Service>, loaded: &Board) -> Vec<Service> {
    fetched
        .into_iter()
        .map(|service| match board::find(current, &service.name) {
            Some(manual) if manual.ingested && changed_since(loaded, manual) => manual.clone(),
            _ => service,
        })
        .collect()
}

fn changed_since(loaded: &Board, manual: &Service) -> bool {
    let Some(before) = board::find(loaded, &manual.name) else {
        return true;
    };
    serde_json::to_string(before).ok() != serde_json::to_string(manual).ok()
}

/// True only for a manual ingest that is still within the stale window.
pub(crate) fn keep_ingested(
    existing: &Board,
    service: &str,
    now: DateTime<Utc>,
    stale_secs: u64,
) -> bool {
    board::find(existing, service).is_some_and(|found| {
        found.ingested
            && found
                .retrieved_at
                .as_deref()
                .is_some_and(|stamp| !board::is_stale(stamp, now, stale_secs))
    })
}

#[cfg(test)]
mod tests;
