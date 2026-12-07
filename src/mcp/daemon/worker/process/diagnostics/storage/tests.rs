use super::{create_private_dir, is_report_name, prune_snapshots, MAX_SNAPSHOTS};
use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn private_diagnostics_directory_rejects_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
    let link = temp.path().join("diagnostics");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_eq!(
        create_private_dir(&link).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

#[test]
fn snapshot_retention_is_bounded_and_ignores_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("diagnostics");
    create_private_dir(&directory).unwrap();
    for index in 0..MAX_SNAPSHOTS + 2 {
        fs::write(
            directory.join(format!("worker-{index}-1-0.log")),
            "snapshot",
        )
        .unwrap();
    }
    let unrelated = directory.join("keep.log");
    fs::write(&unrelated, "keep").unwrap();
    let outside = temp.path().join("outside.log");
    fs::write(&outside, "keep").unwrap();
    std::os::unix::fs::symlink(&outside, directory.join("worker-link.log")).unwrap();
    prune_snapshots(&directory).unwrap();
    let reports = fs::read_dir(&directory)
        .unwrap()
        .flatten()
        .filter(|entry| {
            fs::symlink_metadata(entry.path())
                .unwrap()
                .file_type()
                .is_file()
                && is_report_name(&entry.file_name())
        })
        .count();
    assert_eq!(reports, MAX_SNAPSHOTS - 1);
    assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
    assert_eq!(fs::read_to_string(outside).unwrap(), "keep");
}
