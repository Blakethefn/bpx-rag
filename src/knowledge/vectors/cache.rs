use super::ann;
use super::VectorIndexState;

/// Resident HNSW memory cap, compared with `VectorIndex::memory_usage_bytes`.
///
/// The global sidecar is 384 MiB on disk and 554_650_264 bytes in memory
/// (124_880 vectors). The obsidian-vault source sidecar is 126 MiB on disk
/// and 268_765_736 bytes in memory (41_005 vectors). The pair is 823_416_000
/// bytes. 900 MiB holds that pair, and a further large source does not, so
/// the least recently used index is evicted. An index larger than the cap
/// is kept by itself.
pub(super) const VECTOR_INDEX_CACHE_BYTES: usize = 900 * 1024 * 1024;

#[cfg(test)]
thread_local! {
    static BOUND_OVERRIDE: std::cell::Cell<Option<usize>> =
        const { std::cell::Cell::new(None) };
}

fn cache_bound() -> usize {
    #[cfg(test)]
    if let Some(bound) = BOUND_OVERRIDE.with(|bound| bound.get()) {
        return bound;
    }
    VECTOR_INDEX_CACHE_BYTES
}

#[cfg(test)]
pub(super) fn set_cache_bound_for_test(bound: Option<usize>) {
    BOUND_OVERRIDE.with(|slot| slot.set(bound));
}

#[derive(Default)]
pub(in crate::knowledge) struct VectorIndexCache {
    parked: Vec<Parked>,
    clock: u64,
    active_used: u64,
}

struct Parked {
    state: VectorIndexState,
    index: ann::VectorIndex,
    used: u64,
}

impl VectorIndexCache {
    pub(super) fn contains(&self, state: &VectorIndexState) -> bool {
        self.parked.iter().any(|slot| slot.state == *state)
    }

    fn take(&mut self, state: &VectorIndexState) -> Option<Parked> {
        let position = self.parked.iter().position(|slot| slot.state == *state)?;
        Some(self.parked.swap_remove(position))
    }

    pub(super) fn park(&mut self, state: VectorIndexState, index: ann::VectorIndex) {
        let used = self.active_used;
        self.parked.push(Parked { state, index, used });
    }

    pub(super) fn touch(&mut self) {
        self.clock = self.clock.saturating_add(1);
        self.active_used = self.clock;
    }

    pub(super) fn parked_bytes(&self) -> usize {
        self.parked
            .iter()
            .map(|slot| slot.index.memory_usage_bytes())
            .sum()
    }

    pub(super) fn drop_mismatched(&mut self, desired: &VectorIndexState) {
        self.parked
            .retain(|slot| !same_index(&slot.state, desired) || slot.state == *desired);
    }

    pub(super) fn make_room(&mut self, incoming: usize) {
        let bound = cache_bound();
        if incoming > bound {
            self.parked.clear();
            return;
        }
        while !self.parked.is_empty() && self.parked_bytes().saturating_add(incoming) > bound {
            self.evict_lru();
        }
    }

    fn evict_lru(&mut self) {
        let oldest = self
            .parked
            .iter()
            .enumerate()
            .min_by_key(|(_, slot)| slot.used)
            .map(|(index, _)| index);
        if let Some(index) = oldest {
            self.parked.swap_remove(index);
        }
    }
}

fn same_index(left: &VectorIndexState, right: &VectorIndexState) -> bool {
    left.model_id == right.model_id
        && left.database_id == right.database_id
        && left.source_id == right.source_id
}

impl super::super::KnowledgeStore {
    pub(super) fn park_active_index(&mut self) {
        let Some(state) = self.vector_index_state.take() else {
            self.vector_index = None;
            return;
        };
        let Some(index) = self.vector_index.take() else {
            return;
        };
        self.vector_index_cache.park(state, index);
    }

    pub(super) fn install_cached(&mut self, state: VectorIndexState) {
        self.release_stale(&state);
        let parked = self.vector_index_cache.take(&state);
        self.park_active_index();
        if let Some(parked) = parked {
            self.vector_index = Some(parked.index);
            self.vector_index_state = Some(parked.state);
            self.vector_index_cache.touch();
        }
    }

    pub(super) fn install_fresh(
        &mut self,
        state: VectorIndexState,
        index: Option<ann::VectorIndex>,
    ) {
        self.release_stale(&state);
        self.park_active_index();
        let Some(index) = index else {
            return;
        };
        self.vector_index_cache
            .make_room(index.memory_usage_bytes());
        self.vector_index = Some(index);
        self.vector_index_state = Some(state);
        self.vector_index_cache.touch();
    }

    fn release_stale(&mut self, desired: &VectorIndexState) {
        let stale = self
            .vector_index_state
            .as_ref()
            .is_some_and(|state| same_index(state, desired) && state != desired);
        if stale {
            self.vector_index = None;
            self.vector_index_state = None;
        }
        self.vector_index_cache.drop_mismatched(desired);
    }
}
