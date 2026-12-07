use super::super::super::pool::{WorkerPool, WorkerProcess};
use anyhow::Result;
use serde_json::{json, Value};
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Blocked {
    started: Sender<()>,
    release: Receiver<()>,
}

impl WorkerProcess for Blocked {
    fn execute(&mut self, _request: &Value, timeout: Duration) -> Result<Value> {
        self.started.send(()).unwrap();
        let _ = self.release.recv_timeout(timeout);
        anyhow::bail!("test worker released from blocked state")
    }

    fn terminate(&mut self) {
        let _ = self.release.try_recv();
    }

    fn try_reap(&mut self) -> bool {
        true
    }
}

struct Healthy;

impl WorkerProcess for Healthy {
    fn execute(&mut self, request: &Value, _timeout: Duration) -> Result<Value> {
        Ok(json!({"jsonrpc":"2.0", "id":request["id"], "result":{"ok":true}}))
    }

    fn terminate(&mut self) {}

    fn try_reap(&mut self) -> bool {
        true
    }
}

#[test]
fn independent_relate_lane_runs_while_both_search_workers_are_blocked() {
    let (started_tx, started_rx) = mpsc::channel();
    let releases = Arc::new(Mutex::new(Vec::<Sender<()>>::new()));
    let blocker_releases = Arc::clone(&releases);
    let blocker_started = started_tx.clone();
    let blocked_factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync> =
        Arc::new(move || {
            let (release_tx, release_rx) = mpsc::channel();
            blocker_releases.lock().unwrap().push(release_tx);
            Ok(Box::new(Blocked {
                started: blocker_started.clone(),
                release: release_rx,
            }))
        });
    let healthy_factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync> =
        Arc::new(|| Ok(Box::new(Healthy)));
    let pool = WorkerPool::with_test_lanes(
        [(2, 4), (1, 2), (1, 2), (1, 2)],
        [
            blocked_factory,
            Arc::clone(&healthy_factory),
            Arc::clone(&healthy_factory),
            healthy_factory,
        ],
        Some(Duration::from_secs(5)),
    );
    let _releaser = Releaser(Arc::clone(&releases));
    let (mut client, server) = UnixStream::pair().unwrap();
    let writer = Arc::new(Mutex::new(server));

    for id in [1, 2] {
        pool.submit(
            json!({"id":id,"method":"tools/call","params":{"name":"bpx_search"}}),
            Arc::clone(&writer),
        )
        .unwrap();
    }
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    let submitted = Instant::now();
    pool.submit(
        json!({"id":3,"method":"tools/call","params":{"name":"bpx_relate"}}),
        writer,
    )
    .unwrap();
    let related = receive(&mut client, Duration::from_secs(1));
    assert_eq!(related["id"], 3, "{related}");
    assert_eq!(related["result"]["ok"], true);
    assert!(submitted.elapsed() < Duration::from_secs(1));
    drop(_releaser);
    let mut failed_ids = Vec::new();
    for _ in 0..2 {
        let failed_search = receive(&mut client, Duration::from_secs(1));
        assert_eq!(failed_search["result"]["isError"], true);
        failed_ids.push(failed_search["id"].as_u64().unwrap());
    }
    failed_ids.sort_unstable();
    assert_eq!(failed_ids, [1, 2]);
}

struct Releaser(Arc<Mutex<Vec<Sender<()>>>>);

impl Drop for Releaser {
    fn drop(&mut self) {
        for release in self.0.lock().unwrap().iter() {
            let _ = release.send(());
        }
    }
}

fn receive(stream: &mut UnixStream, timeout: Duration) -> Value {
    stream.set_read_timeout(Some(timeout)).unwrap();
    let mut bytes = Vec::new();
    let mut byte = [0];
    loop {
        stream.read_exact(&mut byte).unwrap();
        if byte[0] == b'\n' {
            return serde_json::from_slice(&bytes).unwrap();
        }
        bytes.push(byte[0]);
    }
}
