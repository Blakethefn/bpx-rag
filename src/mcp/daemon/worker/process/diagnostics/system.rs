use std::fs::{self, File};
use std::io::Read;

mod locks;
use locks::append_lock_entries;

#[cfg(test)]
mod tests;

const MAX_THREADS: usize = 128;
const MAX_BYTES: usize = 512 * 1024;
const MAX_FILE_READ: u64 = 16 * 1024;
const MAX_FDS: usize = 1024;

pub(super) fn snapshot(pid: u32, context: &str) -> String {
    use std::fmt::Write as _;
    let mut report = String::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let _ = writeln!(report, "captured_unix_ms={now}");
    let _ = writeln!(report, "worker_pid={pid}");
    let _ = writeln!(report, "lifecycle=execute_failed_before_termination");
    let _ = writeln!(report, "context={context}");
    append_file(&mut report, "process.stat", &format!("/proc/{pid}/stat"));
    append_file(
        &mut report,
        "process.status",
        &format!("/proc/{pid}/status"),
    );
    append_file(&mut report, "process.statm", &format!("/proc/{pid}/statm"));
    append_file(&mut report, "process.io", &format!("/proc/{pid}/io"));
    append_file(&mut report, "process.wchan", &format!("/proc/{pid}/wchan"));
    append_syscall(
        &mut report,
        "process.syscall",
        &format!("/proc/{pid}/syscall"),
    );
    append_sqlite_fd_counts(&mut report, pid);
    append_lock_entries(&mut report, pid);
    append_threads(&mut report, pid);
    append_file(&mut report, "pressure.io", "/proc/pressure/io");
    append_file(&mut report, "pressure.memory", "/proc/pressure/memory");
    append_file(&mut report, "diskstats.sample_before", "/proc/diskstats");
    truncate(&mut report, MAX_BYTES);
    report
}

pub(super) fn append_file(report: &mut String, label: &str, path: &str) {
    use std::fmt::Write as _;
    let contents = read_limited(path)
        .and_then(|bytes| String::from_utf8(bytes).map_err(std::io::Error::other))
        .unwrap_or_else(|error| format!("unavailable: {error}"));
    let _ = writeln!(report, "\n[{label}]\n{contents}");
}

fn append_syscall(report: &mut String, label: &str, path: &str) {
    use std::fmt::Write as _;
    let syscall = read_limited(path)
        .and_then(|bytes| String::from_utf8(bytes).map_err(std::io::Error::other))
        .map(|value| {
            value
                .split_whitespace()
                .next()
                .unwrap_or("empty")
                .to_owned()
        })
        .unwrap_or_else(|error| format!("unavailable: {error}"));
    let _ = writeln!(report, "\n[{label}]\nnumber={syscall}");
}

fn read_limited(path: &str) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FILE_READ)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn append_threads(report: &mut String, pid: u32) {
    use std::fmt::Write as _;
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/task")) else {
        let _ = writeln!(report, "\n[threads]\nunavailable");
        return;
    };
    let _ = writeln!(report, "\n[threads]");
    for entry in entries.flatten().take(MAX_THREADS) {
        let tid = entry.file_name();
        let tid = tid.to_string_lossy();
        let base = format!("/proc/{pid}/task/{tid}");
        let stat = read_text(&format!("{base}/stat"));
        let wchan = read_text(&format!("{base}/wchan"));
        let syscall = read_limited(&format!("{base}/syscall"))
            .and_then(|bytes| String::from_utf8(bytes).map_err(std::io::Error::other))
            .map(|value| {
                value
                    .split_whitespace()
                    .next()
                    .unwrap_or("empty")
                    .to_owned()
            })
            .unwrap_or_else(|error| format!("unavailable: {error}"));
        let _ = writeln!(
            report,
            "tid={tid} stat={stat} wchan={wchan} syscall={syscall}"
        );
        if report.len() >= MAX_BYTES {
            truncate(report, MAX_BYTES);
            break;
        }
    }
}

fn read_text(path: &str) -> String {
    read_limited(path)
        .and_then(|bytes| String::from_utf8(bytes).map_err(std::io::Error::other))
        .unwrap_or_else(|error| format!("unavailable: {error}"))
}

fn append_sqlite_fd_counts(report: &mut String, pid: u32) {
    use std::fmt::Write as _;
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/fd")) else {
        let _ = writeln!(report, "\n[database_fds]\nunavailable");
        return;
    };
    let mut counts = [0usize; 3];
    for entry in entries.flatten().take(MAX_FDS) {
        if let Ok(target) = fs::read_link(entry.path()) {
            let name = target.file_name().unwrap_or_default().to_string_lossy();
            if name.ends_with("-wal") {
                counts[1] += 1;
            } else if name.ends_with("-shm") {
                counts[2] += 1;
            } else if name.ends_with(".db") || name.ends_with(".sqlite") {
                counts[0] += 1;
            }
        }
    }
    let _ = writeln!(
        report,
        "\n[database_fds]\ndatabase={} wal={} shm={}",
        counts[0], counts[1], counts[2]
    );
}

pub(super) fn truncate(value: &mut String, max: usize) {
    if value.len() > max {
        let mut boundary = max;
        while !value.is_char_boundary(boundary) {
            boundary -= 1;
        }
        value.truncate(boundary);
    }
}
