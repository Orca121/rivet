//! M3 evidence runner for the P7 write and P8 local-remote scenarios.
//!
//! The runner uses a fresh repository for each P7 sample. The P8 samples use
//! one bare origin and two clones on the local file system. It prints a JSON
//! report with the median and p95 latency of each operation.
//!
//! Usage:
//!     m3_evidence [--runs 30] [--out report.json]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rebased_core::git_compat::init_repo;
use rebased_core::write_ops::{
    create_branch, create_commit, fetch_remote, merge_branch, pull_branch, push_branch, stage_path, switch_branch,
};

fn temp_path(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    std::env::temp_dir().join(format!("rebased_m3_{label}_{}_{count}_{nanos}", std::process::id()))
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(repo).args(args).output().expect("run git");
    assert!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn prepare(label: &str) -> PathBuf {
    let path = temp_path(label);
    init_repo(&path, None, None).expect("git init");
    git(&path, &["config", "user.name", "M3 Evidence"]);
    git(&path, &["config", "user.email", "evidence@example.invalid"]);
    git(&path, &["config", "core.autocrlf", "false"]);
    git(&path, &["config", "core.eol", "lf"]);
    path
}

fn base_commit(repo: &Path) {
    fs::write(repo.join("base.txt"), "base\n").expect("write base");
    stage_path(repo, "base.txt", false).expect("stage base");
    create_commit(repo, "base").expect("commit base");
}

fn branch(repo: &Path) -> String {
    git(repo, &["symbolic-ref", "--short", "HEAD"])
}

fn millis(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn summarize(name: &str, mut samples: Vec<f64>) -> String {
    samples.sort_by(|a, b| a.partial_cmp(b).expect("sample"));
    let count = samples.len();
    let median = samples[count / 2];
    let p95 = samples[(count * 95 / 100).min(count - 1)];
    format!(
        "\"{name}\": {{\"runs\": {count}, \"median_ms\": {median:.3}, \"p95_ms\": {p95:.3}, \"min_ms\": {:.3}, \"max_ms\": {:.3}}}",
        samples[0],
        samples[count - 1]
    )
}

fn p7(runs: usize) -> Vec<(String, Vec<f64>)> {
    let mut commit_samples = Vec::new();
    let mut branch_samples = Vec::new();
    let mut merge_samples = Vec::new();

    for index in 0..runs {
        let repo = prepare(&format!("p7_commit_{index}"));
        base_commit(&repo);
        fs::write(repo.join("work.txt"), format!("change {index}\n")).expect("write work");
        let start = Instant::now();
        stage_path(&repo, "work.txt", false).expect("stage");
        create_commit(&repo, "change").expect("commit");
        commit_samples.push(millis(start));
        let _ = fs::remove_dir_all(&repo);

        let repo = prepare(&format!("p7_branch_{index}"));
        base_commit(&repo);
        let name = format!("topic-{index}");
        let start = Instant::now();
        create_branch(&repo, &name, None).expect("create branch");
        switch_branch(&repo, &name).expect("switch branch");
        branch_samples.push(millis(start));
        let _ = fs::remove_dir_all(&repo);

        let repo = prepare(&format!("p7_merge_{index}"));
        base_commit(&repo);
        let main = branch(&repo);
        create_branch(&repo, "topic", None).expect("create topic");
        switch_branch(&repo, "topic").expect("switch topic");
        fs::write(repo.join("topic.txt"), "topic\n").expect("write topic");
        stage_path(&repo, "topic.txt", false).expect("stage topic");
        create_commit(&repo, "topic").expect("commit topic");
        switch_branch(&repo, &main).expect("switch back");
        let start = Instant::now();
        merge_branch(&repo, "topic", None).expect("merge topic");
        merge_samples.push(millis(start));
        let _ = fs::remove_dir_all(&repo);
    }

    vec![
        ("commit".to_string(), commit_samples),
        ("branch_create_switch".to_string(), branch_samples),
        ("merge".to_string(), merge_samples),
    ]
}

fn p8(runs: usize) -> Vec<(String, Vec<f64>)> {
    let origin = temp_path("p8_origin");
    let work = temp_path("p8_work");
    let clone = temp_path("p8_clone");
    let _ = fs::remove_dir_all(&origin);
    Command::new("git")
        .args(["init", "--bare", "--quiet"])
        .arg(&origin)
        .status()
        .expect("init bare");
    Command::new("git")
        .args(["-c", "core.autocrlf=false", "-c", "core.eol=lf", "clone", "--quiet"])
        .arg(&origin)
        .arg(&work)
        .status()
        .expect("clone work");
    git(&work, &["config", "user.name", "M3 Evidence"]);
    git(&work, &["config", "user.email", "evidence@example.invalid"]);
    fs::write(work.join("base.txt"), "base\n").expect("write base");
    stage_path(&work, "base.txt", false).expect("stage base");
    create_commit(&work, "base").expect("commit base");
    let name = branch(&work);
    push_branch(&work, "origin", &name).expect("push base");
    git(&origin, &["symbolic-ref", "HEAD", &format!("refs/heads/{name}")]);
    Command::new("git")
        .args(["-c", "core.autocrlf=false", "-c", "core.eol=lf", "clone", "--quiet"])
        .arg(&origin)
        .arg(&clone)
        .status()
        .expect("clone reader");
    git(&clone, &["config", "user.name", "M3 Evidence"]);
    git(&clone, &["config", "user.email", "evidence@example.invalid"]);

    let mut push_samples = Vec::new();
    let mut fetch_samples = Vec::new();
    let mut pull_samples = Vec::new();

    for index in 0..runs {
        fs::write(work.join("change.txt"), format!("change {index}\n")).expect("write change");
        stage_path(&work, "change.txt", false).expect("stage change");
        create_commit(&work, "change").expect("commit change");
        let start = Instant::now();
        push_branch(&work, "origin", &name).expect("push");
        push_samples.push(millis(start));

        let start = Instant::now();
        fetch_remote(&clone, "origin").expect("fetch");
        fetch_samples.push(millis(start));

        let start = Instant::now();
        pull_branch(&clone, "origin", &name).expect("pull");
        pull_samples.push(millis(start));
    }

    let _ = fs::remove_dir_all(&origin);
    let _ = fs::remove_dir_all(&work);
    let _ = fs::remove_dir_all(&clone);

    vec![
        ("push".to_string(), push_samples),
        ("fetch".to_string(), fetch_samples),
        ("pull".to_string(), pull_samples),
    ]
}

fn main() {
    let mut runs = 30usize;
    let mut out: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--runs" => runs = args.next().and_then(|value| value.parse().ok()).expect("--runs number"),
            "--out" => out = args.next().map(PathBuf::from),
            other => panic!("unknown argument: {other}"),
        }
    }

    let mut rows = Vec::new();
    for (name, samples) in p7(runs) {
        rows.push(summarize(&name, samples));
    }
    for (name, samples) in p8(runs) {
        rows.push(summarize(&name, samples));
    }

    let git_version = Command::new("git").arg("--version").output().expect("git version");
    let report = format!(
        "{{\n  \"git\": \"{}\",\n  \"runs\": {runs},\n  {}\n}}\n",
        String::from_utf8_lossy(&git_version.stdout).trim().replace('"', ""),
        rows.join(",\n  ")
    );
    match out {
        Some(path) => {
            fs::write(&path, &report).expect("write report");
            println!("{}", path.display());
        }
        None => print!("{report}"),
    }
}
