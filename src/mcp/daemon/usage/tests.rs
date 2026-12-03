use super::*;
use std::fs;
use std::time::{Duration, Instant};

#[test]
fn spawn_passes_the_run_argument() {
    let dir = tempfile::tempdir().expect("temp dir");
    let executable = dir.path().join("usagewatch");
    let record = dir.path().join("args");
    write_recorder(&executable, &record);
    let log = dir.path().join("usagewatch.log");

    spawn(&executable, &log).expect("spawn");

    let (args, _) = wait_for(&record, &log);
    assert_eq!(args, "usagewatch run\n");
}

#[test]
fn spawn_appends_child_output_to_the_injected_log() {
    let dir = tempfile::tempdir().expect("temp dir");
    let executable = dir.path().join("usagewatch");
    let record = dir.path().join("args");
    write_recorder(&executable, &record);
    let log = dir.path().join("usagewatch.log");
    fs::write(&log, "pre\n").expect("seed log");

    spawn(&executable, &log).expect("spawn");

    let (_, logged) = wait_for(&record, &log);
    assert!(logged.starts_with("pre\n"), "{logged}");
    assert!(logged.contains("out:usagewatch run\n"), "{logged}");
    assert!(logged.contains("err:usagewatch run\n"), "{logged}");
}

#[test]
fn missing_executable_is_an_error_not_a_panic() {
    let dir = tempfile::tempdir().expect("temp dir");
    let log = dir.path().join("usagewatch.log");
    let missing = dir.path().join("absent");

    let error = spawn(&missing, &log).expect_err("a missing executable must not spawn");

    let message = format!("{error:#}");
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
}

#[test]
fn usage_log_sits_beside_the_daemon_log() {
    let runtime = Path::new("/run/user/example");
    assert_eq!(
        log_path(runtime),
        paths::log(runtime).with_file_name("usagewatch.log")
    );
}

fn write_recorder(executable: &Path, record: &Path) {
    let quoted = record.display().to_string().replace('\'', "'\\''");
    let script = format!(
        "#!/bin/sh\nprintf 'out:%s %s\\n' \"$1\" \"$2\"\nprintf 'err:%s %s\\n' \"$1\" \"$2\" >&2\nprintf '%s %s\\n' \"$1\" \"$2\" > '{quoted}'\n"
    );
    fs::write(executable, script).expect("write recorder");
    let mut permissions = fs::metadata(executable).expect("metadata").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    fs::set_permissions(executable, permissions).expect("chmod");
}

fn wait_for(record: &Path, log: &Path) -> (String, String) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let args = fs::read_to_string(record).unwrap_or_default();
        let logged = fs::read_to_string(log).unwrap_or_default();
        if args == "usagewatch run\n"
            && logged.contains("out:usagewatch run\n")
            && logged.contains("err:usagewatch run\n")
        {
            return (args, logged);
        }
        if Instant::now() >= deadline {
            panic!("recorder did not finish\nargs:{args:?}\nlog:{logged:?}");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn enabled_at_start_is_true_only_for_an_enabled_config() {
    let config = crate::usagewatch::config::parse("enabled = true\n").expect("parse config");
    assert!(enabled_at_start(Ok(config)));
}

#[test]
fn enabled_at_start_is_false_for_a_disabled_config() {
    let config = crate::usagewatch::config::parse("enabled = false\n").expect("parse config");
    assert!(!enabled_at_start(Ok(config)));
}

#[test]
fn enabled_at_start_is_false_when_enabled_is_absent() {
    let config = crate::usagewatch::config::parse("").expect("parse config");
    assert!(!enabled_at_start(Ok(config)));
}

#[test]
fn enabled_at_start_is_false_when_config_fails_to_load() {
    let loaded = Err(anyhow::anyhow!("failed to parse usagewatch config"));
    assert!(!enabled_at_start(loaded));
}
