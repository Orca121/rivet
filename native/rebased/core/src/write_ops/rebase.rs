use super::*;
use crate::CommitSummary;
use std::collections::{HashMap, HashSet};

mod messages;
pub(super) use messages::{resume, run};

#[derive(Debug)]
pub struct RebaseReview {
    repo: PathBuf,
    head: String,
    branch: String,
    commits: Vec<CommitSummary>,
    messages: HashMap<String, String>,
}

fn source(repo: &Path) -> Result<(String, String), String> {
    let dir = recovery::worktree_git_dir(repo)?;
    if PendingOperation::read(repo)?.is_some()
        || ["rebase-apply", "sequencer", "index.lock", "BISECT_START"]
            .iter()
            .any(|name| dir.join(name).exists())
    {
        return Err("Finish the active Git operation before rebasing.".into());
    }
    let status = git_stdout(repo, &["status", "--porcelain=v2", "--branch", "--no-ahead-behind", "-uno", "-z"])?;
    let (mut head, mut branch) = (None, None);
    for line in status.split_terminator('\0') {
        if let Some(id) = line.strip_prefix("# branch.oid ") {
            head = Some(id);
        } else if let Some(name) = line.strip_prefix("# branch.head ") {
            branch = Some(name);
        } else if !line.starts_with("# ") {
            return Err("Commit or stash tracked changes before rebasing.".into());
        }
    }
    let head = head.filter(|id| valid_oid(id)).ok_or("There is no current commit.")?;
    let branch = branch
        .filter(|name| *name != "(detached)")
        .ok_or("Check out a branch before rebasing.")?;
    Ok((head.into(), branch.into()))
}

fn valid_oid(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn linear_suffix(commits: &mut Vec<CommitSummary>) {
    if let Some(i) = commits.iter().rposition(|c| c.parents.len() > 1) {
        commits.drain(..=i);
    }
}

fn verify_root(repo: &Path, commits: &[CommitSummary]) -> Result<(), String> {
    if commits[0].parents.is_empty() && git_stdout(repo, &["rev-parse", "--is-shallow-repository"])? == "true" {
        return Err("Fetch the missing history before rebasing this range.".into());
    }
    Ok(())
}

impl RebaseReview {
    /// Include the selected commit and its successors on the current branch.
    pub fn read(repo: &Path, from: Option<&str>) -> Result<Self, String> {
        let (head, branch) = source(repo)?;
        let mut range = None;
        if let Some(id) = from {
            if !valid_oid(id) || !run_git(repo, &["merge-base", "--is-ancestor", id, &head])?.status.success() {
                return Err("Select a commit on the current branch.".into());
            }
            let parents = git_stdout(repo, &["log", "-1", "--format=%P", "--no-show-signature", id, "--"])?;
            range = Some(match parents.split_whitespace().next() {
                Some(base) => format!("{base}..{head}"),
                None => head.clone(),
            });
        }
        let mut commits = crate::repo::rebase_log(repo, &head, range.as_deref()).map_err(|e| e.to_string())?;
        if from.is_none() {
            linear_suffix(&mut commits);
        }
        if commits.is_empty()
            || commits.iter().any(|c| c.parents.len() > 1)
            || from.is_some_and(|id| id != commits[0].oid)
            || commits.last().is_none_or(|c| c.oid != head)
            || commits.windows(2).any(|pair| pair[1].parents.first() != Some(&pair[0].oid))
        {
            return Err("Select a linear range after the last merge.".into());
        }
        verify_root(repo, &commits)?;
        Ok(Self {
            repo: repo.to_owned(),
            head,
            branch,
            commits,
            messages: HashMap::new(),
        })
    }

    pub fn prepend_earlier(&mut self) -> Result<usize, String> {
        let base = self.base().ok_or("The plan already starts at the root commit.")?;
        let mut earlier = crate::repo::rebase_log(&self.repo, base, None).map_err(|e| e.to_string())?;
        linear_suffix(&mut earlier);
        if earlier.last().is_none_or(|c| c.oid != base) {
            return Err("The preceding commit is a merge. Choose a linear range.".into());
        }
        verify_root(&self.repo, &earlier)?;
        let count = earlier.len();
        earlier.append(&mut self.commits);
        self.commits = earlier;
        Ok(count)
    }

    pub fn commits(&self) -> &[CommitSummary] {
        &self.commits
    }

    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub fn base(&self) -> Option<&str> {
        self.commits[0].parents.first().map(String::as_str)
    }

    pub fn reworded(&self, oid: &str) -> Option<&str> {
        self.messages.get(oid).map(String::as_str)
    }

    pub fn message(&self, oid: &str) -> Result<String, String> {
        if let Some(draft) = self.reworded(oid) {
            return Ok(draft.to_owned());
        }
        if !self.commits.iter().any(|c| c.oid == oid) {
            return Err("The commit is outside this rebase plan.".into());
        }
        let output = run_git(&self.repo, &["log", "-1", "--no-show-signature", "--format=%B", oid, "--"])?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().into());
        }
        let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
        Ok(text.trim_end_matches(['\r', '\n']).replace("\r\n", "\n"))
    }

    pub fn reword(&mut self, oid: &str, message: &str) -> Result<(), String> {
        if !self.commits.iter().any(|c| c.oid == oid) {
            return Err("The commit is outside this rebase plan.".into());
        }
        if message.trim().is_empty() || message.contains('\0') {
            return Err("Enter a non-empty commit message without NUL characters.".into());
        }
        self.messages.insert(oid.to_owned(), message.replace("\r\n", "\n"));
        Ok(())
    }

    pub fn validate(&self, steps: &[RebaseStep]) -> Result<(), String> {
        let mut expected: HashSet<_> = self.commits.iter().map(|c| c.oid.as_str()).collect();
        let mut kept = false;
        for step in steps {
            if !expected.remove(step.oid.as_str()) {
                return Err("The plan repeats a commit or includes another range.".into());
            }
            match step.action {
                RebaseAction::Drop => {}
                RebaseAction::Squash | RebaseAction::Fixup if !kept => {
                    return Err("Keep a preceding commit before using Squash or Fixup.".into());
                }
                RebaseAction::Reword if !self.messages.contains_key(&step.oid) => {
                    return Err("A new commit message is required for Reword.".into());
                }
                _ => kept = true,
            }
        }
        if !expected.is_empty() || !kept {
            return Err("Review all commits and keep at least one.".into());
        }
        Ok(())
    }

    pub fn confirm(self, steps: &[RebaseStep]) -> Result<RebaseOutcome, String> {
        self.validate(steps)?;
        let range = self.base().map(|base| format!("{base}..{}", self.head));
        reset::protect_paths(
            &self.repo,
            "Rebase",
            &[
                "log",
                "--no-show-signature",
                "--root",
                "--name-only",
                "-z",
                "--no-renames",
                "--format=",
                range.as_deref().unwrap_or(&self.head),
                "--",
            ],
        )?;
        let (head, branch) = source(&self.repo)?;
        if head != self.head || branch != self.branch {
            return Err("The current branch or its tip changed. Review the rebase again.".into());
        }
        apply_rebase(&self.repo, self.base(), steps, &self.messages)
    }
}
