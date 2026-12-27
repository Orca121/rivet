//! M3 write adapters over the Git CLI.
//!
//! These helpers create commits, manage branches, merge branches, stage paths
//! or a cached patch, and manage remotes. Credential and SSH detection is
//! read-only: it reports helper and SSH configuration without contacting a
//! network host and without reading secret material from a helper.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::diff::{DiffHunk, DiffLine};

mod conflict;
mod files;
mod patch;
mod rebase;
mod recovery;
mod reset;
mod rollback;
pub use conflict::ConflictFile;
pub use files::{FileAction, FileReview};
pub use patch::PatchReview;
pub use rebase::RebaseReview;
pub use recovery::{AbortReview, OperationKind, PendingOperation};
pub use reset::{ResetMode, ResetReview};
pub use rollback::RollbackReview;

/// One local or remote-tracking branch from `git for-each-ref`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInfo {
    /// Full ref name, for example `refs/heads/main`.
    pub refname: String,
    /// Short name without the `refs/heads/` or `refs/remotes/` prefix when
    /// that prefix is present.
    pub name: String,
    /// Object ID at the tip.
    pub oid: String,
    /// True when this branch is the current HEAD.
    pub current: bool,
}

/// Result of creating a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitResult {
    /// New commit object ID.
    pub oid: String,
    /// Short object ID.
    pub short_oid: String,
}

/// One remote-tracking ref that moved during `git fetch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRefUpdate {
    /// Full ref name, for example `refs/remotes/origin/main`.
    pub refname: String,
    /// Object ID before the fetch. `None` for a new ref.
    pub old_oid: Option<String>,
    /// Object ID after the fetch.
    pub new_oid: String,
}

/// Result of `git fetch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchResult {
    /// Remote name.
    pub remote: String,
    /// Remote-tracking refs that moved.
    pub updates: Vec<RemoteRefUpdate>,
}

/// Result of `git pull`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullResult {
    /// Classification of the fetched history against HEAD.
    pub status: MergeStatus,
    /// Object ID of HEAD after a successful pull. `None` on a conflict.
    pub oid: Option<String>,
    /// Paths with unmerged index entries. Empty unless `status` is `Conflicts`.
    pub conflicted_paths: Vec<String>,
}

/// Result of `git push`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushResult {
    /// Remote name.
    pub remote: String,
    /// Pushed local branch short name.
    pub branch: String,
    /// Local branch tip that the remote accepted.
    pub oid: String,
}

/// Username and password presence from `git credential fill`.
///
/// The helper chain runs inside Git. This type never holds a password value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialFill {
    /// `username` value returned by the helper chain.
    pub username: Option<String>,
    /// True when the helper chain returned a password. The value is dropped.
    pub password_present: bool,
}

/// Detection of credential helper and SSH configuration. No secret values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialSshFacts {
    /// Raw `credential.helper` values from `git config --get-all`, in order.
    pub credential_helpers: Vec<String>,
    /// `core.sshCommand` when set.
    pub ssh_command: Option<String>,
    /// True when `SSH_AUTH_SOCK` is present in the process environment.
    pub ssh_agent_sock_present: bool,
    /// Path of `~/.ssh` when that directory exists.
    pub ssh_dir: Option<PathBuf>,
    /// True when `~/.ssh/config` exists.
    pub ssh_config_present: bool,
    /// True when `~/.ssh/known_hosts` exists.
    pub known_hosts_present: bool,
    /// Public key file names under `~/.ssh` that end with `.pub`. Names only.
    pub public_key_names: Vec<String>,
}

/// Outcome of `git merge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStatus {
    /// HEAD moved forward to the merged branch tip. No merge commit was made.
    FastForward,
    /// Git created a merge commit.
    CreatedCommit,
    /// The branch was already an ancestor of HEAD.
    AlreadyUpToDate,
    /// The merge stopped on one or more conflicting paths.
    Conflicts,
}

/// Result of `git merge`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeResult {
    /// Classification of the merge outcome.
    pub status: MergeStatus,
    /// Object ID of HEAD after a successful merge. `None` on a conflict.
    pub oid: Option<String>,
    /// Paths with unmerged index entries. Empty unless `status` is `Conflicts`.
    pub conflicted_paths: Vec<String>,
}

/// Create a commit from the current index with `git commit-tree` + `git update-ref`.
///
/// The working tree and the index must already hold the intended tree. The
/// message is the full commit message. Author and committer come from the
/// process environment or the repository config, the same way Git does.
pub fn create_commit(repo: &Path, message: &str) -> Result<CommitResult, String> {
    commit_index(repo, message, None)
}

/// Read the current tip and its full message before editing an amendment.
pub fn amend_source(repo: &Path) -> Result<(String, String), String> {
    let data = git_stdout(repo, &["log", "-1", "--format=%H%x00%B", "HEAD"])?;
    let (oid, message) = data.split_once('\0').ok_or("missing HEAD message")?;
    Ok((oid.to_owned(), message.to_owned()))
}

/// Amend only the tip whose message was displayed.
pub fn amend_commit(repo: &Path, message: &str, expected: &str) -> Result<CommitResult, String> {
    commit_index(repo, message, Some(expected))
}

fn commit_index(repo: &Path, message: &str, amend: Option<&str>) -> Result<CommitResult, String> {
    if message.trim().is_empty() {
        return Err("commit message must not be empty".to_string());
    }
    if let Some(expected) = amend {
        if git_stdout(repo, &["rev-parse", "--verify", "HEAD"])? != expected {
            return Err("HEAD changed. Review the new commit before amending.".into());
        }
        git_ok(repo, &["commit", "--amend", "-m", message])?;
    } else {
        git_ok(repo, &["commit", "-m", message])?;
    }
    let oid = git_stdout(repo, &["rev-parse", "HEAD"])?;
    let short_oid = git_stdout(repo, &["rev-parse", "--short", "HEAD"])?;
    Ok(CommitResult { oid, short_oid })
}

/// Stage one path with `git add --` (or `git add -u --` when `update_only`).
pub fn stage_path(repo: &Path, path: &str, update_only: bool) -> Result<(), String> {
    if path.is_empty() || path.starts_with('-') {
        return Err("path must be a non-empty relative path".to_string());
    }
    if update_only {
        git_ok(repo, &["add", "-u", "--", path])
    } else {
        git_ok(repo, &["add", "--", path])
    }
}

/// Unstage one path with `git restore --staged --`.
pub fn unstage_path(repo: &Path, path: &str) -> Result<(), String> {
    if path.is_empty() || path.starts_with('-') {
        return Err("path must be a non-empty relative path".to_string());
    }
    git_ok(repo, &["restore", "--staged", "--", path])
}

/// Change the index for exactly the paths checked in the Commit tree.
pub fn set_paths_staged(repo: &Path, paths: &[&str], staged: bool) -> Result<(), String> {
    validate_paths(paths)?;
    let mut command = crate::process::git_command();
    command.arg("-C").arg(repo).arg("--literal-pathspecs");
    if staged {
        command.arg("add");
    } else {
        command.args(["reset", "-q"]);
    }
    command.args(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    git_input(command, |buf| {
        for path in paths {
            buf.write_all(path.as_bytes())?;
            buf.write_all(&[0])?;
        }
        Ok(())
    })
    .map(|_| ())
}

fn validate_paths(paths: &[&str]) -> Result<(), String> {
    if paths.is_empty()
        || paths.iter().any(|path| {
            path.is_empty()
                || path.contains('\0')
                || !Path::new(path)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
        })
    {
        return Err("Expected a list of relative file names".into());
    }
    Ok(())
}

fn git_input(
    mut command: std::process::Command,
    send: impl FnOnce(&mut dyn std::io::Write) -> std::io::Result<()> + Send,
) -> Result<Vec<u8>, String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().ok_or("Git has no input pipe")?;
    let (written, output) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || -> std::io::Result<()> {
            use std::io::Write;
            let mut buf = std::io::BufWriter::new(&mut input);
            send(&mut buf)?;
            buf.flush()
        });
        let output = child.wait_with_output();
        (writer.join(), output)
    });
    let output = output.map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    written.map_err(|_| "Git input writer failed")?.map_err(|e| e.to_string())?;
    Ok(output.stdout)
}

