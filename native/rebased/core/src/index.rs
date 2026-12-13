//! Read-only parser for the Git index file.
//!
//! The parser reads the `DIRC` header, the entries, and the extension
//! signatures. It does not verify the trailing object ID. The caller gives the
//! object ID length, so the parser works for SHA-1 and SHA-256 repositories.
//!
//! The index version 2, 3, and 4 layouts are supported. The module uses the
//! standard library only.

use std::path::Path;

/// One index entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    /// Path relative to the work tree root.
    pub path: String,
    /// File mode bits, for example `100644` or `040000` for a sparse directory.
    pub mode: u32,
    /// Size of the work tree file when Git wrote the entry.
    pub size: u32,
    /// Modification time in whole seconds.
    pub mtime_seconds: u32,
    /// Change time in whole seconds.
    pub ctime_seconds: u32,
    /// Merge stage, zero for a normal entry.
    pub stage: u8,
}

/// One index extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexExtension {
    /// Four-byte signature, for example `TREE`, `UNTR`, or `sdir`.
    pub signature: String,
    /// Payload size in bytes.
    pub size: usize,
}

/// The parsed content of one index file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexFile {
    /// Index version from the header.
    pub version: u32,
    /// Entries in index order.
    pub entries: Vec<IndexEntry>,
    /// Extensions in file order.
    pub extensions: Vec<IndexExtension>,
    /// Modification time of the index file in whole seconds.
    pub mtime_seconds: u32,
}

