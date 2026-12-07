use anyhow::{Context, Result};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use super::super::pool::WorkerProcess;
use super::Process;
use crate::mcp::transport;

const MAX_RESPONSE: usize = 16 * 1024 * 1024;

impl WorkerProcess for Process {
    fn execute(&mut self, request: &Value, timeout: Duration) -> Result<Value> {
        if let Some(error) = &self.startup_error {
            anyhow::bail!("{error}");
        }
        let writer = self
            .writer
            .as_mut()
            .context("worker socket is unavailable")?;
        let reader = self
            .reader
            .as_mut()
            .context("worker socket is unavailable")?;
        let deadline = Instant::now() + timeout;
        writer.set_write_timeout(Some(timeout.min(Duration::from_secs(5))))?;
        transport::write_message(writer, &request.to_string())
            .context("send MCP request to worker")?;
        let message = read_response(reader, deadline)?;
        serde_json::from_str(&message).context("parse MCP worker response")
    }

    fn terminate(&mut self) {
        if !self.terminated {
            let _ = self.child.kill();
            self.terminated = true;
        }
    }

    fn diagnose(&self, context: String) {
        Process::diagnose(self, context);
    }

    fn try_reap(&mut self) -> bool {
        self.reap()
    }
}

fn read_response(reader: &mut BufReader<UnixStream>, deadline: Instant) -> Result<String> {
    let mut bytes = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            anyhow::bail!("MCP worker response deadline elapsed");
        }
        reader.get_ref().set_read_timeout(Some(remaining))?;
        let available = reader.fill_buf().context("read MCP worker response")?;
        if available.is_empty() {
            anyhow::bail!("MCP worker closed its response stream");
        }
        let end = available.iter().position(|byte| *byte == b'\n');
        let count = end.unwrap_or(available.len());
        if count > MAX_RESPONSE - bytes.len() {
            anyhow::bail!("MCP worker response exceeds the 16 MiB limit");
        }
        bytes.extend_from_slice(&available[..count]);
        reader.consume(count + usize::from(end.is_some()));
        if end.is_some() {
            return String::from_utf8(bytes).context("worker response is not UTF-8");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_large_and_buffered_following_frames() {
        let (mut writer, reader) = UnixStream::pair().unwrap();
        let expected = "x".repeat(100_000);
        let payload = format!("{expected}\nnext\n");
        let thread = std::thread::spawn(move || writer.write_all(payload.as_bytes()).unwrap());
        let mut reader = BufReader::new(reader);
        let deadline = Instant::now() + Duration::from_secs(5);
        assert_eq!(read_response(&mut reader, deadline).unwrap(), expected);
        assert_eq!(read_response(&mut reader, deadline).unwrap(), "next");
        thread.join().unwrap();
    }
}
