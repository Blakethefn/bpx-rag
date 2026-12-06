use anyhow::{Context, Result};
use serde_json::Value;
use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use crate::app::RagApp;
use crate::mcp::{server, transport};

pub(super) fn serve(
    stream: UnixStream,
    project_dir: &Path,
    app: &Arc<Mutex<Option<RagApp>>>,
    search_busy: &Arc<AtomicBool>,
) -> Result<()> {
    let mut writer = stream.try_clone().context("clone client socket")?;
    let mut reader = BufReader::new(stream);
    while let Some(message) = transport::read_message(&mut reader)? {
        let request: Value = serde_json::from_str(&message).context("parse MCP message")?;
        let response = if is_search(&request) {
            run_search(request, project_dir, Arc::clone(search_busy), app)?
        } else if !server::uses_app(&request) {
            server::dispatch(&request, project_dir, &mut None)
        } else {
            match lock_app(app) {
                Ok(mut slot) => server::dispatch(&request, project_dir, &mut slot),
                Err(()) => Some(tool_error(&request, "RAG app is busy; retry the request")),
            }
        };
        if let Some(response) = response {
            transport::write_message(&mut writer, &response.to_string())?;
        }
    }
    Ok(())
}

fn is_search(request: &Value) -> bool {
    request["method"].as_str() == Some("tools/call")
        && request["params"]["name"].as_str() == Some("bpx_search")
}

fn run_search(
    request: Value,
    project_dir: &Path,
    busy: Arc<AtomicBool>,
    app: &Arc<Mutex<Option<RagApp>>>,
) -> Result<Option<Value>> {
    run_search_with_deadline(request, project_dir, busy, app, SEARCH_DEADLINE)
}

pub(super) fn run_search_with_deadline(
    request: Value,
    project_dir: &Path,
    busy: Arc<AtomicBool>,
    app: &Arc<Mutex<Option<RagApp>>>,
    deadline: Duration,
) -> Result<Option<Value>> {
    if busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Ok(Some(tool_error(
            &request,
            "search is busy; retry the request",
        )));
    }
    let app = Arc::clone(app);
    let reservation = Arc::clone(&busy);
    let project = project_dir.to_path_buf();
    let late_request = request.clone();
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let spawn = std::thread::Builder::new()
        .name("bpx-rag-search".into())
        .spawn(move || {
            let _reservation = SearchReservation(busy);
            let response = match lock_app(&app) {
                Ok(mut slot) => server::dispatch(&request, &project, &mut slot),
                Err(()) => Some(tool_error(&request, "RAG app is busy; retry the request")),
            };
            let _ = sender.send(response);
        });
    if let Err(error) = spawn {
        reservation.store(false, Ordering::Release);
        eprintln!("[bpx-rag] search worker spawn failed: {error}");
        return Ok(Some(tool_error(
            &late_request,
            "could not start search worker; retry the request",
        )));
    }
    match receiver.recv_timeout(deadline) {
        Ok(response) => Ok(response),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(Some(tool_error(
            &late_request,
            "search timed out; the worker may still be finishing",
        ))),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(Some(tool_error(
            &late_request,
            "search worker stopped unexpectedly",
        ))),
    }
}

const SEARCH_DEADLINE: Duration = Duration::from_secs(120);

struct SearchReservation(Arc<AtomicBool>);

impl Drop for SearchReservation {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn tool_error(request: &Value, message: &str) -> Value {
    serde_json::json!({"jsonrpc":"2.0", "id":request.get("id"), "result":{"content":[{"type":"text","text":format!("Error: {message}")}],"isError":true}})
}

const APP_LOCK_WAIT: Duration = Duration::from_secs(5);

fn lock_app(app: &Mutex<Option<RagApp>>) -> Result<MutexGuard<'_, Option<RagApp>>, ()> {
    let deadline = Instant::now() + APP_LOCK_WAIT;
    loop {
        match app.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(poison)) => return Ok(poison.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(TryLockError::WouldBlock) => return Err(()),
        }
    }
}
