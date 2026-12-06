use serde_json::Value;
use std::collections::VecDeque;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::SubmitError;

pub(super) struct Call {
    pub(super) request: Value,
    pub(super) writer: Arc<Mutex<UnixStream>>,
}

pub(super) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
    capacity: usize,
}

struct State {
    calls: VecDeque<Call>,
    closed: bool,
}

impl Queue {
    pub(super) fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                calls: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
            capacity,
        })
    }

    pub(super) fn submit(&self, call: Call) -> Result<(), SubmitError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.closed {
            return Err(SubmitError::Stopped);
        }
        if state.calls.len() >= self.capacity {
            return Err(SubmitError::Full);
        }
        state.calls.push_back(call);
        self.ready.notify_one();
        Ok(())
    }

    pub(super) fn close(&self) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .closed = true;
        self.ready.notify_all();
    }

    pub(super) fn requeue(&self, call: Call) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .calls
            .push_front(call);
        self.ready.notify_one();
    }

    pub(super) fn is_closed(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .closed
    }

    pub(super) fn receive(&self) -> Result<Option<Call>, ()> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if let Some(call) = state.calls.pop_front() {
                return Ok(Some(call));
            }
            if state.closed {
                return Err(());
            }
            let (next, timeout) = self
                .ready
                .wait_timeout(state, Duration::from_millis(250))
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state = next;
            if timeout.timed_out() {
                return Ok(None);
            }
        }
    }
}
