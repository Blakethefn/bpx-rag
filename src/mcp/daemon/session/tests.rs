use super::serve;
use crate::mcp::daemon::worker::pool::{WorkerPool, WorkerProcess};
use crate::mcp::transport;
use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use std::io::{BufReader, Read};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

struct BlockedWorker {
    stream: UnixStream,
    peer: Option<UnixStream>,
    started: Option<mpsc::Sender<()>>,
}

impl WorkerProcess for BlockedWorker {
    fn execute(&mut self, _request: &Value, _timeout: Duration) -> Result<Value> {
        self.started.take().unwrap().send(()).unwrap();
        self.stream
            .set_read_timeout(Some(Duration::from_millis(300)))?;
        let mut byte = [0];
        self.stream
            .read_exact(&mut byte)
            .map_err(|error| anyhow!("blocked worker I/O ended: {error}"))?;
        Ok(json!({"unexpected": true}))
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

#[test]
fn protocol_request_on_same_connection_bypasses_blocked_tool() {
    let (started, ready) = mpsc::channel();
    let pool = Arc::new(WorkerPool::with_factory(
        1,
        2,
        Arc::new(move || {
            let (stream, peer) = UnixStream::pair()?;
            Ok(Box::new(BlockedWorker {
                stream,
                peer: Some(peer),
                started: Some(started.clone()),
            }) as Box<dyn WorkerProcess>)
        }),
    ));
    let (server, client) = UnixStream::pair().unwrap();
    let serve_pool = Arc::clone(&pool);
    let session = thread::spawn(move || serve(server, Path::new("."), &serve_pool));
    let mut writer = client.try_clone().unwrap();
    let mut reader = BufReader::new(client.try_clone().unwrap());
    writer
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    transport::write_message(
        &mut writer,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"bpx_search","arguments":{"query":"stall"}}}).to_string(),
    )
    .unwrap();
    ready.recv_timeout(Duration::from_secs(2)).unwrap();
    transport::write_message(
        &mut writer,
        &json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}).to_string(),
    )
    .unwrap();

    let first = transport::read_message(&mut reader).unwrap().unwrap();
    let first: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(
        first["id"], 2,
        "protocol response should bypass blocked tool"
    );
    let second = transport::read_message(&mut reader).unwrap().unwrap();
    let second: Value = serde_json::from_str(&second).unwrap();
    assert_eq!(second["id"], 1);
    assert_eq!(second["result"]["isError"], true);

    drop(writer);
    drop(reader);
    drop(client);
    session.join().unwrap().unwrap();
}