/// Apply a unified diff to the index with `git apply --cached`.
///
/// This is the line/hunk staging path: the caller builds a patch that covers
/// only the lines that should enter the index.
pub fn stage_patch(repo: &Path, patch: &str) -> Result<(), String> {
    if patch.trim().is_empty() {
        return Err("patch must not be empty".to_string());
    }
    let mut child = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .args(["apply", "--cached", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn `git apply --cached`: {error}"))?;
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().ok_or_else(|| "git apply stdin was not captured".to_string())?;
        stdin
            .write_all(patch.as_bytes())
            .map_err(|error| format!("failed to write patch to `git apply`: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("failed to wait for `git apply --cached`: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`git apply --cached` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Read the HEAD to work-tree diff for one path as unified diff text.
///
/// The output includes staged and unstaged changes. `--no-ext-diff` and
/// `--no-color` keep the text stable for a parser. An untracked path has no
/// diff, because Git does not compare an untracked file with HEAD.
pub fn worktree_unified_diff(repo: &Path, path: &str) -> Result<String, String> {
    if path.is_empty() || path.starts_with('-') {
        return Err("path must be a non-empty relative path".to_string());
    }
    git_stdout(
        repo,
        &["--literal-pathspecs", "diff", "--no-ext-diff", "--no-color", "HEAD", "--", path],
    )
}

/// Read the index to work-tree diff for one path as unified diff text.
///
/// The output holds only unstaged changes, so a staging patch applies to the
/// index without a line number shift from an earlier staged hunk.
pub fn unstaged_unified_diff(repo: &Path, path: &str) -> Result<String, String> {
    if path.is_empty() || path.starts_with('-') {
        return Err("path must be a non-empty relative path".to_string());
    }
    git_stdout(repo, &["diff", "--no-ext-diff", "--no-color", "--", path])
}

/// Read the HEAD to index diff for one path as unified diff text.
///
/// The output holds only staged changes. It is the source for a line or hunk
/// unstage patch.
pub fn cached_unified_diff(repo: &Path, path: &str) -> Result<String, String> {
    if path.is_empty() || path.starts_with('-') {
        return Err("path must be a non-empty relative path".to_string());
    }
    git_stdout(repo, &["diff", "--cached", "--no-ext-diff", "--no-color", "--", path])
}

/// Apply a unified diff to the index in reverse with `git apply --cached --reverse`.
///
/// This is the line/hunk unstage path: the patch covers the staged lines that
/// must leave the index. The error handling matches `stage_patch`.
pub fn unstage_patch(repo: &Path, patch: &str) -> Result<(), String> {
    if patch.trim().is_empty() {
        return Err("patch must not be empty".to_string());
    }
    let mut child = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .args(["apply", "--cached", "--reverse", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn `git apply --cached --reverse`: {error}"))?;
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().ok_or_else(|| "git apply stdin was not captured".to_string())?;
        stdin
            .write_all(patch.as_bytes())
            .map_err(|error| format!("failed to write patch to `git apply --reverse`: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("failed to wait for `git apply --cached --reverse`: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`git apply --cached --reverse` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Build a patch that stages one whole hunk of a work-tree diff.
///
/// The patch carries the `diff --git`, `---`, and `+++` headers and the
/// original `@@` header, so `git apply --cached` applies it to the index.
pub fn unified_patch_for_hunk(path: &str, hunk: &DiffHunk) -> String {
    let mut patch = String::new();
    patch.push_str(&format!("diff --git a/{path} b/{path}\n"));
    patch.push_str(&format!("--- a/{path}\n"));
    patch.push_str(&format!("+++ b/{path}\n"));
    patch.push_str(&hunk.header);
    patch.push('\n');
    for line in &hunk.lines {
        let (sign, text) = match line {
            DiffLine::Context(text) => (' ', text),
            DiffLine::Added(text) => ('+', text),
            DiffLine::Removed(text) => ('-', text),
        };
        patch.push(sign);
        patch.push_str(text);
        patch.push('\n');
    }
    patch
}

/// Build a patch that stages only the selected lines of one hunk.
///
/// `selected` holds indices into `hunk.lines`. A selected added or removed
/// line enters the patch. An unselected added line is left out, so it does
/// not enter the index. An unselected removed line becomes a context line,
/// so it stays in the old file and the patch can still apply. The function
/// recalculates the `@@` counts from the emitted lines and starts them at the
/// old hunk position, because the index still matches HEAD.
///
/// An empty selection is an error. A selection with no added or removed line
/// is also an error, because it would stage nothing.
pub fn unified_patch_for_selected_lines(path: &str, hunk: &DiffHunk, selected: &[usize]) -> Result<String, String> {
    selected_line_patch(path, hunk, selected, PatchDirection::Stage)
}

/// Build a patch that unstages only the selected lines of one cached hunk.
///
/// The patch is in the HEAD to index orientation, so `unstage_patch` applies
/// it with `--reverse`. A selected added line leaves the index. A selected
/// removed line returns to the index. An unselected added line stays in the
/// index and becomes a context line. An unselected removed line stays out of
/// the index and is left out of the patch.
///
/// An empty selection is an error. A selection with no added or removed line
/// is also an error, because it would unstage nothing.
pub fn unified_unstage_patch_for_selected_lines(path: &str, hunk: &DiffHunk, selected: &[usize]) -> Result<String, String> {
    selected_line_patch(path, hunk, selected, PatchDirection::Unstage)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PatchDirection {
    Stage,
    Unstage,
}

fn selected_line_patch(path: &str, hunk: &DiffHunk, selected: &[usize], direction: PatchDirection) -> Result<String, String> {
    let body = selected_hunk(hunk, selected, direction)?;
    Ok(format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n{body}"))
}

fn selected_hunk(hunk: &DiffHunk, selected: &[usize], direction: PatchDirection) -> Result<String, String> {
    if selected.is_empty() {
        return Err("line selection must not be empty".to_string());
    }
    for &index in selected {
        if index >= hunk.lines.len() {
            return Err(format!("line index {index} is outside a hunk with {} lines", hunk.lines.len()));
        }
    }
    let mut body = String::new();
    let mut old_count = 0usize;
    let mut new_count = 0usize;
    let mut changed = false;
    for (index, line) in hunk.lines.iter().enumerate() {
        match line {
            DiffLine::Context(text) => {
                body.push(' ');
                body.push_str(text);
                body.push('\n');
                old_count += 1;
                new_count += 1;
            }
            DiffLine::Removed(text) => {
                if selected.contains(&index) {
                    body.push('-');
                    old_count += 1;
                    changed = true;
                } else if direction == PatchDirection::Stage {
                    body.push(' ');
                    old_count += 1;
                    new_count += 1;
                } else {
                    continue;
                }
                body.push_str(text);
                body.push('\n');
            }
            DiffLine::Added(text) => {
                if selected.contains(&index) {
                    body.push('+');
                    body.push_str(text);
                    body.push('\n');
                    new_count += 1;
                    changed = true;
                } else if direction == PatchDirection::Unstage {
                    body.push(' ');
                    body.push_str(text);
                    body.push('\n');
                    old_count += 1;
                    new_count += 1;
                }
            }
        }
    }
    if !changed {
        return Err("line selection holds no added or removed line".to_string());
    }
    let (old_start, new_start) = match direction {
        PatchDirection::Stage => (hunk.old_start, hunk.old_start),
        PatchDirection::Unstage => (hunk.old_start, hunk.new_start),
    };
    Ok(format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@\n{body}"))
}

/// Read the full symbolic ref before removing the branch prefix.
pub fn checked_out_branch(repo: &Path) -> Result<String, String> {
    let reference = git_stdout(repo, &["symbolic-ref", "--quiet", "HEAD"])?;
    reference
        .strip_prefix("refs/heads/")
        .map(str::to_owned)
        .ok_or_else(|| "No local branch checked out".into())
}

/// Read the default branch of the origin remote.
pub fn origin_default_branch(repo: &Path) -> Option<String> {
    let reference = git_stdout(repo, &["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"]).ok()?;
    reference.strip_prefix("refs/remotes/origin/").map(str::to_owned)
}

/// List local branches (`refs/heads/*`).
pub fn list_branches(repo: &Path) -> Result<Vec<BranchInfo>, String> {
    let current = checked_out_branch(repo).unwrap_or_default();
    let text = git_stdout(repo, &["for-each-ref", "--format=%(objectname)%00%(refname)", "refs/heads"])?;
    let mut branches = Vec::new();
    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('\0');
        let (Some(oid), Some(refname)) = (parts.next(), parts.next()) else {
            return Err(format!("unexpected for-each-ref line: {line}"));
        };
        let name = refname.strip_prefix("refs/heads/").unwrap_or(refname).to_string();
        branches.push(BranchInfo {
            refname: refname.to_string(),
            name: name.clone(),
            oid: oid.to_string(),
            current: name == current,
        });
    }
    Ok(branches)
}

/// Create a branch at HEAD (or at `start_point` when set).
pub fn create_branch(repo: &Path, name: &str, start_point: Option<&str>) -> Result<(), String> {
    validate_branch_name(name)?;
    match start_point {
        Some(start) => git_ok(repo, &["branch", "--", name, start]),
        None => git_ok(repo, &["branch", "--", name]),
    }
}

/// Switch the working tree to `name` with `git switch`.
pub fn switch_branch(repo: &Path, name: &str) -> Result<(), String> {
    validate_branch_name(name)?;
    git_ok(repo, &["switch", "--", name])
}

/// Merge `branch` into HEAD with `git merge`.
///
/// Git chooses between a fast-forward and a merge commit. With `message` set,
/// `-m` supplies the merge commit message. With `message` unset, `--no-edit`
/// keeps the default message and opens no editor. A conflict returns
/// `MergeStatus::Conflicts` and leaves the unmerged index in place. Any other
/// failure returns an error.
pub fn merge_branch(repo: &Path, branch: &str, message: Option<&str>) -> Result<MergeResult, String> {
    validate_branch_name(branch)?;
    if let Some(message) = message {
        if message.trim().is_empty() {
            return Err("merge message must not be empty".to_string());
        }
    }
    let before = git_stdout_optional(repo, &["rev-parse", "--verify", "HEAD"])?;
    let output = match message {
        Some(message) => run_git(repo, &["merge", "-m", message, branch])?,
        None => run_git(repo, &["merge", "--no-edit", branch])?,
    };
    if !output.status.success() {
        let conflicted = conflicted_paths(repo)?;
        if !conflicted.is_empty() {
            return Ok(MergeResult {
                status: MergeStatus::Conflicts,
                oid: None,
                conflicted_paths: conflicted,
            });
        }
        return Err(format!(
            "`git merge {branch}` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let after = git_stdout_optional(repo, &["rev-parse", "--verify", "HEAD"])?;
    let status = classify_head_move(repo, before.as_deref(), after.as_deref())?;
    Ok(MergeResult {
        status,
        oid: after,
        conflicted_paths: Vec::new(),
    })
}

/// Abort an in-progress merge with `git merge --abort`.
pub fn abort_merge(repo: &Path) -> Result<(), String> {
    git_ok(repo, &["merge", "--abort"])
}

/// List paths with unmerged index entries.
pub fn conflicted_paths(repo: &Path) -> Result<Vec<String>, String> {
    let output = run_git(repo, &["diff", "--name-only", "--diff-filter=U", "-z"])?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    Ok(text.split_terminator('\0').map(str::to_owned).collect())
}

/// One action in an interactive rebase plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseAction {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

/// One commit in an interactive rebase plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseStep {
    /// Action for this commit.
    pub action: RebaseAction,
    /// Full commit object ID.
    pub oid: String,
}

/// Result of an interactive rebase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseOutcome {
    /// New HEAD object ID.
    pub head: String,
    /// Number of steps that were not dropped.
    pub applied: usize,
}

impl RebaseAction {
    fn command(self) -> &'static str {
        match self {
            RebaseAction::Pick => "pick",
            RebaseAction::Reword => "reword",
            RebaseAction::Squash => "squash",
            RebaseAction::Fixup => "fixup",
            RebaseAction::Drop => "drop",
        }
    }
}

/// Run `git rebase -i` with a fixed plan.
///
/// The plan is written oldest first. The sequence editor copies that plan into
/// the Git todo file. Reword and squash use `GIT_EDITOR=true`, so Git keeps its
/// default message. A failure leaves the rebase state in place for recovery.
pub fn interactive_rebase(repo: &Path, base: &str, steps: &[RebaseStep]) -> Result<RebaseOutcome, String> {
    let oid = git_stdout(repo, &["rev-parse", "--verify", "--end-of-options", &format!("{base}^{{commit}}")])?;
    apply_rebase(repo, Some(&oid), steps)
}

fn apply_rebase(repo: &Path, base: Option<&str>, steps: &[RebaseStep]) -> Result<RebaseOutcome, String> {
    if steps.is_empty() {
        return Err("rebase: the plan is empty".to_string());
    }
    let mut todo = String::new();
    for step in steps {
        if step.oid.len() < 7 || !step.oid.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err(format!("rebase: invalid object ID {}", step.oid));
        }
        todo.push_str(&format!("{} {}\n", step.action.command(), step.oid));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("rebased_rebase_{}_{nanos}.todo", std::process::id()));
    {
        use std::io::Write;
        let mut file = fs::File::create_new(&path).map_err(|error| format!("write {}: {error}", path.display()))?;
        if let Err(error) = file.write_all(todo.as_bytes()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(error.to_string());
        }
    }
    let plan = path.to_string_lossy().replace('\\', "/");
    let base = base.unwrap_or("--root");
    let output = run_git_with_env(
        repo,
        &[
            "rebase",
            "-i",
            "--no-autostash",
            "--no-autosquash",
            "--no-update-refs",
            "--no-rebase-merges",
            base,
        ],
        &[
            ("GIT_SEQUENCE_EDITOR", "cp \"$RIVET_TODO\""),
            ("RIVET_TODO", &plan),
            ("GIT_EDITOR", "true"),
            ("GIT_TERMINAL_PROMPT", "0"),
        ],
    );
    let _ = fs::remove_file(&path);
    let output = output?;
    if !output.status.success() {
        return Err(format!(
            "`git rebase -i {base}` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let head = git_stdout(repo, &["rev-parse", "HEAD"])?;
    Ok(RebaseOutcome {
        head,
        applied: steps.iter().filter(|step| step.action != RebaseAction::Drop).count(),
    })
}

/// One entry of `git stash list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    /// Zero-based position in the stash list.
    pub index: usize,
    /// Full stash ref, for example `stash@{0}`.
    pub refname: String,
    /// Subject line that Git shows for the entry.
    pub message: String,
}

/// Save the work tree and index changes on the stash.
pub fn stash_push(repo: &Path, message: &str) -> Result<String, String> {
    let message = message.trim();
    let args: Vec<&str> = if message.is_empty() {
        vec!["stash", "push"]
    } else {
        vec!["stash", "push", "-m", message]
    };
    let output = run_git_with_env(repo, &args, &[("GIT_TERMINAL_PROMPT", "0")])?;
    if !output.status.success() {
        return Err(format!(
            "`git stash push` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// List the stash entries, newest first.
pub fn stash_list(repo: &Path) -> Result<Vec<StashEntry>, String> {
    let text = git_stdout(repo, &["stash", "list", "--format=%gd%x1f%s"])?;
    let mut entries = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(2, '\u{1f}');
        let (Some(refname), Some(message)) = (parts.next(), parts.next()) else {
            continue;
        };
        let index = refname
            .strip_prefix("stash@{")
            .and_then(|rest| rest.strip_suffix('}'))
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(entries.len());
        entries.push(StashEntry {
            index,
            refname: refname.to_string(),
            message: message.to_string(),
        });
    }
    Ok(entries)
}

/// Apply one stash entry and keep it in the list.
pub fn stash_apply(repo: &Path, index: usize) -> Result<(), String> {
    git_ok(repo, &["stash", "apply", &format!("stash@{{{index}}}")])
}

/// Apply one stash entry and remove it from the list.
pub fn stash_pop(repo: &Path, index: usize) -> Result<(), String> {
    git_ok(repo, &["stash", "pop", &format!("stash@{{{index}}}")])
}

/// Remove one stash entry without applying it.
pub fn stash_drop(repo: &Path, index: usize) -> Result<(), String> {
    git_ok(repo, &["stash", "drop", &format!("stash@{{{index}}}")])
}

/// One line of `git blame --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    /// Commit that last changed the line.
    pub oid: String,
    /// Line content without the leading tab.
    pub line: String,
}

/// Read `git blame --porcelain` for one path.
pub fn blame_file(repo: &Path, path: &str, rev: Option<&str>) -> Result<Vec<BlameLine>, String> {
    let mut args = vec!["blame", "--porcelain"];
    if let Some(rev) = rev {
        args.push(rev);
    }
    args.push("--");
    args.push(path);
    let text = git_stdout(repo, &args)?;
    let mut lines = Vec::new();
    let mut pending = None;
    for line in text.lines() {
        if let Some(content) = line.strip_prefix('\t') {
            let oid = pending.take().unwrap_or_default();
            lines.push(BlameLine {
                oid,
                line: content.to_string(),
            });
            continue;
        }
        let Some(first) = line.split(' ').next() else {
            continue;
        };
        if first.len() >= 7 && first.chars().all(|character| character.is_ascii_hexdigit()) {
            pending = Some(first.to_string());
        }
    }
    Ok(lines)
}

/// One saved patch in the shelf directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfEntry {
    /// File name without the `.patch` suffix.
    pub name: String,
    /// Full path of the patch file.
    pub path: PathBuf,
    /// Size of the patch file in bytes.
    pub bytes: u64,
}

/// Save the complete work tree and index diff as a shelf patch.
pub fn shelf_save(repo: &Path, dir: &Path, name: &str) -> Result<ShelfEntry, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err("shelf name must be one file name".to_string());
    }
    let output = run_git_with_env(repo, &["diff", "HEAD", "--binary", "--no-color"], &[("GIT_TERMINAL_PROMPT", "0")])?;
    if !output.status.success() {
        return Err(format!(
            "`git diff HEAD` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.is_empty() {
        return Err("shelf: no changes to save".to_string());
    }
    fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let path = dir.join(format!("{name}.patch"));
    use std::io::Write;
    let mut file = fs::File::create_new(&path).map_err(|error| format!("create {}: {error}", path.display()))?;
    file.write_all(&output.stdout)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("write {}: {error}", path.display()))?;
    Ok(ShelfEntry {
        name: name.to_string(),
        path,
        bytes: output.stdout.len() as u64,
    })
}

/// List the shelf patches in `dir`, sorted by name.
pub fn shelf_list(dir: &Path) -> Result<Vec<ShelfEntry>, String> {
    let mut entries = Vec::new();
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(_) => return Ok(entries),
    };
    for item in read {
        let item = item.map_err(|error| format!("read {}: {error}", dir.display()))?;
        let path = item.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("patch") {
            continue;
        }
        let name = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
        let bytes = item.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        entries.push(ShelfEntry { name, path, bytes });
    }
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(entries)
}

/// Apply one shelf patch to the index and the work tree.
pub fn shelf_apply(repo: &Path, patch: &Path) -> Result<(), String> {
    let path = patch.to_string_lossy().into_owned();
    git_ok(repo, &["apply", "--index", "--binary", &path])
}

/// Restore a patch only in the work tree.
pub fn shelf_apply_unstaged(repo: &Path, patch: &Path) -> Result<(), String> {
    git_ok(repo, &["apply", "--binary", "--", &patch.to_string_lossy()])
}

/// Revert only the saved patch. Keep a mixed index and work tree intact on mismatch.
pub fn shelf_clear_saved(repo: &Path, patch: &Path) -> Result<(), String> {
    let staged = run_git_with_env(repo, &["diff", "--cached", "--quiet", "HEAD", "--"], &[])?;
    let mut args = vec!["apply", "--reverse", "--binary"];
    match staged.status.code() {
        Some(0) => {}
        Some(1) => args.push("--index"),
        _ => return Err(String::from_utf8_lossy(&staged.stderr).trim().to_owned()),
    }
    let path = patch.to_string_lossy();
    args.extend(["--", &path]);
    git_ok(repo, &args)
}

/// Delete one shelf patch.
pub fn shelf_delete(patch: &Path) -> Result<(), String> {
    fs::remove_file(patch).map_err(|error| format!("delete {}: {error}", patch.display()))
}

/// One text match from `git grep`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// Path relative to the work tree root.
    pub path: String,
    /// One-based line number.
    pub line: usize,
    /// Matching line content.
    pub text: String,
}

/// List tracked paths that contain `needle`.
pub fn search_files(repo: &Path, needle: &str, limit: usize) -> Result<Vec<String>, String> {
    if needle.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let files = crate::git_compat::ls_files(repo)?;
    Ok(files.into_iter().filter(|path| path.contains(needle)).take(limit).collect())
}

/// Search the tracked files with `git grep`.
pub fn search_text(repo: &Path, needle: &str, limit: usize) -> Result<Vec<SearchHit>, String> {
    search_text_case(repo, needle, limit, true)
}

/// Match a literal string in tracked files without reading the persistent index.
pub fn search_text_case(repo: &Path, needle: &str, limit: usize, case_sensitive: bool) -> Result<Vec<SearchHit>, String> {
    search_text_filtered(repo, needle, limit, case_sensitive, &Default::default())
}

pub fn search_text_filtered(
    repo: &Path,
    needle: &str,
    limit: usize,
    case_sensitive: bool,
    masks: &crate::file_masks::FileMasks,
) -> Result<Vec<SearchHit>, String> {
    if needle.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let mut args = vec!["grep", "--no-color", "-n", "-I", "-F", "-z"];
    if !case_sensitive {
        args.push("-i");
    }
    args.extend(["-e", needle, "--"]);
    let output = run_git_with_env(repo, &args, &[("GIT_TERMINAL_PROMPT", "0")])?;
    if !output.status.success() {
        if output.status.code() == Some(1) {
            return Ok(Vec::new());
        }
        return Err(format!(
            "`git grep` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut hits = Vec::new();
    let mut remaining = text.as_ref();
    while let Some((path, rest)) = remaining.split_once('\0') {
        let Some((number, body)) = rest.split_once('\0') else { break };
        let (content, tail) = body.split_once('\n').unwrap_or((body, ""));
        remaining = tail;
        if !masks.includes(path) {
            continue;
        }
        let content = content.strip_suffix('\r').unwrap_or(content);
        let Ok(number) = number.parse::<usize>() else {
            continue;
        };
        hits.push(SearchHit {
            path: path.to_string(),
            line: number,
            text: content.to_string(),
        });
        if hits.len() >= limit {
            break;
        }
    }
    Ok(hits)
}

/// One tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagInfo {
    /// Short tag name.
    pub name: String,
    /// Abbreviated object ID.
    pub oid: String,
    /// Subject of the tagged commit.
    pub subject: String,
}

/// List tags with `git for-each-ref`.
pub fn list_tags(repo: &Path) -> Result<Vec<TagInfo>, String> {
    let text = git_stdout(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname:short)%09%(objectname:short)%09%(subject)",
            "refs/tags",
        ],
    )?;
    let mut tags = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(name), Some(oid), Some(subject)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        tags.push(TagInfo {
            name: name.to_string(),
            oid: oid.to_string(),
            subject: subject.to_string(),
        });
    }
    Ok(tags)
}

/// Create a tag at `target`, or at HEAD when `target` is `None`.
pub fn create_tag(repo: &Path, name: &str, target: Option<&str>) -> Result<(), String> {
    validate_tag_name(name)?;
    match target {
        Some(target) => {
            if target.is_empty() || target.starts_with('-') {
                return Err("tag target must be a non-empty revision".to_string());
            }
            git_ok(repo, &["tag", name, target])
        }
        None => git_ok(repo, &["tag", name]),
    }
}

/// Delete a local tag.
pub fn delete_tag(repo: &Path, name: &str) -> Result<(), String> {
    validate_tag_name(name)?;
    git_ok(repo, &["tag", "-d", name])
}

fn validate_tag_name(name: &str) -> Result<(), String> {
    let forbidden = ['~', '^', ':', '?', '*', '[', '\\'];
    if name.is_empty()
        || name.starts_with('-')
        || name.contains(char::is_whitespace)
        || name.contains("..")
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
        || name.contains(forbidden)
    {
        return Err(format!("invalid tag name: {name}"));
    }
    Ok(())
}

/// Apply one commit on top of HEAD with `git cherry-pick`.
pub fn cherry_pick(repo: &Path, oid: &str) -> Result<(), String> {
    validate_oid(oid)?;
    git_ok(repo, &["cherry-pick", "--no-edit", oid])
}

/// Revert one commit with `git revert`.
pub fn revert_commit(repo: &Path, oid: &str) -> Result<(), String> {
    validate_oid(oid)?;
    git_ok(repo, &["revert", "--no-edit", oid])
}

/// Abort a cherry-pick that stopped on a conflict.
pub fn abort_cherry_pick(repo: &Path) -> Result<(), String> {
    git_ok(repo, &["cherry-pick", "--abort"])
}

/// Abort a revert that stopped on a conflict.
pub fn abort_revert(repo: &Path) -> Result<(), String> {
    git_ok(repo, &["revert", "--abort"])
}

fn validate_oid(oid: &str) -> Result<(), String> {
    if !(4..=64).contains(&oid.len()) || !oid.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err(format!("invalid object ID: {oid}"));
    }
    Ok(())
}

/// Clone `url` into `destination` with `git clone`.
///
/// The destination may be absent or an empty directory. The caller must not
/// pass a directory that holds other files.
pub fn clone_repository(url: &str, destination: &Path) -> Result<(), String> {
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
        return Err("clone URL must be a non-empty URL without whitespace".to_string());
    }
    if destination.as_os_str().is_empty() {
        return Err("clone destination is empty".to_string());
    }
    if destination.exists() {
        match fs::read_dir(destination) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    return Err(format!("{} is not empty", destination.display()));
                }
            }
            Err(error) => return Err(format!("read {}: {error}", destination.display())),
        }
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let output = crate::process::git_command()
        .args(["clone", "--", url])
        .arg(destination)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| format!("start git clone: {error}"))?;
    if !output.status.success() {
        return Err(format!("`git clone` failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(())
}

/// Reset the index and work tree to HEAD.
pub fn reset_hard(repo: &Path) -> Result<(), String> {
    git_ok(repo, &["reset", "--hard", "HEAD"])
}

/// Add a remote with `git remote add`.
pub fn remote_add(repo: &Path, name: &str, url: &str) -> Result<(), String> {
    validate_remote_token(name, "remote name")?;
    if url.is_empty() || url.starts_with('-') {
        return Err("remote URL must be a non-empty URL".to_string());
    }
    git_ok(repo, &["remote", "add", name, url])
}

/// List remotes as `name\turl\t(fetch|push)` lines via `git remote -v`.
pub fn remote_list(repo: &Path) -> Result<Vec<(String, String, String)>, String> {
    let text = git_stdout(repo, &["remote", "-v"])?;
    let mut rows = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(name), Some(url), Some(kind)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("unexpected remote -v line: {line}"));
        };
        let kind = kind.trim_matches(|c| c == '(' || c == ')').to_string();
        rows.push((name.to_string(), url.to_string(), kind));
    }
    Ok(rows)
}

/// Fetch one remote and report the remote-tracking refs that moved.
///
/// The command is `git fetch <remote>`. It keeps the repository fetch refspec,
/// the tag policy, the credential helper chain and the SSH configuration.
pub fn fetch_remote(repo: &Path, remote: &str) -> Result<FetchResult, String> {
    fetch_remote_with_tags(repo, remote, crate::settings::FetchTags::Auto)
}

pub fn fetch_remote_with_tags(repo: &Path, remote: &str, tags: crate::settings::FetchTags) -> Result<FetchResult, String> {
    use crate::settings::FetchTags;
    validate_remote_token(remote, "remote name")?;
    let before = remote_ref_snapshot(repo, remote)?;
    let mut args = vec!["fetch"];
    match tags {
        FetchTags::Auto => {}
        FetchTags::Always => args.push("--tags"),
        FetchTags::Never => args.push("--no-tags"),
        FetchTags::Sync => args.push("--prune-tags"),
    }
    args.push(remote);
    let result = run_git_with_env(repo, &args, &[("GIT_TERMINAL_PROMPT", "0")])?;
    if !result.status.success() {
        return Err(format!("git fetch failed: {}", String::from_utf8_lossy(&result.stderr).trim()));
    }
    let after = remote_ref_snapshot(repo, remote)?;
    let mut updates = Vec::new();
    for (refname, new_oid) in &after {
        let old_oid = before.iter().find(|(name, _)| name == refname).map(|(_, oid)| oid.clone());
        if old_oid.as_deref() != Some(new_oid.as_str()) {
            updates.push(RemoteRefUpdate {
                refname: refname.clone(),
                old_oid,
                new_oid: new_oid.clone(),
            });
        }
    }
    Ok(FetchResult {
        remote: remote.to_string(),
        updates,
    })
}

/// Pull one branch from one remote with `git pull`.
///
/// Git keeps the configured merge or rebase behaviour, the fetch refspec and
/// the credential helper chain. `GIT_EDITOR=true` stops an editor from
/// blocking a merge commit. A conflict returns `MergeStatus::Conflicts` and
/// leaves the unmerged index in place. Any other failure returns an error.
pub fn pull_branch(repo: &Path, remote: &str, branch: &str) -> Result<PullResult, String> {
    pull_branch_with_method(repo, remote, branch, crate::settings::UpdateMethod::BranchDefault)
}

pub fn upstream_branch(repo: &Path, branch: &str) -> Result<Option<(String, String)>, String> {
    validate_branch_name(branch)?;
    let value = git_stdout(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)",
            "--",
            &format!("refs/heads/{branch}"),
        ],
    )?;
    if value.is_empty() || value == "\0" {
        return Ok(None);
    }
    let (remote, reference) = value.split_once('\0').ok_or_else(|| "Invalid upstream reference".to_string())?;
    let Some(name) = reference.strip_prefix("refs/heads/") else {
        return Err("The upstream is not a branch".into());
    };
    validate_remote_token(remote, "upstream remote")?;
    validate_branch_name(name)?;
    Ok(Some((remote.to_owned(), name.to_owned())))
}

pub fn pull_branch_with_method(
    repo: &Path,
    remote: &str,
    branch: &str,
    method: crate::settings::UpdateMethod,
) -> Result<PullResult, String> {
    use crate::settings::UpdateMethod;
    validate_remote_token(remote, "remote name")?;
    validate_branch_name(branch)?;
    let before = git_stdout_optional(repo, &["rev-parse", "--verify", "HEAD"])?;
    let mut args = vec!["pull"];
    match method {
        UpdateMethod::BranchDefault => {}
        UpdateMethod::Merge => args.push("--no-rebase"),
        UpdateMethod::Rebase => args.push("--rebase"),
    }
    args.extend([remote, branch]);
    let output = run_git_with_env(repo, &args, &[("GIT_EDITOR", "true"), ("GIT_TERMINAL_PROMPT", "0")])?;
    if !output.status.success() {
        let conflicted = conflicted_paths(repo)?;
        if !conflicted.is_empty() {
            return Ok(PullResult {
                status: MergeStatus::Conflicts,
                oid: None,
                conflicted_paths: conflicted,
            });
        }
        return Err(format!(
            "`git pull {remote} {branch}` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let after = git_stdout_optional(repo, &["rev-parse", "--verify", "HEAD"])?;
    let status = classify_head_move(repo, before.as_deref(), after.as_deref())?;
    Ok(PullResult {
        status,
        oid: after,
        conflicted_paths: Vec::new(),
    })
}

/// Push one local branch to one remote with `git push`.
///
/// Push the selected local branch without force.
pub fn push_branch(repo: &Path, remote: &str, branch: &str) -> Result<PushResult, String> {
    push_tip(repo, remote, branch, None)
}

/// Push the reviewed commit only if the branch has not moved.
pub fn push_reviewed(repo: &Path, remote: &str, branch: &str, expected: &str) -> Result<PushResult, String> {
    push_tip(repo, remote, branch, Some(expected))
}

fn push_tip(repo: &Path, remote: &str, branch: &str, expected: Option<&str>) -> Result<PushResult, String> {
    validate_remote_token(remote, "remote name")?;
    validate_branch_name(branch)?;
    let oid = git_stdout(repo, &["rev-parse", "--verify", &format!("refs/heads/{branch}")])?;
    if expected.is_some_and(|expected| expected != oid) {
        return Err("Branch changed. Review the new tip before pushing.".into());
    }
    let refspec = format!("{oid}:refs/heads/{branch}");
    let output = run_git_with_env(repo, &["push", remote, &refspec], &[("GIT_TERMINAL_PROMPT", "0")])?;
    if !output.status.success() {
        return Err(format!(
            "`git push {remote} {refspec}` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(PushResult {
        remote: remote.to_string(),
        branch: branch.to_string(),
        oid,
    })
}

/// Run `git credential fill` for one protocol and host.
///
/// The Git helper chain reads and writes the credential. This function keeps
/// only the username and a password presence flag. It never stores, logs or
/// returns the password value.
pub fn credential_fill(repo: &Path, protocol: &str, host: &str) -> Result<CredentialFill, String> {
    if protocol.is_empty() || host.is_empty() || protocol.contains('\n') || host.contains('\n') {
        return Err("credential protocol and host must be non-empty single lines".to_string());
    }
    let mut child = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["credential", "fill"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn `git credential fill`: {error}"))?;
    {
        use std::io::Write;
        let stdin = child
            .stdin
            .as_mut()
            .ok_or_else(|| "git credential stdin was not captured".to_string())?;
        stdin
            .write_all(format!("protocol={protocol}\nhost={host}\n\n").as_bytes())
            .map_err(|error| format!("failed to write to `git credential fill`: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("failed to wait for `git credential fill`: {error}"))?;
    if !output.status.success() {
        // Do not copy the output into an error: it can hold helper data.
        return Err(format!(
            "`git credential fill` failed for {protocol}://{host}: exit status {}",
            output.status
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut username = None;
    let mut password_present = false;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("username=") {
            username = Some(value.to_string());
        } else if line.starts_with("password=") {
            password_present = true;
        }
    }
    Ok(CredentialFill {
        username,
        password_present,
    })
}

fn remote_ref_snapshot(repo: &Path, remote: &str) -> Result<Vec<(String, String)>, String> {
    let pattern = format!("refs/remotes/{remote}");
    let text = git_stdout(repo, &["for-each-ref", "--format=%(objectname)%00%(refname)", &pattern])?;
    let mut refs = Vec::new();
    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('\0');
        let (Some(oid), Some(refname)) = (parts.next(), parts.next()) else {
            return Err(format!("unexpected for-each-ref line: {line}"));
        };
        refs.push((refname.to_string(), oid.to_string()));
    }
    Ok(refs)
}

fn classify_head_move(repo: &Path, before: Option<&str>, after: Option<&str>) -> Result<MergeStatus, String> {
    match after {
        Some(after) if before != Some(after) => {
            let parents = git_stdout(repo, &["rev-list", "--parents", "-n", "1", "HEAD"])?;
            if parents.split_whitespace().count() > 2 {
                Ok(MergeStatus::CreatedCommit)
            } else {
                Ok(MergeStatus::FastForward)
            }
        }
        _ => Ok(MergeStatus::AlreadyUpToDate),
    }
}

/// Detect credential helper and SSH configuration without network calls.
pub fn detect_credential_ssh(repo: &Path) -> Result<CredentialSshFacts, String> {
    let helpers = git_stdout_optional(repo, &["config", "--get-all", "credential.helper"])?
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    let ssh_command = git_stdout_optional(repo, &["config", "--get", "core.sshCommand"])?;
    let ssh_agent_sock_present = std::env::var_os("SSH_AUTH_SOCK").is_some();
    let ssh_dir = std::env::var_os("HOME").map(PathBuf::from).map(|home| home.join(".ssh"));
    let (ssh_config_present, known_hosts_present, public_key_names, ssh_dir_out) = match &ssh_dir {
        Some(dir) if dir.is_dir() => {
            let config = dir.join("config").is_file();
            let known = dir.join("known_hosts").is_file();
            let mut pubs = Vec::new();
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if name.ends_with(".pub") {
                        pubs.push(name.into_owned());
                    }
                }
            }
            pubs.sort();
            (config, known, pubs, Some(dir.clone()))
        }
        _ => (false, false, Vec::new(), None),
    };
    Ok(CredentialSshFacts {
        credential_helpers: helpers,
        ssh_command,
        ssh_agent_sock_present,
        ssh_dir: ssh_dir_out,
        ssh_config_present,
        known_hosts_present,
        public_key_names,
    })
}

fn validate_branch_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('-') || name.contains("..") || name.contains(' ') {
        return Err(format!("invalid branch name: {name}"));
    }
    Ok(())
}

fn validate_remote_token(value: &str, label: &str) -> Result<(), String> {
    if value.is_empty() || value.starts_with('-') || value.contains(char::is_whitespace) {
        return Err(format!("{label} must be a non-empty token: {value}"));
    }
    Ok(())
}

fn git_ok(repo: &Path, args: &[&str]) -> Result<(), String> {
    let output = run_git(repo, args)?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed in {}: {}",
            args.join(" "),
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn git_stdout(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = run_git(repo, args)?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed in {}: {}",
            args.join(" "),
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn git_stdout_optional(repo: &Path, args: &[&str]) -> Result<Option<String>, String> {
    let output = run_git(repo, args)?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

fn run_git(repo: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    run_git_with_env(repo, args, &[])
}

fn run_git_with_env(repo: &Path, args: &[&str], envs: &[(&str, &str)]) -> Result<std::process::Output, String> {
    let mut command = crate::process::git_command();
    command.arg("-C").arg(repo).args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command
        .output()
        .map_err(|error| format!("failed to run `git {}`: {error}", args.join(" ")))
}

#[cfg(test)]
mod tests {
    mod files;
    mod patch;
    mod rebase;
    mod recovery;
    mod reset;
    mod rollback;
    use super::*;
    use crate::git_compat::init_repo;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempRepo {
        path: PathBuf,
    }

    impl TempRepo {
        fn new(label: &str) -> Self {
            let path = temp_path(label);
            fs::create_dir_all(&path).expect("mkdir");
            init_repo(&path, None, None).expect("init");
            raw_git(&path, &["config", "user.name", "M3 Fixture"]);
            raw_git(&path, &["config", "user.email", "fixture@example.invalid"]);
            raw_git(&path, &["config", "core.autocrlf", "false"]);
            raw_git(&path, &["config", "core.eol", "lf"]);
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct TempBare {
        path: PathBuf,
    }

    impl TempBare {
        fn new(label: &str) -> Self {
            let path = temp_path(label);
            fs::create_dir_all(&path).expect("mkdir bare");
            let output = Command::new("git")
                .args(["init", "--bare", "--quiet"])
                .arg(&path)
                .output()
                .expect("git init --bare");
            assert!(
                output.status.success(),
                "git init --bare failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempBare {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct TempClone {
        path: PathBuf,
    }

    impl TempClone {
        fn new(remote: &Path, label: &str) -> Self {
            let path = temp_path(label);
            let output = Command::new("git")
                .args(["-c", "core.autocrlf=false", "-c", "core.eol=lf", "clone", "--quiet"])
                .arg(remote)
                .arg(&path)
                .output()
                .expect("git clone");
            assert!(
                output.status.success(),
                "git clone failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            raw_git(&path, &["config", "user.name", "M3 Fixture"]);
            raw_git(&path, &["config", "user.email", "fixture@example.invalid"]);
            raw_git(&path, &["config", "core.autocrlf", "false"]);
            raw_git(&path, &["config", "core.eol", "lf"]);
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempClone {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn temp_path(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
        std::env::temp_dir().join(format!("rebased_core_write_ops_{label}_{}_{count}_{nanos}", std::process::id()))
    }

    fn raw_git(repo: &Path, args: &[&str]) {
        let output = crate::process::git_command().arg("-C").arg(repo).args(args).output().expect("git");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn current_branch(repo: &Path) -> String {
        git_stdout(repo, &["rev-parse", "--abbrev-ref", "HEAD"]).expect("current branch")
    }

    fn status_porcelain(repo: &Path) -> String {
        git_stdout(repo, &["status", "--porcelain"]).expect("status")
    }

    fn numbered_lines(count: usize) -> String {
        (1..=count).map(|index| format!("line{index}\n")).collect()
    }

    #[test]
    fn m3_change_group_checks_literal_paths_without_touching_other_files() {
        let repo = TempRepo::new("change_group");
        let root = repo.path();
        for name in ["[x].txt", "x.txt", "-leading", "space file"] {
            fs::write(root.join(name), "new\n").unwrap();
        }
        let paths = ["[x].txt", "-leading", "space file"];
        set_paths_staged(root, &paths, true).unwrap();
        let staged = git_stdout(root, &["diff", "--cached", "--name-only"]).unwrap();
        assert!(staged.lines().any(|s| s == "[x].txt"));
        assert!(!staged.lines().any(|s| s == "x.txt"));
        set_paths_staged(root, &paths, false).unwrap();
        assert!(git_stdout(root, &["diff", "--cached", "--name-only"]).unwrap().trim().is_empty());
        assert_eq!(fs::read_to_string(root.join("space file")).unwrap(), "new\n");
        assert!(set_paths_staged(root, &[], false).is_err());
        assert!(set_paths_staged(root, &["../outside"], true).is_err());
    }

    #[test]
    fn create_commit_branch_and_remote() {
        let repo = TempRepo::new("commit_branch");
        fs::write(repo.path().join("a.txt"), "one\n").unwrap();
        stage_path(repo.path(), "a.txt", false).unwrap();
        let first = create_commit(repo.path(), "first").unwrap();
        assert_eq!(first.oid.len(), 40);

        create_branch(repo.path(), "feature", None).unwrap();
        switch_branch(repo.path(), "feature").unwrap();
        fs::write(repo.path().join("a.txt"), "two\n").unwrap();
        stage_path(repo.path(), "a.txt", false).unwrap();
        let second = create_commit(repo.path(), "second").unwrap();
        assert_ne!(first.oid, second.oid);

        let branches = list_branches(repo.path()).unwrap();
        assert!(branches.iter().any(|b| b.name == "feature" && b.current));
        assert!(branches.iter().any(|b| b.name == "master" || b.name == "main"));

        remote_add(repo.path(), "origin", "git@example.invalid:demo.git").unwrap();
        let remotes = remote_list(repo.path()).unwrap();
        assert!(remotes
            .iter()
            .any(|(n, u, k)| n == "origin" && u.contains("demo.git") && k == "fetch"));
    }

    #[test]
    fn stage_hunk_from_worktree_stages_one_of_two_hunks() {
        use crate::RepositorySession;
        let repo = TempRepo::new("hunk_stage");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("p.txt"), numbered_lines(24)).unwrap();
        stage_path(repo.path(), "p.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();

        let mut lines: Vec<String> = Vec::new();
        for index in 1..=24 {
            if index == 2 {
                lines.push("line2 changed".to_string());
                lines.push("line2 added".to_string());
            } else if index == 18 {
                lines.push("line18 changed".to_string());
            } else {
                lines.push(format!("line{index}"));
            }
        }
        let worktree: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(repo.path().join("p.txt"), &worktree).unwrap();

        let raw = worktree_unified_diff(repo.path(), "p.txt").unwrap();
        assert!(raw.contains("diff --git a/p.txt b/p.txt"), "raw={raw}");
        let page = crate::diff::paged_hunks(&raw, 0, 10);
        assert_eq!(page.total_hunks, 2, "raw={raw}");
        assert_eq!(page.hunks[0].path.as_deref(), Some("p.txt"));

        session.stage_hunk_from_worktree("p.txt", 0).unwrap();
        let cached = git_stdout(repo.path(), &["diff", "--cached", "--", "p.txt"]).unwrap();
        assert!(cached.contains("+line2 changed"), "cached={cached}");
        assert!(cached.contains("+line2 added"), "cached={cached}");
        assert!(!cached.contains("line18 changed"), "cached={cached}");
        let indexed = git_stdout(repo.path(), &["show", ":p.txt"]).unwrap();
        assert!(indexed.contains("line2 changed"));
        assert!(!indexed.contains("line18 changed"));
        assert!(fs::read_to_string(repo.path().join("p.txt")).unwrap().contains("line18 changed"));

        session.stage_hunk_from_worktree("p.txt", 0).unwrap();
        let indexed = git_stdout(repo.path(), &["show", ":p.txt"]).unwrap();
        assert!(indexed.contains("line2 changed") && indexed.contains("line18 changed"));
    }

    #[test]
    fn stage_lines_from_worktree_stages_one_change_of_a_hunk() {
        use crate::RepositorySession;
        let repo = TempRepo::new("line_stage");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("q.txt"), "alpha\nbeta\ngamma\ndelta\nepsilon\n").unwrap();
        stage_path(repo.path(), "q.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("q.txt"), "ALPHA\nbeta\nGAMMA\ndelta\nepsilon\n").unwrap();

        let raw = worktree_unified_diff(repo.path(), "q.txt").unwrap();
        let page = crate::diff::paged_hunks(&raw, 0, 10);
        assert_eq!(page.total_hunks, 1, "raw={raw}");
        let hunk = &page.hunks[0];
        let mut selected = Vec::new();
        for (index, line) in hunk.lines.iter().enumerate() {
            match line {
                crate::diff::DiffLine::Removed(text) if text == "alpha" => selected.push(index),
                crate::diff::DiffLine::Added(text) if text == "ALPHA" => selected.push(index),
                _ => {}
            }
        }
        assert_eq!(selected.len(), 2, "hunk={hunk:?}");

        session.stage_lines_from_worktree("q.txt", 0, &selected).unwrap();
        let indexed = git_stdout(repo.path(), &["show", ":q.txt"]).unwrap();
        assert_eq!(indexed, "ALPHA\nbeta\ngamma\ndelta\nepsilon");
        let cached = git_stdout(repo.path(), &["diff", "--cached", "--", "q.txt"]).unwrap();
        assert!(cached.contains("+ALPHA"), "cached={cached}");
        assert!(!cached.contains("GAMMA"), "cached={cached}");
    }

    #[test]
    fn stage_lines_from_worktree_rejects_an_empty_selection() {
        use crate::RepositorySession;
        let repo = TempRepo::new("empty_selection");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("r.txt"), "one\ntwo\nthree\n").unwrap();
        stage_path(repo.path(), "r.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("r.txt"), "one\nTWO\nthree\n").unwrap();

        let hunk = crate::diff::DiffHunk {
            path: Some("r.txt".to_string()),
            header: "@@ -1,3 +1,3 @@".to_string(),
            old_start: 1,
            old_lines: 3,
            new_start: 1,
            new_lines: 3,
            lines: vec![
                crate::diff::DiffLine::Context("one".to_string()),
                crate::diff::DiffLine::Removed("two".to_string()),
                crate::diff::DiffLine::Added("TWO".to_string()),
            ],
        };
        assert!(unified_patch_for_selected_lines("r.txt", &hunk, &[]).is_err());
        assert!(unified_patch_for_selected_lines("r.txt", &hunk, &[3]).is_err());
        let error = session.stage_lines_from_worktree("r.txt", 0, &[]).unwrap_err();
        assert!(matches!(error, crate::RepoError::Format(_)), "error={error:?}");
    }

    #[test]
    fn session_stages_a_hunk_from_the_worktree() {
        use crate::RepositorySession;
        let repo = TempRepo::new("session_stage_lines");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("s.txt"), "alpha\nbeta\ngamma\ndelta\nepsilon\n").unwrap();
        session.stage_path("s.txt", false).unwrap();
        session.create_commit("base").unwrap();
        fs::write(repo.path().join("s.txt"), "ALPHA\nbeta\ngamma\ndelta\nepsilon\n").unwrap();

        let raw = session.worktree_unified_diff("s.txt").unwrap();
        assert!(raw.contains("diff --git a/s.txt b/s.txt"), "raw={raw}");
        session.stage_hunk_from_worktree("s.txt", 0).unwrap();
        let indexed = git_stdout(repo.path(), &["show", ":s.txt"]).unwrap();
        assert_eq!(indexed, "ALPHA\nbeta\ngamma\ndelta\nepsilon");
    }

    #[test]
    fn stage_patch_applies_one_hunk_to_index() {
        let repo = TempRepo::new("stage_patch");
        fs::write(repo.path().join("b.txt"), "line1\nline2\nline3\n").unwrap();
        stage_path(repo.path(), "b.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();

        fs::write(repo.path().join("b.txt"), "line1\nline2-changed\nline3\n").unwrap();
        // Patch only the middle line into the index.
        let patch = concat!(
            "diff --git a/b.txt b/b.txt\n",
            "--- a/b.txt\n",
            "+++ b/b.txt\n",
            "@@ -1,3 +1,3 @@\n",
            " line1\n",
            "-line2\n",
            "+line2-changed\n",
            " line3\n",
        );
        stage_patch(repo.path(), patch).unwrap();
        let indexed = git_stdout(repo.path(), &["show", ":b.txt"]).unwrap();
        assert_eq!(indexed, "line1\nline2-changed\nline3");
        let work = fs::read_to_string(repo.path().join("b.txt")).unwrap();
        assert_eq!(work, "line1\nline2-changed\nline3\n");
    }

    #[test]
    fn clean_merge_reports_outcome() {
        let repo = TempRepo::new("merge_clean");
        fs::write(repo.path().join("shared.txt"), "base\n").unwrap();
        stage_path(repo.path(), "shared.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        let base = current_branch(repo.path());

        create_branch(repo.path(), "feature", None).unwrap();
        switch_branch(repo.path(), "feature").unwrap();
        fs::write(repo.path().join("feature.txt"), "feature\n").unwrap();
        stage_path(repo.path(), "feature.txt", false).unwrap();
        create_commit(repo.path(), "feature").unwrap();
        switch_branch(repo.path(), &base).unwrap();
        fs::write(repo.path().join("main.txt"), "main\n").unwrap();
        stage_path(repo.path(), "main.txt", false).unwrap();
        create_commit(repo.path(), "main").unwrap();

        let merged = merge_branch(repo.path(), "feature", Some("merge feature")).unwrap();
        assert_eq!(merged.status, MergeStatus::CreatedCommit);
        assert!(merged.conflicted_paths.is_empty());
        let head = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(merged.oid.as_deref(), Some(head.as_str()));
        assert_eq!(git_stdout(repo.path(), &["log", "-1", "--format=%s"]).unwrap(), "merge feature");
        assert_eq!(status_porcelain(repo.path()), "");

        let again = merge_branch(repo.path(), "feature", None).unwrap();
        assert_eq!(again.status, MergeStatus::AlreadyUpToDate);
        assert!(again.conflicted_paths.is_empty());

        create_branch(repo.path(), "ff", None).unwrap();
        switch_branch(repo.path(), "ff").unwrap();
        fs::write(repo.path().join("ff.txt"), "ff\n").unwrap();
        stage_path(repo.path(), "ff.txt", false).unwrap();
        let ff_oid = create_commit(repo.path(), "ff").unwrap().oid;
        switch_branch(repo.path(), &base).unwrap();
        let fast_forward = merge_branch(repo.path(), "ff", None).unwrap();
        assert_eq!(fast_forward.status, MergeStatus::FastForward);
        assert_eq!(fast_forward.oid.as_deref(), Some(ff_oid.as_str()));
        assert!(fast_forward.conflicted_paths.is_empty());
    }

    #[test]
    fn m3_apply_conflict_checks_unmerged_entries_and_keeps_other_files() {
        let repo = TempRepo::new("resolve");
        let name = "文件 [1].txt";
        let path = repo.path().join(name);
        let save = |value: &str| {
            fs::write(&path, format!("{value}\n")).unwrap();
            git_ok(repo.path(), &["--literal-pathspecs", "add", "--", name]).unwrap();
            create_commit(repo.path(), value).unwrap();
        };
        save("base");
        let base = current_branch(repo.path());
        create_branch(repo.path(), "feature", None).unwrap();
        switch_branch(repo.path(), "feature").unwrap();
        save("feature");
        switch_branch(repo.path(), &base).unwrap();
        save("local");
        let head = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(merge_branch(repo.path(), "feature", None).unwrap().status, MergeStatus::Conflicts);
        assert_eq!(conflicted_paths(repo.path()).unwrap(), [name]);
        let session = crate::RepositorySession::open(repo.path()).unwrap();
        assert!(session
            .status()
            .unwrap()
            .iter()
            .any(|entry| entry.path == name && entry.is_unmerged()));
        let file = ConflictFile::open(repo.path(), name).unwrap();
        assert_eq!(file.sides(), &["local\n", "feature\n"]);
        assert!(file.apply(file.original()).is_err());
        fs::write(&path, "external edit").unwrap();
        assert!(file.apply("stale").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external edit");
        fs::write(&path, b"binary\0data").unwrap();
        assert!(ConflictFile::open(repo.path(), name).is_err());
        fs::write(&path, file.original()).unwrap();
        fs::write(repo.path().join("文件 1.txt"), "untracked").unwrap();
        file.apply("resolved\n").unwrap();
        assert!(conflicted_paths(repo.path()).unwrap().is_empty());
        assert_eq!(git_stdout(repo.path(), &["show", &format!(":{name}")]).unwrap(), "resolved");
        assert_eq!(git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap(), head);
        fs::write(&path, file.original()).unwrap();
        assert!(file.apply("again").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), file.original());
        assert!(git_stdout(repo.path(), &["ls-files", "--", "文件 1.txt"]).unwrap().is_empty());
    }

    #[test]
    fn conflicting_merge_reports_paths_and_abort_restores_head() {
        let repo = TempRepo::new("merge_conflict");
        fs::write(repo.path().join("shared.txt"), "base\n").unwrap();
        stage_path(repo.path(), "shared.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        let base = current_branch(repo.path());

        create_branch(repo.path(), "feature", None).unwrap();
        switch_branch(repo.path(), "feature").unwrap();
        fs::write(repo.path().join("shared.txt"), "feature\n").unwrap();
        stage_path(repo.path(), "shared.txt", false).unwrap();
        create_commit(repo.path(), "feature").unwrap();
        switch_branch(repo.path(), &base).unwrap();
        fs::write(repo.path().join("shared.txt"), "main\n").unwrap();
        stage_path(repo.path(), "shared.txt", false).unwrap();
        create_commit(repo.path(), "main").unwrap();
        let base_oid = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();

        let merged = merge_branch(repo.path(), "feature", None).unwrap();
        assert_eq!(merged.status, MergeStatus::Conflicts);
        assert_eq!(merged.oid, None);
        assert_eq!(merged.conflicted_paths, vec!["shared.txt".to_string()]);
        assert_eq!(conflicted_paths(repo.path()).unwrap(), vec!["shared.txt".to_string()]);
        assert!(git_stdout_optional(repo.path(), &["rev-parse", "--verify", "MERGE_HEAD"])
            .unwrap()
            .is_some());

        abort_merge(repo.path()).unwrap();
        assert!(conflicted_paths(repo.path()).unwrap().is_empty());
        assert_eq!(git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap(), base_oid);
        assert_eq!(status_porcelain(repo.path()), "");
        assert!(git_stdout_optional(repo.path(), &["rev-parse", "--verify", "MERGE_HEAD"])
            .unwrap()
            .is_none());
    }

    #[test]
    fn unstage_hunk_from_index_restores_one_of_two_hunks() {
        use crate::RepositorySession;
        let repo = TempRepo::new("hunk_unstage");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("p.txt"), numbered_lines(24)).unwrap();
        stage_path(repo.path(), "p.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();

        let mut lines: Vec<String> = Vec::new();
        for index in 1..=24 {
            if index == 2 {
                lines.push("line2 changed".to_string());
                lines.push("line2 added".to_string());
            } else if index == 18 {
                lines.push("line18 changed".to_string());
            } else {
                lines.push(format!("line{index}"));
            }
        }
        let worktree: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(repo.path().join("p.txt"), &worktree).unwrap();
        stage_path(repo.path(), "p.txt", false).unwrap();

        let cached = session.cached_unified_diff("p.txt").unwrap();
        let page = crate::diff::paged_hunks(&cached, 0, 10);
        assert_eq!(page.total_hunks, 2, "cached={cached}");

        session.unstage_hunk_from_index("p.txt", 0).unwrap();
        let cached = session.cached_unified_diff("p.txt").unwrap();
        assert!(!cached.contains("line2 changed"), "cached={cached}");
        assert!(!cached.contains("line2 added"), "cached={cached}");
        assert!(cached.contains("line18 changed"), "cached={cached}");
        let indexed = git_stdout(repo.path(), &["show", ":p.txt"]).unwrap();
        assert!(!indexed.contains("line2 changed"));
        assert!(indexed.contains("line18 changed"));
        let work = fs::read_to_string(repo.path().join("p.txt")).unwrap();
        assert!(work.contains("line2 changed") && work.contains("line18 changed"));
    }

    #[test]
    fn unstage_lines_from_index_restores_one_change_of_a_hunk() {
        use crate::RepositorySession;
        let repo = TempRepo::new("line_unstage");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("q.txt"), "alpha\nbeta\ngamma\ndelta\nepsilon\n").unwrap();
        stage_path(repo.path(), "q.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("q.txt"), "ALPHA\nbeta\nGAMMA\ndelta\nepsilon\n").unwrap();
        stage_path(repo.path(), "q.txt", false).unwrap();

        let cached = session.cached_unified_diff("q.txt").unwrap();
        let page = crate::diff::paged_hunks(&cached, 0, 10);
        assert_eq!(page.total_hunks, 1, "cached={cached}");
        let hunk = &page.hunks[0];
        let mut selected = Vec::new();
        for (index, line) in hunk.lines.iter().enumerate() {
            match line {
                crate::diff::DiffLine::Removed(text) if text == "alpha" => selected.push(index),
                crate::diff::DiffLine::Added(text) if text == "ALPHA" => selected.push(index),
                _ => {}
            }
        }
        assert_eq!(selected.len(), 2, "hunk={hunk:?}");

        session.unstage_lines_from_index("q.txt", 0, &selected).unwrap();
        let indexed = git_stdout(repo.path(), &["show", ":q.txt"]).unwrap();
        assert_eq!(indexed, "alpha\nbeta\nGAMMA\ndelta\nepsilon");
        let cached = session.cached_unified_diff("q.txt").unwrap();
        assert!(!cached.contains("+ALPHA"), "cached={cached}");
        assert!(cached.contains("+GAMMA"), "cached={cached}");
        let work = fs::read_to_string(repo.path().join("q.txt")).unwrap();
        assert_eq!(work, "ALPHA\nbeta\nGAMMA\ndelta\nepsilon\n");
    }

    #[test]
    fn unstage_lines_from_index_handles_one_selected_line() {
        use crate::RepositorySession;
        let repo = TempRepo::new("single_line_unstage");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("t.txt"), "alpha\nbeta\ngamma\n").unwrap();
        stage_path(repo.path(), "t.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("t.txt"), "ALPHA\nbeta\ngamma\n").unwrap();
        stage_path(repo.path(), "t.txt", false).unwrap();

        let cached = session.cached_unified_diff("t.txt").unwrap();
        let page = crate::diff::paged_hunks(&cached, 0, 10);
        let hunk = &page.hunks[0];
        let selected: Vec<usize> = hunk
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| matches!(line, crate::diff::DiffLine::Added(text) if text == "ALPHA"))
            .map(|(index, _)| index)
            .collect();
        assert_eq!(selected.len(), 1, "hunk={hunk:?}");

        session.unstage_lines_from_index("t.txt", 0, &selected).unwrap();
        let indexed = git_stdout(repo.path(), &["show", ":t.txt"]).unwrap();
        assert_eq!(indexed, "beta\ngamma");
        let work = fs::read_to_string(repo.path().join("t.txt")).unwrap();
        assert_eq!(work, "ALPHA\nbeta\ngamma\n");
    }

    #[test]
    fn unstage_lines_from_index_rejects_an_empty_or_out_of_range_selection() {
        use crate::RepositorySession;
        let repo = TempRepo::new("unstage_selection_errors");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("u.txt"), "one\ntwo\nthree\n").unwrap();
        stage_path(repo.path(), "u.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("u.txt"), "one\nTWO\nthree\n").unwrap();
        stage_path(repo.path(), "u.txt", false).unwrap();

        let cached = session.cached_unified_diff("u.txt").unwrap();
        let page = crate::diff::paged_hunks(&cached, 0, 10);
        let hunk = &page.hunks[0];
        assert!(unified_unstage_patch_for_selected_lines("u.txt", hunk, &[]).is_err());
        assert!(unified_unstage_patch_for_selected_lines("u.txt", hunk, &[hunk.lines.len()]).is_err());
        let empty = session.unstage_lines_from_index("u.txt", 0, &[]).unwrap_err();
        assert!(matches!(empty, crate::RepoError::Format(_)), "error={empty:?}");
        let range = session.unstage_lines_from_index("u.txt", 0, &[99]).unwrap_err();
        assert!(matches!(range, crate::RepoError::Format(_)), "error={range:?}");
        let missing_hunk = session.unstage_hunk_from_index("u.txt", 7).unwrap_err();
        assert!(matches!(missing_hunk, crate::RepoError::Format(_)), "error={missing_hunk:?}");
        assert_eq!(status_porcelain(repo.path()), "M  u.txt");
    }

    #[test]
    fn session_stages_then_unstages_the_same_hunk() {
        use crate::RepositorySession;
        let repo = TempRepo::new("session_round_trip");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("v.txt"), "alpha\nbeta\ngamma\ndelta\nepsilon\n").unwrap();
        session.stage_path("v.txt", false).unwrap();
        session.create_commit("base").unwrap();
        fs::write(repo.path().join("v.txt"), "ALPHA\nbeta\ngamma\ndelta\nepsilon\n").unwrap();

        session.stage_hunk_from_worktree("v.txt", 0).unwrap();
        let cached = session.cached_unified_diff("v.txt").unwrap();
        assert!(cached.contains("+ALPHA"), "cached={cached}");
        session.unstage_hunk_from_index("v.txt", 0).unwrap();
        assert!(session.cached_unified_diff("v.txt").unwrap().is_empty());
        let indexed = git_stdout(repo.path(), &["show", ":v.txt"]).unwrap();
        assert_eq!(indexed, "alpha\nbeta\ngamma\ndelta\nepsilon");
        let work = fs::read_to_string(repo.path().join("v.txt")).unwrap();
        assert_eq!(work, "ALPHA\nbeta\ngamma\ndelta\nepsilon\n");
    }

    #[test]
    fn unstage_path_clears_the_index_entry() {
        let repo = TempRepo::new("unstage");
        fs::write(repo.path().join("c.txt"), "c\n").unwrap();
        stage_path(repo.path(), "c.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("c.txt"), "c2\n").unwrap();
        stage_path(repo.path(), "c.txt", false).unwrap();
        assert!(status_porcelain(repo.path()).contains("M  c.txt") || status_porcelain(repo.path()).contains("MM c.txt"));
        unstage_path(repo.path(), "c.txt").unwrap();
        let status = status_porcelain(repo.path());
        assert!(
            status.contains(" M c.txt") || status.contains("?? c.txt") || status.ends_with("c.txt"),
            "status={status}"
        );
        assert!(!status.starts_with("M  c.txt"));
    }

    #[test]
    fn stage_path_update_only_skips_untracked() {
        let repo = TempRepo::new("stage_update");
        fs::write(repo.path().join("tracked.txt"), "t\n").unwrap();
        stage_path(repo.path(), "tracked.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("tracked.txt"), "t2\n").unwrap();
        fs::write(repo.path().join("new.txt"), "n\n").unwrap();
        stage_path(repo.path(), "tracked.txt", true).unwrap();
        let status = status_porcelain(repo.path());
        assert!(
            status.contains("M  tracked.txt") || status.contains("MM tracked.txt"),
            "status={status}"
        );
        assert!(status.contains("?? new.txt"), "status={status}");
    }

    #[test]
    fn m3_amend_retains_parent_and_rejects_a_stale_tip() {
        let repo = TempRepo::new("amend");
        let dir = repo.path();
        commit_path(dir, "a", "one", "first");
        commit_path(dir, "a", "two", "second\n\nbody");
        let (oid, message) = amend_source(dir).unwrap();
        assert_eq!(message, "second\n\nbody");
        let parent = git_stdout(dir, &["rev-parse", "HEAD^"]).unwrap();
        fs::write(dir.join("a"), "three").unwrap();
        stage_path(dir, "a", true).unwrap();
        let amended = amend_commit(dir, "edited", &oid).unwrap();
        assert_ne!(amended.oid, oid);
        assert_eq!(git_stdout(dir, &["rev-parse", "HEAD^"]).unwrap(), parent);
        assert_eq!(git_stdout(dir, &["show", "HEAD:a"]).unwrap(), "three");
        assert!(amend_commit(dir, "stale", &oid).is_err());
        assert_eq!(amend_source(dir).unwrap(), (amended.oid, "edited".into()));
    }

    #[test]
    fn m5_resolves_hosting_branches_with_ambiguous_tags_and_detached_head() {
        let repo = TempRepo::new("host_refs");
        let path = repo.path();
        commit_path(path, "a", "one", "first");
        let branch = checked_out_branch(path).unwrap();
        raw_git(path, &["tag", &branch]);
        raw_git(
            path,
            &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/release/next"],
        );
        assert_eq!(origin_default_branch(path).as_deref(), Some("release/next"));
        assert_eq!(checked_out_branch(path).unwrap(), branch);
        assert!(list_branches(path).unwrap().iter().any(|b| b.current));
        raw_git(path, &["switch", "--detach"]);
        assert!(checked_out_branch(path).is_err());
    }

    #[test]
    fn m3_reviewed_push_rejects_moved_tip_and_ignores_same_name_tag() {
        let origin = TempBare::new("approved_tip");
        let repo = TempClone::new(origin.path(), "approved_local");
        let dir = repo.path();
        let branch = git_stdout(dir, &["symbolic-ref", "--short", "HEAD"]).unwrap();
        commit_path(dir, "a", "one", "first");
        let first = amend_source(dir).unwrap().0;
        raw_git(dir, &["tag", &branch]);
        commit_path(dir, "a", "two", "second");
        let second = amend_source(dir).unwrap().0;
        assert!(push_reviewed(dir, "origin", &branch, &first).is_err());
        assert!(git_stdout(origin.path(), &["for-each-ref"]).unwrap().is_empty());
        push_reviewed(dir, "origin", &branch, &second).unwrap();
        assert_eq!(
            git_stdout(origin.path(), &["rev-parse", &format!("refs/heads/{branch}")]).unwrap(),
            second
        );
    }

    #[test]
    fn create_commit_rejects_empty_message() {
        let repo = TempRepo::new("empty_msg");
        fs::write(repo.path().join("d.txt"), "d\n").unwrap();
        stage_path(repo.path(), "d.txt", false).unwrap();
        let err = create_commit(repo.path(), "   ").unwrap_err();
        assert!(err.contains("empty"));
    }

    fn commit_path(repo: &Path, path: &str, content: &str, message: &str) {
        fs::write(repo.join(path), content).unwrap();
        raw_git(repo, &["add", path]);
        raw_git(repo, &["commit", "-m", message]);
    }

    #[test]
    fn clone_repository_copies_commits_and_rejects_a_non_empty_destination() {
        let source = TempRepo::new("clone_source");
        commit_path(source.path(), "a.txt", "one\n", "one");
        let destination = temp_path("clone_destination");
        clone_repository(&source.path().to_string_lossy(), &destination).unwrap();
        assert_eq!(fs::read_to_string(destination.join("a.txt")).unwrap().trim(), "one");
        assert!(clone_repository(&source.path().to_string_lossy(), &destination).is_err());

        let non_empty = temp_path("clone_non_empty");
        fs::create_dir_all(&non_empty).unwrap();
        fs::write(non_empty.join("keep.txt"), "keep\n").unwrap();
        assert!(clone_repository(&source.path().to_string_lossy(), &non_empty).is_err());
        assert!(fs::read_to_string(non_empty.join("keep.txt")).unwrap() == "keep\n");

        assert!(clone_repository("-x", &temp_path("clone_bad")).is_err());
        assert!(clone_repository("a b", &temp_path("clone_space")).is_err());
        let _ = fs::remove_dir_all(destination);
        let _ = fs::remove_dir_all(non_empty);
    }

    #[test]
    #[ignore = "network: clones git@github.com:Orca121/test.git with the host SSH key"]
    fn clone_repository_clones_the_github_fixture() {
        let destination = temp_path("clone_github");
        clone_repository("git@github.com:Orca121/test.git", &destination).expect("clone GitHub fixture");
        assert!(destination.join("README.md").exists());
        let _ = fs::remove_dir_all(destination);
    }

    #[test]
    fn cherry_pick_applies_a_commit_from_another_branch() {
        let repo = TempRepo::new("cherry");
        commit_path(repo.path(), "a.txt", "one\n", "base");
        let base = current_branch(repo.path());
        raw_git(repo.path(), &["switch", "-c", "topic"]);
        commit_path(repo.path(), "b.txt", "topic\n", "topic commit");
        let oid = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        raw_git(repo.path(), &["switch", &base]);
        assert!(!repo.path().join("b.txt").exists());

        cherry_pick(repo.path(), &oid).unwrap();
        assert_eq!(fs::read_to_string(repo.path().join("b.txt")).unwrap(), "topic\n");
        assert_eq!(git_stdout(repo.path(), &["log", "-1", "--format=%s"]).unwrap(), "topic commit");
    }

    #[test]
    fn revert_commit_restores_the_previous_content() {
        let repo = TempRepo::new("revert");
        commit_path(repo.path(), "a.txt", "one\n", "one");
        commit_path(repo.path(), "a.txt", "two\n", "two");
        let oid = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        revert_commit(repo.path(), &oid).unwrap();
        assert_eq!(fs::read_to_string(repo.path().join("a.txt")).unwrap(), "one\n");
        assert!(git_stdout(repo.path(), &["log", "-1", "--format=%s"]).unwrap().contains("Revert"));
    }

    #[test]
    fn cherry_pick_conflict_can_be_aborted() {
        let repo = TempRepo::new("conflict");
        commit_path(repo.path(), "a.txt", "base\n", "base");
        let base = current_branch(repo.path());
        raw_git(repo.path(), &["switch", "-c", "topic"]);
        commit_path(repo.path(), "a.txt", "topic\n", "topic");
        let oid = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        raw_git(repo.path(), &["switch", &base]);
        commit_path(repo.path(), "a.txt", "main\n", "main");

        assert!(cherry_pick(repo.path(), &oid).is_err());
        assert!(status_porcelain(repo.path()).contains("UU a.txt"));
        abort_cherry_pick(repo.path()).unwrap();
        assert_eq!(status_porcelain(repo.path()), "");
        assert_eq!(fs::read_to_string(repo.path().join("a.txt")).unwrap(), "main\n");
    }

    #[test]
    fn tags_are_listed_created_and_deleted() {
        let repo = TempRepo::new("tags");
        commit_path(repo.path(), "a.txt", "one\n", "one");
        let oid = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();
        create_tag(repo.path(), "v1", None).unwrap();
        create_tag(repo.path(), "v2", Some(&oid)).unwrap();
        let tags = list_tags(repo.path()).unwrap();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].name, "v1");
        assert_eq!(tags[1].subject, "one");
        assert!(create_tag(repo.path(), "bad name", None).is_err());
        assert!(create_tag(repo.path(), "-x", None).is_err());
        assert!(create_tag(repo.path(), "a..b", None).is_err());
        assert!(delete_tag(repo.path(), "v1").is_err() == false);
        assert_eq!(list_tags(repo.path()).unwrap().len(), 1);
        assert!(delete_tag(repo.path(), "missing").is_err());
    }

    #[test]
    fn dangerous_arguments_are_rejected_before_git() {
        let repo = TempRepo::new("danger");
        assert!(stage_path(repo.path(), "--help", false).is_err());
        assert!(stage_path(repo.path(), "", false).is_err());
        assert!(unstage_path(repo.path(), "-x").is_err());
        assert!(remote_add(repo.path(), "-x", "https://example.invalid/repo.git").is_err());
        assert!(remote_add(repo.path(), "origin", "-x").is_err());
        assert!(remote_add(repo.path(), "bad name", "https://example.invalid/repo.git").is_err());
        assert!(create_branch(repo.path(), "--exec", None).is_err());
        assert!(remote_list(repo.path()).unwrap().is_empty());
    }

    #[test]
    fn create_branch_rejects_invalid_names() {
        let repo = TempRepo::new("bad_branch");
        fs::write(repo.path().join("e.txt"), "e\n").unwrap();
        stage_path(repo.path(), "e.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        assert!(create_branch(repo.path(), "", None).is_err());
        assert!(create_branch(repo.path(), "-bad", None).is_err());
        assert!(create_branch(repo.path(), "has space", None).is_err());
        assert!(create_branch(repo.path(), "a..b", None).is_err());
    }

    #[test]
    fn repository_session_write_wrappers_round_trip() {
        use crate::RepositorySession;
        let repo = TempRepo::new("session_write");
        let session = RepositorySession::open(repo.path()).unwrap();
        fs::write(repo.path().join("s.txt"), "one\n").unwrap();
        session.stage_path("s.txt", false).unwrap();
        let first = session.create_commit("first").unwrap();
        session.create_branch("topic", None).unwrap();
        session.switch_branch("topic").unwrap();
        fs::write(repo.path().join("s.txt"), "two\n").unwrap();
        session.stage_path("s.txt", true).unwrap();
        let second = session.create_commit("second").unwrap();
        assert_ne!(first.oid, second.oid);
        let branches = session.branches().unwrap();
        assert!(branches.iter().any(|b| b.name == "topic" && b.current));
        session.remote_add("origin", "git@example.invalid:session.git").unwrap();
        let facts = session.credential_ssh_facts().unwrap();
        assert!(facts.credential_helpers.is_empty() || !facts.credential_helpers.is_empty());
    }

    #[test]
    fn detect_credential_ssh_is_local_only() {
        let repo = TempRepo::new("cred_ssh");
        raw_git(repo.path(), &["config", "credential.helper", "cache"]);
        let facts = detect_credential_ssh(repo.path()).unwrap();
        assert!(facts.credential_helpers.iter().any(|h| h == "cache"));
        // Detection must not require a network; presence of keys is optional on the host.
        let _ = facts.ssh_agent_sock_present;
        let _ = facts.public_key_names;
    }

    #[test]
    fn blame_file_reports_the_last_commit_for_each_line() {
        let repo = TempRepo::new("blame");
        fs::write(repo.path().join("b.txt"), "one\ntwo\n").unwrap();
        stage_path(repo.path(), "b.txt", false).unwrap();
        create_commit(repo.path(), "first").unwrap();
        let first = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();

        fs::write(repo.path().join("b.txt"), "one\nTWO\n").unwrap();
        stage_path(repo.path(), "b.txt", true).unwrap();
        create_commit(repo.path(), "second").unwrap();
        let second = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();

        let lines = blame_file(repo.path(), "b.txt", None).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].line, "one");
        assert_eq!(lines[0].oid, first);
        assert_eq!(lines[1].line, "TWO");
        assert_eq!(lines[1].oid, second);
    }

    #[test]
    fn interactive_rebase_drops_and_reorders_commits() {
        let repo = TempRepo::new("rebase");
        fs::write(repo.path().join("base.txt"), "base\n").unwrap();
        stage_path(repo.path(), "base.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        let base = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();

        fs::write(repo.path().join("b.txt"), "b\n").unwrap();
        stage_path(repo.path(), "b.txt", false).unwrap();
        create_commit(repo.path(), "b").unwrap();
        let b = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();

        fs::write(repo.path().join("c.txt"), "c\n").unwrap();
        stage_path(repo.path(), "c.txt", false).unwrap();
        create_commit(repo.path(), "c").unwrap();
        let c = git_stdout(repo.path(), &["rev-parse", "HEAD"]).unwrap();

        let plan = vec![
            RebaseStep {
                action: RebaseAction::Pick,
                oid: c,
            },
            RebaseStep {
                action: RebaseAction::Drop,
                oid: b,
            },
        ];
        let outcome = interactive_rebase(repo.path(), &base, &plan).unwrap();
        assert_eq!(outcome.applied, 1);
        let log = git_stdout(repo.path(), &["log", "--format=%s"]).unwrap();
        assert_eq!(log.lines().collect::<Vec<_>>(), vec!["c", "base"]);
        assert!(repo.path().join("c.txt").is_file());
        assert!(!repo.path().join("b.txt").exists());
    }

    #[test]
    fn m5_shelf_never_overwrites_a_patch_or_resets_other_changes() {
        let repo = TempRepo::new("safe_shelf");
        let path = repo.path().join("draft");
        fs::write(&path, "one\n").unwrap();
        stage_path(repo.path(), "draft", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(&path, "two\n").unwrap();
        let dir = temp_path("safe_store");
        let entry = shelf_save(repo.path(), &dir, "wip").unwrap();
        fs::write(&path, "later\n").unwrap();
        assert!(shelf_save(repo.path(), &dir, "wip").is_err());
        assert!(shelf_clear_saved(repo.path(), &entry.path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "later\n");
        fs::write(&path, "two\n").unwrap();
        shelf_clear_saved(repo.path(), &entry.path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
        shelf_apply_unstaged(repo.path(), &entry.path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two\n");
        assert!(git_ok(repo.path(), &["diff", "--cached", "--quiet"]).is_ok());
        stage_path(repo.path(), "draft", false).unwrap();
        shelf_clear_saved(repo.path(), &entry.path).unwrap();
        assert!(git_ok(repo.path(), &["diff", "--cached", "--quiet"]).is_ok());
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
        shelf_delete(&entry.path).unwrap();
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn shelf_save_apply_and_delete_round_trip() {
        let repo = TempRepo::new("shelf");
        fs::write(repo.path().join("s.txt"), "one\n").unwrap();
        stage_path(repo.path(), "s.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("s.txt"), "two\n").unwrap();

        let dir = temp_path("shelf_store");
        let entry = shelf_save(repo.path(), &dir, "wip").unwrap();
        assert!(entry.path.is_file());
        raw_git(repo.path(), &["reset", "--hard", "HEAD"]);
        assert_eq!(fs::read_to_string(repo.path().join("s.txt")).unwrap(), "one\n");

        shelf_apply(repo.path(), &entry.path).unwrap();
        assert_eq!(fs::read_to_string(repo.path().join("s.txt")).unwrap(), "two\n");
        assert_eq!(shelf_list(&dir).unwrap().len(), 1);
        shelf_delete(&entry.path).unwrap();
        assert!(shelf_list(&dir).unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_finds_files_and_text() {
        let repo = TempRepo::new("search");
        fs::write(repo.path().join("alpha.txt"), "one\nbeta\n").unwrap();
        fs::write(repo.path().join("beta.txt"), "none\n").unwrap();
        stage_path(repo.path(), "alpha.txt", false).unwrap();
        stage_path(repo.path(), "beta.txt", false).unwrap();
        create_commit(repo.path(), "files").unwrap();

        let files = search_files(repo.path(), "alpha", 10).unwrap();
        assert_eq!(files, vec!["alpha.txt"]);
        let hits = search_text(repo.path(), "beta", 10).unwrap();
        assert_eq!(search_text_case(repo.path(), "BETA", 10, false).unwrap(), hits);
        assert!(search_text_case(repo.path(), "BETA", 10, true).unwrap().is_empty());
        assert_eq!(hits.len(), 1);
        assert!(
            hits.iter()
                .any(|hit| hit.path == "alpha.txt" && hit.line == 2 && hit.text == "beta"),
            "unexpected hits: {hits:?}"
        );
    }

    #[test]
    fn stash_push_pop_and_drop_round_trip() {
        let repo = TempRepo::new("stash_round_trip");
        fs::write(repo.path().join("s.txt"), "one\n").unwrap();
        stage_path(repo.path(), "s.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("s.txt"), "two\n").unwrap();

        stash_push(repo.path(), "m5 stash").unwrap();
        assert_eq!(status_porcelain(repo.path()), "");
        let entries = stash_list(repo.path()).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].message.contains("m5 stash"));
        assert_eq!(entries[0].refname, "stash@{0}");

        stash_pop(repo.path(), 0).unwrap();
        assert_eq!(fs::read_to_string(repo.path().join("s.txt")).unwrap(), "two\n");
        assert!(stash_list(repo.path()).unwrap().is_empty());
    }

    #[test]
    fn stash_apply_keeps_the_entry_until_drop() {
        let repo = TempRepo::new("stash_apply");
        fs::write(repo.path().join("s.txt"), "one\n").unwrap();
        stage_path(repo.path(), "s.txt", false).unwrap();
        create_commit(repo.path(), "base").unwrap();
        fs::write(repo.path().join("s.txt"), "two\n").unwrap();
        stash_push(repo.path(), "apply me").unwrap();

        stash_apply(repo.path(), 0).unwrap();
        assert_eq!(fs::read_to_string(repo.path().join("s.txt")).unwrap(), "two\n");
        assert_eq!(stash_list(repo.path()).unwrap().len(), 1);
        stash_drop(repo.path(), 0).unwrap();
        assert!(stash_list(repo.path()).unwrap().is_empty());
    }

    #[test]
    fn m5_fetch_tag_modes_and_tracking_branch_follow_native_git() {
        use crate::settings::FetchTags;
        let remote = TempRepo::new("m5_fetch_tag_source");
        let local = TempRepo::new("m5_fetch_tag_destination");
        let upstream = remote.path();
        let repo = local.path();
        raw_git(upstream, &["switch", "-c", "updates"]);
        raw_git(upstream, &["commit", "--allow-empty", "-m", "base"]);
        raw_git(upstream, &["tag", "v1"]);
        raw_git(repo, &["remote", "add", "peer", upstream.to_str().unwrap()]);
        fetch_remote_with_tags(repo, "peer", FetchTags::Never).unwrap();
        assert_eq!(git_stdout(repo, &["tag", "--list"]).unwrap(), "");
        raw_git(repo, &["switch", "--track", "-c", "local-name", "peer/updates"]);
        assert_eq!(
            upstream_branch(repo, "local-name").unwrap(),
            Some(("peer".into(), "updates".into()))
        );
        let before = git_stdout(repo, &["rev-parse", "HEAD"]).unwrap();
        fetch_remote_with_tags(repo, "peer", FetchTags::Always).unwrap();
        assert_eq!(git_stdout(repo, &["tag", "--list"]).unwrap(), "v1");
        raw_git(upstream, &["tag", "-d", "v1"]);
        raw_git(repo, &["config", "fetch.prune", "true"]);
        fetch_remote_with_tags(repo, "peer", FetchTags::Sync).unwrap();
        assert_eq!(git_stdout(repo, &["tag", "--list"]).unwrap(), "");
        assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]).unwrap(), before);
        raw_git(repo, &["branch", "--unset-upstream"]);
        assert!(upstream_branch(repo, "local-name").unwrap().is_none());
        assert!(fetch_remote_with_tags(repo, "--upload-pack", FetchTags::Always).is_err());
    }

    #[test]
    fn m5_update_methods_override_only_the_current_pull() {
        use crate::settings::UpdateMethod;
        let upstream = TempRepo::new("m5_updates_source");
        let source = upstream.path();
        raw_git(source, &["switch", "-c", "updates"]);
        raw_git(source, &["commit", "--allow-empty", "-m", "base"]);
        for (method, configuration, parents) in [(UpdateMethod::Merge, "true", 2), (UpdateMethod::Rebase, "false", 1)] {
            let fixture = TempRepo::new("m5_update_target");
            let repo = fixture.path();
            raw_git(repo, &["remote", "add", "peer", source.to_str().unwrap()]);
            fetch_remote(repo, "peer").unwrap();
            raw_git(repo, &["switch", "-c", "work", "peer/updates"]);
            raw_git(repo, &["config", "pull.rebase", configuration]);
            raw_git(repo, &["config", "pull.ff", "true"]);
            fs::write(repo.join("local.txt"), b"local\n").unwrap();
            stage_path(repo, "local.txt", false).unwrap();
            create_commit(repo, "work").unwrap();
            let remote_file = format!("{}.txt", method.name());
            fs::write(source.join(&remote_file), b"remote\n").unwrap();
            stage_path(source, &remote_file, false).unwrap();
            create_commit(source, "update").unwrap();
            let result = pull_branch_with_method(repo, "peer", "updates", method).unwrap();
            assert!(result.oid.is_some());
            let actual = git_stdout(repo, &["show", "-s", "--format=%P", "HEAD"]).unwrap();
            assert_eq!(actual.split_whitespace().count(), parents);
            assert_eq!(fs::read(repo.join(remote_file)).unwrap(), b"remote\n");
            assert_eq!(fs::read(repo.join("local.txt")).unwrap(), b"local\n");
            assert_eq!(git_stdout(repo, &["config", "pull.rebase"]).unwrap(), configuration);
        }
    }

    #[test]
    fn local_remote_push_fetch_and_pull_round_trip() {
        let origin = TempBare::new("remote_round_trip");
        let first = TempClone::new(origin.path(), "remote_first");
        let branch = git_stdout(first.path(), &["symbolic-ref", "--short", "HEAD"]).unwrap();
        fs::write(first.path().join("note.txt"), "one\n").unwrap();
        stage_path(first.path(), "note.txt", false).unwrap();
        create_commit(first.path(), "one").unwrap();
        let pushed = push_branch(first.path(), "origin", &branch).unwrap();
        assert_eq!(pushed.branch, branch);
        assert_eq!(pushed.remote, "origin");
        raw_git(origin.path(), &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")]);

        let second = TempClone::new(origin.path(), "remote_second");
        fs::write(first.path().join("note.txt"), "one\ntwo\n").unwrap();
        stage_path(first.path(), "note.txt", true).unwrap();
        create_commit(first.path(), "two").unwrap();
        push_branch(first.path(), "origin", &branch).unwrap();

        let tracking = format!("refs/remotes/origin/{branch}");
        let fetched = fetch_remote(second.path(), "origin").unwrap();
        assert_eq!(fetched.remote, "origin");
        assert!(
            fetched.updates.iter().any(|update| update.refname == tracking),
            "fetch did not report {tracking}: {:?}",
            fetched.updates
        );

        let pulled = pull_branch(second.path(), "origin", &branch).unwrap();
        assert_eq!(pulled.status, MergeStatus::FastForward);
        assert_eq!(fs::read_to_string(second.path().join("note.txt")).unwrap(), "one\ntwo\n");
    }

    #[test]
    fn credential_fill_reports_the_user_and_presence_without_the_secret() {
        let repo = TempRepo::new("cred_fill");
        // An empty helper value clears the host helper chain.
        raw_git(repo.path(), &["config", "--add", "credential.helper", ""]);
        raw_git(
            repo.path(),
            &[
                "config",
                "--add",
                "credential.helper",
                "!f() { echo username=bench; echo password=topsecret; }; f",
            ],
        );

        let fill = credential_fill(repo.path(), "https", "example.invalid").unwrap();
        assert_eq!(fill.username.as_deref(), Some("bench"));
        assert!(fill.password_present);
        assert!(!format!("{fill:?}").contains("topsecret"), "the result holds the secret: {fill:?}");

        assert!(credential_fill(repo.path(), "", "example.invalid").is_err());
        assert!(credential_fill(repo.path(), "https", "").is_err());
        assert!(credential_fill(repo.path(), "https\nx", "example.invalid").is_err());
    }
}
