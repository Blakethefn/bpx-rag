use super::super::super::*;

#[test]
fn unscoped_embedding_changes_recover_their_source_without_moving_global_generation() {
    let conn = Connection::open_in_memory().unwrap();
    apply_schema(&conn).unwrap();
    conn.execute(
        "INSERT INTO knowledge_sources(label, path) VALUES ('vault', '/vault')",
        [],
    )
    .unwrap();
    let source_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO knowledge_files(source_id, rel_path, content_hash, size_bytes)
         VALUES (?1, 'a.md', 'hash', 1)",
        [source_id],
    )
    .unwrap();
    let file_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO knowledge_chunk_meta(chunk_rowid, file_id, source_id) VALUES (1, ?1, ?2)",
        [file_id, source_id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO knowledge_embeddings(chunk_rowid, embedding, dim, model_id)
         VALUES (1, X'00000000', 1, 'model')",
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE knowledge_embedding_changes SET source_id = NULL",
        [],
    )
    .unwrap();
    let global_before = generation(&conn);
    conn.execute(
        "DELETE FROM knowledge_index_meta WHERE key = 'embedding_change_source_v1'",
        [],
    )
    .unwrap();

    apply_schema(&conn).unwrap();

    let recorded: Option<i64> = conn
        .query_row(
            "SELECT source_id FROM knowledge_embedding_changes WHERE chunk_rowid = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, Some(source_id));
    let source_generation: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(change_id), 0)
             FROM knowledge_embedding_changes WHERE source_id = ?1",
            [source_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(source_generation > 0);
    assert_eq!(generation(&conn), global_before);

    conn.execute(
        "UPDATE knowledge_embeddings SET embedding = X'0000803F' WHERE chunk_rowid = 1",
        [],
    )
    .unwrap();
    let replaced: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(change_id), 0)
             FROM knowledge_embedding_changes WHERE source_id = ?1",
            [source_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        replaced > source_generation,
        "same-count replacement left the source generation at {source_generation}"
    );
    assert!(generation(&conn) > global_before);
}

fn generation(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT generation FROM knowledge_embedding_state WHERE state_id = 1",
        [],
        |row| row.get(0),
    )
    .unwrap()
}
