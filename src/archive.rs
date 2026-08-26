//! Opened `.mgfl` archive helpers.

use std::path::{Path, PathBuf};

use mega_file::{FileMeta, ListItem, MegaFile, FileBackend, WriteFile};

pub type Archive = MegaFile<FileBackend>;

pub struct OpenedArchive {
    pub path: PathBuf,
    pub mega: Archive,
}

impl OpenedArchive {
    pub fn open(path: impl AsRef<Path>) -> mega_file::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let mega = MegaFile::open(&path)?;
        Ok(Self { path, mega })
    }

    /// Create a fresh empty archive on disk (truncates if the path already exists).
    pub fn create(path: impl AsRef<Path>) -> mega_file::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let mega = MegaFile::create(&path)?;
        Ok(Self { path, mega })
    }

    pub fn list_dir(&self, dir: &str) -> mega_file::Result<Vec<ListItem>> {
        self.mega.list(dir)
    }

    pub fn meta(&self, path: &str) -> mega_file::Result<FileMeta> {
        self.mega.meta(path)
    }

    pub fn read_all(&self, path: &str) -> mega_file::Result<Vec<u8>> {
        self.mega.read_all(path)
    }

    pub fn file_count(&self) -> usize {
        self.mega.list_all().map(|v| v.len()).unwrap_or(0)
    }

    pub fn write_file(&self, file: WriteFile) -> mega_file::Result<()> {
        self.mega.write_file(file)
    }

    pub fn delete(&self, path: &str) -> mega_file::Result<()> {
        self.mega.delete(path)
    }

    /// Copy entry to a new key, then remove the old one.
    pub fn rename(&self, from: &str, to: &str) -> mega_file::Result<()> {
        if from == to {
            return Ok(());
        }
        mega_file::validate_path(to)?;
        if self.mega.meta(to).is_ok() {
            return Err(mega_file::Error::InvalidPath(format!(
                "already exists: {to}"
            )));
        }
        let meta = self.mega.meta(from)?;
        let data = self.mega.read_all(from)?;
        self.mega.write_file(WriteFile {
            path: to.to_string(),
            kind: meta.kind,
            data,
            created_at: Some(meta.created_at),
            updated_at: None,
            flags: meta.flags,
            overwrite: false,
        })?;
        self.mega.delete(from)?;
        Ok(())
    }

    /// Rewrite the same path with a new `kind` (data unchanged).
    pub fn set_kind(&self, path: &str, kind: &str) -> mega_file::Result<()> {
        let meta = self.mega.meta(path)?;
        if meta.kind == kind {
            return Ok(());
        }
        let data = self.mega.read_all(path)?;
        self.mega.write_file(WriteFile {
            path: path.to_string(),
            kind: kind.to_string(),
            data,
            created_at: Some(meta.created_at),
            updated_at: None,
            flags: meta.flags,
            overwrite: true,
        })
    }
}

/// Join virtual archive dir + child segment → absolute path.
pub fn join_dir(dir: &str, name: &str) -> String {
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() || dir == "/" {
        format!("/{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// Display name for a full archive path.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(path)
}

pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

/// `created_at` is millis since Unix epoch (mega_file convention in demo).
pub fn format_time(ms: u64) -> String {
    if ms == 0 {
        return "—".into();
    }
    // Prefer secs if value looks like seconds (pre-2001 ms would be huge if mis-tagged).
    let secs = if ms > 10_000_000_000 {
        ms / 1000
    } else {
        ms
    };
    let Ok(dt) = time_fmt(secs) else {
        return format!("{ms}");
    };
    dt
}

fn time_fmt(secs: u64) -> Result<String, ()> {
    use std::time::{Duration, UNIX_EPOCH};
    let t = UNIX_EPOCH + Duration::from_secs(secs);
    // Local-ish via system: format with chrono-less UTC approximation.
    let Ok(elapsed) = t.duration_since(UNIX_EPOCH) else {
        return Err(());
    };
    let total = elapsed.as_secs();
    let s = total % 60;
    let m = (total / 60) % 60;
    let h = (total / 3600) % 24;
    let days = total / 86400;
    // Civil date from days since epoch (1970-01-01).
    let (y, mo, d) = days_to_ymd(days as i64);
    Ok(format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02}"))
}

fn days_to_ymd(mut days: i64) -> (i32, u32, u32) {
    // Algorithm from civil_from_days (Howard Hinnant), days since 1970-01-01.
    days += 719468;
    let era = if days >= 0 {
        days
    } else {
        days - 146096
    } / 146097;
    let doe = (days - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64 + era * 400) as i32;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}
