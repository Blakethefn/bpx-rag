use super::super::super::pool::{WorkerPool, WorkerProcess};
use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct BlockedIo {
    stream: UnixStream,
    peer: Option<UnixStream>,
}

impl WorkerProcess for BlockedIo {
    fn execute(&mut self, _request: &Value, timeout: Duration) -> Result<Value> {
        self.stream
            .set_read_timeout(Some(timeout.min(Duration::from_millis(50))))?;
        let mut byte = [0];
        self.stream
            .read_exact(&mut byte)
            .map_err(|error| anyhow!("blocked worker read ended: {error}"))?;
        Ok(json!({"unexpected": "read completed"}))
    }

    fn terminate(&mut self) {
        if let Some(peer) = self.peer.take() {
            let _ = peer.shutdown(std::net::Shutdown::Both);
        }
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

fn receive(stream: &mut UnixStream) -> Value {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut bytes = Vec::new();
    let mut byte = [0];
    loop {
        stream.read_exact(&mut byte).unwrap();
        if byte[0] == b'\n' {
            break;
        }
        bytes.push(byte[0]);
    }
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn blocked_worker_io_is_replaced_and_later_request_succeeds() {
    let starts = Arc::new(AtomicUsize::new(0));
    let factory_starts = Arc::clone(&starts);
    let pool = WorkerPool::with_factory(
        1,
        2,
        Arc::new(move || {
            if factory_starts.fetch_add(1, Ordering::SeqCst) == 0 {
                let (stream, peer) = UnixStream::pair()?;
                Ok(Box::new(BlockedIo {
                    stream,
                    peer: Some(peer),
                }) as Box<dyn WorkerProcess>)
            } else {
                Ok(Box::new(Healthy) as Box<dyn WorkerProcess>)
            }
        }),
    );
    let (mut client, server) = UnixStream::pair().unwrap();
    let writer = Arc::new(Mutex::new(server));
    pool.submit(
        json!({"id":1,"method":"tools/call","params":{"name":"bpx_search"}}),
        Arc::clone(&writer),
    )
    .unwrap();
    let stalled = receive(&mut client);
    assert_eq!(stalled["id"], 1);
    assert_eq!(stalled["result"]["isError"], true);
    pool.submit(
        json!({"id":2,"method":"tools/call","params":{"name":"bpx_search"}}),
        writer,
    )
    .unwrap();
    let recovered = receive(&mut client);
    assert_eq!(recovered["id"], 2);
    assert_eq!(recovered["result"]["ok"], true);
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}
