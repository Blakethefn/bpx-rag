use std::fs::{self, File};
use std::time::{Duration, SystemTime};

use super::{last_windows, newest};

#[test]
fn reads_newest_rollout_from_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let day = dir.path().join("sessions/2026/12/02");
    fs::create_dir_all(&day).unwrap();
    let older = day.join("rollout-old.jsonl");
    let newer = day.join("rollout-new.jsonl");
    fs::write(
        &older,
        "{\"rate_limits\":{\"primary\":{\"used_percent\":80,\"window_minutes\":300,\"resets_at\":2}}}\n",
    )
    .unwrap();
    fs::write(
        &newer,
        "{\"text\":\"transcript-secret\"}\n{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":9,\"window_minutes\":300,\"resets_at\":2},\"secondary\":{\"used_percent\":4,\"window_minutes\":10080,\"resets_at\":4}}}}\n{\"text\":\"later-secret\"}\n",
    )
    .unwrap();
    File::open(&older)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(10))
        .unwrap();
    File::open(&newer)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(50))
        .unwrap();
    let path = newest(&dir.path().join("sessions")).unwrap();
    let windows = last_windows(&path).unwrap().unwrap();
    assert_eq!(windows[0].used_pct, 9.0);
    assert_eq!(windows[1].name, "secondary");
    assert_eq!(windows[1].used_pct, 4.0);
    let rendered = format!("{windows:?}");
    assert!(!rendered.contains("transcript-secret"));
    assert!(!rendered.contains("later-secret"));
}
