use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use super::forward;
use super::listen::serve_at;
use super::paths;
use super::proxy::connect_or_start;
use super::session;
use crate::mcp::transport;

fn temp_runtime() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp runtime dir")
}

fn background(runtime: &Path) {
    let runtime = runtime.to_path_buf();
    thread::spawn(move || {
        if let Err(error) = serve_at(&runtime, Path::new(".")) {
            eprintln!("[bpx-rag] test daemon: {error:#}");
        }
    });
}

fn initialize(stream: &UnixStream, id: i64) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {}
    })
    .to_string();
    transport::write_message(&mut writer, &body).unwrap();
    let message = transport::read_message(&mut reader)
        .unwrap()
        .expect("initialize response");
    let value: Value = serde_json::from_str(&message).unwrap();
    assert_eq!(value["id"], id);
    assert_eq!(value["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(value["result"]["serverInfo"]["name"], "bpx-rag");
}

#[test]
fn second_starter_does_not_spawn_another_daemon() {
    let dir = temp_runtime();
    let runtime = dir.path().to_path_buf();
    assert!(paths::socket(&runtime).starts_with(&runtime));
    assert!(paths::lock(&runtime).starts_with(&runtime));
    let spawns = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(2));
    let mut joins = Vec::new();
    for id in [1_i64, 2] {
        let runtime = runtime.clone();
        let spawns = Arc::clone(&spawns);
        let barrier = Arc::clone(&barrier);
        joins.push(thread::spawn(move || {
            barrier.wait();
            let stream = connect_or_start(&runtime, || {
                spawns.fetch_add(1, Ordering::SeqCst);
                background(&runtime);
                Ok(())
            })
            .unwrap();
            initialize(&stream, id);
        }));
    }
    for join in joins {
        join.join().unwrap();
    }
    assert_eq!(spawns.load(Ordering::SeqCst), 1);
}

#[test]
fn client_exit_leaves_the_daemon_accepting() {
    let dir = temp_runtime();
    let runtime = dir.path().to_path_buf();
    let daemon = connect_or_start(&runtime, || {
        background(&runtime);
        Ok(())
    })
    .unwrap();
    let (client, local) = UnixStream::pair().unwrap();
    let input = local.try_clone().unwrap();
    let bridged = thread::spawn(move || forward::bridge(input, local, daemon));
    initialize(&client, 1);
    drop(client);
    bridged.join().unwrap().unwrap();
    let next = UnixStream::connect(paths::socket(&runtime)).unwrap();
    initialize(&next, 2);
}

#[test]
fn two_clients_each_complete_initialize() {
    let dir = temp_runtime();
    let runtime = dir.path().to_path_buf();
    let starter = connect_or_start(&runtime, || {
        background(&runtime);
        Ok(())
    })
    .unwrap();
    drop(starter);
    let mut joins = Vec::new();
    for id in [7_i64, 8] {
        let runtime = runtime.clone();
        joins.push(thread::spawn(move || {
            let stream = UnixStream::connect(paths::socket(&runtime)).unwrap();
            initialize(&stream, id);
        }));
    }
    for join in joins {
        join.join().unwrap();
    }
}

#[test]
fn protocol_requests_bypass_busy_app_and_tool_requests_fail_then_recover() {
    let app = Arc::new(std::sync::Mutex::new(None));
    let search_busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let held = app.lock().unwrap();
    let (server, client) = UnixStream::pair().unwrap();
    let app_for_session = Arc::clone(&app);
    let busy_for_session = Arc::clone(&search_busy);
    let session = thread::spawn(move || {
        session::serve(server, Path::new("."), &app_for_session, &busy_for_session)
    });
    client
        .set_read_timeout(Some(Duration::from_secs(7)))
        .unwrap();
    let mut writer = client.try_clone().unwrap();
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let initialize = json!({"jsonrpc":"2.0","id":21,"method":"initialize","params":{}}).to_string();
    transport::write_message(&mut writer, &initialize).unwrap();
    let message = transport::read_message(&mut reader).unwrap().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&message).unwrap()["id"], 21);

    let call = json!({"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"bpx_search","arguments":{"query":"test"}}}).to_string();
    transport::write_message(&mut writer, &call).unwrap();
    let message = transport::read_message(&mut reader).unwrap().unwrap();
    let response: Value = serde_json::from_str(&message).unwrap();
    assert_eq!(response["id"], 22);
    assert_eq!(response["result"]["isError"], true);
    assert!(response["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("busy"));

    drop(held);
    transport::write_message(&mut writer, &initialize.replace("21", "23")).unwrap();
    let message = transport::read_message(&mut reader).unwrap().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&message).unwrap()["id"], 23);
    drop(writer);
    drop(reader);
    drop(client);
    session.join().unwrap().unwrap();
}

#[test]
fn search_timeout_keeps_worker_reserved_until_it_finishes() {
    let app = Arc::new(std::sync::Mutex::new(None));
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let held = app.lock().unwrap();
    let request = json!({"jsonrpc":"2.0","id":31,"method":"tools/call","params":{"name":"missing","arguments":{}}});
    let response = session::run_search_with_deadline(
        request.clone(),
        Path::new("."),
        Arc::clone(&busy),
        &app,
        Duration::from_millis(50),
    )
    .unwrap()
    .unwrap();
    assert!(response["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("timed out"));
    assert!(busy.load(Ordering::Acquire));
    let rejected = session::run_search_with_deadline(
        request,
        Path::new("."),
        Arc::clone(&busy),
        &app,
        Duration::from_millis(50),
    )
    .unwrap()
    .unwrap();
    assert!(rejected["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("busy"));
    drop(held);
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while busy.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    assert!(!busy.load(Ordering::Acquire));
}

#[test]
fn stale_socket_is_replaced_and_a_live_daemon_is_kept() {
    let dir = temp_runtime();
    let runtime = dir.path().to_path_buf();
    std::fs::create_dir_all(&runtime).unwrap();
    drop(UnixListener::bind(paths::socket(&runtime)).unwrap());
    let spawns = AtomicUsize::new(0);
    let stream = connect_or_start(&runtime, || {
        spawns.fetch_add(1, Ordering::SeqCst);
        background(&runtime);
        Ok(())
    })
    .unwrap();
    initialize(&stream, 3);
    assert_eq!(spawns.load(Ordering::SeqCst), 1);
    let again = connect_or_start(&runtime, || {
        spawns.fetch_add(1, Ordering::SeqCst);
        Err(anyhow::anyhow!("live daemon must not be replaced"))
    })
    .unwrap();
    initialize(&again, 4);
    assert_eq!(spawns.load(Ordering::SeqCst), 1);
}
