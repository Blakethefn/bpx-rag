use anyhow::Result;

use super::ann;

pub(in crate::knowledge) mod cache;
mod candidates;
mod scope;

#[cfg(test)]
mod tests;

use scope::{index_scope, IndexScope};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct VectorIndexState {
    model_id: String,
    dimensions: usize,
    generation: i64,
    database_id: String,
    source_id: Option<i64>,
}

enum Prepared {
    Current,
    Cached(VectorIndexState),
    Fresh(VectorIndexState, Option<ann::VectorIndex>),
}

impl super::KnowledgeStore {
    pub(crate) fn ensure_vector_index_for_scope(
        &mut self,
        model_id: &str,
        dimensions: usize,
        source_label: Option<&str>,
        scoped_embedding_count: i64,
    ) -> Result<()> {
        match index_scope(source_label, scoped_embedding_count) {
            IndexScope::Global => self.ensure_vector_index(model_id, dimensions),
            IndexScope::Source(label) => {
                self.ensure_vector_index_for_source(model_id, dimensions, label)
            }
            IndexScope::Exact => {
                self.park_active_index();
                Ok(())
            }
        }
    }

    fn ensure_vector_index_for_source(
        &mut self,
        model_id: &str,
        dimensions: usize,
        source_label: &str,
    ) -> Result<()> {
        let Some(source) = self.get_source(source_label)? else {
            self.park_active_index();
            return Ok(());
        };
        self.ensure_vector_index_scope(model_id, dimensions, Some(source.id))
    }

    pub fn ensure_vector_index(&mut self, model_id: &str, dimensions: usize) -> Result<()> {
        self.ensure_vector_index_scope(model_id, dimensions, None)
    }

    fn ensure_vector_index_scope(
        &mut self,
        model_id: &str,
        dimensions: usize,
        source_id: Option<i64>,
    ) -> Result<()> {
        self.conn.execute_batch("BEGIN")?;
        let prepared = (|| -> Result<Prepared> {
            let state = desired_state(self, model_id, dimensions, source_id)?;
            if self.vector_index_state.as_ref() == Some(&state) {
                return Ok(Prepared::Current);
            }
            if self.vector_index_cache.contains(&state) {
                return Ok(Prepared::Cached(state));
            }
            let index = ann::VectorIndex::load_or_build_scoped(
                &self.conn,
                self.vector_index_dir.as_deref(),
                &state.model_id,
                state.dimensions,
                state.generation,
                &state.database_id,
                state.source_id,
            )?;
            Ok(Prepared::Fresh(state, index))
        })();
        match prepared {
            Ok(prepared) => {
                self.conn.execute_batch("COMMIT")?;
                self.apply_prepared(prepared);
                Ok(())
            }
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }

    fn apply_prepared(&mut self, prepared: Prepared) {
        match prepared {
            Prepared::Current => self.vector_index_cache.touch(),
            Prepared::Cached(state) => self.install_cached(state),
            Prepared::Fresh(state, index) => self.install_fresh(state, index),
        }
    }

    pub(crate) fn clear_vector_index(&mut self) {
        self.vector_index = None;
        self.vector_index_state = None;
    }

    pub(crate) fn vector_index_memory_usage(&self) -> usize {
        let active = self
            .vector_index
            .as_ref()
            .map_or(0, ann::VectorIndex::memory_usage_bytes);
        active + self.vector_index_cache.parked_bytes()
    }
}

fn desired_state(
    store: &super::KnowledgeStore,
    model_id: &str,
    dimensions: usize,
    source_id: Option<i64>,
) -> Result<VectorIndexState> {
    let (global_generation, database_id) = store.conn.query_row(
        "SELECT generation, database_id FROM knowledge_embedding_state WHERE state_id = 1",
        [],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
    )?;
    let generation = match source_id {
        Some(source_id) => ann::source_generation(&store.conn, source_id)?,
        None => global_generation,
    };
    Ok(VectorIndexState {
        model_id: model_id.to_string(),
        dimensions,
        generation,
        database_id,
        source_id,
    })
}
