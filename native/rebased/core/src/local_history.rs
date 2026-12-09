//! Tier 1 local history: a content store, a snapshot timeline and file undo.
//!
//! The store keeps one directory per repository. The index is an append-only
//! TSV file. File bytes live in `blobs/` under a content ID. The ID is an
//! FNV-1a hash plus the byte length; a hash match is verified against the
//! stored bytes, so a collision cannot corrupt the history.
//!
//! This module is not compatible with the IntelliJ Local VCS storage.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One captured point in time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySnapshot {
    /// Monotonic snapshot ID.
    pub id: u64,
    /// Milliseconds since the Unix epoch.
    pub timestamp_ms: u64,
    /// Short label, for example `manual` or `pre-commit`.
    pub label: String,
    /// Number of paths in the snapshot.
    pub files: usize,
}

/// One revision of one path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRevision {
    /// Snapshot that holds this revision.
    pub snapshot: u64,
    /// Milliseconds since the Unix epoch.
    pub timestamp_ms: u64,
    /// Snapshot label.
    pub label: String,
    /// Path relative to the work tree root.
    pub path: String,
    /// Blob ID, or `None` when the path was absent.
    pub blob: Option<String>,
    /// Content size in bytes.
    pub size: u64,
}

/// Local history store for one repository.
#[derive(Debug, Clone)]
pub struct LocalHistory {
    dir: PathBuf,
    snapshots: Vec<HistorySnapshot>,
    revisions: Vec<FileRevision>,
    next_id: u64,
}

