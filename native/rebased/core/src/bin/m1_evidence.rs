//! Evidence fixture generator and read-session runner for M1 acceptance.
//!
//! Modes:
//!   m1_evidence generate --dir PATH [--commits 1000] [--files-per-commit 10]
//!   m1_evidence session --repo PATH [--runs 5] [--hold-ms 5000] [--out FILE]
//!   m1_evidence pages --repo PATH [--page 2000] [--out FILE]
//!   m1_evidence index --repo PATH --out FILE [--paths] [--author S] [--subject S] [--path S] [--page 20]
//!   m1_evidence diffpage --repo PATH --old REV --new REV [--path S] [--first 0] [--hunks 5]
//!
//! `generate` builds a repository with `git fast-import`, then checks out the
//! files. The default size is 1,000 commits and about 10,000 files, the S1
//! fixture. `session` opens the repository with `RepositorySession`, measures
//! the read operations, keeps the pages in memory, and holds. A probe run can
//! sample the process while it holds.
//!
//! The runner reports the Rust-side time only. It does not measure the GPUI
//! application and it does not compare against the original IDE.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rebased_core::{ls_files, RepoDiff, RepositorySession};

fn main() {
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = run(&args, start);
    if let Err(error) = result {
        eprintln!("ERROR: {error}");
        std::process::exit(2);
    }
}

fn run(args: &[String], start: Instant) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("generate") => run_generate(&args[1..]),
        Some("session") => run_session(&args[1..], start),
        Some("pages") => run_pages(&args[1..]),
        Some("index") => run_index(&args[1..]),
        Some("diffpage") => run_diffpage(&args[1..]),
        _ => Err(usage()),
    }
}

fn usage() -> String {
    "m1_evidence generate --dir PATH [--commits N] [--files-per-commit N]\n\
     m1_evidence session --repo PATH [--runs N] [--hold-ms N] [--out FILE]\n\
     m1_evidence pages --repo PATH [--page N] [--out FILE]\n\
     m1_evidence index --repo PATH --out FILE [--paths] [--author S] [--subject S] [--path S] [--page N]\n\
     m1_evidence diffpage --repo PATH --old REV --new REV [--path S] [--first N] [--hunks N]"
        .to_string()
}

struct Options {
    values: std::collections::HashMap<String, String>,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut values = std::collections::HashMap::new();
        let mut index = 0;
        while index < args.len() {
            let key = args[index]
                .strip_prefix("--")
                .ok_or_else(|| format!("unexpected argument: {}", args[index]))?;
            match args.get(index + 1) {
                Some(value) if !value.starts_with("--") => {
                    values.insert(key.to_string(), value.clone());
                    index += 2;
                }
                _ => {
                    values.insert(key.to_string(), "1".to_string());
                    index += 1;
                }
            }
        }
        Ok(Self { values })
    }

    fn required(&self, key: &str) -> Result<&str, String> {
        self.values.get(key).map(String::as_str).ok_or_else(|| format!("missing --{key}"))
    }

    fn number(&self, key: &str, default: usize) -> Result<usize, String> {
        match self.values.get(key) {
            Some(value) => value.parse().map_err(|_| format!("invalid number for --{key}: {value}")),
            None => Ok(default),
        }
    }
}

