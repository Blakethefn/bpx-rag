use super::super::Process;
use crate::mcp::daemon::worker::pool::{WorkerPool, WorkerProcess};
use crate::mcp::transport;
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn bpx_binary() -> PathBuf {
    let harness = std::env::current_exe().unwrap();
    let binary = harness.parent().unwrap().parent().unwrap().join("bpx-rag");
    assert!(
        binary.is_file(),
        "cargo test must build {}",
        binary.display()
    );
    binary
}

fn status(id: u64) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"bpx_status","arguments":{}}})
}

fn read_response(reader: &mut BufReader<UnixStream>, id: u64) -> Value {
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let message = transport::read_message(reader).unwrap().unwrap();
    let response: Value = serde_json::from_str(&message).unwrap();
    assert_eq!(response["id"], id);
    response
}

fn assert_helper(pid: u32, runtime: &Path, binary: &Path) {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).unwrap();
    assert_eq!(exe, binary);
    let environment = fs::read(format!("/proc/{pid}/environ")).unwrap();
    let marker = format!("BPX_RAG_MCP_WORKER={}", runtime.display());
    assert!(
        environment
            .split(|byte| *byte == 0)
            .any(|entry| entry.starts_with(marker.as_bytes()))
    );
}

#[test]
fn stopped_real_helper_is_killed_replaced_and_status_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("runtime");
    let config = dir.path().join("config");
    let data = dir.path().join("data");
    let cache = dir.path().join("cache");
    fs::create_dir_all(&runtime).unwrap();
    let binary = bpx_binary();
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let envs = vec![
        ("HOME".into(), dir.path().join("home").into_os_string()),
        ("XDG_CONFIG_HOME".into(), config.into_os_string()),
        ("XDG_DATA_HOME".into(), data.into_os_string()),
        ("XDG_CACHE_HOME".into(), cache.into_os_string()),
    ];
    let (pid_tx, pid_rx) = mpsc::channel();
    let factory = Arc::new(move || -> Result<Box<dyn WorkerProcess>> {
        let process = Process::spawn_at(&project, &runtime, &binary, &envs)?;
        pid_tx.send(process.pid())?;
        Ok(Box::new(process))
    });
    let pool = WorkerPool::with_factory_and_deadline(1, 4, factory, Some(Duration::from_secs(2)));
    let (client, server) = UnixStream::pair().unwrap();
    let writer = Arc::new(Mutex::new(server));

    pool.submit(status(1), Arc::clone(&writer)).unwrap();
    let first_pid = pid_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let first = read_response(&mut BufReader::new(client.try_clone().unwrap()), 1);
    assert_ne!(
        first["result"]["isError"], true,
        "first status must use the real app"
    );
    assert_helper(first_pid, &dir.path().join("runtime"), &bpx_binary());

    let stopped = Command::new("kill")
        .args(["-STOP", &first_pid.to_string()])
        .status()
        .unwrap();
    assert!(stopped.success(), "could not stop helper process");
    pool.submit(status(2), Arc::clone(&writer)).unwrap();
    let timeout = read_response(&mut BufReader::new(client.try_clone().unwrap()), 2);
    assert_eq!(timeout["result"]["isError"], true);
    let gone_deadline = std::time::Instant::now() + Duration::from_secs(3);
    while Path::new(&format!("/proc/{first_pid}")).exists()
        && std::time::Instant::now() < gone_deadline
    {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!Path::new(&format!("/proc/{first_pid}")).exists());

    pool.submit(status(3), writer).unwrap();
    let second_pid = pid_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let recovered = read_response(&mut BufReader::new(client), 3);
    assert_ne!(
        recovered["result"]["isError"], true,
        "replacement app status must succeed"
    );
    assert_ne!(second_pid, first_pid);
    assert_helper(second_pid, &dir.path().join("runtime"), &bpx_binary());
}
