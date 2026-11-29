use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const RUNTIME_ENV: &str = "BPX_RUNTIME_DIR";

pub(super) fn resolve() -> Result<PathBuf> {
    if let Some(value) = std::env::var_os(RUNTIME_ENV) {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }
    dirs::runtime_dir().context("could not find a runtime directory; set BPX_RUNTIME_DIR")
}

pub(super) fn socket(runtime: &Path) -> PathBuf {
    runtime.join("bpx-rag.sock")
}

pub(super) fn lock(runtime: &Path) -> PathBuf {
    runtime.join("bpx-rag.lock")
}

pub(super) fn log(runtime: &Path) -> PathBuf {
    runtime.join("bpx-rag.log")
}
