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
use std::process::Stdio;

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
    /// Files whose size and modification time matched the previous build.
    pub reused: usize,
    /// Files in the index.
    pub files: usize,
    /// Tracked files that were skipped.
    pub skipped: usize,
    /// Total indexed bytes.
    pub bytes: u64,
    /// Symbols in the index.
    pub symbols: usize,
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

/// One symbol match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolHit {
    /// The symbol kind, for example `fn` or `struct`.
    pub kind: String,
    /// The symbol name.
    pub name: String,
    /// Path relative to the work tree root.
    pub path: String,
    /// One-based line number.
    pub line: usize,
}

/// Files, symbols and text lines that match one query.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexSearch {
    /// Paths whose name matches, best first.
    pub files: Vec<String>,
    /// Rust symbols whose name matches, best first.
    pub symbols: Vec<SymbolHit>,
    /// Text lines that match, best first.
    pub text: Vec<TextHit>,
}

/// Build or rebuild the index for `repo`.
///
/// The build writes a temporary file and renames it on success, so a failed
/// build does not replace a good index.
pub fn build_text_index(repo: &Path, index_path: &Path, cancel: Option<&CancelToken>) -> Result<TextIndexStats, String> {
    update_index(repo, index_path, cancel, false)
}

/// Reuse unchanged records and discard paths that Git no longer tracks.
pub fn refresh_text_index(repo: &Path, index_path: &Path, cancel: Option<&CancelToken>) -> Result<TextIndexStats, String> {
    update_index(repo, index_path, cancel, true)
}

struct PendingIndex(std::path::PathBuf);

