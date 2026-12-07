use anyhow::Result;
use serde_json::Value;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::process::Process;
use route::lane;

mod queue;
mod response;
mod route;
mod runtime;
use queue::{Call, Queue};
use runtime::start_workers;

const WORKERS: usize = 2;
const QUEUE: usize = 16;

pub(crate) trait WorkerProcess: Send {
    fn execute(&mut self, request: &Value, timeout: Duration) -> Result<Value>;
    fn diagnose(&self, _context: String) {}
    fn terminate(&mut self);
    fn try_reap(&mut self) -> bool;
}
pub(crate) struct WorkerPool {
    lanes: [Arc<Queue>; 4],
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
        Self::with_lanes([(WORKERS, QUEUE), (1, QUEUE), (1, 4), (1, 4)], factory)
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
        start_workers(&queue_state, workers, Arc::clone(&factory), "test", timeout);
        Self {
            lanes: std::array::from_fn(|_| Arc::clone(&queue_state)),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_lanes(
        lanes: [(usize, usize); 4],
        factories: [Arc<dyn Fn() -> Result<Box<dyn WorkerProcess>> + Send + Sync>; 4],
        timeout: Option<Duration>,
    ) -> Self {
        let queues = lanes
            .into_iter()
            .zip(factories)
            .map(|((workers, capacity), factory)| {
                let queue = Queue::new(capacity);
                start_workers(&queue, workers, factory, "test", timeout);
                queue
            })
            .collect::<Vec<_>>();
        let lanes = match queues.try_into() {
            Ok(lanes) => lanes,
            Err(_) => unreachable!("four worker lanes were provided"),
        };
        Self { lanes }
    }

    fn with_lanes(
        lanes: [(usize, usize); 4],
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
