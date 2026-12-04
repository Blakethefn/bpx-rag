use std::{
    ops::{Deref, DerefMut},
    process::{Child, ExitStatus},
};

use super::process;

pub(super) struct ChildGuard {
    child: Child,
    process_id: u32,
    process_started: Option<u64>,
    stopped: bool,
    reaped: bool,
}

impl ChildGuard {
    pub(super) fn new(child: Child, process_id: u32, process_started: Option<u64>) -> Self {
        Self {
            child,
            process_id,
            process_started,
            stopped: false,
            reaped: false,
        }
    }

    pub(super) fn stop(&mut self) -> bool {
        self.stopped |= process::stop_group(self.process_id, self.process_started);
        self.stopped
    }

    pub(super) fn wait(&mut self) -> std::io::Result<ExitStatus> {
        let status = self.child.wait()?;
        self.reaped = true;
        Ok(status)
    }
}

impl Deref for ChildGuard {
    type Target = Child;
    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

impl DerefMut for ChildGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !self.stopped {
            self.stop();
        }
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