impl Drop for PendingIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn update_index(repo: &Path, index_path: &Path, cancel: Option<&CancelToken>, reuse: bool) -> Result<TextIndexStats, String> {
    if let Some(parent) = index_path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err("the index build was cancelled".into());
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporary = index_path.with_extension(format!("{}-{nonce}.tmp", std::process::id()));
    let file = File::create_new(&temporary).map_err(|e| e.to_string())?;
    let pending = PendingIndex(temporary);
    let mut child = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .args(["ls-files", "-z"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("start git ls-files: {error}"))?;
    let result = write_index(repo, &mut child, file, reuse.then_some(index_path), cancel);
    if result.is_err() {
        let _ = child.kill();
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let stats = result?;
    if !output.status.success() {
        return Err(format!("git ls-files failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err("the index build was cancelled".into());
    }
    fs::rename(&pending.0, index_path).map_err(|error| format!("replace {}: {error}", index_path.display()))?;
    Ok(stats)
}

fn write_index(
    repo: &Path,
    child: &mut std::process::Child,
    file: File,
    old: Option<&Path>,
    cancel: Option<&CancelToken>,
) -> Result<TextIndexStats, String> {
    let mut reader = BufReader::new(child.stdout.take().ok_or("cannot read git ls-files output")?);
    let mut previous = old
        .and_then(|path| File::open(path).ok())
        .into_iter()
        .flat_map(|file| BufReader::new(file).lines().map_while(Result::ok))
        .peekable();
    let mut writer = BufWriter::new(file);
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
            return Err("the index build was cancelled".to_string());
        }
        if buffer.last() == Some(&0) {
            buffer.pop();
        }
        let path = String::from_utf8_lossy(&buffer).to_string();
        if path.is_empty() {
            continue;
        }
        let metadata = match fs::symlink_metadata(repo.join(&path)) {
            Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_FILE_BYTES => metadata,
            _ => {
                stats.skipped += 1;
                continue;
            }
        };
        let modified = metadata.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let escaped = escape(&path);
        let marker = format!("M\t{escaped}\t{}\t{}", metadata.len(), modified.map_or(0, |t| t.as_nanos()));
        while let Some(line) = previous.peek() {
            if let Some(name) = line
                .strip_prefix("M\t")
                .and_then(|s| s.split_once('\t'))
                .map(|(name, _)| unescape(name))
            {
                if name >= path {
                    break;
                }
            }
            previous.next();
        }
        if modified.is_some() && previous.next_if_eq(&marker).is_some() {
            let prefix = format!("F\t{escaped}\t");
            if let Some(record) = previous.next_if(|line| line.starts_with(&prefix)) {
                writeln!(writer, "{marker}\n{record}").map_err(|e| e.to_string())?;
                while let Some(symbol) = previous.next_if(|line| line.starts_with("S\t")) {
                    writeln!(writer, "{symbol}").map_err(|e| e.to_string())?;
                    stats.symbols += 1;
                }
                stats.files += 1;
                stats.reused += 1;
                stats.bytes += metadata.len();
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
        writeln!(writer, "{marker}\nF\t{escaped}\t{}", escape(&text)).map_err(|error| format!("write index: {error}"))?;
        stats.files += 1;
        stats.bytes += bytes.len() as u64;
        if path.ends_with(".rs") {
            for (kind, name, line) in extract_symbols(&text) {
                writeln!(writer, "S\t{}\t{}\t{}\t{}", escape(&kind), escape(&name), escape(&path), line)
                    .map_err(|error| format!("write index: {error}"))?;
                stats.symbols += 1;
            }
        }
    }
    writer.flush().map_err(|error| format!("flush index: {error}"))?;
    Ok(stats)
}

/// Search an existing index. The match is case-insensitive.
pub fn search_text_index(index_path: &Path, needle: &str, limit: usize) -> Result<IndexSearch, String> {
    search_scoped(index_path, needle, limit, false, SearchScope::All)
}

/// Search files, Rust symbols and text with an optional case match.
pub fn search_everywhere(index_path: &Path, needle: &str, limit: usize, case_sensitive: bool) -> Result<IndexSearch, String> {
    search_scoped(index_path, needle, limit, case_sensitive, SearchScope::All)
}

/// Select the records to score in the shared text index.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    /// File names, symbols and text.
    All,
    /// File names and symbols.
    Names,
    /// File names and paths.
    Files,
    /// Symbol names.
    Symbols,
    /// Text lines.
    Text,
}

/// Avoid decoding and scoring file contents during name lookup.
pub fn search_scoped(
    index_path: &Path,
    needle: &str,
    limit: usize,
    case_sensitive: bool,
    scope: SearchScope,
) -> Result<IndexSearch, String> {
    search_filtered(index_path, needle, limit, case_sensitive, scope, &Default::default())
}

pub fn search_filtered(
    index_path: &Path,
    needle: &str,
    limit: usize,
    case_sensitive: bool,
    scope: SearchScope,
    masks: &crate::file_masks::FileMasks,
) -> Result<IndexSearch, String> {
    let want_files = matches!(scope, SearchScope::All | SearchScope::Names | SearchScope::Files);
    let want_symbols = matches!(scope, SearchScope::All | SearchScope::Names | SearchScope::Symbols);
    let want_text = matches!(scope, SearchScope::All | SearchScope::Text);
    let mut search = IndexSearch::default();
    let terms: Vec<String> = needle.split_whitespace().map(|term| term.to_string()).collect();
    if terms.is_empty() || limit == 0 {
        return Ok(search);
    }
    let file = File::open(index_path).map_err(|error| format!("open text index {}: {error}", index_path.display()))?;
    let collection_cap = limit.saturating_mul(8);
    let mut files: Vec<(i32, String)> = Vec::new();
    let mut symbols: Vec<(i32, SymbolHit)> = Vec::new();
    let mut text: Vec<(i32, TextHit)> = Vec::new();

    for line in BufReader::new(file).lines() {
        let line = line.map_err(|error| format!("read text index: {error}"))?;
        let mut parts = line.splitn(5, '\t');
        match parts.next() {
            Some("F") if want_files || want_text => {
                let Some(path) = parts.next() else { continue };
                let path = unescape(path);
                if !masks.includes(&path) {
                    continue;
                }
                if want_files && files.len() < collection_cap {
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
                    if let Some(rank) = score(name, &terms, case_sensitive).or_else(|| score(&path, &terms, case_sensitive)) {
                        files.push((rank, path.clone()));
                    }
                }
                if !want_text || text.len() >= collection_cap {
                    continue;
                }
                let Some(body) = parts.next() else { continue };
                let body = unescape(body);
                for (number, content) in body.lines().enumerate() {
                    if text.len() >= collection_cap {
                        break;
                    }
                    if let Some(score) = score(content, &terms, case_sensitive) {
                        text.push((
                            score,
                            TextHit {
                                path: path.clone(),
                                line: number + 1,
                                text: content.trim_end().to_string(),
                            },
                        ));
                    }
                }
            }
            Some("S") if want_symbols => {
                let (Some(kind), Some(name), Some(path), Some(number)) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
                    continue;
                };
                let Ok(number) = number.parse::<usize>() else {
                    continue;
                };
                let path = unescape(path);
                if !masks.includes(&path) {
                    continue;
                }
                let kind = unescape(kind);
                let name = unescape(name);
                if let Some(score) = score(&name, &terms, case_sensitive) {
                    if symbols.len() < collection_cap {
                        symbols.push((
                            score,
                            SymbolHit {
                                kind,
                                name,
                                path,
                                line: number,
                            },
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    files.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    symbols.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.name.cmp(&right.1.name))
            .then_with(|| left.1.path.cmp(&right.1.path))
    });
    text.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.path.cmp(&right.1.path))
            .then_with(|| left.1.line.cmp(&right.1.line))
    });
    search.files = files.into_iter().take(limit).map(|(_, path)| path).collect();
    search.symbols = symbols.into_iter().take(limit).map(|(_, symbol)| symbol).collect();
    search.text = text.into_iter().take(limit).map(|(_, hit)| hit).collect();
    Ok(search)
}

/// Rank tracked paths without creating or reading a text index.
pub fn search_tracked_paths(repo: &Path, query: &str, limit: usize, case_sensitive: bool) -> Result<Vec<String>, String> {
    search_tracked_filtered(repo, query, limit, case_sensitive, &Default::default())
}

pub fn search_tracked_filtered(
    repo: &Path,
    query: &str,
    limit: usize,
    case_sensitive: bool,
    masks: &crate::file_masks::FileMasks,
) -> Result<Vec<String>, String> {
    let terms: Vec<_> = query.split_whitespace().map(str::to_owned).collect();
    if terms.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let mut hits: Vec<_> = crate::git_compat::ls_files(repo)?
        .into_iter()
        .filter(|path| masks.includes(path))
        .filter_map(|path| {
            let name = path.rsplit('/').next().unwrap_or(&path);
            score(name, &terms, case_sensitive)
                .or_else(|| score(&path, &terms, case_sensitive))
                .map(|rank| (std::cmp::Reverse(rank), path))
        })
        .collect();
    hits.sort_unstable();
    hits.dedup();
    Ok(hits.into_iter().take(limit).map(|(_, path)| path).collect())
}

/// Score a candidate for every term. The best match wins.
fn score(candidate: &str, terms: &[String], case_sensitive: bool) -> Option<i32> {
    let haystack = if case_sensitive {
        candidate.to_string()
    } else {
        candidate.to_lowercase()
    };
    let mut total = 0i32;
    for term in terms {
        let needle = if case_sensitive { term.clone() } else { term.to_lowercase() };
        let at = haystack.find(&needle)?;
        let bonus = if haystack == needle {
            100
        } else if at == 0 {
            80
        } else if is_boundary(&haystack, at) {
            60
        } else {
            40
        };
        total += bonus;
    }
    Some(total)
}

fn is_boundary(text: &str, index: usize) -> bool {
    index > 0
        && !text[..index]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_alphanumeric() || character == '_')
}

/// Extract Rust declarations from one file. This is a text scan, not a parser.
fn extract_symbols(text: &str) -> Vec<(String, String, usize)> {
    let mut symbols = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') || trimmed.starts_with('#') {
            continue;
        }
        let code = trimmed.split_once("//").map(|(before, _)| before).unwrap_or(trimmed);
        let tokens: Vec<&str> = code.split_whitespace().collect();
        let mut position = 0;
        while position < tokens.len() {
            let token = tokens[position];
            let modifier = token == "pub"
                || token.starts_with("pub(")
                || token == "unsafe"
                || token == "async"
                || token == "default"
                || token == "extern"
                || token.starts_with('"')
                || (token == "const"
                    && tokens
                        .get(position + 1)
                        .is_some_and(|next| matches!(*next, "fn" | "unsafe" | "async" | "extern")));
            if !modifier {
                break;
            }
            position += 1;
        }
        let Some(token) = tokens.get(position).copied() else {
            continue;
        };
        let (kind, rest) = if token == "macro_rules!" {
            ("macro", tokens.get(position + 1).copied().unwrap_or(""))
        } else if token == "impl" || token.starts_with("impl<") {
            ("impl", code.split_once("impl").map(|(_, after)| after).unwrap_or(""))
        } else if matches!(
            token,
            "fn" | "struct" | "enum" | "trait" | "type" | "mod" | "const" | "static" | "union"
        ) {
            (token, tokens.get(position + 1).copied().unwrap_or(""))
        } else {
            continue;
        };
        let name = if kind == "impl" { impl_name(rest) } else { identifier_prefix(rest) };
        if !name.is_empty() {
            symbols.push((kind.to_string(), name, index + 1));
        }
    }
    symbols
}

