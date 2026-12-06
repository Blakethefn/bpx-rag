use anyhow::Result;
use serde_json::Value;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::process::Process;
use route::{deadline, lane};

mod queue;
mod response;
mod route;
use queue::{Call, Queue};

const WORKERS: usize = 2;
const QUEUE: usize = 16;
const MAX_UNREAPED: usize = 2;

pub(crate) trait WorkerProcess: Send {
    fn execute(&mut self, request: &Value, timeout: Duration) -> Result<Value>;
    fn terminate(&mut self);
    fn try_reap(&mut self) -> bool;
}

pub(crate) struct WorkerPool {
    lanes: [Arc<Queue>; 3],
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SubmitError {
    Full,
    Stopped,
}

impl WorkerPool {
    pub(crate) fn start(project_dir: &Path) -> Self {
        let project = project_dir.to_path_buf();
        let factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync> =
            Arc::new(move || Process::spawn(&project));
        Self::with_lanes([
            (WORKERS, QUEUE),
            (1, QUEUE),
            (1, 4),
        ], factory)
    }

    #[cfg(test)]
    pub(crate) fn with_factory(
        workers: usize,
        queue: usize,
        factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync>,
    ) -> Self {
        Self::with_factory_and_deadline(workers, queue, factory, None)
    }

    #[cfg(test)]
    pub(crate) fn with_factory_and_deadline(
        workers: usize,
        queue: usize,
        factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync>,
        timeout: Option<Duration>,
    ) -> Self {
        let queue_state = Queue::new(queue);
        start_workers(
            &queue_state,
            workers,
            Arc::clone(&factory),
            "test",
            timeout,
        );
        Self { lanes: std::array::from_fn(|_| Arc::clone(&queue_state)) }
    }

    fn with_lanes(
        lanes: [(usize, usize); 3],
        factory: Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync>,
    ) -> Self {
        let queues = lanes.map(|(workers, capacity)| {
            let queue = Queue::new(capacity);
            start_workers(&queue, workers, Arc::clone(&factory), "mcp", None);
            queue
        });
        Self { lanes: queues }
    }

    pub(crate) fn submit(
        &self,
        request: Value,
        writer: Arc<Mutex<UnixStream>>,
    ) -> std::result::Result<(), SubmitError> {
        self.lanes[lane(&request)].submit(Call { request, writer })
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        for queue in &self.lanes {
            queue.close();
        }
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
            Ok(response) => response::success(&call, &response),
            Err(error) => {
                eprintln!("[bpx-rag] MCP tool worker failed: {error:#}");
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

fn start_workers(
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