fn run_generate(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let dir = PathBuf::from(options.required("dir")?);
    let commits = options.number("commits", 1000)?;
    let files_per_commit = options.number("files-per-commit", 10)?;
    if commits == 0 || files_per_commit == 0 {
        return Err("--commits and --files-per-commit must be greater than zero".to_string());
    }
    if dir.exists() && std::fs::read_dir(&dir).map(|mut entries| entries.next().is_some()).unwrap_or(false) {
        return Err(format!("{} exists and is not empty", dir.display()));
    }

    let start = Instant::now();
    std::fs::create_dir_all(&dir).map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    run_git(&dir, &["init", "-q"])?;
    run_git(&dir, &["symbolic-ref", "HEAD", "refs/heads/master"])?;
    run_git(&dir, &["config", "user.name", "M1 Fixture"])?;
    run_git(&dir, &["config", "user.email", "fixture@example.invalid"])?;
    run_git(&dir, &["config", "commit.gpgsign", "false"])?;

    let stream_start = Instant::now();
    {
        let mut child = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["fast-import", "--quiet"])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot start git fast-import: {error}"))?;
        let stdin = child.stdin.take().ok_or_else(|| "git fast-import has no stdin".to_string())?;
        let mut out = BufWriter::new(stdin);
        write_stream(&mut out, commits, files_per_commit)?;
        out.flush()
            .map_err(|error| format!("cannot flush the fast-import stream: {error}"))?;
        drop(out);
        let status = child.wait().map_err(|error| format!("cannot wait for git fast-import: {error}"))?;
        if !status.success() {
            return Err(format!("git fast-import failed with {status}"));
        }
    }
    let stream_ms = stream_start.elapsed().as_secs_f64() * 1000.0;

    run_git(&dir, &["reset", "--hard", "-q", "HEAD"])?;
    std::fs::write(dir.join("untracked.txt"), "untracked evidence file\n")
        .map_err(|error| format!("cannot write the untracked file: {error}"))?;
    std::fs::write(dir.join("churn.txt"), churn_text(commits) + "dirty change\n")
        .map_err(|error| format!("cannot write the dirty churn file: {error}"))?;

    let listed = ls_files(&dir).map_err(|error| format!("cannot list the fixture files: {error}"))?;
    let count = run_git(&dir, &["rev-list", "--count", "HEAD"])?;
    let count: usize = count.trim().parse().map_err(|_| "git rev-list returned no count".to_string())?;
    if count != commits {
        return Err(format!("fixture has {count} commits, expected {commits}"));
    }
    println!(
        "{{\"repo\":\"{}\",\"commits\":{count},\"tracked_files\":{},\"untracked_files\":1,\"stream_ms\":{stream_ms:.3},\"wall_ms\":{:.3}}}",
        escape(&dir.display().to_string()),
        listed.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

fn write_stream(out: &mut impl Write, commits: usize, files_per_commit: usize) -> Result<(), String> {
    let mut churn = String::new();
    let mut medium = String::new();
    for index in 1..=commits {
        churn.push_str(&format!("change {index}\n"));
        if index == 500 {
            medium = medium_text();
        }
        if index == commits && commits >= 2 {
            medium = medium_changed_text();
        }

        write!(out, "commit refs/heads/master\nmark :{index}\n").map_err(io_error)?;
        let time = 1_700_000_000u64 + index as u64;
        writeln!(out, "author M1 Fixture <fixture@example.invalid> {time} +0000").map_err(io_error)?;
        writeln!(out, "committer M1 Fixture <fixture@example.invalid> {time} +0000").map_err(io_error)?;
        let message = format!("commit {index}\n");
        write!(out, "data {}\n", message.len()).map_err(io_error)?;
        out.write_all(message.as_bytes()).map_err(io_error)?;
        out.write_all(b"\n").map_err(io_error)?;

        for file in 1..=files_per_commit {
            let path = format!("tree/{index:04}/file{file:02}.txt");
            let content = format!("commit {index} file {file}\n");
            write_blob(out, &path, &content)?;
        }
        write_blob(out, "churn.txt", &churn)?;
        if index == 500 || index == commits {
            write_blob(out, "medium.txt", &medium)?;
        }
    }
    Ok(())
}

fn write_blob(out: &mut impl Write, path: &str, content: &str) -> Result<(), String> {
    write!(out, "M 100644 inline {path}\ndata {}\n", content.len()).map_err(io_error)?;
    out.write_all(content.as_bytes()).map_err(io_error)?;
    out.write_all(b"\n").map_err(io_error)?;
    Ok(())
}

fn io_error(error: std::io::Error) -> String {
    format!("cannot write the fast-import stream: {error}")
}

fn churn_text(commits: usize) -> String {
    let mut text = String::new();
    for index in 1..=commits {
        text.push_str(&format!("change {index}\n"));
    }
    text
}

fn medium_text() -> String {
    let mut text = String::new();
    for line in 1..=400 {
        text.push_str(&format!("medium line {line}\n"));
    }
    text
}

fn medium_changed_text() -> String {
    let mut text = String::new();
    for line in 1..=400 {
        if (100..200).contains(&line) {
            text.push_str(&format!("medium line {line} changed\n"));
        } else {
            text.push_str(&format!("medium line {line}\n"));
        }
    }
    text
}

fn run_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .map_err(|error| format!("cannot run `git {}`: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed in {}: {}",
            args.join(" "),
            dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_session(args: &[String], process_start: Instant) -> Result<(), String> {
    let options = Options::parse(args)?;
    let repo = PathBuf::from(options.required("repo")?);
    let runs = options.number("runs", 5)?.max(1);
    let hold_ms = options.number("hold-ms", 5000)?;

    let session = RepositorySession::open(&repo).map_err(|error| format!("cannot open {}: {error}", repo.display()))?;
    let status = session.status().map_err(|error| format!("status failed: {error}"))?;
    let log = session.log(0, 100).map_err(|error| format!("log failed: {error}"))?;
    let cold_start_ms = process_start.elapsed().as_secs_f64() * 1000.0;

    let (status_ms, _) = measure(runs, || session.status());
    let (log_ms, _) = measure(runs, || session.log(0, 100));
    let (log_1000_ms, _) = measure(runs, || session.log(0, 1000));
    let head = log.first().ok_or_else(|| "the fixture has no commit".to_string())?.oid.clone();
    let (detail_ms, _) = measure(runs, || session.commit_detail(&head));
    let (medium_diff_ms, _) = measure(runs, || session.text_diff("HEAD~1", "HEAD", Some("medium.txt")));
    let (small_diff_ms, _) = measure(runs, || session.text_diff("HEAD~1", "HEAD", Some("churn.txt")));

    let pages = Pages {
        status,
        log: session.log(0, 1000).map_err(|error| format!("log page failed: {error}"))?,
        detail: session
            .commit_detail(&head)
            .map_err(|error| format!("commit detail failed: {error}"))?,
        medium_diff: RepoDiff::parse(
            &session
                .text_diff("HEAD~1", "HEAD", Some("medium.txt"))
                .map_err(|error| format!("medium diff failed: {error}"))?,
        )
        .map_err(|error| format!("medium diff parse failed: {error}"))?,
        small_diff: RepoDiff::parse(
            &session
                .text_diff("HEAD~1", "HEAD", Some("churn.txt"))
                .map_err(|error| format!("small diff failed: {error}"))?,
        )
        .map_err(|error| format!("small diff parse failed: {error}"))?,
    };

    let json = format!(
        "{{\"pid\":{},\"repo\":\"{}\",\"cold_start_ms\":{cold_start_ms:.3},\"status_ms\":{status_ms:.3},\
\"log100_ms\":{log_ms:.3},\"log1000_ms\":{log_1000_ms:.3},\"commit_detail_ms\":{detail_ms:.3},\
\"medium_diff_ms\":{medium_diff_ms:.3},\"small_diff_ms\":{small_diff_ms:.3},\"runs\":{runs},\
\"retained\":{{\"status_entries\":{},\"log_entries\":{},\"diff_lines\":{}}}}}",
        std::process::id(),
        escape(&repo.display().to_string()),
        pages.status.len(),
        pages.log.len(),
        pages.medium_diff.lines.len() + pages.small_diff.lines.len()
    );
    if let Some(file) = options.values.get("out") {
        let mut out = File::create(file).map_err(|error| format!("cannot create {file}: {error}"))?;
        out.write_all(json.as_bytes())
            .map_err(|error| format!("cannot write {file}: {error}"))?;
        out.write_all(b"\n").map_err(|error| format!("cannot write {file}: {error}"))?;
    }
    println!("{json}");
    println!("READY");
    std::io::stdout().flush().map_err(|error| format!("cannot flush stdout: {error}"))?;

    std::thread::sleep(Duration::from_millis(hold_ms as u64));
    std::hint::black_box(&pages.detail);
    std::hint::black_box(&pages);
    Ok(())
}

struct Pages {
    status: Vec<rebased_core::StatusEntry>,
    log: Vec<rebased_core::CommitSummary>,
    detail: rebased_core::CommitDetail,
    medium_diff: RepoDiff,
    small_diff: RepoDiff,
}

fn measure<T>(runs: usize, mut operation: impl FnMut() -> Result<T, rebased_core::RepoError>) -> (f64, T) {
    let mut samples = Vec::with_capacity(runs);
    let mut last = None;
    for _ in 0..runs {
        let started = Instant::now();
        let value = operation().expect("the measured read must succeed");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        last = Some(value);
    }
    samples.sort_by(|left, right| left.partial_cmp(right).expect("timings are finite"));
    let median = samples[samples.len() / 2];
    (median, last.expect("one run"))
}

/// Measure one full page walk of the commit log.
///
/// Each page asks `RepositorySession::log(start, limit)` for the same range the
/// Commit log surface requests. The runner writes one JSON line per page. The
/// page walk is sequential, so the numbers show the cost of a direct jump and
/// the cost of a step to the next page.
fn run_pages(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let repo = PathBuf::from(options.required("repo")?);
    let page = options.number("page", 2000)?.max(1);

    let session = RepositorySession::open(&repo).map_err(|error| format!("cannot open {}: {error}", repo.display()))?;
    let started = Instant::now();
    let total = session.commit_count().map_err(|error| format!("commit count failed: {error}"))?;
    let count_ms = started.elapsed().as_secs_f64() * 1000.0;

    let mut lines = Vec::new();
    lines.push(format!(
        "{{\"page\":\"summary\",\"total\":{total},\"page_size\":{page},\"commit_count_ms\":{count_ms:.3}}}"
    ));
    let mut start = 0usize;
    while start < total {
        let limit = page.min(total - start);
        let read = Instant::now();
        let rows = session
            .log(start, limit)
            .map_err(|error| format!("log page at {start} failed: {error}"))?;
        let ms = read.elapsed().as_secs_f64() * 1000.0;
        let first = rows.first().map(|row| row.oid.clone()).unwrap_or_default();
        let last = rows.last().map(|row| row.oid.clone()).unwrap_or_default();
        lines.push(format!(
            "{{\"page\":\"read\",\"start\":{start},\"limit\":{limit},\"rows\":{},\"ms\":{ms:.3},\
\"first_oid\":\"{first}\",\"last_oid\":\"{last}\"}}",
            rows.len()
        ));
        start += limit.max(1);
    }
    let text = lines.join("\n") + "\n";
    if let Some(file) = options.values.get("out") {
        std::fs::write(file, &text).map_err(|error| format!("cannot write {file}: {error}"))?;
    }
    print!("{text}");
    Ok(())
}

/// Build a query index, run one filtered page, and print one JSON line.
fn run_index(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let repo = PathBuf::from(options.required("repo")?);
    let out = PathBuf::from(options.required("out")?);
    let include_paths = options.values.contains_key("paths");
    let page = options.number("page", 20)?;
    let token = rebased_core::CancelToken::new();
    let build = rebased_core::QueryIndex::build(&repo, &out, include_paths, &token)?;
    let index = rebased_core::QueryIndex::open(&out)?;
    let filter = rebased_core::QueryFilter {
        author: options.values.get("author").cloned(),
        subject: options.values.get("subject").cloned(),
        path: options.values.get("path").cloned(),
    };
    let read = Instant::now();
    let result = index.query(&filter, 0, page, &token)?;
    let query_ms = read.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{{\"records\":{},\"bytes\":{},\"path_records\":{},\"path_bytes\":{},\"build_ms\":{:.3},\
\"matches\":{},\"page_rows\":{},\"query_ms\":{query_ms:.3},\"first_oid\":\"{}\"}}",
        build.records,
        build.bytes,
        build.path_records,
        build.path_bytes,
        build.build_ms,
        result.total_matches,
        result.records.len(),
        result.records.first().map(|record| record.oid.clone()).unwrap_or_default()
    );
    Ok(())
}

/// Read one text diff and report the cost of one hunk page.
fn run_diffpage(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let repo = PathBuf::from(options.required("repo")?);
    let old = options.required("old")?;
    let new = options.required("new")?;
    let path = options.values.get("path").map(String::as_str);
    let first = options.number("first", 0)?;
    let hunks = options.number("hunks", 5)?;

    let session = RepositorySession::open(&repo).map_err(|error| format!("cannot open {}: {error}", repo.display()))?;
    let read = Instant::now();
    let text = session
        .text_diff(old, new, path)
        .map_err(|error| format!("text diff failed: {error}"))?;
    let diff_ms = read.elapsed().as_secs_f64() * 1000.0;
    let diff_bytes = text.len();
    let started = Instant::now();
    let page = rebased_core::paged_hunks(&text, first, hunks);
    let page_ms = started.elapsed().as_secs_f64() * 1000.0;
    let high_water_kb = own_high_water_kb().unwrap_or(0);
    println!(
        "{{\"diff_bytes\":{diff_bytes},\"diff_ms\":{diff_ms:.3},\"total_hunks\":{},\"first_hunk\":{},\
\"page_hunks\":{},\"page_lines\":{},\"page_ms\":{page_ms:.3},\"own_peak_kb\":{high_water_kb}}}",
        page.total_hunks,
        page.first_hunk,
        page.hunks.len(),
        page.line_count()
    );
    Ok(())
}

/// Peak resident set of this process in KiB, from `/proc/self/status`.
fn own_high_water_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("VmHWM:") {
            return value.split_whitespace().next().and_then(|number| number.parse().ok());
        }
    }
    None
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
