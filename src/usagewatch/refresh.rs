use anyhow::Result;
use chrono::Utc;

use crate::usagewatch::board::{self, Board};
use crate::usagewatch::claude;
use crate::usagewatch::codex;
use crate::usagewatch::config;
use crate::usagewatch::cursor;
use crate::usagewatch::store::Store;

pub fn refresh() -> Result<()> {
    let config = config::load()?;
    let store = Store::open()?;
    let now = Utc::now();
    let existing = match store.load() {
        Ok(board) => board,
        Err(error) => {
            eprintln!("[usagewatch] ignoring unreadable board: {error:#}");
            board::empty(now)
        }
    };
    let services = vec![
        claude::fetch(board::find(&existing, "claude"), now, config.stale_secs)?,
        codex::fetch(board::find(&existing, "codex"), now, config.stale_secs)?,
        cursor::fetch(board::find(&existing, "cursor"), now, config.stale_secs)?,
    ];
    store.save(&Board {
        retrieved_at: board::stamp(now),
        services,
    })
}
