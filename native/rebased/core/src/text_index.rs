//! A persistent text index for the work tree.
//!
//! The index holds one record per tracked file: the path and the file text,
//! both escaped on one line. The build streams `git ls-files -z`, so memory
//! does not grow with the number of files. A search streams the index and
//! keeps only the matching page.
//!
//! The index skips a binary file and a file over one mebibyte. It is not the
//! IntelliJ index format.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::cancel::CancelToken;
use crate::escaped::{escape, unescape};

/// Header of the index file. A reader rejects any other version.
const HEADER: &str = "# rebased-text-index 1";
/// Largest indexed file.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Bytes inspected for a NUL byte.
const BINARY_PROBE_BYTES: usize = 8192;

/// Result of one index build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextIndexStats {
    /// Files in the index.
    pub files: usize,
    /// Tracked files that were skipped.
    pub skipped: usize,
    /// Total indexed bytes.
    pub bytes: u64,
}

/// One text match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextHit {
    /// Path relative to the work tree root.
    pub path: String,
    /// One-based line number.
    pub line: usize,
    /// Matching line content.
    pub text: String,
}

/// Files and text lines that match one query.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexSearch {
    /// Paths whose name matches.
    pub files: Vec<String>,
    /// Text lines that match.
    pub text: Vec<TextHit>,
}

