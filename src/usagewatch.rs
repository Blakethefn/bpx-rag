mod board;
mod claude;
mod codex;
pub(crate) mod config;
mod decide;
mod fixture;
mod handoff;
mod http;
mod ingest;
mod note;
mod parse;
mod paths;
mod pick;
mod reading;
mod refresh;
mod rollout;
mod run;
mod store;

use std::io;

use anyhow::Result;
use chrono::Utc;

use crate::cli::UsagewatchAction;

pub fn dispatch(action: UsagewatchAction) -> Result<()> {
    match action {
        UsagewatchAction::Refresh => refresh::refresh(),
        UsagewatchAction::Status => status(),
        UsagewatchAction::Decide => print_decision(),
        UsagewatchAction::Ingest { service } => ingest_stdin(&service),
        UsagewatchAction::Run if !enabled()? => Ok(()),
        UsagewatchAction::Run => run::run(),
        UsagewatchAction::Move if !enabled()? => Ok(()),
        UsagewatchAction::Move => handoff::move_task(),
    }
}

fn enabled() -> Result<bool> {
    Ok(config::load()?.enabled)
}

pub(crate) fn eligible_services(excluded: Option<&str>) -> Result<Vec<String>> {
    let config = config::load()?;
    anyhow::ensure!(
        config.enabled,
        "usagewatch is disabled; cannot route by usage"
    );
    let board = store::Store::open()?.load()?;
    let now = Utc::now();
    anyhow::ensure!(
        !board::is_stale(&board.retrieved_at, now, config.stale_secs),
        "usage board is stale; refresh usagewatch before routing"
    );
    Ok(
        pick::eligible(&board, now, config.stale_secs, config.warn_pct, excluded)
            .into_iter()
            .map(|service| service.name.clone())
            .collect(),
    )
}

fn status() -> Result<()> {
    let store = store::Store::open()?;
    println!("{}", serde_json::to_string(&store.load()?)?);
    Ok(())
}

fn print_decision() -> Result<()> {
    let loaded = config::load()?;
    let store = store::Store::open()?;
    if !loaded.enabled {
        println!(
            "{}",
            serde_json::to_string(&decide::disabled(&store.handoff()))?
        );
        return Ok(());
    }
    let mode = config::resolve_mode(&loaded)?;
    let board = store.load()?;
    let service = config::requested_service()?;
    let decision = decide::decide(&decide::Input {
        board: &board,
        mode,
        warn_pct: loaded.warn_pct,
        checkpoint_pct: loaded.checkpoint_pct,
        stale_secs: loaded.stale_secs,
        service: service.as_deref(),
        handoff: &store.handoff(),
        now: Utc::now(),
    });
    println!("{}", serde_json::to_string(&decision)?);
    Ok(())
}

fn ingest_stdin(service: &str) -> Result<()> {
    let document = ingest::read_limited(io::stdin())?;
    ingest::ingest(&store::Store::open()?, service, &document)?;
    Ok(())
}