impl LocalHistory {
    /// Open or create the store in `dir`.
    pub fn open(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir.join("blobs")).map_err(|error| format!("create {}: {error}", dir.display()))?;
        let mut history = Self {
            dir: dir.to_path_buf(),
            snapshots: Vec::new(),
            revisions: Vec::new(),
            next_id: 1,
        };
        history.load_index()?;
        Ok(history)
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join("index.tsv")
    }

    fn load_index(&mut self) -> Result<(), String> {
        let text = match fs::read_to_string(self.index_path()) {
            Ok(text) => text,
            Err(_) => return Ok(()),
        };
        for line in text.lines() {
            let mut parts = line.split('\t');
            match parts.next() {
                Some("S") => {
                    let (Some(id), Some(timestamp), Some(label), Some(files)) = (parts.next(), parts.next(), parts.next(), parts.next())
                    else {
                        continue;
                    };
                    let (Ok(id), Ok(timestamp), Ok(files)) = (id.parse(), timestamp.parse(), files.parse()) else {
                        continue;
                    };
                    self.snapshots.push(HistorySnapshot {
                        id,
                        timestamp_ms: timestamp,
                        label: unescape(label),
                        files,
                    });
                    self.next_id = self.next_id.max(id + 1);
                }
                Some("F") => {
                    let (Some(snapshot), Some(blob), Some(size), Some(path)) = (parts.next(), parts.next(), parts.next(), parts.next())
                    else {
                        continue;
                    };
                    let Ok(snapshot) = snapshot.parse() else {
                        continue;
                    };
                    let Ok(size) = size.parse() else {
                        continue;
                    };
                    let timestamp = self
                        .snapshots
                        .iter()
                        .find(|entry| entry.id == snapshot)
                        .map(|entry| entry.timestamp_ms)
                        .unwrap_or(0);
                    let label = self
                        .snapshots
                        .iter()
                        .find(|entry| entry.id == snapshot)
                        .map(|entry| entry.label.clone())
                        .unwrap_or_default();
                    self.revisions.push(FileRevision {
                        snapshot,
                        timestamp_ms: timestamp,
                        label,
                        path: unescape(path),
                        blob: Some(blob.to_string()),
                        size,
                    });
                }
                Some("D") => {
                    let (Some(snapshot), Some(path)) = (parts.next(), parts.next()) else {
                        continue;
                    };
                    let Ok(snapshot) = snapshot.parse() else {
                        continue;
                    };
                    let (timestamp, label) = self
                        .snapshots
                        .iter()
                        .find(|entry| entry.id == snapshot)
                        .map(|entry| (entry.timestamp_ms, entry.label.clone()))
                        .unwrap_or((0, String::new()));
                    self.revisions.push(FileRevision {
                        snapshot,
                        timestamp_ms: timestamp,
                        label,
                        path: unescape(path),
                        blob: None,
                        size: 0,
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// All snapshots in capture order.
    pub fn snapshots(&self) -> &[HistorySnapshot] {
        &self.snapshots
    }

    /// Revisions of one path, newest first.
    pub fn file_revisions(&self, path: &str) -> Vec<FileRevision> {
        let mut revisions: Vec<FileRevision> = self.revisions.iter().filter(|revision| revision.path == path).cloned().collect();
        revisions.sort_by(|left, right| right.snapshot.cmp(&left.snapshot));
        revisions
    }

    /// Read the content of one blob.
    pub fn read_content(&self, blob: &str) -> Result<Vec<u8>, String> {
        fs::read(self.dir.join("blobs").join(blob)).map_err(|error| format!("read blob {blob}: {error}"))
    }

    /// Capture `paths` into a new snapshot.
    ///
    /// A missing path records a deletion. An empty path list records an empty
    /// snapshot.
    pub fn snapshot_paths(&mut self, repo: &Path, paths: &[String], label: &str) -> Result<HistorySnapshot, String> {
        let id = self.next_id;
        self.next_id += 1;
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        let label = label.trim();
        let mut unique: Vec<String> = Vec::new();
        for path in paths {
            let path = path.trim();
            if !path.is_empty() && !unique.iter().any(|seen| seen == path) {
                unique.push(path.to_string());
            }
        }

        enum Captured {
            File(String, u64),
            Missing,
        }
        let mut captured: Vec<(String, Captured)> = Vec::new();
        for path in &unique {
            match fs::read(repo.join(path)) {
                Ok(bytes) => {
                    let blob = self.store_blob(&bytes)?;
                    captured.push((path.clone(), Captured::File(blob, bytes.len() as u64)));
                }
                Err(_) => captured.push((path.clone(), Captured::Missing)),
            }
        }

        let mut lines = String::new();
        lines.push_str(&format!("S\t{id}\t{timestamp_ms}\t{}\t{}\n", escape(label), unique.len()));
        for (path, entry) in &captured {
            match entry {
                Captured::File(blob, size) => lines.push_str(&format!("F\t{id}\t{blob}\t{size}\t{}\n", escape(path))),
                Captured::Missing => lines.push_str(&format!("D\t{id}\t{}\n", escape(path))),
            }
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.index_path())
            .map_err(|error| format!("open index: {error}"))?;
        file.write_all(lines.as_bytes()).map_err(|error| format!("append index: {error}"))?;

        let snapshot = HistorySnapshot {
            id,
            timestamp_ms,
            label: label.to_string(),
            files: unique.len(),
        };
        for (path, entry) in captured {
            let (blob, size) = match entry {
                Captured::File(blob, size) => (Some(blob), size),
                Captured::Missing => (None, 0),
            };
            self.revisions.push(FileRevision {
                snapshot: id,
                timestamp_ms,
                label: label.to_string(),
                path,
                blob,
                size,
            });
        }
        self.snapshots.push(snapshot.clone());
        Ok(snapshot)
    }

    /// Write one blob and return its content ID.
    fn store_blob(&self, bytes: &[u8]) -> Result<String, String> {
        let base = content_id(bytes);
        let mut id = base.clone();
        let mut counter = 0u32;
        loop {
            let path = self.dir.join("blobs").join(&id);
            match fs::read(&path) {
                Ok(existing) if existing == bytes => return Ok(id),
                Ok(_) => {
                    counter += 1;
                    id = format!("{base}-{counter}");
                }
                Err(_) => {
                    fs::write(&path, bytes).map_err(|error| format!("write blob {id}: {error}"))?;
                    return Ok(id);
                }
            }
        }
    }

    /// Restore one path from a blob.
    pub fn revert_file(&self, repo: &Path, path: &str, blob: &str) -> Result<(), String> {
        if path.split(['/', '\\']).any(|part| part == "..") {
            return Err("revert path must stay inside the repository".to_string());
        }
        let bytes = self.read_content(blob)?;
        let full = repo.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        fs::write(&full, bytes).map_err(|error| format!("write {}: {error}", full.display()))
    }
}

fn content_id(bytes: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}-{:x}", bytes.len())
}

fn escape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => result.push_str("\\\\"),
            '\t' => result.push_str("\\t"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            _ => result.push(character),
        }
    }
    result
}

fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }
        match chars.next() {
            Some('\\') => result.push('\\'),
            Some('t') => result.push('\t'),
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some(other) => result.push(other),
            None => result.push('\\'),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("rebased_lh_{label}_{}_{count}_{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn snapshot_and_revert_round_trip() {
        let repo = temp_dir("repo");
        let store = temp_dir("store");
        fs::write(repo.join("a.txt"), "one\n").unwrap();

        let mut history = LocalHistory::open(&store).unwrap();
        history.snapshot_paths(&repo, &["a.txt".to_string()], "first").unwrap();
        fs::write(repo.join("a.txt"), "two\n").unwrap();
        history.snapshot_paths(&repo, &["a.txt".to_string()], "second").unwrap();

        let revisions = history.file_revisions("a.txt");
        assert_eq!(revisions.len(), 2);
        assert_eq!(revisions[0].label, "second");
        assert_eq!(history.read_content(revisions[0].blob.as_deref().unwrap()).unwrap(), b"two\n");
        history.revert_file(&repo, "a.txt", revisions[1].blob.as_deref().unwrap()).unwrap();
        assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "one\n");
        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&store);
    }

    #[test]
    fn identical_content_shares_one_blob() {
        let repo = temp_dir("repo");
        let store = temp_dir("store");
        fs::write(repo.join("a.txt"), "same\n").unwrap();
        fs::write(repo.join("b.txt"), "same\n").unwrap();
        let mut history = LocalHistory::open(&store).unwrap();
        history
            .snapshot_paths(&repo, &["a.txt".to_string(), "b.txt".to_string()], "same")
            .unwrap();
        let first = history.file_revisions("a.txt")[0].blob.clone().unwrap();
        let second = history.file_revisions("b.txt")[0].blob.clone().unwrap();
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&store);
    }

    #[test]
    fn deletion_is_recorded_and_reopen_sees_history() {
        let repo = temp_dir("repo");
        let store = temp_dir("store");
        fs::write(repo.join("a.txt"), "one\n").unwrap();
        {
            let mut history = LocalHistory::open(&store).unwrap();
            history.snapshot_paths(&repo, &["a.txt".to_string()], "present").unwrap();
            fs::remove_file(repo.join("a.txt")).unwrap();
            history.snapshot_paths(&repo, &["a.txt".to_string()], "gone").unwrap();
        }
        let history = LocalHistory::open(&store).unwrap();
        assert_eq!(history.snapshots().len(), 2);
        let revisions = history.file_revisions("a.txt");
        assert_eq!(revisions.len(), 2);
        assert!(revisions[0].blob.is_none());
        assert!(revisions[1].blob.is_some());
        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&store);
    }

    #[test]
    fn labels_with_tabs_round_trip() {
        let repo = temp_dir("repo");
        let store = temp_dir("store");
        fs::write(repo.join("a.txt"), "one\n").unwrap();
        let mut history = LocalHistory::open(&store).unwrap();
        history.snapshot_paths(&repo, &["a.txt".to_string()], "tab\there").unwrap();
        let reopened = LocalHistory::open(&store).unwrap();
        assert_eq!(reopened.snapshots()[0].label, "tab\there");
        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&store);
    }
}
