mod forward;
mod listen;
mod paths;
mod proxy;
mod session;
mod spawn;
mod usage;

pub(super) const DAEMON_ENV: &str = "BPX_RAG_DAEMON";
pub(crate) const WORKER_ENV: &str = "BPX_RAG_MCP_WORKER";

pub(super) use listen::listen;
pub(super) use proxy::run as proxy;
pub(super) use usage::start_usagewatch;
pub(crate) use worker::run as run_worker;

mod worker;

pub(super) fn in_process() -> bool {
    std::env::var_os(DAEMON_ENV).is_some_and(|value| value == "1")
}

#[cfg(test)]
mod tests;
