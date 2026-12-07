use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_SNAPSHOTS: usize = 32;
static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

pub(super) fn persist(directory: &Path, pid: u32, report: String) -> std::io::Result<()> {
    let Some(directory) = tmpfs_directory(directory) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no usable tmpfs diagnostics directory",
        ));
    };
    create_private_dir(&directory)?;
    prune_snapshots(&directory)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let serial = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = directory.join(format!("worker-{pid}-{timestamp}-{serial}.log"));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    output.write_all(report.as_bytes())?;
    output.flush()
}

fn tmpfs_directory(runtime_path: &Path) -> Option<PathBuf> {
    if is_tmpfs(Path::new("/dev/shm")) {
        return fs::canonicalize("/dev/shm")
            .ok()
            .map(|path| path.join(format!("bpx-rag-diagnostics-{}", current_uid())));
    }
    is_tmpfs(runtime_path).then(|| runtime_path.to_path_buf())
}

fn is_tmpfs(path: &Path) -> bool {
    let Some(path) = canonical_with_missing(path) else {
        return false;
    };
    fs::read_to_string("/proc/mounts")
        .map(|mounts| {
            mounts
                .lines()
                .filter_map(|line| {
                    let fields = line.split_whitespace().collect::<Vec<_>>();
                    (fields.len() >= 3)
                        .then(|| decode_mount(fields[1]).map(|mount| (mount, fields[2])))
                        .flatten()
                        .filter(|(mount, _)| path.starts_with(mount))
                })
                .max_by_key(|(mount, _)| mount.components().count())
                .is_some_and(|(_, fs_type)| fs_type == "tmpfs")
        })
        .unwrap_or(false)
}

fn canonical_with_missing(path: &Path) -> Option<PathBuf> {
    let mut ancestor = path;
    let mut suffix = Vec::new();
    while !ancestor.exists() {
        suffix.push(ancestor.file_name()?.to_os_string());
        ancestor = ancestor.parent()?;
    }
    let mut resolved = fs::canonicalize(ancestor).ok()?;
    for component in suffix.into_iter().rev() {
        resolved.push(component);
    }
    Some(resolved)
}

fn decode_mount(path: &str) -> Option<PathBuf> {
    Some(PathBuf::from(
        path.replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\134", "\\"),
    ))
}

fn current_uid() -> u32 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("Uid:")?.split_whitespace().next())
                .and_then(|uid| uid.parse().ok())
        })
        .unwrap_or_default()
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_dir()
        || metadata.uid() != current_uid()
        || metadata.permissions().mode() & 0o777 != 0o700
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "diagnostics directory is not an owner-only directory",
        ));
    }
    Ok(())
}

fn prune_snapshots(directory: &Path) -> std::io::Result<()> {
    let mut files = fs::read_dir(directory)?
        .flatten()
        .filter_map(|entry| {
            let metadata = fs::symlink_metadata(entry.path()).ok()?;
            (is_report_name(&entry.file_name())
                && metadata.file_type().is_file()
                && metadata.uid() == current_uid())
            .then(|| (metadata.modified().ok(), entry.path()))
        })
        .collect::<Vec<_>>();
    if files.len() < MAX_SNAPSHOTS {
        return Ok(());
    }
    files.sort_by_key(|(modified, _)| *modified);
    let remove = files.len() - (MAX_SNAPSHOTS - 1);
    for (_, path) in files.into_iter().take(remove) {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn is_report_name(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name.starts_with("worker-") && name.ends_with(".log")
}

#[cfg(test)]
mod tests;
