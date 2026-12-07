use super::Process;
use crate::mcp::daemon::worker::pool::WorkerProcess;
use crate::mcp::transport;
use serde_json::json;
use std::fs;
use std::io::{BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

mod e2e;

const SOCKET_ENV: &str = "BPX_RAG_TEST_WORKER_SOCKET";
const READY_ENV: &str = "BPX_RAG_TEST_WORKER_READY";

#[test]
fn worker_child_fixture() {
    let Ok(socket) = std::env::var(SOCKET_ENV) else {
        return;
    };
    let ready = PathBuf::from(std::env::var(READY_ENV).unwrap());
    let stream = UnixStream::connect(socket).unwrap();
    let mut reader = BufReader::new(stream);
    assert!(transport::read_message(&mut reader).unwrap().is_some());
    fs::write(ready, "request received").unwrap();
    let mut byte = [0];
    let _ = reader.read_exact(&mut byte);
}

#[test]
fn timed_out_worker_process_is_killed_and_reaped() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("worker.sock");
    let ready = temp.path().join("worker.ready");
    let listener = UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
    listener.set_nonblocking(true).unwrap();

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "mcp::daemon::worker::process::tests::worker_child_fixture",
            "--nocapture",
        ])
        .env(SOCKET_ENV, &socket)
        .env(READY_ENV, &ready)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "worker fixture did not connect");
                assert!(
                    child.try_wait().unwrap().is_none(),
                    "worker fixture exited early"
                );
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("accept worker fixture: {error}"),
        }
    };
    let writer = stream.try_clone().unwrap();
    let mut process = Process {
        child,
        reader: Some(BufReader::new(stream)),
        writer: Some(writer),
        socket,
        terminated: false,
        startup_error: None,
        runtime: temp.path().to_path_buf(),
    };
    let request =
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"bpx_search"}});
    let outcome = process.execute(&request, Duration::from_millis(100));
    assert!(
        outcome.is_err(),
        "worker should time out waiting for a response"
    );

    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        ready.exists(),
        "fixture must have received the tool request"
    );
    process.terminate();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !process.try_reap() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(process.try_reap(), "killed worker should be reaped");
}
