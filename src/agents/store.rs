use std::{
    fs,
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub service: String,
    pub mode: String,
    pub status: String,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub result: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub job: Job,
    pub task: String,
    pub workspace: PathBuf,
    pub worker_pid: Option<u32>,
    pub worker_started: Option<u64>,
    pub process_pid: Option<u32>,
    pub process_started: Option<u64>,
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open() -> Result<Self> {
        let root = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"))
                    .join(".local/state")
            })
            .join("agents")
            .join("jobs");
        fs::create_dir_all(&root).with_context(|| format!("create {}", root.display()))?;
        private_dir(&root)?;
        Ok(Self { root })
    }

    pub fn lock(&self) -> Result<File> {
        let file = private_file(&self.root.join("jobs.lock"))?;
        file.lock().context("lock agent job store")?;
        Ok(file)
    }

    pub fn list(&self) -> Result<Vec<Record>> {
        let mut rows = Vec::new();
        for entry in fs::read_dir(&self.root).context("list agent jobs")? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                rows.push(self.load_path(&path)?);
            }
        }
        rows.sort_by(|left, right| right.job.created_at.cmp(&left.job.created_at));
        Ok(rows)
    }

    pub fn load(&self, id: &str) -> Result<Record> {
        validate_id(id)?;
        self.load_path(&self.root.join(format!("{id}.json")))
    }

    pub fn save(&self, record: &Record) -> Result<()> {
        validate_id(&record.job.id)?;
        let path = self.root.join(format!("{}.json", record.job.id));
        let text = serde_json::to_vec(record)?;
        let tmp = self
            .root
            .join(format!("{}.{}.tmp", record.job.id, std::process::id()));
        let mut file = private_file(&tmp)?;
        if let Err(error) = file.write_all(&text).and_then(|()| file.sync_all()) {
            let _ = fs::remove_file(&tmp);
            return Err(error).with_context(|| format!("write {}", tmp.display()));
        }
        if let Err(error) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(error).with_context(|| format!("replace {}", path.display()));
        }
        Ok(())
    }

    fn load_path(&self, path: &Path) -> Result<Record> {
        let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
    }
}

pub fn stamp() -> String {
    Utc::now().to_rfc3339()
}

pub fn expired(created_at: &str, timeout_secs: u64) -> bool {
    DateTime::parse_from_rfc3339(created_at)
        .ok()
        .is_some_and(|at| Utc::now().signed_duration_since(at).num_seconds() >= timeout_secs as i64)
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        anyhow::bail!("invalid agent job ID");
    }
    Ok(())
}

fn private_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options
        .create(true)
        .read(true)
        .write(true)
        .truncate(path.extension().is_some_and(|ext| ext == "tmp"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .with_context(|| format!("open {}", path.display()))
}

fn private_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("protect {}", path.display()))?;
    }
    Ok(())
}
