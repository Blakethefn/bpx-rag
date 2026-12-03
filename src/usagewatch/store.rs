use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;

use crate::usagewatch::board::{self, Board};
use crate::usagewatch::paths;

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open() -> Result<Self> {
        Self::at(paths::state_dir())
    }

    pub fn at(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)
            .with_context(|| format!("failed to create {}", root.display()))?;
        Ok(Self { root })
    }

    pub fn load(&self) -> Result<Board> {
        let path = self.board_path();
        if !path.is_file() {
            return Ok(board::empty(Utc::now()));
        }
        let text = fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        let board = serde_json::from_str(&text)
            .with_context(|| format!("failed to parse {}", path.display()))?;
        Ok(board::normalize(board))
    }

    pub fn save(&self, board: &Board) -> Result<()> {
        let path = self.board_path();
        let text = serde_json::to_string(board)?;
        write_private(&path, text.as_bytes())
    }

    /// Takes the exclusive `board.lock`, blocking until other writers release it.
    /// Hold the returned guard across the whole load -> modify -> save sequence.
    pub fn lock(&self) -> Result<BoardLock<'_>> {
        let path = self.lock_path();
        let mut options = OpenOptions::new();
        options.create(true).read(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        file.lock()
            .with_context(|| format!("failed to lock {}", path.display()))?;
        Ok(BoardLock { store: self, _file: file })
    }

    pub fn handoff(&self) -> PathBuf {
        self.root.join("handoff.md")
    }

    pub fn run_lock(&self) -> PathBuf {
        self.root.join("run.lock")
    }

    pub fn move_locks(&self) -> PathBuf {
        self.root.join("move.lock")
    }

    fn board_path(&self) -> PathBuf {
        self.root.join("board.json")
    }

    fn lock_path(&self) -> PathBuf {
        self.root.join("board.lock")
    }
}

/// Holds `board.lock` for its lifetime; the lock is released on drop.
pub struct BoardLock<'a> {
    store: &'a Store,
    _file: File,
}

impl BoardLock<'_> {
    pub fn load(&self) -> Result<Board> {
        self.store.load()
    }

    pub fn save(&self, board: &Board) -> Result<()> {
        self.store.save(board)
    }
}

/// Writes through a pid-named temp file, then renames it over `path`, so a crash
/// or a concurrent reader never sees a truncated file. The file is owner-only.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&tmp)
        .with_context(|| format!("failed to create {}", tmp.display()))?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("failed to write {}", tmp.display()));
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("failed to replace {}", path.display()));
    }
    Ok(())
}
