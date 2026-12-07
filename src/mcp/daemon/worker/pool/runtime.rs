use anyhow::Result;
use serde_json::Value;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::queue::Queue;
use super::response;
use super::route::deadline;
use super::WorkerProcess;

const MAX_UNREAPED: usize = 2;

pub(super) fn start_workers(
    queue: &Arc<Queue>,
    workers: usize,
    factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync>,
    lane: &str,
    timeout: Option<Duration>,
) {
    for index in 0..workers {
        let queue = Arc::clone(queue);
        let factory = Arc::clone(&factory);
        thread::Builder::new()
            .name(format!("bpx-rag-{lane}-worker-{index}"))
            .spawn(move || supervise(queue, factory, timeout))
            .expect("start MCP worker supervisor");
    }
}

fn supervise(
    queue: Arc<Queue>,
    factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync>,
    timeout: Option<Duration>,
) {
    let mut process: Option<Box<dyn WorkerProcess>> = None;
    let mut unreaped: Vec<Box<dyn WorkerProcess>> = Vec::new();
    loop {
        unreaped.retain_mut(|child| !child.try_reap());
        if process.is_none() && unreaped.len() >= MAX_UNREAPED {
            if queue.is_closed() {
                return;
            }
            match queue.receive() {
                Ok(Some(call)) => {
                    unreaped.retain_mut(|child| !child.try_reap());
                    if unreaped.len() < MAX_UNREAPED {
                        queue.requeue(call);
                    } else {
                        response::error(
                            &call,
                            "worker capacity is unavailable while earlier helpers remain in kernel I/O; this request was not executed",
                        );
                    }
                }
                Ok(None) => {}
                Err(()) => return,
            }
            continue;
        }
        let call = match queue.receive() {
            Ok(Some(call)) => call,
            Ok(None) => continue,
            Err(()) => {
                if let Some(mut process) = process {
                    process.terminate();
                }
                for process in unreaped.iter_mut() {
                    process.terminate();
                }
                return;
            }
        };
        if process.is_none() {
            process = match factory() {
                Ok(worker) => Some(worker),
                Err(error) => {
                    eprintln!("[bpx-rag] could not start MCP tool worker: {error:#}");
                    response::error(&call, "MCP tool worker could not start; retry the request");
                    continue;
                }
            };
        }
        let worker = process.as_mut().expect("worker was started");
        match worker.execute(
            &call.request,
            timeout.unwrap_or_else(|| deadline(&call.request)),
        ) {
            Ok(result) => response::success(&call, &result),
            Err(error) => {
                eprintln!("[bpx-rag] MCP tool worker failed: {error:#}");
                worker.diagnose(request_context(&call.request));
                response::failure(&call);
                worker.terminate();
                let mut failed = process.take().expect("failed worker exists");
                if !failed.try_reap() {
                    unreaped.push(failed);
                }
            }
        }
    }
}

fn request_context(request: &Value) -> String {
    let tool = request["params"]["name"]
        .as_str()
        .filter(|tool| {
            matches!(
                *tool,
                "bpx_search"
                    | "bpx_add"
                    | "bpx_sync"
                    | "bpx_status"
                    | "bpx_remove"
                    | "bpx_read"
                    | "bpx_embed"
                    | "bpx_models"
                    | "bpx_relate"
                    | "bpx_agents"
                    | "bpx_watch"
                    | "bpx_symbol"
                    | "bpx_findings"
            )
        })
        .unwrap_or("unknown");
    let action = request["params"]["arguments"]["action"]
        .as_str()
        .filter(|action| matches!(*action, "download" | "submit" | "on" | "off"));
    match action {
        Some(action) => format!("worker call failed: tool={tool} action={action}"),
        None => format!("worker call failed: tool={tool}"),
    }
}
