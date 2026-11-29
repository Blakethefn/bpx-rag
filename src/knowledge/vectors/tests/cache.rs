use super::super::cache::set_cache_bound_for_test;
use super::super::scope::RETRIEVAL_ANN_THRESHOLD;
use crate::embed::embedding_to_bytes;
use crate::knowledge::ann::ANN_MIN_VECTORS;
use crate::knowledge::{open_in_memory, KnowledgeStore};
use rusqlite::params;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

const DIM: usize = 8;
const MODEL: &str = "test-model";

struct BoundGuard;

impl BoundGuard {
    fn set(bound: usize) -> Self {
        set_cache_bound_for_test(Some(bound));
        Self
    }
}

impl Drop for BoundGuard {
    fn drop(&mut self) {
        set_cache_bound_for_test(None);
    }
}

fn seed(store: &KnowledgeStore, label: &str) -> i64 {
    let source_id = store
        .add_source(label, &format!("/synthetic/{label}"), &[], &[])
        .unwrap();
    let conn = store.conn();
    conn.execute(
        "INSERT INTO knowledge_files (source_id, rel_path, extension, content_hash, size_bytes)
         VALUES (?1, 'a.rs', 'rs', 'hash', 1)",
        params![source_id],
    )
    .unwrap();
    let file_id = conn.last_insert_rowid();
    conn.execute_batch("BEGIN").unwrap();
    {
        let mut meta = conn
            .prepare(
                "INSERT INTO knowledge_chunk_meta (chunk_rowid, file_id, source_id, metadata)
                 VALUES (?1, ?2, ?3, '{}')",
            )
            .unwrap();
        let mut embedding = conn
            .prepare(
                "INSERT INTO knowledge_embeddings (chunk_rowid, embedding, dim, model_id)
                 VALUES (?1, ?2, ?3, ?4)",
            )
            .unwrap();
        for index in 0..ANN_MIN_VECTORS {
            let rowid = source_id * 10_000_000 + index as i64 + 1;
            let mut values = [0.05_f32; DIM];
            values[index % DIM] += 1.0;
            meta.execute(params![rowid, file_id, source_id]).unwrap();
            embedding
                .execute(params![
                    rowid,
                    embedding_to_bytes(&values),
                    DIM as i64,
                    MODEL
                ])
                .unwrap();
        }
    }
    conn.execute_batch("COMMIT").unwrap();
    source_id
}

fn store_with(labels: &[&str]) -> (KnowledgeStore, tempfile::TempDir) {
    let mut store = open_in_memory().unwrap();
    let dir = tempdir().unwrap();
    store.vector_index_dir = Some(dir.path().to_path_buf());
    for label in labels {
        seed(&store, label);
    }
    (store, dir)
}

fn load(store: &mut KnowledgeStore, label: &str) {
    store
        .ensure_vector_index_for_scope(MODEL, DIM, Some(label), RETRIEVAL_ANN_THRESHOLD)
        .unwrap();
}

fn usearch_count(dir: &Path) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .ok()
                .is_some_and(|entry| entry.path().extension().is_some_and(|ext| ext == "usearch"))
        })
        .count()
}

fn clear_sidecars(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|ext| ext == "usearch" || ext == "json")
        {
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn exact_scope_keeps_the_loaded_source_index() {
    let (mut store, dir) = store_with(&["vault"]);
    load(&mut store, "vault");
    let resident = store.vector_index_memory_usage();
    assert!(resident > 0);
    clear_sidecars(dir.path());

    store
        .ensure_vector_index_for_scope(MODEL, DIM, Some("bpx-rag"), 1_697)
        .unwrap();
    assert!(store.vector_index.is_none());
    assert_eq!(store.vector_index_memory_usage(), resident);
    assert_eq!(usearch_count(dir.path()), 0);

    load(&mut store, "vault");
    assert!(store.vector_index.is_some());
    assert_eq!(store.vector_index_memory_usage(), resident);
    assert_eq!(usearch_count(dir.path()), 0);
}

#[test]
fn cache_evicts_the_least_recent_index_past_the_bound() {
    let (mut store, dir) = store_with(&["alpha", "beta", "gamma"]);
    load(&mut store, "alpha");
    let alpha = store.vector_index_memory_usage();
    load(&mut store, "beta");
    let beta = store.vector_index_memory_usage() - alpha;
    let _bound = BoundGuard::set(alpha + beta + alpha.min(beta) / 2);

    load(&mut store, "gamma");
    clear_sidecars(dir.path());
    load(&mut store, "beta");
    load(&mut store, "gamma");
    assert_eq!(usearch_count(dir.path()), 0);
    load(&mut store, "alpha");
    assert!(usearch_count(dir.path()) > 0);
}

#[test]
fn index_over_the_bound_stays_loaded() {
    let (mut store, dir) = store_with(&["vault"]);
    let _bound = BoundGuard::set(1);
    load(&mut store, "vault");
    assert!(store.vector_index.is_some());
    assert!(store.vector_index_memory_usage() > 1);
    clear_sidecars(dir.path());
    load(&mut store, "vault");
    assert_eq!(usearch_count(dir.path()), 0);
}
