
pub(super) fn append_lock_entries(report: &mut String, pid: u32) {
    use std::fmt::Write as _;
    let Ok(locks) = super::read_limited("/proc/locks")
        .and_then(|bytes| String::from_utf8(bytes).map_err(std::io::Error::other))
    else {
        let _ = writeln!(report, "\n[locks]\nunavailable");
        return;
    };
    let _ = writeln!(report, "\n[locks]");
    for line in locks
        .lines()
        .filter(|line| lock_owner(line) == Some(pid))
        .take(64)
    {
        let _ = writeln!(report, "{line}");
    }
}

fn lock_owner(line: &str) -> Option<u32> {
    let fields = line.split_whitespace().collect::<Vec<_>>();
    let offset = if fields.get(1) == Some(&"->") { 2 } else { 0 };
    fields.get(offset + 4)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::lock_owner;

    #[test]
    fn lock_owner_parses_normal_and_blocked_entries() {
        assert_eq!(
            lock_owner("1: POSIX ADVISORY WRITE 1234 08:01:42 0 EOF"),
            Some(1234)
        );
        assert_eq!(
            lock_owner("2: -> 1 POSIX ADVISORY WRITE 4321 08:01:42 0 EOF"),
            Some(4321)
        );
        assert_eq!(
            lock_owner("3: FLOCK ADVISORY WRITE -1 08:01:42 0 EOF"),
            None
        );
    }
}
