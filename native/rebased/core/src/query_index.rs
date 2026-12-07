//! A persistent query index for the commit log.
//!
//! The index is one text file with one record per commit. A record holds the
//! object ID, the commit time, the author, and the subject. An optional paths
//! file holds one `oid<TAB>path` record per changed path, so a path filter does
//! not read a tree.
//!
//! Build streams the output of one `git log` child, so memory does not grow
//! with the history length. A query streams the file and keeps only the
//! matching page. The cost of a query is a full file scan; the memory cost is
//! one page. Both files use UTF-8 with escaped tabs and newlines.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::cancel::CancelToken;

/// Header of an index file. A reader rejects any other version.
const HEADER: &str = "# rebased-query-index 1";

/// One commit record of the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexRecord {
    /// Hex object ID.
    pub oid: String,
    /// Commit time in seconds since the epoch.
    pub time: i64,
    /// Author name.
    pub author: String,
    /// Subject line.
    pub subject: String,
}

/// A filter over the index. Every field is an optional substring.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryFilter {
    /// Substring of the author name, case-insensitive.
    pub author: Option<String>,
    /// Substring of the subject, case-insensitive.
    pub subject: Option<String>,
    /// Substring of a changed path, case-sensitive.
    pub path: Option<String>,
}

impl QueryFilter {
    fn matches(&self, record: &IndexRecord, paths: Option<&HashSet<String>>) -> bool {
        if let Some(author) = &self.author {
            if !record.author.to_lowercase().contains(&author.to_lowercase()) {
                return false;
            }
        }
        if let Some(subject) = &self.subject {
            if !record.subject.to_lowercase().contains(&subject.to_lowercase()) {
                return false;
            }
        }
        if self.path.is_some() {
            match paths {
                Some(paths) => {
                    if !paths.contains(&record.oid) {
                        return false;
                    }
                }
                None => return false,
            }
        }
        true
    }

    /// True when the filter needs the paths file.
    pub fn needs_paths(&self) -> bool {
        self.path.is_some()
    }
}

/// One page of query results.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryPage {
    /// The matching records of the page.
    pub records: Vec<IndexRecord>,
    /// Records that the scan read.
    pub scanned: usize,
    /// Matches in the whole index.
    pub total_matches: usize,
    /// True when a cancel token stopped the scan.
    pub cancelled: bool,
}

/// Counts of one index build.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct IndexStats {
    /// Records in the index file.
    pub records: usize,
    /// Byte length of the index file.
    pub bytes: u64,
    /// Records in the paths file.
    pub path_records: usize,
    /// Byte length of the paths file.
    pub path_bytes: u64,
    /// Build time in milliseconds.
    pub build_ms: f64,
}

/// An opened query index.
#[derive(Debug, Clone)]
pub struct QueryIndex {
    records_path: PathBuf,
    paths_path: Option<PathBuf>,
}

