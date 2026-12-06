use super::can_resume_add;
use crate::knowledge::KnowledgeSourceInfo;
use crate::app::RagApp;
use crate::config::Config;
use crate::knowledge::{self, KnowledgeStore};
use std::fs;
use std::path::Path;
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::Duration;

fn interrupted_source() -> KnowledgeSourceInfo {
    KnowledgeSourceInfo {
        id: 1,
        label: "repo".into(),
        path: "/workspace/repo".into(),
        patterns: vec!["src/**".into()],
        enrichments: vec![],
        created_at: "now".into(),
        last_sync: None,
        file_count: 0,
        chunk_count: 0,
    }
}

#[test]
fn interrupted_add_can_resume_only_when_identity_matches_and_no_sync_committed() {
    let source = interrupted_source();
    assert!(can_resume_add(
        &source,
        Path::new("/workspace/repo"),
        &["src/**".into()],
        &[]
    ));

    let mut completed = interrupted_source();
    completed.last_sync = Some("2026-12-06".into());
    assert!(!can_resume_add(
        &completed,
        Path::new("/workspace/repo"),
        &["src/**".into()],
        &[]
    ));
    assert!(!can_resume_add(
        &source,
        Path::new("/workspace/other"),
        &["src/**".into()],
        &[]
    ));
}

#[test]
fn sync_resolves_sources_after_acquiring_writer_lock() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("knowledge.db");
    let source_dir = dir.path().join("source");
    fs::create_dir(&source_dir).unwrap();
    fs::write(source_dir.join("readme.md"), "# sample\n").unwrap();
    let knowledge = KnowledgeStore::open_at(&database).unwrap();
    knowledge
        .add_source("repo", source_dir.to_str().unwrap(), &[], &[])
        .unwrap();
    let mut app = RagApp {
        config: Config::default(),
        knowledge,
        embedding_notice: None,
        embedder_state: Mutex::new(crate::app::embed::EmbedderState::Uninitialized),
    };
    let lock_path = knowledge::lock::writer_lock_path(&database);
    let held = knowledge::lock::FileLock::acquire(&lock_path).unwrap();
    let (started, ready) = mpsc::channel();
    let sync = thread::spawn(move || {
        started.send(()).unwrap();
        app.sync_sources(None)
    });
    ready.recv().unwrap();
    thread::sleep(Duration::from_millis(50));

    KnowledgeStore::open_at(&database)
        .unwrap()
        .remove_source("repo")
        .unwrap();
    drop(held);

    assert!(sync.join().unwrap().unwrap().is_empty());
}
