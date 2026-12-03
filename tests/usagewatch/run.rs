use std::fs::OpenOptions;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

use super::{command, env};

#[test]
fn run_exits_successfully_when_another_process_holds_the_run_lock() {
    let env = env();
    let holder = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(env.state.join("run.lock"))
        .expect("open run.lock");
    holder.try_lock().expect("hold run.lock");

    let mut child = command(&env)
        .args(["usagewatch", "run"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn usagewatch run");
    let deadline = Instant::now() + Duration::from_secs(3);
    let exited = loop {
        if child.try_wait().expect("poll usagewatch run").is_some() {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(20));
    };
    if !exited {
        child.kill().expect("kill usagewatch run");
        child.wait().expect("reap usagewatch run");
        panic!("usagewatch run did not exit within 3 seconds while the lock was held");
    }
    let output = child
        .wait_with_output()
        .expect("collect usagewatch run output");
    assert!(
        output.status.success(),
        "status: {:?}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}
