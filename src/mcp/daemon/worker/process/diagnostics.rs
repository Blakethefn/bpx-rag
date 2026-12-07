use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

mod storage;
mod system;

const QUEUE: usize = 8;
const MAX_BYTES: usize = 512 * 1024;
const STORAGE_SAMPLE_INTERVAL: Duration = Duration::from_millis(250);
const SNAPSHOT_GRACE: Duration = Duration::from_millis(50);

struct Job {
    directory: PathBuf,
    pid: u32,
    context: String,
    sampled: mpsc::SyncSender<()>,
}

static SENDER: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();

pub(super) fn capture_async(runtime: &Path, pid: u32, context: String) {
    let Some(sender) = sender() else {
        eprintln!("[bpx-rag] worker diagnostics unavailable: no writable tmpfs");
        return;
    };
    let (sampled, acknowledged) = mpsc::sync_channel(1);
    if sender
        .try_send(Job {
            directory: runtime.join("bpx-rag-diagnostics"),
            pid,
            context,
            sampled,
        })
        .is_err()
    {
        eprintln!("[bpx-rag] worker diagnostics queue is full; snapshot dropped");
        return;
    }
    let _ = acknowledged.recv_timeout(SNAPSHOT_GRACE);
}

fn sender() -> Option<&'static SyncSender<Job>> {
    SENDER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::sync_channel::<Job>(QUEUE);
            thread::Builder::new()
                .name("bpx-rag-diagnostics".into())
                .spawn(move || {
                    while let Ok(job) = receiver.recv() {
                        if let Err(error) = capture(job) {
                            eprintln!("[bpx-rag] worker diagnostics capture failed: {error}");
                        }
                    }
                })
                .ok()?;
            Some(sender)
        })
        .as_ref()
}

fn capture(job: Job) -> std::io::Result<()> {
    let mut report = system::snapshot(job.pid, &job.context);
    let _ = job.sampled.send(());
    thread::sleep(STORAGE_SAMPLE_INTERVAL);
    system::append_file(
        &mut report,
        "diskstats.sample_after_250ms",
        "/proc/diskstats",
    );
    system::truncate(&mut report, MAX_BYTES);
    storage::persist(&job.directory, job.pid, report)
}