/// Build or rebuild the index for `repo`.
///
/// The build writes a temporary file and renames it on success, so a failed
/// build does not replace a good index.
pub fn build_text_index(repo: &Path, index_path: &Path, cancel: Option<&CancelToken>) -> Result<TextIndexStats, String> {
    if let Some(parent) = index_path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["ls-files", "-z"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("start git ls-files: {error}"))?;
    let stdout = child.stdout.take().ok_or("cannot read git ls-files output")?;
    let mut reader = BufReader::new(stdout);

    let temporary = index_path.with_extension("tmp");
    let mut writer = BufWriter::new(File::create(&temporary).map_err(|error| format!("create {}: {error}", temporary.display()))?);
    writer
        .write_all(format!("{HEADER}\n").as_bytes())
        .map_err(|error| format!("write index: {error}"))?;

    let mut stats = TextIndexStats::default();
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let read = reader
            .read_until(0, &mut buffer)
            .map_err(|error| format!("read ls-files: {error}"))?;
        if read == 0 {
            break;
        }
        if cancel.is_some_and(CancelToken::is_cancelled) {
            let _ = fs::remove_file(&temporary);
            return Err("the index build was cancelled".to_string());
        }
        if buffer.last() == Some(&0) {
            buffer.pop();
        }
        let path = String::from_utf8_lossy(&buffer).to_string();
        if path.is_empty() {
            continue;
        }
        match fs::metadata(repo.join(&path)) {
            Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_FILE_BYTES => {}
            _ => {
                stats.skipped += 1;
                continue;
            }
        }
        let bytes = match fs::read(repo.join(&path)) {
            Ok(bytes) => bytes,
            Err(_) => {
                stats.skipped += 1;
                continue;
            }
        };
        if bytes.len() as u64 > MAX_FILE_BYTES || bytes.iter().take(BINARY_PROBE_BYTES).any(|byte| *byte == 0) {
            stats.skipped += 1;
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        writeln!(writer, "F\t{}\t{}", escape(&path), escape(&text)).map_err(|error| format!("write index: {error}"))?;
        stats.files += 1;
        stats.bytes += bytes.len() as u64;
    }
    writer.flush().map_err(|error| format!("flush index: {error}"))?;
    drop(writer);
    let output = child
        .wait_with_output()
        .map_err(|error| format!("wait for git ls-files: {error}"))?;
    if !output.status.success() {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "git ls-files failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    fs::rename(&temporary, index_path).map_err(|error| format!("replace {}: {error}", index_path.display()))?;
    Ok(stats)
}

/// Search an existing index. The match is case-insensitive.
///
/// A query is split on whitespace. Every term must appear in the path, or in
/// the same text line.
pub fn search_text_index(index_path: &Path, needle: &str, limit: usize) -> Result<IndexSearch, String> {
    let mut search = IndexSearch::default();
    let terms: Vec<String> = needle.split_whitespace().map(|term| term.to_lowercase()).collect();
    if terms.is_empty() || limit == 0 {
        return Ok(search);
    }
    let file = File::open(index_path).map_err(|error| format!("open text index {}: {error}; press i to build it", index_path.display()))?;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|error| format!("read text index: {error}"))?;
        if !line.starts_with("F\t") {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let _ = parts.next();
        let (Some(path), Some(text)) = (parts.next(), parts.next()) else {
            continue;
        };
        let path = unescape(path);
        let path_lower = path.to_lowercase();
        if search.files.len() < limit && terms.iter().all(|term| path_lower.contains(term)) {
            search.files.push(path.clone());
        }
        if search.text.len() >= limit {
            continue;
        }
        let text = unescape(text);
        for (number, content) in text.lines().enumerate() {
            if search.text.len() >= limit {
                break;
            }
            let content_lower = content.to_lowercase();
            if terms.iter().all(|term| content_lower.contains(term)) {
                search.text.push(TextHit {
                    path: path.clone(),
                    line: number + 1,
                    text: content.trim_end().to_string(),
                });
            }
        }
    }
    Ok(search)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_compat::init_repo;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture {
        repo: PathBuf,
        store: PathBuf,
    }

    impl Fixture {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let base = std::env::temp_dir().join(format!("rebased_ti_{label}_{}_{count}_{nanos}", std::process::id()));
            let repo = base.join("repo");
            let store = base.join("store");
            fs::create_dir_all(&repo).unwrap();
            fs::create_dir_all(&store).unwrap();
            init_repo(&repo, None, None).unwrap();
            for args in [
                ["config", "user.name", "Text Index Fixture"].as_slice(),
                ["config", "user.email", "fixture@example.invalid"].as_slice(),
            ] {
                let status = Command::new("git").arg("-C").arg(&repo).args(args).status().unwrap();
                assert!(status.success());
            }
            fs::create_dir_all(repo.join("src")).unwrap();
            fs::write(repo.join("src/main.rs"), "fn main() {\n    let needle = 1;\n}\n").unwrap();
            fs::write(repo.join("notes.txt"), "first line\nsecond needle line\n").unwrap();
            fs::write(repo.join("binary.bin"), [0u8, 1, 2, 3]).unwrap();
            let status = Command::new("git").arg("-C").arg(&repo).args(["add", "-A"]).status().unwrap();
            assert!(status.success());
            Self { repo, store }
        }

        fn index(&self) -> PathBuf {
            self.store.join("index.txt")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.repo.parent().unwrap_or(&self.repo));
        }
    }

    #[test]
    fn build_indexes_text_and_skips_binary() {
        let fixture = Fixture::new("build");
        let stats = build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        assert_eq!(stats.files, 2);
        assert_eq!(stats.skipped, 1);
        assert!(fixture.index().exists());
    }

    #[test]
    fn search_returns_file_name_and_text_hits() {
        let fixture = Fixture::new("search");
        build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        let search = search_text_index(&fixture.index(), "needle", 10).unwrap();
        assert!(search.files.is_empty());
        assert_eq!(search.text.len(), 2);
        assert_eq!(search.text[0].path, "notes.txt");
        assert_eq!(search.text[0].line, 2);
        assert_eq!(search.text[1].path, "src/main.rs");
        assert_eq!(search.text[1].line, 2);

        let files = search_text_index(&fixture.index(), "notes", 10).unwrap();
        assert_eq!(files.files, vec!["notes.txt".to_string()]);
        assert!(files.text.is_empty());
    }

    #[test]
    fn search_is_case_insensitive_and_limited() {
        let fixture = Fixture::new("limit");
        build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        let search = search_text_index(&fixture.index(), "NEEDLE", 1).unwrap();
        assert_eq!(search.text.len(), 1);
        assert!(search.files.is_empty());
        let files = search_text_index(&fixture.index(), "MAIN", 10).unwrap();
        assert_eq!(files.files, vec!["src/main.rs".to_string()]);
        let empty = search_text_index(&fixture.index(), "", 10).unwrap();
        assert!(empty.files.is_empty() && empty.text.is_empty());
    }

    #[test]
    fn multi_term_search_requires_every_term() {
        let fixture = Fixture::new("terms");
        build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        let near = search_text_index(&fixture.index(), "needle line", 10).unwrap();
        assert_eq!(near.text.len(), 1);
        assert_eq!(near.text[0].path, "notes.txt");
        assert_eq!(near.text[0].line, 2);
        let files = search_text_index(&fixture.index(), "src main", 10).unwrap();
        assert_eq!(files.files, vec!["src/main.rs".to_string()]);
        let missing = search_text_index(&fixture.index(), "needle absent", 10).unwrap();
        assert!(missing.text.is_empty() && missing.files.is_empty());
    }

    #[test]
    fn cancelled_build_keeps_the_old_index() {
        let fixture = Fixture::new("cancel");
        build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        let before = fs::read_to_string(fixture.index()).unwrap();
        let token = CancelToken::new();
        token.cancel();
        let result = build_text_index(&fixture.repo, &fixture.index(), Some(&token));
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(fixture.index()).unwrap(), before);
    }
}
