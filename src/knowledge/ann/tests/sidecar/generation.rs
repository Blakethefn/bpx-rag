use super::*;

#[test]
fn same_count_replacement_updates_the_source_index() {
    let count = 4_096;
    let conn = Connection::open_in_memory().unwrap();
    crate::knowledge::schema::apply_schema(&conn).unwrap();
    conn.execute(
        "INSERT INTO knowledge_sources(label, path) VALUES ('vault', '/vault')",
        [],
    )
    .unwrap();
    let source_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO knowledge_files(source_id, rel_path, content_hash, size_bytes)
         VALUES (?1, 'note.md', 'hash', 1)",
        [source_id],
    )
    .unwrap();
    let file_id = conn.last_insert_rowid();
    for index in 0..count {
        let rowid = index as i64 + 1;
        conn.execute(
            "INSERT INTO knowledge_chunk_meta(chunk_rowid, file_id, source_id)
             VALUES (?1, ?2, ?3)",
            params![rowid, file_id, source_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO knowledge_embeddings(chunk_rowid, embedding, dim, model_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                rowid,
                embed::embedding_to_bytes(&vector_for(index)),
                TEST_DIMENSIONS as i64,
                TEST_MODEL
            ],
        )
        .unwrap();
    }

    let generation = super::super::super::source_generation(&conn, source_id).unwrap();
    let database_id = database_id(&conn);
    let dir = tempfile::tempdir().unwrap();
    let index = VectorIndex::load_or_build_scoped(
        &conn,
        Some(dir.path()),
        TEST_MODEL,
        TEST_DIMENSIONS,
        generation,
        &database_id,
        Some(source_id),
    )
    .unwrap()
    .unwrap();
    assert_eq!(index.index.size(), count);
    drop(index);

    let global_before = global_generation(&conn);
    // The live change log recorded this replacement before source_id was stored.
    conn.execute_batch("DROP TRIGGER knowledge_embeddings_generation_update")
        .unwrap();
    let replacement = vector_for(count + 10);
    conn.execute(
        "UPDATE knowledge_embeddings SET embedding = ?1 WHERE chunk_rowid = 1",
        params![embed::embedding_to_bytes(&replacement)],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO knowledge_embedding_changes(chunk_rowid, model_id, operation, source_id)
         VALUES (1, ?1, 'upsert', NULL)",
        [TEST_MODEL],
    )
    .unwrap();
    conn.execute(
        "UPDATE knowledge_embedding_state SET generation = last_insert_rowid() WHERE state_id = 1",
        [],
    )
    .unwrap();
    let global_after = global_generation(&conn);
    assert!(global_after > global_before);
    assert_eq!(
        super::super::super::source_generation(&conn, source_id).unwrap(),
        generation
    );
    conn.execute(
        "DELETE FROM knowledge_index_meta WHERE key = 'embedding_change_source_v1'",
        [],
    )
    .unwrap();
    crate::knowledge::schema::apply_schema(&conn).unwrap();

    let next = super::super::super::source_generation(&conn, source_id).unwrap();
    assert!(
        next > generation,
        "source generation stayed {generation} after a same-count replacement"
    );
    let index = VectorIndex::load_or_build_scoped(
        &conn,
        Some(dir.path()),
        TEST_MODEL,
        TEST_DIMENSIONS,
        next,
        &database_id,
        Some(source_id),
    )
    .unwrap()
    .unwrap();
    assert_eq!(index.index.size(), count);
    let nearest = index.candidates(&replacement, 1, None).unwrap().unwrap();
    assert_eq!(nearest.first(), Some(&1));
    assert_eq!(global_generation(&conn), global_after);
}

fn database_id(conn: &Connection) -> String {
    conn.query_row(
        "SELECT database_id FROM knowledge_embedding_state WHERE state_id = 1",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

fn global_generation(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT generation FROM knowledge_embedding_state WHERE state_id = 1",
        [],
        |row| row.get(0),
    )
    .unwrap()
}