fn impl_name(rest: &str) -> String {
    let mut text = rest.trim_start();
    if text.starts_with('<') {
        let mut depth = 0usize;
        for (index, character) in text.char_indices() {
            match character {
                '<' => depth += 1,
                '>' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        text = text[index + character.len_utf8()..].trim_start();
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    text = text.trim_start_matches('!').trim_start();
    identifier_prefix(text)
}

fn identifier_prefix(token: &str) -> String {
    token
        .trim_start_matches(|character: char| character == '&' || character == '\'')
        .chars()
        .take_while(|character| character.is_alphanumeric() || *character == '_')
        .collect()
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
    fn build_reports_symbols_and_searches_them() {
        let fixture = Fixture::new("symbols");
        let stats = build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        assert!(stats.symbols >= 1);
        let found = search_everywhere(&fixture.index(), "main", 10, false).unwrap();
        assert!(found.symbols.iter().any(|symbol| symbol.name == "main" && symbol.kind == "fn"));
        assert!(found.files.iter().any(|path| path == "src/main.rs"));
    }

    #[test]
    fn m5_search_tabs_return_only_requested_records() {
        let fixture = Fixture::new("scoped");
        build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        let all = search_everywhere(&fixture.index(), "main", 10, false).unwrap();
        assert!(!all.files.is_empty() && !all.symbols.is_empty() && !all.text.is_empty());
        for (scope, files, symbols, text) in [
            (SearchScope::Files, true, false, false),
            (SearchScope::Symbols, false, true, false),
            (SearchScope::Names, true, true, false),
            (SearchScope::Text, false, false, true),
        ] {
            let found = search_scoped(&fixture.index(), "main", 10, false, scope).unwrap();
            assert_eq!(found.files.as_slice(), if files { all.files.as_slice() } else { &[] });
            assert_eq!(found.symbols.as_slice(), if symbols { all.symbols.as_slice() } else { &[] });
            assert_eq!(found.text.as_slice(), if text { all.text.as_slice() } else { &[] });
        }
    }

    #[test]
    fn case_sensitive_search_requires_the_same_case() {
        let fixture = Fixture::new("case");
        build_text_index(&fixture.repo, &fixture.index(), None).unwrap();
        let insensitive = search_everywhere(&fixture.index(), "NEEDLE", 10, false).unwrap();
        assert_eq!(insensitive.text.len(), 2);
        let sensitive = search_everywhere(&fixture.index(), "NEEDLE", 10, true).unwrap();
        assert!(sensitive.text.is_empty() && sensitive.files.is_empty() && sensitive.symbols.is_empty());
    }

    #[test]
    fn symbols_skip_comments_and_handle_generics() {
        let symbols = extract_symbols(
            "// fn hidden() {}\npub(crate) struct Visible;\nimpl<T> Wrapper<T> {\n    pub async fn run(&self) {}\n}\nmacro_rules! make_thing { () => {} }\n",
        );
        let names: Vec<&str> = symbols.iter().map(|(_, name, _)| name.as_str()).collect();
        assert!(names.contains(&"Visible"));
        assert!(names.contains(&"Wrapper"));
        assert!(names.contains(&"run"));
        assert!(names.contains(&"make_thing"));
        assert!(!names.contains(&"hidden"));
    }

    #[test]
    fn old_index_without_symbols_still_searches() {
        let fixture = Fixture::new("old");
        fs::write(fixture.index(), "# rebased-text-index 1\nF\tsrc/main.rs\tfn main() { needle(); }\n").unwrap();
        let found = search_everywhere(&fixture.index(), "needle", 10, false).unwrap();
        assert!(found.files.is_empty());
        assert_eq!(found.text.len(), 1);
        assert!(found.symbols.is_empty());
    }

    #[test]
    fn malformed_records_are_ignored() {
        let fixture = Fixture::new("malformed");
        fs::write(
            fixture.index(),
            "# rebased-text-index 1\nF\tonly-a-path\nS\tfn\nS\tfn\tmain\tsrc/main.rs\tnot-a-number\nF\tsrc/main.rs\tfn main() { needle(); }\n",
        )
        .unwrap();
        let found = search_everywhere(&fixture.index(), "needle", 10, false).unwrap();
        assert_eq!(found.text.len(), 1);
        assert!(found.symbols.is_empty());
    }

    #[test]
    fn refresh_reuses_records_and_drops_renamed_paths() {
        let f = Fixture::new("refresh");
        let initial = build_text_index(&f.repo, &f.index(), None).unwrap();
        let same = refresh_text_index(&f.repo, &f.index(), None).unwrap();
        assert_eq!(same.reused, initial.files);
        assert_eq!(same.symbols, initial.symbols);
        assert!(Command::new("git")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(&f.repo)
            .args(["mv", "src/main.rs", "src/moved.rs"])
            .status()
            .unwrap()
            .success());
        fs::write(f.repo.join("src/moved.rs"), "fn moved_target() {}\n").unwrap();
        let refreshed = refresh_text_index(&f.repo, &f.index(), None).unwrap();
        assert_eq!(refreshed.reused + 1, initial.files);
        assert!(search_everywhere(&f.index(), "main.rs", 20, false).unwrap().files.is_empty());
        assert_eq!(
            search_everywhere(&f.index(), "moved_target", 20, false).unwrap().symbols[0].path,
            "src/moved.rs"
        );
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