impl QueryIndex {
    /// Build an index for `repo` and write it to `out`.
    ///
    /// When `include_paths` is true, the build also writes `<out>.paths`.
    pub fn build(repo: &Path, out: &Path, include_paths: bool, cancel: &CancelToken) -> Result<IndexStats, String> {
        let started = Instant::now();
        let records_file = File::create(out).map_err(|error| format!("cannot create {}: {error}", out.display()))?;
        let mut records_out = BufWriter::new(records_file);
        writeln!(records_out, "{HEADER}").map_err(|error| format!("cannot write {}: {error}", out.display()))?;

        let mut child = Command::new("git")
            .arg("-C")
            .arg(repo)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args([
                "--no-pager",
                "log",
                "-z",
                "--format=%H%x1f%ct%x1f%an%x1f%s%x1e",
                "--max-count=100000000",
                "HEAD",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot start `git log`: {error}"))?;
        let stdout = child.stdout.take().ok_or_else(|| "the Git child has no stdout".to_string())?;
        let mut reader = BufReader::new(stdout);
        let mut chunk = Vec::new();
        let mut records = 0usize;
        loop {
            cancel.check().map_err(|_| "the index build was cancelled".to_string())?;
            chunk.clear();
            let read = reader
                .read_until(0x1e, &mut chunk)
                .map_err(|error| format!("cannot read `git log`: {error}"))?;
            if read == 0 {
                break;
            }
            let text = String::from_utf8_lossy(&chunk);
            let text = text.trim_matches('\0').trim_end_matches('\x1e').trim_end();
            if text.is_empty() {
                continue;
            }
            let fields: Vec<&str> = text.split('\x1f').collect();
            if fields.len() != 4 {
                return Err(format!("unexpected index record: {}", text.chars().take(80).collect::<String>()));
            }
            writeln!(
                records_out,
                "{}\t{}\t{}\t{}",
                fields[0],
                fields[1],
                escape(fields[2]),
                escape(fields[3])
            )
            .map_err(|error| format!("cannot write {}: {error}", out.display()))?;
            records += 1;
        }
        let status = child.wait().map_err(|error| format!("cannot wait for `git log`: {error}"))?;
        if !status.success() {
            return Err(format!("`git log` failed with {status}"));
        }
        records_out
            .flush()
            .map_err(|error| format!("cannot flush {}: {error}", out.display()))?;
        drop(records_out);

        let mut path_records = 0usize;
        let paths_path = if include_paths {
            let path_out = paths_path_for(out);
            let file = File::create(&path_out).map_err(|error| format!("cannot create {}: {error}", path_out.display()))?;
            let mut paths_out = BufWriter::new(file);
            writeln!(paths_out, "{HEADER}").map_err(|error| format!("cannot write {}: {error}", path_out.display()))?;
            path_records = write_paths(repo, &mut paths_out, cancel)?;
            paths_out
                .flush()
                .map_err(|error| format!("cannot flush {}: {error}", path_out.display()))?;
            Some(path_out)
        } else {
            None
        };

        let bytes = file_len(out);
        let path_bytes = paths_path.as_ref().map(|path| file_len(path)).unwrap_or(0);
        Ok(IndexStats {
            records,
            bytes,
            path_records,
            path_bytes,
            build_ms: started.elapsed().as_secs_f64() * 1000.0,
        })
    }

    /// Open an index file. The paths file is used when it exists.
    pub fn open(out: &Path) -> Result<Self, String> {
        let file = File::open(out).map_err(|error| format!("cannot open {}: {error}", out.display()))?;
        let mut reader = BufReader::new(file);
        let mut header = String::new();
        reader
            .read_line(&mut header)
            .map_err(|error| format!("cannot read {}: {error}", out.display()))?;
        if header.trim_end() != HEADER {
            return Err(format!("{} is not a query index or has another version", out.display()));
        }
        let candidate = paths_path_for(out);
        let paths_path = candidate.exists().then_some(candidate);
        Ok(Self {
            records_path: out.to_path_buf(),
            paths_path,
        })
    }

    /// True when the index has a paths file.
    pub fn has_paths(&self) -> bool {
        self.paths_path.is_some()
    }

    /// Return one page of matches.
    ///
    /// The scan reads the whole record file, so `total_matches` is exact. The
    /// method keeps one page of records and the matching object IDs of a path
    /// filter.
    pub fn query(&self, filter: &QueryFilter, start: usize, limit: usize, cancel: &CancelToken) -> Result<QueryPage, String> {
        let path_matches = match (&filter.path, &self.paths_path) {
            (Some(path), Some(paths_file)) => Some(self.matching_oids(paths_file, path, cancel)?),
            _ => None,
        };
        let mut page = QueryPage::default();
        let file = File::open(&self.records_path).map_err(|error| format!("cannot open {}: {error}", self.records_path.display()))?;
        let reader = BufReader::new(file);
        let mut skipped_header = false;
        for line in reader.lines() {
            let line = line.map_err(|error| format!("cannot read {}: {error}", self.records_path.display()))?;
            if !skipped_header {
                skipped_header = true;
                continue;
            }
            if line.is_empty() {
                continue;
            }
            if cancel.is_cancelled() {
                page.cancelled = true;
                return Ok(page);
            }
            page.scanned += 1;
            let Some(record) = parse_record(&line) else {
                return Err(format!("unexpected index record: {}", line.chars().take(80).collect::<String>()));
            };
            if !filter.matches(&record, path_matches.as_ref()) {
                continue;
            }
            if page.total_matches >= start && page.records.len() < limit {
                page.records.push(record);
            }
            page.total_matches += 1;
        }
        Ok(page)
    }

    /// Count the matches of `filter`.
    pub fn count(&self, filter: &QueryFilter, cancel: &CancelToken) -> Result<usize, String> {
        Ok(self.query(filter, 0, 0, cancel)?.total_matches)
    }

    fn matching_oids(&self, paths_file: &Path, path: &str, cancel: &CancelToken) -> Result<HashSet<String>, String> {
        let file = File::open(paths_file).map_err(|error| format!("cannot open {}: {error}", paths_file.display()))?;
        let reader = BufReader::new(file);
        let mut matched = HashSet::new();
        let mut skipped_header = false;
        for line in reader.lines() {
            let line = line.map_err(|error| format!("cannot read {}: {error}", paths_file.display()))?;
            if !skipped_header {
                skipped_header = true;
                continue;
            }
            if cancel.is_cancelled() {
                break;
            }
            let Some((oid, recorded_path)) = line.split_once('\t') else {
                continue;
            };
            if unescape(recorded_path).contains(path) {
                matched.insert(oid.to_string());
            }
        }
        Ok(matched)
    }
}

fn write_paths(repo: &Path, out: &mut impl Write, cancel: &CancelToken) -> Result<usize, String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "--no-pager",
            "log",
            "--no-renames",
            "--name-only",
            "--format=%x1e%H",
            "--max-count=100000000",
            "HEAD",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start `git log --name-only`: {error}"))?;
    let stdout = child.stdout.take().ok_or_else(|| "the Git child has no stdout".to_string())?;
    let reader = BufReader::new(stdout);
    let mut current = String::new();
    let mut records = 0usize;
    for line in reader.lines() {
        let line = line.map_err(|error| format!("cannot read `git log --name-only`: {error}"))?;
        if let Some(oid) = line.strip_prefix('\x1e') {
            current.clear();
            current.push_str(oid.trim_end_matches('\0'));
            continue;
        }
        if line.is_empty() || current.is_empty() {
            continue;
        }
        if records % 4096 == 0 {
            cancel.check().map_err(|_| "the index build was cancelled".to_string())?;
        }
        writeln!(out, "{}\t{}", current, escape(&line)).map_err(|error| format!("cannot write a path record: {error}"))?;
        records += 1;
    }
    let status = child.wait().map_err(|error| format!("cannot wait for `git log`: {error}"))?;
    if !status.success() {
        return Err(format!("`git log --name-only` failed with {status}"));
    }
    Ok(records)
}

fn paths_path_for(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_os_string();
    name.push(".paths");
    PathBuf::from(name)
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn parse_record(line: &str) -> Option<IndexRecord> {
    let mut fields = line.split('\t');
    let oid = fields.next()?.to_string();
    let time = fields.next()?.parse().ok()?;
    let author = unescape(fields.next()?);
    let subject = unescape(fields.next()?);
    Some(IndexRecord {
        oid,
        time,
        author,
        subject,
    })
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is after 1970")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased-query-{label}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create the fixture");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(args)
            .output()
            .expect("git starts");
        assert!(
            output.status.success(),
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn commit(dir: &Path, name: &str, email: &str, message: &str, file: &str) {
        std::fs::write(dir.join(file), format!("{message}\n")).expect("write the fixture file");
        git(dir, &["add", file]);
        git(
            dir,
            &[
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                message,
                "--author",
                &format!("{name} <{email}>"),
            ],
        );
    }

    fn fixture(label: &str) -> TempDir {
        let dir = TempDir::new(label);
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.name", "Query Fixture"]);
        git(dir.path(), &["config", "user.email", "query@example.invalid"]);
        git(dir.path(), &["config", "commit.gpgsign", "false"]);
        commit(dir.path(), "Alice", "alice@example.invalid", "Add the parser", "parser.rs");
        commit(
            dir.path(),
            "Bob",
            "bob@example.invalid",
            "Fix the cache\n\nA detail line.",
            "cache.rs",
        );
        commit(dir.path(), "Alice", "alice@example.invalid", "Improve the cache path", "cache.rs");
        commit(dir.path(), "Carol", "carol@example.invalid", "Add the view", "view.rs");
        dir
    }

    fn build(dir: &Path, label: &str, paths: bool) -> (PathBuf, IndexStats) {
        let out = std::env::temp_dir().join(format!("rebased-query-{label}-{}.idx", std::process::id()));
        let stats = QueryIndex::build(dir, &out, paths, &CancelToken::new()).expect("the index builds");
        (out, stats)
    }

    #[test]
    fn build_records_every_commit() {
        let dir = fixture("build");
        let (out, stats) = build(dir.path(), "build", false);
        let expected: usize = {
            let output = Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(["rev-list", "--count", "HEAD"])
                .output()
                .expect("git starts");
            String::from_utf8_lossy(&output.stdout).trim().parse().expect("a count")
        };
        assert_eq!(stats.records, expected);
        assert!(stats.bytes > 0);
        assert_eq!(stats.path_records, 0);
        let index = QueryIndex::open(&out).expect("the index opens");
        assert!(!index.has_paths());
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn author_and_subject_filters_match_git_log() {
        let dir = fixture("filters");
        let (out, _) = build(dir.path(), "filters", false);
        let index = QueryIndex::open(&out).expect("the index opens");
        let token = CancelToken::new();

        let page = index
            .query(
                &QueryFilter {
                    author: Some("alice".to_string()),
                    ..Default::default()
                },
                0,
                10,
                &token,
            )
            .expect("the query runs");
        assert_eq!(page.total_matches, 2);
        assert_eq!(page.records.len(), 2);
        assert!(page.records.iter().all(|record| record.author == "Alice"));

        let page = index
            .query(
                &QueryFilter {
                    subject: Some("cache".to_string()),
                    ..Default::default()
                },
                0,
                10,
                &token,
            )
            .expect("the query runs");
        assert_eq!(page.total_matches, 2);
        assert!(page.records.iter().all(|record| record.subject.to_lowercase().contains("cache")));

        let listed = std::fs::read_to_string(&out).expect("read the index");
        assert_eq!(listed.lines().count(), 1 + 4);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn a_page_starts_at_the_requested_match() {
        let dir = fixture("page");
        let (out, _) = build(dir.path(), "page", false);
        let index = QueryIndex::open(&out).expect("the index opens");
        let token = CancelToken::new();
        let filter = QueryFilter::default();
        let first = index.query(&filter, 0, 2, &token).expect("the first page");
        let second = index.query(&filter, 2, 2, &token).expect("the second page");
        assert_eq!(first.records.len(), 2);
        assert_eq!(second.records.len(), 2);
        assert_eq!(first.total_matches, 4);
        assert_eq!(second.total_matches, 4);
        assert_ne!(first.records[0].oid, second.records[0].oid);
        let beyond = index.query(&filter, 4, 2, &token).expect("a page past the end");
        assert!(beyond.records.is_empty());
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn a_path_filter_uses_the_paths_file() {
        let dir = fixture("paths");
        let (out, stats) = build(dir.path(), "paths", true);
        assert!(stats.path_records >= 4);
        let index = QueryIndex::open(&out).expect("the index opens");
        assert!(index.has_paths());
        let token = CancelToken::new();
        let page = index
            .query(
                &QueryFilter {
                    path: Some("cache.rs".to_string()),
                    ..Default::default()
                },
                0,
                10,
                &token,
            )
            .expect("the path query runs");
        assert_eq!(page.total_matches, 2);
        assert!(page.records.iter().all(|record| record.subject.to_lowercase().contains("cache")));
        let paths = paths_path_for(&out);
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&paths);
    }

    #[test]
    fn a_path_filter_without_paths_returns_nothing() {
        let dir = fixture("nopaths");
        let (out, _) = build(dir.path(), "nopaths", false);
        let index = QueryIndex::open(&out).expect("the index opens");
        let page = index
            .query(
                &QueryFilter {
                    path: Some("cache.rs".to_string()),
                    ..Default::default()
                },
                0,
                10,
                &CancelToken::new(),
            )
            .expect("the query runs");
        assert_eq!(page.total_matches, 0);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn a_cancelled_token_stops_the_scan() {
        let dir = fixture("cancel");
        let (out, _) = build(dir.path(), "cancel", false);
        let index = QueryIndex::open(&out).expect("the index opens");
        let token = CancelToken::new();
        token.cancel();
        let page = index.query(&QueryFilter::default(), 0, 10, &token).expect("the query runs");
        assert!(page.cancelled);
        assert!(page.records.is_empty());
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn a_cancelled_build_returns_an_error() {
        let dir = fixture("buildcancel");
        let out = std::env::temp_dir().join(format!("rebased-query-buildcancel-{}.idx", std::process::id()));
        let token = CancelToken::new();
        token.cancel();
        let result = QueryIndex::build(dir.path(), &out, false, &token);
        assert!(result.is_err(), "a cancelled build must not report success");
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn a_foreign_file_is_rejected() {
        let dir = fixture("foreign");
        let out = std::env::temp_dir().join(format!("rebased-query-foreign-{}.idx", std::process::id()));
        std::fs::write(&out, "not an index\n").expect("write the foreign file");
        assert!(QueryIndex::open(&out).is_err());
        let _ = std::fs::remove_dir_all(dir.path());
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn tabs_and_newlines_survive_the_round_trip() {
        assert_eq!(unescape(&escape("a\tb\nc\\d")), "a\tb\nc\\d");
    }
}
