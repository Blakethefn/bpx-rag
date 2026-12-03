mod board;
mod claude;
mod codex;
mod config;
mod cursor;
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

use std::io::{self, Read};

use anyhow::Result;
use chrono::Utc;

use crate::cli::UsagewatchAction;

pub fn dispatch(action: UsagewatchAction) -> Result<()> {
    match action {
        UsagewatchAction::Refresh => refresh::refresh(),
        UsagewatchAction::Status => status(),
        UsagewatchAction::Decide => print_decision(),
        UsagewatchAction::Ingest { service } => ingest_stdin(&service),
        UsagewatchAction::Run => run::run(),
        UsagewatchAction::Move => handoff::move_task(),
    }
}

fn status() -> Result<()> {
    let store = store::Store::open()?;
    println!("{}", serde_json::to_string(&store.load()?)?);
    Ok(())
}

fn print_decision() -> Result<()> {
    let loaded = config::load()?;
    let mode = config::resolve_mode(&loaded)?;
    let store = store::Store::open()?;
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
    let mut document = String::new();
    io::stdin().read_to_string(&mut document)?;
    ingest::ingest(&store::Store::open()?, service, &document)?;
    Ok(())
}
