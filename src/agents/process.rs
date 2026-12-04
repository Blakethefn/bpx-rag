use std::{io, os::unix::process::CommandExt, process::Command, thread, time::Duration};

pub(super) fn detach(command: &mut Command) {
    // SAFETY: the pre-exec function calls only setsid and reads the OS error.
    unsafe { command.pre_exec(start_session) };
}

fn start_session() -> io::Result<()> {
    extern "C" {
        fn setsid() -> i32;
    }
    if unsafe { setsid() } == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn stop_group(pid: u32, expected: Option<u64>) -> bool {
    if pid == 0 || expected.is_none() || !group_alive(pid) {
        return true;
    }
    let valid = || match process_start(pid) {
        Some(started) => Some(started) == expected,
        None => group_alive(pid),
    };
    if !valid() {
        return false;
    }
    let mut stopped = signal_group(pid, "TERM");
    thread::sleep(Duration::from_millis(250));
    if valid() && group_alive(pid) {
        stopped = signal_group(pid, "KILL") || stopped;
    }
    for _ in 0..20 {
        if !group_alive(pid) {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    !group_alive(pid) && stopped
}

fn signal_group(pid: u32, signal: &str) -> bool {
    let group = format!("-{pid}");
    let signal = format!("-{signal}");
    Command::new("/bin/kill")
        .args([&signal, "--", &group])
        .status()
        .is_ok_and(|status| status.success())
}

pub(super) fn group_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(processes) = std::fs::read_dir("/proc") else {
        return false;
    };
    processes.flatten().any(|entry| {
        let Ok(process_id) = entry.file_name().to_string_lossy().parse::<u32>() else {
            return false;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{process_id}/stat")) else {
            return false;
        };
        let Some((_, fields)) = stat.rsplit_once(')') else {
            return false;
        };
        let mut fields = fields.split_whitespace();
        let state = fields.next().unwrap_or_default();
        let _parent = fields.next();
        let group = fields.next().and_then(|value| value.parse::<u32>().ok());
        group == Some(pid) && state != "Z" && state != "X"
    })
}

pub(super) fn process_start(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_name = stat.rsplit_once(')')?.1.trim();
    let fields = after_name.split_whitespace().collect::<Vec<_>>();
    if matches!(fields.first().copied(), Some("Z" | "X")) {
        return None;
    }
    fields.get(19)?.parse().ok()
}

pub(super) fn terminate_recorded(pid: Option<u32>, started: Option<u64>) {
    if let (Some(pid), Some(started)) = (pid, started) {
        stop_group(pid, Some(started));
    }
}

pub(super) fn terminate_worker(pid: Option<u32>, started: Option<u64>) {
    if let (Some(pid), Some(started)) = (pid, started) {
        if process_start(pid) == Some(started) {
            let _ = Command::new("/bin/kill")
                .args(["-TERM", "--", &pid.to_string()])
                .status();
        }
    }
}
