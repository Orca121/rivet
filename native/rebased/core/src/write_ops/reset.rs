use super::*;
use recovery::{fingerprint, worktree_git_dir};
use std::collections::BTreeSet;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    Soft,
    #[default]
    Mixed,
    Hard,
    Keep,
}

impl ResetMode {
    pub const ALL: [Self; 4] = [Self::Soft, Self::Mixed, Self::Hard, Self::Keep];

    pub fn name(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Mixed => "mixed",
            Self::Hard => "hard",
            Self::Keep => "keep",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResetReview {
    repo: PathBuf,
    target: String,
    head: String,
    branch: Option<String>,
    index: u64,
    tracked: u64,
    staged: usize,
    unstaged: usize,
}

impl ResetReview {
    pub fn read(repo: &Path, target: &str) -> Result<Self, String> {
        if !matches!(target.len(), 40 | 64)
            || !target.bytes().all(|b| b.is_ascii_hexdigit())
            || git_stdout(repo, &["rev-parse", "--verify", &format!("{target}^{{commit}}")])? != target
        {
            return Err("Select a commit from this repository.".into());
        }
        let dir = worktree_git_dir(repo)?;
        if PendingOperation::read(repo)?.is_some()
            || ["rebase-apply", "sequencer", "index.lock", "BISECT_START"]
                .iter()
                .any(|name| dir.join(name).exists())
        {
            return Err("Finish the active Git operation before resetting.".into());
        }
        let status = run_git(
            repo,
            &[
                "status",
                "--porcelain=v2",
                "--branch",
                "--no-ahead-behind",
                "--no-renames",
                "-uno",
                "-z",
            ],
        )?;
        if !status.status.success() {
            return Err(String::from_utf8_lossy(&status.stderr).trim().into());
        }
        let mut head = None;
        let mut branch = None;
        let (mut staged, mut unstaged) = (0, 0);
        for line in status.stdout.split(|&b| b == 0) {
            if let Some(id) = line.strip_prefix(b"# branch.oid ") {
                head = Some(std::str::from_utf8(id).map_err(|e| e.to_string())?.to_owned());
            } else if let Some(name) = line.strip_prefix(b"# branch.head ") {
                branch = Some(std::str::from_utf8(name).map_err(|e| e.to_string())?.to_owned());
            } else if line.starts_with(b"u ") {
                return Err("Resolve conflicts before resetting.".into());
            } else if let [b'1', b' ', x, y, ..] = line {
                staged += usize::from(*x != b'.');
                unstaged += usize::from(*y != b'.');
            }
        }
        let head = head
            .filter(|id| id.len() == target.len())
            .ok_or("Cannot read the current commit.")?;
        let name = branch.ok_or("Cannot read the current branch.")?;
        let branch = (name != "(detached)").then_some(name);
        let index = fingerprint(repo, &["--cached", "--raw", "--no-abbrev"])?;
        let tracked = fingerprint(repo, &["--binary", "--full-index", "--unified=0"])?;
        Ok(Self {
            repo: repo.into(),
            target: target.into(),
            head,
            branch,
            index,
            tracked,
            staged,
            unstaged,
        })
    }

    pub fn source(&self) -> String {
        self.branch.clone().unwrap_or_else(|| format!("HEAD ({})", &self.head[..8]))
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.staged, self.unstaged)
    }

    pub fn confirm(self, mode: ResetMode) -> Result<(), String> {
        if matches!(mode, ResetMode::Hard | ResetMode::Keep) {
            protect_untracked(&self.repo, &self.target)?;
        }
        if Self::read(&self.repo, &self.target)? != self {
            return Err("The branch, index or files changed. Review the reset again.".into());
        }
        git_ok(&self.repo, &["reset", &format!("--{}", mode.name()), &self.target, "--"])
    }
}

fn paths(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = run_git(repo, args)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().into());
    }
    Ok(out.stdout)
}

#[cfg(windows)]
fn key(path: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    Ok(std::str::from_utf8(path)
        .map_err(|e| e.to_string())?
        .to_lowercase()
        .into_bytes()
        .into())
}

#[cfg(not(windows))]
fn key(path: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    Ok(path.into())
}

fn protect_untracked(repo: &Path, target: &str) -> Result<(), String> {
    protect_paths(repo, "Reset", &["ls-tree", "-r", "--name-only", "-z", target])
}

pub(super) fn protect_paths(repo: &Path, operation: &str, args: &[&str]) -> Result<(), String> {
    let raw = paths(repo, &["ls-files", "--others", "-z"])?;
    let mut files = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    for path in raw.split(|&c| c == 0).filter(|p| !p.is_empty()) {
        let path = path.strip_suffix(b"/").unwrap_or(path);
        files.insert(key(path)?);
        for i in slashes(path) {
            dirs.insert(key(&path[..i])?);
        }
    }
    if files.is_empty() {
        return Ok(());
    }
    let tree = paths(repo, args)?;
    for name in tree.split(|&c| c == 0).filter(|p| !p.is_empty()) {
        let path = key(name)?;
        if files.contains(&path) || dirs.contains(&path) || slashes(&path).any(|i| files.contains(&path[..i])) {
            return Err(format!(
                "{operation} could overwrite an untracked or ignored file at {}. Move it first.",
                String::from_utf8_lossy(name)
            ));
        }
    }
    Ok(())
}

fn slashes(path: &[u8]) -> impl Iterator<Item = usize> + '_ {
    path.iter().enumerate().filter_map(|(i, &c)| (c == b'/').then_some(i))
}
