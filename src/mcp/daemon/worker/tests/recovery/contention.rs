use super::super::super::pool::{WorkerPool, WorkerProcess};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct DatabaseWorker {
    path: PathBuf,
    started: Sender<()>,
}

impl WorkerProcess for DatabaseWorker {
    fn execute(&mut self, request: &Value, _timeout: Duration) -> Result<Value> {
        self.started.send(()).unwrap();
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(Duration::from_millis(150))?;
        connection.execute("UPDATE sample SET value = value + 1", [])?;
        Ok(json!({"id":request["id"],"result":{"updated":true}}))
    }

    fn terminate(&mut self) {}

    fn try_reap(&mut self) -> bool {
        true
    }
}

struct Healthy;

impl WorkerProcess for Healthy {
    fn execute(&mut self, request: &Value, _timeout: Duration) -> Result<Value> {
        Ok(json!({"id":request["id"],"result":{"ok":true}}))
    }

    fn terminate(&mut self) {}

    fn try_reap(&mut self) -> bool {
        true
    }
}

#[test]
fn sqlite_write_contention_does_not_block_relate_lane_and_recovers_after_release() {
    let directory = tempfile::tempdir().unwrap();
    let db_path = directory.path().join("isolated.db");
    let setup = Connection::open(&db_path).unwrap();
    setup.execute_batch("CREATE TABLE sample (value INTEGER NOT NULL); INSERT INTO sample VALUES (0);").unwrap();
    drop(setup);

    let lock = Connection::open(&db_path).unwrap();
    lock.busy_timeout(Duration::ZERO).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE; UPDATE sample SET value = value + 10;").unwrap();

    let (started_tx, started_rx) = mpsc::channel();
    let path = db_path.clone();
    let db_factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync> =
        Arc::new(move || {
            Ok(Box::new(DatabaseWorker {
                path: path.clone(),
                started: started_tx.clone(),
            }))
        });
    let healthy_factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync> =
        Arc::new(|| Ok(Box::new(Healthy)));
    let pool = WorkerPool::with_test_lanes(
        [(1, 2), (1, 2), (1, 2), (1, 2)],
        [
            Arc::clone(&db_factory),
            Arc::clone(&healthy_factory),
            Arc::clone(&healthy_factory),
            healthy_factory,
        ],
        Some(Duration::from_secs(2)),
    );
    let (mut client, server) = UnixStream::pair().unwrap();
    let writer = Arc::new(Mutex::new(server));

    submit(&pool, &writer, 1, "bpx_search");
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let submitted = Instant::now();
    submit(&pool, &writer, 2, "bpx_relate");
    let related = receive(&mut client, Duration::from_secs(1));
    assert_eq!(related["id"], 2);
    assert_eq!(related["result"]["ok"], true);
    assert!(submitted.elapsed() < Duration::from_secs(1));

    let blocked = receive(&mut client, Duration::from_secs(1));
    assert_eq!(blocked["id"], 1);
    assert_eq!(blocked["result"]["isError"], true);
    drop(lock);

    submit(&pool, &writer, 3, "bpx_search");
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let recovered = receive(&mut client, Duration::from_secs(1));
    assert_eq!(recovered["id"], 3);
    assert_eq!(recovered["result"]["updated"], true);
}

fn submit(pool: &WorkerPool, writer: &Arc<Mutex<UnixStream>>, id: u64, tool: &str) {
    pool.submit(
        json!({"id":id,"method":"tools/call","params":{"name":tool,"arguments":{}}}),
        Arc::clone(writer),
    )
    .unwrap();
}

fn receive(stream: &mut UnixStream, timeout: Duration) -> Value {
    stream.set_read_timeout(Some(timeout)).unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
