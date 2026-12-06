use super::super::super::pool::{WorkerPool, WorkerProcess};
use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct UnreapedIo {
    stream: UnixStream,
    _peer: UnixStream,
    reaped: Arc<std::sync::atomic::AtomicBool>,
}

impl WorkerProcess for UnreapedIo {
    fn execute(&mut self, _request: &Value, timeout: Duration) -> Result<Value> {
        self.stream.set_read_timeout(Some(timeout))?;
        let mut byte = [0];
        self.stream
            .read_exact(&mut byte)
            .map_err(|error| anyhow!("unreaped worker read ended: {error}"))?;
        Ok(json!({"unexpected": true}))
    }

    fn terminate(&mut self) {}

    fn try_reap(&mut self) -> bool {
        self.reaped.load(Ordering::Acquire)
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

fn receive(stream: &mut UnixStream, timeout: Duration) -> Option<Value> {
    stream.set_read_timeout(Some(timeout)).unwrap();
    let mut bytes = Vec::new();
    let mut byte = [0];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => panic!("MCP socket closed before response"),
            Ok(_) if byte[0] == b'\n' => return Some(serde_json::from_slice(&bytes).unwrap()),
            Ok(_) => bytes.push(byte[0]),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                assert!(bytes.is_empty(), "response was truncated");
                return None;
            }
            Err(error) => panic!("read MCP response: {error}"),
        }
    }
}

#[test]
fn unreaped_workers_allow_replacement_but_cap_quarantine_and_recover() {
    let starts = Arc::new(AtomicUsize::new(0));
    let reaped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let factory_starts = Arc::clone(&starts);
    let factory_reaped = Arc::clone(&reaped);
    let pool = WorkerPool::with_factory_and_deadline(
        1,
        4,
        Arc::new(move || {
            let index = factory_starts.fetch_add(1, Ordering::SeqCst);
            if index < 2 {
                let (stream, peer) = UnixStream::pair()?;
                Ok(Box::new(UnreapedIo {
                    stream,
                    _peer: peer,
                    reaped: Arc::clone(&factory_reaped),
                }) as Box<dyn WorkerProcess>)
            } else {
                Ok(Box::new(Healthy) as Box<dyn WorkerProcess>)
            }
        }),
        Some(Duration::from_millis(40)),
    );
    let (mut client, server) = UnixStream::pair().unwrap();
    let writer = Arc::new(Mutex::new(server));

    for id in [1, 2] {
        pool.submit(
            json!({"id":id,"method":"tools/call","params":{"name":"bpx_search"}}),
            Arc::clone(&writer),
        )
        .unwrap();
        let response = receive(&mut client, Duration::from_secs(2)).unwrap();
        assert_eq!(response["id"], id);
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(starts.load(Ordering::SeqCst), id as usize);
    }

    pool.submit(
        json!({"id":3,"method":"tools/call","params":{"name":"bpx_search"}}),
        Arc::clone(&writer),
    )
    .unwrap();
    let unavailable = receive(&mut client, Duration::from_secs(2)).unwrap();
    assert_eq!(unavailable["id"], 3);
    assert_eq!(unavailable["result"]["isError"], true);
    assert!(unavailable["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("not executed"));
    assert_eq!(starts.load(Ordering::SeqCst), 2);

    reaped.store(true, Ordering::Release);
    pool.submit(
        json!({"id":4,"method":"tools/call","params":{"name":"bpx_search"}}),
        writer,
    )
    .unwrap();
    let recovered = receive(&mut client, Duration::from_secs(2)).unwrap();
    assert_eq!(recovered["id"], 4);
    assert_eq!(recovered["result"]["ok"], true, "{recovered}");
    assert_eq!(starts.load(Ordering::SeqCst), 3);
}