impl IndexFile {
    /// Read and parse the index file at `path`.
    ///
    /// `object_id_len` is 20 for SHA-1 and 32 for SHA-256.
    pub fn read(path: &Path, object_id_len: usize) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let metadata = std::fs::metadata(path).map_err(|error| format!("cannot stat {}: {error}", path.display()))?;
        let mtime_seconds = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_secs().min(u32::MAX as u64) as u32);
        Self::parse(&bytes, object_id_len, mtime_seconds)
    }

    /// Parse the raw bytes of an index file.
    pub fn parse(bytes: &[u8], object_id_len: usize, mtime_seconds: u32) -> Result<Self, String> {
        if bytes.len() < 12 || &bytes[..4] != b"DIRC" {
            return Err("index has no DIRC header".to_string());
        }
        if !matches!(object_id_len, 20 | 32) {
            return Err(format!("unsupported object ID length: {object_id_len}"));
        }
        let version = read_u32(bytes, 4)?;
        if !matches!(version, 2 | 3 | 4) {
            return Err(format!("unsupported index version: {version}"));
        }
        let count = read_u32(bytes, 8)? as usize;
        let mut offset = 12;
        let mut entries = Vec::with_capacity(count);
        let mut previous_path = String::new();

        for _ in 0..count {
            let start = offset;
            let ctime_seconds = read_u32(bytes, offset)?;
            let _ctime_nsec = read_u32(bytes, offset + 4)?;
            let mtime_seconds = read_u32(bytes, offset + 8)?;
            let _mtime_nsec = read_u32(bytes, offset + 12)?;
            let _dev = read_u32(bytes, offset + 16)?;
            let _ino = read_u32(bytes, offset + 20)?;
            let mode = read_u32(bytes, offset + 24)?;
            let _uid = read_u32(bytes, offset + 28)?;
            let _gid = read_u32(bytes, offset + 32)?;
            let size = read_u32(bytes, offset + 36)?;
            offset += 40;
            offset = offset
                .checked_add(object_id_len)
                .ok_or_else(|| "index entry offset overflow".to_string())?;
            if offset > bytes.len() {
                return Err("index entry is truncated".to_string());
            }
            let flags = read_u16(bytes, offset)?;
            offset += 2;
            if flags & 0x4000 != 0 {
                if version < 3 {
                    return Err("extended flags need index version 3".to_string());
                }
                offset += 2;
            }
            let stage = ((flags >> 12) & 0x3) as u8;

            let path = if version == 4 {
                let (strip, next) = read_offset_varint(bytes, offset)?;
                offset = next;
                if strip > previous_path.len() {
                    return Err("index version 4 prefix is longer than the previous path".to_string());
                }
                let end = bytes[offset..]
                    .iter()
                    .position(|byte| *byte == 0)
                    .map(|index| offset + index)
                    .ok_or_else(|| "index version 4 path has no terminator".to_string())?;
                let suffix = std::str::from_utf8(&bytes[offset..end]).map_err(|_| "index path is not valid UTF-8".to_string())?;
                offset = end + 1;
                let mut path = previous_path.clone();
                path.truncate(path.len() - strip);
                path.push_str(suffix);
                path
            } else {
                let end = bytes[offset..]
                    .iter()
                    .position(|byte| *byte == 0)
                    .map(|index| offset + index)
                    .ok_or_else(|| "index path has no terminator".to_string())?;
                let path = std::str::from_utf8(&bytes[offset..end])
                    .map_err(|_| "index path is not valid UTF-8".to_string())?
                    .to_string();
                offset = end + 1;
                while (offset - start) % 8 != 0 {
                    offset += 1;
                }
                path
            };
            previous_path = path.clone();
            if offset > bytes.len() {
                return Err("index entry padding is truncated".to_string());
            }
            entries.push(IndexEntry {
                path,
                mode,
                size,
                mtime_seconds,
                ctime_seconds,
                stage,
            });
        }

        let mut extensions = Vec::new();
        while bytes.len().saturating_sub(offset) > object_id_len {
            if bytes.len() - offset < 8 {
                return Err("index extension header is truncated".to_string());
            }
            let signature = std::str::from_utf8(&bytes[offset..offset + 4])
                .map_err(|_| "index extension signature is not ASCII".to_string())?
                .to_string();
            let size = read_u32(bytes, offset + 4)? as usize;
            offset += 8;
            if bytes.len().saturating_sub(offset) < size {
                return Err(format!("index extension {signature} is truncated"));
            }
            extensions.push(IndexExtension { signature, size });
            offset += size;
        }

        Ok(Self {
            version,
            entries,
            extensions,
            mtime_seconds,
        })
    }

    /// True when the index has the named extension.
    pub fn has_extension(&self, signature: &str) -> bool {
        self.extensions.iter().any(|extension| extension.signature == signature)
    }

    /// True when the index has the `sdir` extension, which marks a sparse index.
    pub fn is_sparse(&self) -> bool {
        self.has_extension("sdir")
    }

    /// Number of entries whose modification time is in the same second as the
    /// index file. Git must verify the content of these entries because a
    /// same-second edit could hide a change. This is the racy-index condition.
    pub fn racy_entries(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.mtime_seconds == self.mtime_seconds)
            .count()
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice = bytes.get(offset..offset + 2).ok_or_else(|| "index is truncated".to_string())?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes.get(offset..offset + 4).ok_or_else(|| "index is truncated".to_string())?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Read the offset encoding that index version 4 uses for the strip count.
fn read_offset_varint(bytes: &[u8], mut offset: usize) -> Result<(usize, usize), String> {
    let first = *bytes.get(offset).ok_or_else(|| "index version 4 varint is truncated".to_string())?;
    offset += 1;
    let mut value = (first & 0x7f) as usize;
    let mut current = first;
    while current & 0x80 != 0 {
        current = *bytes.get(offset).ok_or_else(|| "index version 4 varint is truncated".to_string())?;
        offset += 1;
        value = (value + 1) * 128 + (current & 0x7f) as usize;
    }
    Ok((value, offset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempRepo {
        path: PathBuf,
    }

    impl TempRepo {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock is after the epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased_core_index_{label}_{}_{count}_{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temporary repository directory");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn raw_git(repo: &Path, args: &[&str]) -> String {
        let output = Command::new("git").arg("-C").arg(repo).args(args).output().expect("run git");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_and_commit(repo: &Path, paths: &[&str]) {
        raw_git(repo, &["init", "-q"]);
        raw_git(repo, &["config", "user.name", "Maintainer"]);
        raw_git(repo, &["config", "user.email", "maintainer@example.invalid"]);
        for path in paths {
            let full = repo.join(path);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).expect("create the path parent");
            }
            std::fs::write(full, format!("{path}\n")).expect("write the fixture path");
        }
        raw_git(repo, &["add", "-A"]);
        raw_git(repo, &["commit", "-q", "-m", "fixture"]);
    }

    fn index_path(repo: &Path) -> PathBuf {
        let path = raw_git(repo, &["rev-parse", "--git-path", "index"]);
        let path = PathBuf::from(path);
        if path.is_absolute() {
            path
        } else {
            repo.join(path)
        }
    }

    #[test]
    fn entries_match_ls_files_and_tree_extension_is_present() {
        let Ok(_) = Command::new("git").arg("--version").output() else {
            return;
        };
        let repo = TempRepo::new("entries");
        init_and_commit(repo.path(), &["a.txt", "dir/b.txt"]);

        let index = IndexFile::read(&index_path(repo.path()), 20).unwrap();
        assert!(matches!(index.version, 2 | 3));
        let paths: Vec<&str> = index.entries.iter().map(|entry| entry.path.as_str()).collect();
        assert_eq!(paths, vec!["a.txt", "dir/b.txt"]);
        assert_eq!(paths.join("\n"), raw_git(repo.path(), &["ls-files"]));
        assert!(
            index.has_extension("TREE"),
            "a committed index has a TREE extension: {:?}",
            index.extensions
        );
    }

    #[test]
    fn sparse_index_has_sdir_extension() {
        let Ok(_) = Command::new("git").arg("--version").output() else {
            return;
        };
        let repo = TempRepo::new("sparse");
        init_and_commit(repo.path(), &["keep/a.txt", "outside/b.txt"]);
        let init = Command::new("git")
            .arg("-C")
            .arg(repo.path())
            .args(["sparse-checkout", "init", "--cone", "--sparse-index"])
            .output()
            .expect("run git sparse-checkout init");
        if !init.status.success() {
            return;
        }
        let set = Command::new("git")
            .arg("-C")
            .arg(repo.path())
            .args(["sparse-checkout", "set", "keep"])
            .output()
            .expect("run git sparse-checkout set");
        if !set.status.success() {
            return;
        }

        let index = IndexFile::read(&index_path(repo.path()), 20).unwrap();
        assert!(index.is_sparse(), "sparse index has the sdir extension: {:?}", index.extensions);
        let listed = raw_git(repo.path(), &["ls-files", "--sparse"]);
        assert!(
            listed.lines().any(|line| line.ends_with('/')),
            "raw sparse listing lost the directory entry: {listed}"
        );
    }

    #[test]
    fn untracked_cache_extension_appears_when_git_writes_it() {
        let Ok(_) = Command::new("git").arg("--version").output() else {
            return;
        };
        let repo = TempRepo::new("untracked");
        init_and_commit(repo.path(), &["a.txt"]);
        raw_git(repo.path(), &["config", "core.untrackedCache", "true"]);
        raw_git(repo.path(), &["update-index", "--untracked-cache"]);
        std::fs::write(repo.path().join("untracked.txt"), "untracked\n").expect("write the untracked file");
        raw_git(repo.path(), &["status", "--porcelain"]);

        let index = IndexFile::read(&index_path(repo.path()), 20).unwrap();
        assert!(
            index.has_extension("UNTR"),
            "untracked cache has the UNTR extension: {:?}",
            index.extensions
        );
    }

    #[test]
    fn sha256_index_uses_32_byte_object_ids() {
        let Ok(_) = Command::new("git").arg("--version").output() else {
            return;
        };
        let repo = TempRepo::new("sha256");
        raw_git(repo.path(), &["init", "-q", "--object-format=sha256"]);
        raw_git(repo.path(), &["config", "user.name", "Maintainer"]);
        raw_git(repo.path(), &["config", "user.email", "maintainer@example.invalid"]);
        std::fs::write(repo.path().join("a.txt"), "a\n").expect("write a.txt");
        raw_git(repo.path(), &["add", "-A"]);
        raw_git(repo.path(), &["commit", "-q", "-m", "sha256"]);
        assert_eq!(raw_git(repo.path(), &["rev-parse", "--show-object-format"]), "sha256");

        let wrong = IndexFile::read(&index_path(repo.path()), 20);
        assert!(wrong.is_err(), "a 20-byte object ID length must fail on a SHA-256 index");
        let index = IndexFile::read(&index_path(repo.path()), 32).unwrap();
        assert_eq!(index.entries.len(), 1);
        assert_eq!(index.entries[0].path, "a.txt");
    }
}
