use super::{conflicted_paths, fs, git_stdout, run_git_with_env, Path, PathBuf, Stdio};
use std::hash::{DefaultHasher, Hasher};
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    Rebase,
    Merge,
    CherryPick,
    Revert,
}

impl OperationKind {
    fn command(self) -> &'static str {
        match self {
            Self::Rebase => "rebase",
            Self::Merge => "merge",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

/// The Git operation that was visible when the user chose an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOperation {
    pub kind: OperationKind,
    pub branch: Option<String>,
    pub progress: Option<(u32, u32)>,
    repo: PathBuf,
    git_dir: PathBuf,
    head: String,
    markers: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbortReview {
    operation: PendingOperation,
    staged: u64,
    tracked: u64,
}

fn read_marker(dir: &Path, name: &str) -> Result<Option<String>, String> {
    let path = dir.join(name);
    let meta = match fs::symlink_metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.to_string()),
        Ok(meta) => meta,
    };
    if !meta.is_file() || meta.len() > 8192 {
        return Err(format!("Invalid Git state file {name}"));
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    Ok(Some(text.trim().to_owned()))
}

pub(super) fn worktree_git_dir(repo: &Path) -> Result<PathBuf, String> {
    let dir = repo.join(".git");
    if dir.is_dir() && std::env::var_os("GIT_DIR").is_none() {
        return Ok(dir);
    }
    git_stdout(repo, &["rev-parse", "--absolute-git-dir"]).map(PathBuf::from)
}

impl PendingOperation {
    pub fn read(repo: &Path) -> Result<Option<Self>, String> {
        let git_dir = worktree_git_dir(repo)?;
        let merge = git_dir.join("rebase-merge");
        let apply = git_dir.join("rebase-apply");
        let mut progress = None;
        let mut branch = None;
        let mut markers = Vec::new();
        let kind = if merge.is_dir() || apply.join("rebasing").is_file() {
            let (dir, current, total) = if merge.is_dir() {
                (&merge, "msgnum", "end")
            } else {
                (&apply, "next", "last")
            };
            let step = read_marker(dir, current)?.and_then(|s| s.parse::<u32>().ok());
            let count = read_marker(dir, total)?.and_then(|s| s.parse::<u32>().ok());
            progress = step.zip(count);
            let name = read_marker(dir, "head-name")?;
            branch = name.as_deref().and_then(|n| n.strip_prefix("refs/heads/")).map(str::to_owned);
            markers.push(name);
            for name in ["orig-head", "onto", "stopped-sha", "original-commit"] {
                markers.push(read_marker(dir, name)?);
            }
            OperationKind::Rebase
        } else {
            let mut found = None;
            for (name, op) in [
                ("MERGE_HEAD", OperationKind::Merge),
                ("CHERRY_PICK_HEAD", OperationKind::CherryPick),
                ("REVERT_HEAD", OperationKind::Revert),
            ] {
                if let Some(value) = read_marker(&git_dir, name)? {
                    found = Some(op);
                    markers.push(Some(value));
                    break;
                }
            }
            let Some(op) = found else { return Ok(None) };
            markers.push(read_marker(&git_dir, "sequencer/head")?);
            op
        };
        let head = git_stdout(repo, &["rev-parse", "--verify", "HEAD"])?;
        let symbolic = read_marker(&git_dir, "HEAD")?;
        if branch.is_none() {
            branch = symbolic
                .as_deref()
                .and_then(|n| n.strip_prefix("ref: refs/heads/"))
                .map(str::to_owned);
        }
        markers.push(symbolic);
        Ok(Some(Self {
            kind,
            branch,
            progress,
            repo: repo.to_path_buf(),
            git_dir,
            head,
            markers,
        }))
    }

    fn require_current(&self) -> Result<(), String> {
        if Self::read(&self.repo)?.as_ref() != Some(self) {
            return Err("The Git operation changed. Refresh before continuing.".into());
        }
        Ok(())
    }

    fn run(&self, action: &str) -> Result<(), String> {
        self.require_current()?;
        let cmd = self.kind.command();
        let out = if self.kind == OperationKind::Rebase && action == "--continue" {
            super::rebase::resume(&self.repo, &self.git_dir)?
        } else {
            run_git_with_env(&self.repo, &[cmd, action], &[("GIT_EDITOR", "true"), ("GIT_TERMINAL_PROMPT", "0")])?
        };
        if !out.status.success() {
            return Err(format!("git {cmd} {action}: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(())
    }

    /// Continue with Git's prepared message only after every resolution has been staged.
    pub fn resume(&self) -> Result<(), String> {
        if !conflicted_paths(&self.repo)?.is_empty() {
            return Err("Resolve and stage the remaining conflicts first.".into());
        }
        self.run("--continue")
    }

    pub fn review_abort(&self) -> Result<AbortReview, String> {
        self.require_current()?;
        let staged = fingerprint(&self.repo, &["--cached", "--raw", "--no-abbrev"])?;
        let tracked = fingerprint(&self.repo, &["--binary", "--full-index", "--unified=0"])?;
        self.require_current()?;
        Ok(AbortReview {
            operation: self.clone(),
            staged,
            tracked,
        })
    }
}

impl AbortReview {
    pub fn confirm(self) -> Result<(), String> {
        if self.operation.review_abort()? != self {
            return Err("The index or tracked files changed. Review the abort again.".into());
        }
        self.operation.run("--abort")
    }
}

/// Compare live changes without saving patches or loading entire diffs into memory.
pub(super) fn fingerprint(repo: &Path, flags: &[&str]) -> Result<u64, String> {
    let mut child = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .args(["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames"])
        .args(flags)
        .args(["HEAD", "--"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().expect("piped git diff");
    let mut hasher = DefaultHasher::new();
    let mut block = [0u8; 16 * 1024];
    loop {
        match stdout.read(&mut block) {
            Ok(0) => break,
            Ok(n) => hasher.write(&block[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    }
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("Cannot inspect pending changes.".into());
    }
    Ok(hasher.finish())
}
