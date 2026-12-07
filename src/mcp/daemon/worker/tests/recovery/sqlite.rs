use rusqlite::Connection;
use std::fs;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const DB_ENV: &str = "BPX_RAG_TEST_LOCK_DB";
const READY_ENV: &str = "BPX_RAG_TEST_LOCK_READY";

#[test]
fn sqlite_lock_child_fixture() {
    let (Some(db), Some(ready)) = (std::env::var_os(DB_ENV), std::env::var_os(READY_ENV)) else {
        return;
    };
    let connection = Connection::open(db).unwrap();
    connection.busy_timeout(Duration::ZERO).unwrap();
    connection
        .execute_batch("BEGIN IMMEDIATE; UPDATE sample SET value = 'uncommitted';")
        .unwrap();
    fs::write(ready, b"locked").unwrap();
    thread::sleep(Duration::from_secs(60));
}

#[test]
fn killed_writer_releases_sqlite_lock_and_preserves_integrity() {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("lock.db");
    let ready = directory.path().join("ready");
    let connection = crate::db::open_db(&db).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE sample (value TEXT NOT NULL); INSERT INTO sample VALUES ('committed');",
        )
        .unwrap();
    drop(connection);

    let mut child = ChildCleanup(spawn_lock_holder(&db, &ready));
    wait_until_ready(&ready, &mut child.0);

    let contender = Connection::open(&db).unwrap();
    contender.busy_timeout(Duration::from_millis(50)).unwrap();
    let blocked = contender.execute("UPDATE sample SET value = 'blocked'", []);
    assert!(
        blocked.is_err(),
        "second writer unexpectedly acquired the lock"
    );
    child.0.kill().unwrap();
    child.0.wait().unwrap();

    let recovered = crate::db::open_db(&db).unwrap();
    let value: String = recovered
        .query_row("SELECT value FROM sample", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, "committed");
    let integrity: String = recovered
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    recovered
        .execute("UPDATE sample SET value = 'recovered'", [])
        .unwrap();
}

fn spawn_lock_holder(db: &std::path::Path, ready: &std::path::Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "mcp::daemon::worker::tests::recovery::sqlite::sqlite_lock_child_fixture",
            "--nocapture",
        ])
        .env(DB_ENV, db)
        .env(READY_ENV, ready)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn wait_until_ready(ready: &std::path::Path, child: &mut Child) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if ready.exists() {
            return;
        }
        assert!(
            child.try_wait().unwrap().is_none(),
            "SQLite lock fixture exited early"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    panic!("SQLite lock fixture did not acquire its lock");
}

struct ChildCleanup(Child);

impl Drop for ChildCleanup {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
