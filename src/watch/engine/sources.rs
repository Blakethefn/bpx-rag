use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;

use crate::knowledge::sync::sync_source;

use super::super::SourceState;
use super::events::{locked_sync, register};
use super::fail;
use super::Engine;

impl Engine {
    pub(in crate::watch) fn reconcile_due(&mut self, interval: std::time::Duration) {
        let now = unix_now();
        let due: Vec<String> = self
            .watched
            .iter()
            .filter(|(_, entry)| {
                entry.state == SourceState::Watching
                    && entry
                        .reconciled_at
                        .is_some_and(|last| now.saturating_sub(last) >= interval.as_secs() as i64)
            })
            .map(|(label, _)| label.clone())
            .collect();
        for label in due {
            self.reconcile(&label);
        }
    }

    pub(in crate::watch) fn refresh_sources(&mut self) -> Result<()> {
        let wanted = self.store.watched_sources()?;
        let wanted_labels: BTreeSet<String> =
            wanted.iter().map(|source| source.label.clone()).collect();
        self.watched
            .retain(|label, _| wanted_labels.contains(label));
        for source in wanted {
            let label = source.label.clone();
            if let Some(entry) = self.watched.get_mut(&label) {
                entry.source = source;
            } else {
                let root = PathBuf::from(&source.path);
                self.watched.insert(
                    label.clone(),
                    super::Watched {
                        source,
                        root,
                        registration: None,
                        state: SourceState::Reconciling,
                        reconciled_at: None,
                        batches: 0,
                        reindexed_files: 0,
                        last_error: None,
                        skipped: Vec::new(),
                        retry_at: None,
                        backoff: self.options.retry_base,
                        pending: BTreeSet::new(),
                        need_full: false,
                        first_event: None,
                        last_event: None,
                    },
                );
                self.start_source(&label);
            }
        }
        self.write_status();
        Ok(())
    }

    fn ensure_embedder(&mut self) {
        if let Some(loader) = self.embedder_loader.take() {
            if let Some(embedder) = loader() {
                self.store.set_embedder(embedder);
            }
        }
    }

    fn start_source(&mut self, label: &str) {
        if self.disabled_warning.is_some() {
            return;
        }
        self.ensure_embedder();
        let Some(root) = self.watched.get(label).map(|entry| entry.root.clone()) else {
            return;
        };
        let registration = self
            .watched
            .get(label)
            .is_some_and(|entry| entry.registration.is_none())
            .then(|| register(label, &root, self.events_tx.clone()));
        if let Some(result) = registration {
            match result {
                Ok(watcher) => {
                    if let Some(entry) = self.watched.get_mut(label) {
                        entry.registration = Some(watcher);
                    }
                }
                Err(error) if super::super::runtime::permission_denied(&error) => {
                    self.disabled_warning = Some(super::disabled_warning(&error));
                    if let Some(entry) = self.watched.get_mut(label) {
                        entry.state = SourceState::Error;
                        entry.last_error = self.disabled_warning.clone();
                        entry.retry_at = None;
                    }
                    self.write_status();
                    return;
                }
                Err(error) => {
                    if let Some(entry) = self.watched.get_mut(label) {
                        fail(
                            entry,
                            format!("watch registration failed: {error:#}"),
                            &self.options,
                        );
                    }
                    self.write_status();
                    return;
                }
            }
        }
        self.reconcile(label);
    }

    pub(in crate::watch) fn reconcile(&mut self, label: &str) {
        let Some(entry) = self.watched.get_mut(label) else {
            return;
        };
        entry.state = SourceState::Reconciling;
        let result = locked_sync(
            &self.db_path,
            &self.store,
            &entry.source,
            |store, source, enrichment| sync_source(store, source, enrichment),
        );
        match result {
            Ok(result) => {
                entry.skipped = result.skipped_files;
                entry.state = SourceState::Watching;
                entry.reconciled_at = Some(unix_now());
                entry.last_error = None;
                entry.backoff = self.options.retry_base;
                entry.retry_at = None;
                entry.need_full = false;
                entry.pending.clear();
                entry.first_event = None;
                entry.last_event = None;
            }
            Err(error) => fail(entry, format!("{error:#}"), &self.options),
        }
        self.write_status();
    }

    pub(in crate::watch) fn retry_due(&mut self) {
        if self.disabled_warning.is_some() {
            return;
        }
        let due: Vec<String> = self
            .watched
            .iter()
            .filter(|(_, entry)| {
                entry.state == SourceState::Error
                    && entry.retry_at.is_some_and(|at| Instant::now() >= at)
            })
            .map(|(label, _)| label.clone())
            .collect();
        for label in due {
            let registered = self
                .watched
                .get(&label)
                .is_some_and(|entry| entry.registration.is_some());
            if registered {
                self.reconcile(&label);
            } else {
                self.start_source(&label);
            }
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
