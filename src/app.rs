use std::sync::Mutex;

use anyhow::Result;

use crate::config::Config;
use crate::knowledge::lock::FileLock;
use crate::knowledge::{self, KnowledgeStore};
use crate::search::sort::SortOrder;
use crate::watch::{self, RunOutcome, WatchOptions};

mod backfill;
mod embed;
mod query;
mod read;
mod sources;
mod status;
mod symbols;

use sources::validate_label;

pub use embed::{embedding_model_status, load_watch_embedder, model_directory};
pub use sources::format_sync_result;

pub const MAX_SYMBOL_LIMIT: usize = 100;

pub struct RagApp {
    config: Config,
    knowledge: KnowledgeStore,
    embedding_notice: Option<String>,
    embedder_state: Mutex<embed::EmbedderState>,
}

#[derive(Debug, Clone)]
pub struct SearchOptions<'a> {
    pub source: Option<&'a str>,
    pub filter: Option<&'a str>,
    pub limit: u32,
    pub max_per_file: u32,
    pub profile: Option<&'a str>,
    pub explain: bool,
    pub count_only: bool,
    pub sort: SortOrder,
}

impl Default for SearchOptions<'_> {
    fn default() -> Self {
        Self {
            source: None,
            filter: None,
            limit: 10,
            max_per_file: 1,
            profile: None,
            explain: false,
            count_only: false,
            sort: SortOrder::Relevance,
        }
    }
}

impl RagApp {
    pub fn open() -> Result<Self> {
        let config = Config::load()?;
        let knowledge = KnowledgeStore::open()?;
        let embedding_notice = embed::embedding_notice(&config);
        Ok(Self {
            config,
            knowledge,
            embedding_notice,
            embedder_state: Mutex::new(embed::EmbedderState::Uninitialized),
        })
    }

    pub fn findings(&self, source: Option<&str>) -> Result<String> {
        knowledge::findings::report(&self.knowledge, source)
    }

    pub fn set_watch(&self, label: &str, enabled: bool) -> Result<String> {
        validate_label(label)?;
        let _writer = self.writer_lock()?;
        self.knowledge.set_watch(label, enabled)?;
        Ok(format!(
            "Watch mode {} for source '{label}'.",
            if enabled { "enabled" } else { "disabled" }
        ))
    }

    pub fn run_watch(&self) -> Result<RunOutcome> {
        let db_path = knowledge::schema::knowledge_db_path()?;
        let stop = std::sync::atomic::AtomicBool::new(false);
        watch::run_with_loader(
            &db_path,
            &WatchOptions::default(),
            &stop,
            Box::new(load_watch_embedder),
        )
    }

    pub(in crate::app) fn writer_lock(&self) -> Result<FileLock> {
        let db_path = match self.knowledge.conn().path().filter(|path| !path.is_empty()) {
            Some(path) => std::path::PathBuf::from(path),
            None => knowledge::schema::knowledge_db_path()?,
        };
        FileLock::acquire(&knowledge::lock::writer_lock_path(&db_path))
    }
}
