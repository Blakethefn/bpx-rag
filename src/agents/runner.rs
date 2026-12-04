use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};

use super::{
    child::ChildGuard,
    command, config, output, process,
    store::{self, Store},
};

pub fn run(id: &str) -> Result<()> {
    let store = Store::open()?;
    claim(&store, id)?;
    let result = run_inner(id);
    if let Err(error) = &result {
        if let Ok(store) = Store::open() {
            let _ = fail_job(&store, id, &format!("{error:#}"));
        }
    }
    result
}

fn run_inner(id: &str) -> Result<()> {
    let store = Store::open()?;
    let mut record = store.load(id)?;
    if record.job.status == "cancelling" {
        return mark_cancelled(&store, id);
    }
    if record.job.status != "running" {
        bail!("job is not runnable");
    }
    let config = config::load()?;
    let argv = command::configured_command(&config, &record.job.service, &record.job.mode)?;
    let mut command = Command::new("setsid");
    command
        .arg(&argv[0])
        .args(&argv[1..])
        .current_dir(&record.workspace);
    command.env("BPX_RAG_AGENT_WORKER", "1");
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command
        .spawn()
        .with_context(|| format!("start {} worker", record.job.service))?;
    let process_id = child.id();
    let process_started = process::process_start(process_id);
    let mut child = ChildGuard::new(child, process_id, process_started);
    let stdout = child.stdout.take().context("capture worker stdout")?;
    let errors = child.stderr.take().context("capture worker stderr")?;
    let input = child.stdin.take().context("open worker stdin")?;
    record.process_pid = Some(process_id);
    record.process_started = process_started;
    if !update_process(&store, id, process_id)? {
        if !child.stop() {
            bail!("failed to terminate worker after cancellation");
        }
        child.wait().context("reap cancelled worker")?;
        output::finish(&store, id, false, true, false, Vec::new(), Vec::new())?;
        return Ok(());
    }
    let out_thread = thread::spawn(move || output::read_limited(stdout, 100_000));
    let err_thread = thread::spawn(move || output::read_limited(errors, 10_000));
    let input_text = record.task.into_bytes();
    let input_thread = thread::spawn(move || {
        use std::io::Write;
        let mut input = input;
        input.write_all(&input_text)
    });
    let started = Instant::now();
    let mut cancelled = false;
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        let latest = store.load(id)?;
        if matches!(latest.job.status.as_str(), "cancelled" | "cancelling") {
            if !child.stop() {
                bail!("failed to terminate cancelled worker");
            }
            cancelled = latest.job.error.as_deref() != Some("worker exceeded configured timeout");
            break;
        }
        if started.elapsed() >= Duration::from_secs(config.timeout_secs) {
            if !child.stop() {
                bail!("failed to terminate timed-out worker");
            }
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    let status = child.wait().context("wait for worker")?;
    if !child.stop() {
        bail!("worker process group remained active after exit");
    }
    let latest = store.load(id)?;
    if latest.job.status == "cancelling" {
        cancelled = latest.job.error.as_deref() != Some("worker exceeded configured timeout");
    }
    let input_result = input_thread
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("worker input thread panicked")));
    let input_ok = input_result.is_ok();
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = match input_result {
        Ok(()) => err_thread.join().unwrap_or_default(),
        Err(error) => {
            let _ = err_thread.join();
            format!("failed to send task to provider: {error}").into_bytes()
        }
    };
    let timed_out = started.elapsed() >= Duration::from_secs(config.timeout_secs) && !cancelled;
    output::finish(
        &store,
        id,
        status.success() && input_ok,
        cancelled,
        timed_out,
        stdout,
        stderr,
    )
}

fn mark_cancelled(store: &Store, id: &str) -> Result<()> {
    let _lock = store.lock()?;
    let mut record = store.load(id)?;
    if record.job.status == "cancelling" {
        record.job.status = "cancelled".into();
        record.job.finished_at = Some(store::stamp());
        store.save(&record)?;
    }
    Ok(())
}

fn update_process(store: &Store, id: &str, process_id: u32) -> Result<bool> {
    let _lock = store.lock()?;
    let mut record = store.load(id)?;
    let running = record.job.status == "running";
    if running {
        record.process_pid = Some(process_id);
        record.process_started = process::process_start(process_id);
        store.save(&record)?;
    }
    Ok(running)
}

fn claim(store: &Store, id: &str) -> Result<()> {
    let _lock = store.lock()?;
    let record = store.load(id)?;
    if record.job.status != "running" {
        bail!("job is not runnable");
    }
    if record.worker_pid != Some(std::process::id()) {
        bail!("job is already owned by another worker");
    }
    Ok(())
}

pub fn fail_job(store: &Store, id: &str, message: &str) -> Result<()> {
    let _lock = store.lock()?;
    let mut record = store.load(id)?;
    if record.job.status == "running" || record.job.status == "queued" {
        record.job.status = "failed".into();
        record.job.finished_at = Some(store::stamp());
        record.job.error = Some(message.chars().take(10_000).collect());
        record.process_pid = None;
        store.save(&record)?;
    }
    Ok(())
}
