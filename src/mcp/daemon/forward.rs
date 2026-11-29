use anyhow::{Context, Result};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::thread;

pub(super) fn bridge(
    input: impl Read + Send + 'static,
    mut output: impl Write,
    mut daemon: UnixStream,
) -> Result<()> {
    let mut to_daemon = daemon.try_clone().context("clone daemon socket")?;
    let inbound = thread::spawn(move || -> io::Result<()> {
        let mut input = input;
        copy_flush(&mut input, &mut to_daemon)?;
        to_daemon.shutdown(Shutdown::Write)?;
        Ok(())
    });
    let copied = copy_flush(&mut daemon, &mut output);
    if inbound.is_finished() {
        match inbound.join() {
            Ok(result) => result.context("forward client input")?,
            Err(_) => anyhow::bail!("client input forward stopped"),
        }
    }
    copied.context("forward daemon output")?;
    Ok(())
}

fn copy_flush(reader: &mut impl Read, writer: &mut impl Write) -> io::Result<()> {
    let mut buf = [0u8; 8192];
    loop {
        let read = reader.read(&mut buf)?;
        if read == 0 {
            return Ok(());
        }
        writer.write_all(&buf[..read])?;
        writer.flush()?;
    }
}
