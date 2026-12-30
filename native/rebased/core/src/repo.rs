//! Read-only repository session over the `git-cli` adapter.
//!
//! `RepositorySession` opens a work tree or a bare repository and reads
//! status, the commit log, one commit, and a text diff. Every read runs the
//! Git CLI with `GIT_OPTIONAL_LOCKS=0` so that a read cannot take a lock.
//!
//! The module uses the standard library only. It does not link `gix`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::diff::DiffLine;
use crate::git_compat::{
    detect_alternates, detect_partial_clone, detect_repo, list_remotes, list_submodules, list_worktrees, submodule_status,
    PartialCloneFacts, RemoteUrl, RepoGitFacts, SubmoduleInfo, SubmoduleStatus, WorktreeEntry,
};

/// Signature verdict from Git for one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitSignature {
    Unsigned,
    Verified { signer: String, fingerprint: String },
    UnknownTrust,
    Expired,
    ExpiredKey,
    RevokedKey,
    Bad,
    Unavailable,
}

impl CommitSignature {
    fn from_git(status: &str, signer: &str, fingerprint: &str) -> Self {
        match status {
            "N" => Self::Unsigned,
            "G" if !fingerprint.is_empty() => Self::Verified {
                signer: signer.chars().filter(|c| !c.is_control()).take(256).collect(),
                fingerprint: fingerprint.chars().filter(|c| !c.is_control()).take(128).collect(),
            },
            "U" => Self::UnknownTrust,
            "X" => Self::Expired,
            "Y" => Self::ExpiredKey,
            "R" => Self::RevokedKey,
            "B" => Self::Bad,
            _ => Self::Unavailable,
        }
    }
}

/// A failure in a read-only repository operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoError {
    /// The `git` executable could not be started.
    Spawn(String),
    /// The Git command exited with a non-zero status.
    Git { args: String, stderr: String },
    /// The Git output does not have the documented shape.
    Format(String),
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(message) => f.write_str(message),
            Self::Git { args, stderr } => write!(f, "`git {args}` failed: {stderr}"),
            Self::Format(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for RepoError {}

/// One entry of `git status --porcelain=v1`.
///
/// `index` and `worktree` hold the two status characters of the entry. Git
/// uses `?` for an untracked file and `!` for an ignored file. A space means
/// "unchanged". `original_path` is set for a rename or a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    /// Status of the index, the first character of `XY`.
    pub index: char,
    /// Status of the work tree, the second character of `XY`.
    pub worktree: char,
    /// Path relative to the work tree root.
    pub path: String,
    /// Source path of a rename or a copy.
    pub original_path: Option<String>,
}

impl StatusEntry {
    pub fn is_unmerged(&self) -> bool {
        matches!(self.code(), ['D', 'D'] | ['A', 'A'] | ['A' | 'D' | 'U', 'U'] | ['U', 'A' | 'D'])
    }

    /// Return the two status characters in the order of `git status`.
    pub fn code(&self) -> [char; 2] {
        [self.index, self.worktree]
    }

    /// Render the entry in the `git status --porcelain=v1` text form.
    ///
    /// A rename renders as `XY <new path> <- <original path>`. The NUL form
    /// of Git stores the new path first and the original path second.
    pub fn render(&self) -> String {
        let mut text = format!("{}{} {}", self.index, self.worktree, self.path);
        if let Some(original) = &self.original_path {
            text.push_str(" <- ");
            text.push_str(original);
        }
        text
    }
}

/// One commit of `git log`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitSummary {
    /// Full object ID.
    pub oid: String,
    /// Abbreviated object ID, as `git log` shows it.
    pub short_oid: String,
    /// First line of the commit message.
    pub subject: String,
    /// Author name.
    pub author_name: String,
    /// Author email as stored in the commit.
    pub author_email: String,
    /// Author date in strict ISO 8601 form.
    pub author_time: String,
    /// Author date in the host time zone, with minute precision.
    pub local_time: String,
    /// Committer date in the host time zone, with minute precision.
    pub commit_local_time: String,
    /// Parent object IDs, first parent first.
    pub parents: Vec<String>,
}

/// One commit with its message body, parents, and changed paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetail {
    /// The commit fields that `log` shows.
    pub summary: CommitSummary,
    /// Commit message without the subject line. Empty when there is none.
    pub body: String,
    /// Parent object IDs in order.
    pub parents: Vec<String>,
    /// Paths that differ from the first parent. Root commits list every path.
    pub changed_paths: Vec<String>,
}

/// One content line of a parsed text diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoDiffLine {
    /// The line without the `+`, `-`, or space prefix.
    pub text: String,
    /// The line number in the old file for an unchanged or a removed line.
    pub old_line: Option<usize>,
    /// The line number in the new file for an unchanged or an added line.
    pub new_line: Option<usize>,
}

impl RepoDiffLine {
    /// Convert the line to the `DiffLine` model of the diff surface.
    pub fn to_diff_line(&self) -> DiffLine {
        if self.old_line.is_none() {
            DiffLine::Added(self.text.clone())
        } else if self.new_line.is_none() {
            DiffLine::Removed(self.text.clone())
        } else {
            DiffLine::Context(self.text.clone())
        }
    }
}

/// A parsed text diff.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepoDiff {
    /// Content lines in diff order.
    pub lines: Vec<RepoDiffLine>,
}

impl RepoDiff {
    /// Parse the text form of `git diff`.
    ///
    /// The parser reads the hunk headers and the content lines. It ignores
    /// the file headers, the index line, and the "no newline" markers.
    pub fn parse(text: &str) -> Result<Self, RepoError> {
        let mut lines = Vec::new();
        let mut old_line = 0usize;
        let mut new_line = 0usize;

        for raw in text.lines() {
            if raw.starts_with("@@ ") {
                let (old, new) = parse_hunk_header(raw)?;
                old_line = old;
                new_line = new;
                continue;
            }
            if old_line == 0 && new_line == 0 {
                continue;
            }
            let (prefix, rest) = match raw.chars().next() {
                Some(prefix @ (' ' | '+' | '-')) => (prefix, &raw[1..]),
                _ => continue,
            };
            let line = match prefix {
                '+' => {
                    let line = RepoDiffLine {
                        text: rest.to_string(),
                        old_line: None,
                        new_line: Some(new_line),
                    };
                    new_line += 1;
                    line
                }
                '-' => {
                    let line = RepoDiffLine {
                        text: rest.to_string(),
                        old_line: Some(old_line),
                        new_line: None,
                    };
                    old_line += 1;
                    line
                }
                _ => {
                    let line = RepoDiffLine {
                        text: rest.to_string(),
                        old_line: Some(old_line),
                        new_line: Some(new_line),
                    };
                    old_line += 1;
                    new_line += 1;
                    line
                }
            };
            lines.push(line);
        }

        Ok(Self { lines })
    }

    /// Convert every line to the `DiffLine` model of the diff surface.
    pub fn diff_lines(&self) -> Vec<DiffLine> {
        self.lines.iter().map(RepoDiffLine::to_diff_line).collect()
    }
}

fn parse_hunk_header(header: &str) -> Result<(usize, usize), RepoError> {
    let mut fields = header.splitn(4, ' ');
    let marker = fields.next();
    let old = fields.next();
    let new = fields.next();
    let (Some("@@"), Some(old), Some(new)) = (marker, old, new) else {
        return Err(RepoError::Format(format!("unexpected diff hunk header: {header}")));
    };
    Ok((parse_hunk_range(old, '-')?, parse_hunk_range(new, '+')?))
}

fn parse_hunk_range(field: &str, prefix: char) -> Result<usize, RepoError> {
    let field = field
        .strip_prefix(prefix)
        .ok_or_else(|| RepoError::Format(format!("unexpected diff hunk range: {field}")))?;
    let start = field.split_once(',').map_or(field, |(start, _count)| start);
    start
        .parse::<usize>()
        .map_err(|_| RepoError::Format(format!("unexpected diff hunk range: {field}")))
}

/// A read-only session on one Git repository.
#[derive(Debug, Clone)]
pub struct RepositorySession {
    path: PathBuf,
    facts: RepoGitFacts,
}

/// Filters for a commit log query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogQuery {
    /// Match the subject with this text.
    pub text: Option<String>,
    /// Start from these branches or revisions instead of HEAD.
    pub branches: Vec<String>,
    /// Include local branches, remote branches and tags when no specific ref is selected.
    pub all_branches: bool,
    /// Restrict to these author names or emails.
    pub authors: Vec<String>,
    /// Restrict to commits younger than this many days.
    pub since_days: Option<u32>,
    /// Restrict to commits that touch these paths.
    pub paths: Vec<String>,
    /// Match the text with case sensitivity.
    pub match_case: bool,
    /// Treat the text as a regular expression.
    pub regex: bool,
}

impl LogQuery {
    /// True when no filter is set.
    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(str::is_empty)
            && self.branches.is_empty()
            && !self.all_branches
            && self.authors.is_empty()
            && self.since_days.is_none()
            && self.paths.is_empty()
    }
}

impl RepositorySession {
    /// Open a work tree or a bare repository.
    ///
    /// The Git CLI decides whether `path` is a repository. A path that is not
    /// a repository returns a `RepoError::Git` error.
    pub fn open(path: &Path) -> Result<Self, RepoError> {
        let facts = detect_repo(path).map_err(|message| RepoError::Git {
            args: "rev-parse".to_string(),
            stderr: message,
        })?;
        Ok(Self {
            path: path.to_path_buf(),
            facts,
        })
    }

    /// The path that the session was opened on.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The repository facts from the `git-cli` adapter.
    pub fn facts(&self) -> &RepoGitFacts {
        &self.facts
    }

    /// List the work trees with `git worktree list --porcelain`.
    ///
    /// A session that was opened on a linked work tree still lists every work
    /// tree of the main repository.
    pub fn worktrees(&self) -> Result<Vec<WorktreeEntry>, RepoError> {
        list_worktrees(&self.path).map_err(|message| adapter_error("worktree list", message))
    }

    /// List the submodules that `.gitmodules` declares.
    pub fn submodules(&self) -> Result<Vec<SubmoduleInfo>, RepoError> {
        list_submodules(&self.path).map_err(|message| adapter_error("config -f .gitmodules", message))
    }

    /// Read `git submodule status` without recursion.
    pub fn submodule_status(&self) -> Result<Vec<SubmoduleStatus>, RepoError> {
        submodule_status(&self.path).map_err(|message| adapter_error("submodule status", message))
    }

    /// Read the partial clone state from the local config.
    pub fn partial_clone(&self) -> Result<PartialCloneFacts, RepoError> {
        detect_partial_clone(&self.path).map_err(|message| adapter_error("config --get-regexp", message))
    }

    /// Read the alternate object directories.
    ///
    /// `None` means the alternates file is absent or empty.
    pub fn alternates(&self) -> Result<Option<Vec<String>>, RepoError> {
        detect_alternates(&self.path).map_err(|message| adapter_error("rev-parse --git-path", message))
    }

    /// List the remote URLs with `git remote -v`.
    pub fn remotes(&self) -> Result<Vec<RemoteUrl>, RepoError> {
        list_remotes(&self.path).map_err(|message| adapter_error("remote -v", message))
    }

    /// Create a commit from the index through the M3 write adapter.
    pub fn create_commit(&self, message: &str) -> Result<crate::write_ops::CommitResult, RepoError> {
        crate::write_ops::create_commit(&self.path, message).map_err(|message| adapter_error("commit", message))
    }

    /// Read branch and tag tips. Use the peeled object for annotated tags.
    pub fn log_references(&self) -> Result<Vec<LogReference>, RepoError> {
        let bytes = run_git(
            &self.path,
            &[
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(symref)",
                "refs/heads/",
                "refs/remotes/",
                "refs/tags/",
            ],
        )?;
        String::from_utf8_lossy(&bytes)
            .lines()
            .map(|line| {
                let mut fields = line.split('\0');
                let (Some(reference), Some(oid), Some(peeled), Some(symbolic), None) =
                    (fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
                else {
                    return Err(RepoError::Format("malformed reference".into()));
                };
                if !symbolic.is_empty() {
                    return Ok(None);
                }
                let (kind, name) = if let Some(name) = reference.strip_prefix("refs/heads/") {
                    (ReferenceKind::Local, name)
                } else if let Some(name) = reference.strip_prefix("refs/remotes/") {
                    (ReferenceKind::Remote, name)
                } else if let Some(name) = reference.strip_prefix("refs/tags/") {
                    (ReferenceKind::Tag, name)
                } else {
                    return Ok(None);
                };
                Ok(Some(LogReference {
                    kind,
                    name: name.into(),
                    refname: reference.into(),
                    oid: if peeled.is_empty() { oid } else { peeled }.into(),
                }))
            })
            .filter_map(Result::transpose)
            .collect()
    }

    /// Return branches that contain a selected commit, including remote branches.
    pub fn containing_branches(&self, oid: &str) -> Result<Vec<String>, RepoError> {
        if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(RepoError::Format("expected a full commit ID".into()));
        }
        let bytes = run_git(
            &self.path,
            &[
                "for-each-ref",
                &format!("--contains={oid}"),
                "--format=%(refname:strip=2)%00%(symref)",
                "refs/heads/",
                "refs/remotes/",
            ],
        )?;
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| line.strip_suffix('\0').map(str::to_string))
            .collect())
    }

    /// List local branches.
    pub fn branches(&self) -> Result<Vec<crate::write_ops::BranchInfo>, RepoError> {
        crate::write_ops::list_branches(&self.path).map_err(|message| adapter_error("branch list", message))
    }

    /// Create a local branch.
    pub fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), RepoError> {
        crate::write_ops::create_branch(&self.path, name, start_point).map_err(|message| adapter_error("branch", message))
    }

    /// Switch to a local branch.
    pub fn switch_branch(&self, name: &str) -> Result<(), RepoError> {
        crate::write_ops::switch_branch(&self.path, name).map_err(|message| adapter_error("switch", message))
    }

    /// Merge a local branch into HEAD.
    pub fn merge_branch(&self, branch: &str, message: Option<&str>) -> Result<crate::write_ops::MergeResult, RepoError> {
        crate::write_ops::merge_branch(&self.path, branch, message).map_err(|message| adapter_error("merge", message))
    }

    /// Abort an in-progress merge.
    pub fn abort_merge(&self) -> Result<(), RepoError> {
        crate::write_ops::abort_merge(&self.path).map_err(|message| adapter_error("merge --abort", message))
    }

    /// Read the three index stages of a conflicted path.
    ///
    /// A missing stage (an add or a delete on one side) reads as an empty text.
    pub fn merge_versions(&self, path: &str) -> Result<(String, String, String), RepoError> {
        let read = |stage: u8| -> Result<String, RepoError> {
            let spec = format!(":{stage}:{path}");
            let output = crate::process::git_command()
                .arg("-C")
                .arg(&self.path)
                .args(["show", "--end-of-options", &spec])
                .output()
                .map_err(|error| RepoError::Spawn(format!("failed to run `git show {spec}`: {error}")))?;
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            } else {
                Ok(String::new())
            }
        };
        Ok((read(1)?, read(2)?, read(3)?))
    }

    /// List paths with unmerged index entries.
    pub fn conflicted_paths(&self) -> Result<Vec<String>, RepoError> {
        crate::write_ops::conflicted_paths(&self.path).map_err(|message| adapter_error("diff --diff-filter=U", message))
    }

    /// Stage a path into the index.
    pub fn stage_path(&self, path: &str, update_only: bool) -> Result<(), RepoError> {
        crate::write_ops::stage_path(&self.path, path, update_only).map_err(|message| adapter_error("add", message))
    }

    /// Apply a unified diff to the index (line / hunk staging).
    pub fn stage_patch(&self, patch: &str) -> Result<(), RepoError> {
        crate::write_ops::stage_patch(&self.path, patch).map_err(|message| adapter_error("apply --cached", message))
    }

    /// Read the HEAD to work-tree diff for one path as unified diff text.
    pub fn worktree_unified_diff(&self, path: &str) -> Result<String, RepoError> {
        crate::write_ops::worktree_unified_diff(&self.path, path).map_err(|message| adapter_error("diff HEAD", message))
    }

    /// Read the complete display context for one tracked file. Keep the base revision with the result.
    pub fn worktree_view(&self, path: &str) -> Result<(Option<String>, crate::RowPage), RepoError> {
        let head = match run_git(&self.path, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
            Ok(bytes) => Some(String::from_utf8_lossy(&bytes).trim().to_owned()),
            Err(RepoError::Git { .. }) if run_git(&self.path, &["symbolic-ref", "-q", "HEAD"]).is_ok() => None,
            Err(error) => return Err(error),
        };
        let base = match &head {
            Some(oid) => oid.clone(),
            None => self.empty_tree_oid()?,
        };
        let text = self.viewer_patch(&base, None, path)?;
        Ok((head, crate::paged_rows(&text, 0, usize::MAX)))
    }

    /// Read all context for the file viewer without changing patch generation for staging.
    pub fn viewer_patch(&self, base: &str, tip: Option<&str>, path: &str) -> Result<String, RepoError> {
        if path.is_empty()
            || !Path::new(path)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(RepoError::Format("expected a repository-relative file path".into()));
        }
        let mut args = vec!["--literal-pathspecs", "diff", "--no-color", "--unified=2147483647"];
        if tip.is_none() {
            args.push("--no-ext-diff");
        }
        args.extend(["--end-of-options", base]);
        args.extend(tip);
        args.extend(["--", path]);
        let bytes = run_git(&self.path, &args)?;
        String::from_utf8(bytes).map_err(|_| RepoError::Format("diff output is not valid UTF-8".into()))
    }

    /// Read the index to work-tree diff for one path as unified diff text.
    pub fn unstaged_unified_diff(&self, path: &str) -> Result<String, RepoError> {
        crate::write_ops::unstaged_unified_diff(&self.path, path).map_err(|message| adapter_error("diff", message))
    }

    /// Read the HEAD to index diff for one path as unified diff text.
    pub fn cached_unified_diff(&self, path: &str) -> Result<String, RepoError> {
        crate::write_ops::cached_unified_diff(&self.path, path).map_err(|message| adapter_error("diff --cached", message))
    }

    /// Stage one whole hunk of the index to work-tree diff.
    ///
    /// `hunk_index` counts the hunks of the unstaged diff for `path`. The
    /// method parses the diff, builds a patch for that hunk, and applies it
    /// with `git apply --cached`.
    pub fn stage_hunk_from_worktree(&self, path: &str, hunk_index: usize) -> Result<(), RepoError> {
        let text = self.unstaged_unified_diff(path)?;
        let page = crate::diff::paged_hunks(&text, hunk_index, 1);
        let Some(hunk) = page.hunks.first() else {
            return Err(RepoError::Format(format!("diff for {path} has no hunk {hunk_index}")));
        };
        let patch = crate::write_ops::unified_patch_for_hunk(path, hunk);
        self.stage_patch(&patch)
    }

    /// Stage the selected lines of one hunk of the index to work-tree diff.
    ///
    /// `line_indices` are indices into `hunk.lines`. The method builds a patch
    /// that holds only the selected added or removed lines and applies it with
    /// `git apply --cached`.
    pub fn stage_lines_from_worktree(&self, path: &str, hunk_index: usize, line_indices: &[usize]) -> Result<(), RepoError> {
        let text = self.unstaged_unified_diff(path)?;
        let page = crate::diff::paged_hunks(&text, hunk_index, 1);
        let Some(hunk) = page.hunks.first() else {
            return Err(RepoError::Format(format!("diff for {path} has no hunk {hunk_index}")));
        };
        let patch = crate::write_ops::unified_patch_for_selected_lines(path, hunk, line_indices).map_err(RepoError::Format)?;
        self.stage_patch(&patch)
    }

    /// Unstage one whole hunk of the HEAD to index diff.
    ///
    /// `hunk_index` counts the hunks of the cached diff for `path`. The
    /// method parses the diff, builds a patch for that hunk, and reverses it
    /// into the index with `git apply --cached --reverse`.
    pub fn unstage_hunk_from_index(&self, path: &str, hunk_index: usize) -> Result<(), RepoError> {
        let text = self.cached_unified_diff(path)?;
        let page = crate::diff::paged_hunks(&text, hunk_index, 1);
        let Some(hunk) = page.hunks.first() else {
            return Err(RepoError::Format(format!("cached diff for {path} has no hunk {hunk_index}")));
        };
        let patch = crate::write_ops::unified_patch_for_hunk(path, hunk);
        crate::write_ops::unstage_patch(&self.path, &patch).map_err(|message| adapter_error("apply --cached --reverse", message))
    }

    /// Unstage the selected lines of one hunk of the HEAD to index diff.
    ///
    /// `line_indices` are indices into `hunk.lines`. The method builds a
    /// patch that holds only the selected added or removed lines and reverses
    /// it into the index with `git apply --cached --reverse`.
    pub fn unstage_lines_from_index(&self, path: &str, hunk_index: usize, line_indices: &[usize]) -> Result<(), RepoError> {
        let text = self.cached_unified_diff(path)?;
        let page = crate::diff::paged_hunks(&text, hunk_index, 1);
        let Some(hunk) = page.hunks.first() else {
            return Err(RepoError::Format(format!("cached diff for {path} has no hunk {hunk_index}")));
        };
        let patch = crate::write_ops::unified_unstage_patch_for_selected_lines(path, hunk, line_indices).map_err(RepoError::Format)?;
        crate::write_ops::unstage_patch(&self.path, &patch).map_err(|message| adapter_error("apply --cached --reverse", message))
    }

    /// Unstage a path from the index.
    pub fn unstage_path(&self, path: &str) -> Result<(), RepoError> {
        crate::write_ops::unstage_path(&self.path, path).map_err(|message| adapter_error("restore --staged", message))
    }

    /// Add a remote.
    pub fn remote_add(&self, name: &str, url: &str) -> Result<(), RepoError> {
        crate::write_ops::remote_add(&self.path, name, url).map_err(|message| adapter_error("remote add", message))
    }

    /// Detect credential helper and SSH configuration without network calls.
    pub fn credential_ssh_facts(&self) -> Result<crate::write_ops::CredentialSshFacts, RepoError> {
        crate::write_ops::detect_credential_ssh(&self.path).map_err(|message| adapter_error("credential/ssh detect", message))
    }

    /// Read `git status --porcelain=v1 -z`.
    ///
    /// A rename or a copy is one entry. The NUL form stores the new path
    /// first and the original path second. A bare repository has no work
    /// tree, so its status is empty.
    pub fn status(&self) -> Result<Vec<StatusEntry>, RepoError> {
        if self.facts.bare {
            return Ok(Vec::new());
        }
        let output = run_git(&self.path, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
        let text = String::from_utf8_lossy(&output).into_owned();
        parse_status(&text)
    }

    /// Read a page of the commit log, newest first.
    ///
    /// `skip` is the number of commits to omit from the newest end. `limit`
    /// is the maximum number of commits to return. An empty repository
    /// returns an empty vector.
    pub fn log(&self, skip: usize, limit: usize) -> Result<Vec<CommitSummary>, RepoError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(start) = self.head_revision()? else {
            return Ok(Vec::new());
        };

        let args = log_args(&start, skip, limit);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run_git(&self.path, &args)?;
        parse_log(&String::from_utf8_lossy(&output))
    }

    /// List commits whose subject matches `pattern`, newest first.
    pub fn log_filtered(&self, skip: usize, limit: usize, pattern: &str) -> Result<Vec<CommitSummary>, RepoError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(start) = self.head_revision()? else {
            return Ok(Vec::new());
        };
        let mut args = log_args(&start, skip, limit);
        args.push("--fixed-strings".to_string());
        args.push("-i".to_string());
        args.push(format!("--grep={pattern}"));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run_git(&self.path, &args)?;
        parse_log(&String::from_utf8_lossy(&output))
    }

    pub(crate) fn log_hash(&self, query: &LogQuery) -> Result<Option<String>, RepoError> {
        let Some(text) = query.text.as_deref() else {
            return Ok(None);
        };
        if query.regex || !(4..=64).contains(&text.len()) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        let hash = text.to_ascii_lowercase();
        let candidate = crate::process::git_command()
            .arg("-C")
            .arg(&self.path)
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &format!("{hash}^{{commit}}"),
            ])
            .output()
            .map_err(|err| RepoError::Spawn(err.to_string()))?;
        let oid = String::from_utf8_lossy(&candidate.stdout).trim().to_owned();
        Ok((candidate.status.success() && oid.starts_with(&hash)).then_some(oid))
    }

    fn filtered_log_args(&self, query: &LogQuery) -> Result<Vec<String>, RepoError> {
        let starts = self.log_starts(query)?;
        if starts.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(oid) = self.log_hash(query)? {
            if !query.branches.is_empty() || !query.all_branches {
                let mut reachable = false;
                for tip in starts {
                    let check = crate::process::git_command()
                        .arg("-C")
                        .arg(&self.path)
                        .args(["merge-base", "--is-ancestor", &oid, &tip])
                        .output()
                        .map_err(|err| RepoError::Spawn(err.to_string()))?;
                    match check.status.code() {
                        Some(0) => {
                            reachable = true;
                            break;
                        }
                        Some(1) => {}
                        _ => return Err(adapter_error("merge-base", String::from_utf8_lossy(&check.stderr).to_string())),
                    }
                }
                if !reachable {
                    return Ok(Vec::new());
                }
            }
            let mut args = vec!["--no-walk".to_owned(), oid];
            push_log_query_args(
                &mut args,
                &LogQuery {
                    text: None,
                    ..query.clone()
                },
            );
            return Ok(args);
        }
        let mut args = starts;
        push_log_query_args(&mut args, query);
        Ok(args)
    }

    fn log_starts(&self, query: &LogQuery) -> Result<Vec<String>, RepoError> {
        if !query.branches.is_empty() {
            if query.branches.iter().any(|name| name.is_empty() || name.starts_with('-')) {
                return Err(RepoError::Format("Invalid branch filter".into()));
            }
            return Ok(query.branches.clone());
        }
        let mut starts = Vec::new();
        if query.all_branches {
            starts.extend(["--branches".to_owned(), "--remotes".to_owned(), "--tags".to_owned()]);
        }
        starts.extend(self.head_revision()?);
        Ok(starts)
    }

    /// List commits that match `query`, newest first.
    pub fn log_query(&self, skip: usize, limit: usize, query: &LogQuery) -> Result<Vec<CommitSummary>, RepoError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let starts = self.filtered_log_args(query)?;
        if starts.is_empty() {
            return Ok(Vec::new());
        }
        let mut args = vec![
            "log".to_string(),
            "-z".to_string(),
            LOG_DATE.to_string(),
            LOG_FORMAT.to_string(),
            "--no-show-signature".into(),
            format!("--skip={skip}"),
            format!("--max-count={limit}"),
        ];
        args.extend(starts);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run_git(&self.path, &args)?;
        parse_log(&String::from_utf8_lossy(&output))
    }

    /// Return a global row and its object ID without retaining the entire log.
    pub fn log_position(&self, query: &LogQuery, target: LogTarget) -> Result<Option<(usize, String)>, RepoError> {
        let (oid, child) = match target {
            LogTarget::ChildOf(oid) => (oid, true),
            LogTarget::Commit(name) => {
                let name = name.trim();
                let candidate = if name == "HEAD" {
                    self.head_revision()?
                } else {
                    let refs = self.log_references()?;
                    let mut matches = refs.iter().filter(|r| r.refname == name || r.name == name);
                    if let Some(first) = matches.next() {
                        if matches.any(|other| other.oid != first.oid) {
                            return Ok(None);
                        }
                        Some(first.oid.clone())
                    } else {
                        self.log_hash(&LogQuery {
                            text: Some(name.into()),
                            ..Default::default()
                        })?
                    }
                };
                let Some(oid) = candidate else { return Ok(None) };
                (oid, false)
            }
        };
        self.log_position_by_id(query, &oid, child, None)
    }

    pub(crate) fn log_position_by_id(
        &self,
        query: &LogQuery,
        oid: &str,
        child: bool,
        cancel: Option<&crate::cancel::CancelToken>,
    ) -> Result<Option<(usize, String)>, RepoError> {
        use std::io::{BufRead, BufReader, Read};
        let starts = self.filtered_log_args(query)?;
        if starts.is_empty() {
            return Ok(None);
        }
        let mut process = crate::process::git_command()
            .arg("-C")
            .arg(&self.path)
            .args(["log", "--format=%H %P", "--no-show-signature"])
            .args(starts)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| RepoError::Spawn(err.to_string()))?;
        let mut stderr = process.stderr.take().unwrap();
        let errors = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            bytes
        });
        let mut reader = BufReader::new(process.stdout.take().unwrap());
        let mut line = String::new();
        let mut row = 0;
        let found = loop {
            if cancel.is_some_and(|token| token.is_cancelled()) {
                let _ = process.kill();
                break Err(RepoError::Spawn("log search cancelled".into()));
            }
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break Ok(None),
                Err(e) => break Err(RepoError::Spawn(e.to_string())),
                Ok(_) => {}
            }
            let mut fields = line.split_ascii_whitespace();
            let Some(id) = fields.next() else { continue };
            let matches = if child { fields.any(|parent| parent == oid) } else { id == oid };
            if matches {
                break Ok(Some((row, id.to_owned())));
            }
            row += 1;
        };
        drop(reader);
        let status = process.wait();
        let message = errors.join().unwrap_or_default();
        if !status.map_err(|e| RepoError::Spawn(e.to_string()))?.success() && matches!(found, Ok(None)) {
            return Err(adapter_error("log", String::from_utf8_lossy(&message).into_owned()));
        }
        found
    }

    /// Count the commits that match `query`.
    pub fn log_query_count(&self, query: &LogQuery) -> Result<usize, RepoError> {
        let starts = self.filtered_log_args(query)?;
        if starts.is_empty() {
            return Ok(0);
        }
        let mut args = vec!["rev-list".to_string(), "--count".to_string()];
        args.extend(starts);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run_git(&self.path, &args)?;
        Ok(String::from_utf8_lossy(&output).trim().parse().unwrap_or(0))
    }

    /// List commits that touched one path, newest first.
    pub fn file_history(&self, path: &str, limit: usize) -> Result<Vec<CommitSummary>, RepoError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(start) = self.head_revision()? else {
            return Ok(Vec::new());
        };
        let mut args = log_args(&start, 0, limit);
        args.push("--".to_string());
        args.push(path.to_string());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run_git(&self.path, &args)?;
        parse_log(&String::from_utf8_lossy(&output))
    }

    /// Count the commits that the log addresses.
    ///
    /// An empty repository returns zero. The count is the number of revisions
    /// that `git rev-list --count` reports, so a surface can show a total and
    /// an honest residency limit.
    pub fn commit_count(&self) -> Result<usize, RepoError> {
        let Some(start) = self.head_revision()? else {
            return Ok(0);
        };
        let output = run_git(&self.path, &["rev-list", "--count", &start])?;
        let text = String::from_utf8_lossy(&output);
        text.trim()
            .parse::<usize>()
            .map_err(|_| RepoError::Format(format!("unexpected `git rev-list --count` output: {}", text.trim())))
    }

    /// Count only commits reachable from HEAD. Use Git when the graph cannot represent the active history.
    pub fn commit_count_fast(&self) -> Result<usize, RepoError> {
        let Some(head) = self.head_revision()? else {
            return Ok(0);
        };
        let git_dir = run_git(&self.path, &["rev-parse", "--absolute-git-dir"])?;
        let git_dir = String::from_utf8_lossy(&git_dir).trim().to_string();
        let git_dir = Path::new(&git_dir);
        if self.facts.shallow || git_dir.join("info/grafts").exists() || std::env::var_os("GIT_REPLACE_REF_BASE").is_some() {
            return self.commit_count();
        }
        if let Ok(Some(graph)) = crate::commit_graph::CommitGraph::open(git_dir) {
            let replacements = run_git(&self.path, &["for-each-ref", "--count=1", "--format=%(refname)", "refs/replace"])?;
            if replacements.is_empty() {
                if let Some(count) = graph.reachable_count(&head) {
                    return Ok(count);
                }
            }
        }
        self.commit_count()
    }

    /// Read the commit graph of the repository when the file exists.
    pub fn commit_graph(&self) -> Result<Option<crate::commit_graph::CommitGraph>, RepoError> {
        let git_dir = run_git(&self.path, &["rev-parse", "--absolute-git-dir"])?;
        let git_dir = String::from_utf8_lossy(&git_dir).trim().to_string();
        crate::commit_graph::CommitGraph::open(Path::new(&git_dir)).map_err(|message| RepoError::Format(format!("commit graph: {message}")))
    }

    /// Read the disk topology of the repository.
    pub fn disk_topology(&self) -> Result<crate::topology::DiskTopology, RepoError> {
        crate::topology::disk_topology(&self.path).map_err(RepoError::Format)
    }

    /// Take a snapshot for an incremental refresh.
    pub fn snapshot(&self) -> Result<crate::refresh::RepoSnapshot, RepoError> {
        crate::refresh::snapshot(&self.path).map_err(RepoError::Format)
    }

    /// Ask Git to check a bounded list of visible commits in request order.
    pub fn commit_signatures(&self, ids: &[String]) -> Result<Vec<CommitSignature>, RepoError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if ids.len() > 64
            || ids
                .iter()
                .any(|id| !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(RepoError::Format("Invalid signature request".into()));
        }
        let mut args = vec![
            "-c",
            "gpg.program=gpg",
            "-c",
            "gpg.openpgp.program=gpg",
            "-c",
            "gpg.ssh.program=ssh-keygen",
            "-c",
            "gpg.x509.program=gpgsm",
            "log",
            "--no-walk=unsorted",
            "--no-notes",
            "--no-decorate",
            "--no-show-signature",
            "--no-color",
            "--no-patch",
            "-z",
            "--format=%H%x00%G?%x00%GS%x00%GF",
            "--end-of-options",
        ];
        args.extend(ids.iter().map(String::as_str));
        args.push("--");
        let output = run_git(&self.path, &args)?;
        let text = String::from_utf8_lossy(&output);
        let mut fields = text.split_terminator('\0');
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let (Some(oid), Some(status), Some(signer), Some(fingerprint)) = (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err(RepoError::Format("Incomplete signature record".into()));
            };
            if oid != id {
                return Err(RepoError::Format("Unexpected signature record".into()));
            }
            results.push(CommitSignature::from_git(status, signer, fingerprint));
        }
        if fields.next().is_some() {
            return Err(RepoError::Format("Extra signature data".into()));
        }
        Ok(results)
    }

    /// Read one commit by any revision that `git log` accepts.
    pub fn commit_detail(&self, oid: &str) -> Result<CommitDetail, RepoError> {
        let summary = self.commit_summary(oid)?;
        let body = self.commit_body(&summary.oid)?;
        let parents = summary.parents.clone();
        let changed_paths = if parents.is_empty() {
            self.commit_paths(&summary.oid)?
        } else {
            self.paths_against_parent(&summary, 0)?
        };
        Ok(CommitDetail {
            summary,
            body,
            parents,
            changed_paths,
        })
    }

    /// Read messages and changed paths for a bounded selection in display order.
    pub fn selected_details(&self, selection: &[&CommitSummary]) -> Result<Vec<CommitDetail>, RepoError> {
        if selection.is_empty() {
            return Ok(Vec::new());
        }
        if selection.len() > 50
            || selection
                .iter()
                .any(|commit| !matches!(commit.oid.len(), 40 | 64) || !commit.oid.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(RepoError::Format("Invalid commit selection".into()));
        }
        let mut args = vec![
            "log",
            "--no-walk=unsorted",
            "--no-color",
            "--no-notes",
            "--no-show-signature",
            "--format=%x00%H%x00%B",
            "--name-only",
            "--no-renames",
            "--root",
            "--diff-merges=first-parent",
            "-z",
            "--end-of-options",
        ];
        args.extend(selection.iter().map(|commit| commit.oid.as_str()));
        args.push("--");
        let output = run_git(&self.path, &args)?;
        let text = String::from_utf8_lossy(&output);
        let mut fields = text.split_terminator('\0').peekable();
        let mut details = Vec::with_capacity(selection.len());
        for &summary in selection {
            if fields.next() != Some("") || fields.next() != Some(&summary.oid) {
                return Err(RepoError::Format("Unexpected Git selection order".into()));
            }
            let body = fields.next().ok_or_else(|| RepoError::Format("Missing commit message".into()))?;
            let mut changed_paths = Vec::new();
            while let Some(path) = fields.next_if(|s| !s.is_empty()) {
                let path = if changed_paths.is_empty() {
                    path.strip_prefix('\n').unwrap_or(path)
                } else {
                    path
                };
                changed_paths.push(path.to_owned());
            }
            details.push(CommitDetail {
                summary: summary.clone(),
                body: strip_trailing_newlines(body).to_owned(),
                parents: summary.parents.clone(),
                changed_paths,
            });
        }
        Ok(details)
    }

    /// Read a text diff with the format of `git diff`.
    ///
    /// `path` limits the diff to one path. The output keeps the lines of Git
    /// and is not trimmed. This helper passes `--no-ext-diff`, so it ignores
    /// an external diff program. Use [`Self::text_diff_honoring_attributes`]
    /// when the diff must follow the repository configuration.
    pub fn text_diff(&self, old_rev: &str, new_rev: &str, path: Option<&str>) -> Result<String, RepoError> {
        self.diff_with_flags(&["--no-ext-diff"], old_rev, new_rev, path)
    }

    /// Read a text diff and parse it into the `DiffLine` model.
    pub fn text_diff_lines(&self, old_rev: &str, new_rev: &str, path: Option<&str>) -> Result<Vec<DiffLine>, RepoError> {
        let text = self.text_diff(old_rev, new_rev, path)?;
        Ok(RepoDiff::parse(&text)?.diff_lines())
    }

    /// Read the diff from HEAD to the work tree for one path.
    ///
    /// The diff covers staged and unstaged changes. An untracked path has no
    /// diff, because Git does not compare an untracked file with HEAD.
    pub fn worktree_diff_lines(&self, path: &str) -> Result<Vec<DiffLine>, RepoError> {
        let args = ["diff", "--no-ext-diff", "--no-color", "HEAD", "--", path];
        let output = run_git(&self.path, &args)?;
        let text = String::from_utf8(output).map_err(|_| RepoError::Format("diff output is not valid UTF-8".to_string()))?;
        Ok(RepoDiff::parse(&text)?.diff_lines())
    }

    /// Read a text diff that follows the repository configuration.
    ///
    /// Unlike [`Self::text_diff`], this helper does not pass `--no-ext-diff`.
    /// Git runs `diff.<driver>.command` or `diff.external` when configured.
    pub fn text_diff_honoring_attributes(&self, old_rev: &str, new_rev: &str, path: Option<&str>) -> Result<String, RepoError> {
        self.diff_with_flags(&[], old_rev, new_rev, path)
    }

    /// Read a text diff that follows the repository configuration and parse
    /// it into the `DiffLine` model.
    pub fn text_diff_lines_honoring_attributes(
        &self,
        old_rev: &str,
        new_rev: &str,
        path: Option<&str>,
    ) -> Result<Vec<DiffLine>, RepoError> {
        let text = self.text_diff_honoring_attributes(old_rev, new_rev, path)?;
        Ok(RepoDiff::parse(&text)?.diff_lines())
    }

    /// Read a text diff with the text conversion driver of the path applied.
    ///
    /// This helper passes `--textconv`. Git uses `diff.<driver>.textconv` for
    /// a path that `.gitattributes` assigns to the driver.
    pub fn text_diff_with_textconv(&self, old_rev: &str, new_rev: &str, path: Option<&str>) -> Result<String, RepoError> {
        self.diff_with_flags(&["--textconv"], old_rev, new_rev, path)
    }

    fn diff_with_flags(&self, flags: &[&str], old_rev: &str, new_rev: &str, path: Option<&str>) -> Result<String, RepoError> {
        let mut args = vec!["diff"];
        args.extend_from_slice(flags);
        args.extend_from_slice(&["--no-color", old_rev, new_rev, "--"]);
        if let Some(path) = path {
            args.push(path);
        }
        let output = run_git(&self.path, &args)?;
        String::from_utf8(output).map_err(|_| RepoError::Format("diff output is not valid UTF-8".to_string()))
    }

    /// Read the content of `rev:path` with the Git filters applied.
    ///
    /// The read runs `git cat-file --filters`, so the content follows the
    /// `filter` attributes and the `filter.<driver>` configuration.
    pub fn filtered_blob(&self, rev: &str, path: &str) -> Result<Vec<u8>, RepoError> {
        self.cat_file_with(&["--filters"], rev, path)
    }

    /// Read the content of `rev:path` with the text conversion driver applied.
    ///
    /// The read runs `git cat-file --textconv`, so the content follows the
    /// `diff.<driver>.textconv` configuration.
    pub fn textconv_blob(&self, rev: &str, path: &str) -> Result<Vec<u8>, RepoError> {
        self.cat_file_with(&["--textconv"], rev, path)
    }

    fn cat_file_with(&self, mode: &[&str], rev: &str, path: &str) -> Result<Vec<u8>, RepoError> {
        let spec = format!("{rev}:{path}");
        let mut args = vec!["cat-file"];
        args.extend_from_slice(mode);
        args.push(&spec);
        run_git(&self.path, &args)
    }

    /// Resolve the object ID of the empty tree in the object format of the
    /// repository.
    ///
    /// A root commit has no parent. A diff of a root commit uses the empty
    /// tree as the old revision.
    pub fn empty_tree_oid(&self) -> Result<String, RepoError> {
        let args = ["hash-object", "-t", "tree", "--stdin"];
        let mut child = crate::process::git_command()
            .arg("-C")
            .arg(&self.path)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| RepoError::Spawn(format!("failed to run `git {}`: {error}", args.join(" "))))?;
        // An empty stdin hashes the empty tree.
        drop(child.stdin.take());
        let output = child
            .wait_with_output()
            .map_err(|error| RepoError::Spawn(format!("failed to run `git {}`: {error}", args.join(" "))))?;
        if !output.status.success() {
            return Err(RepoError::Git {
                args: args.join(" "),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Resolve the commit that the log starts from.
    ///
    /// A bare repository has `HEAD` on its default branch. A push to another
    /// branch leaves `HEAD` unborn. In that case the first local branch in
    /// name order is the start, so the log is still readable. `None` means
    /// the repository has no commit.
    pub(crate) fn head_revision(&self) -> Result<Option<String>, RepoError> {
        let output = crate::process::git_command()
            .arg("-C")
            .arg(&self.path)
            .args(["rev-parse", "--verify", "--quiet", "HEAD"])
            .output()
            .map_err(|error| RepoError::Spawn(format!("failed to run `git rev-parse`: {error}")))?;
        if output.status.success() {
            return Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()));
        }

        let args = ["for-each-ref", "--count=1", "--format=%(objectname)", "refs/heads"];
        let output = run_git(&self.path, &args)?;
        Ok(String::from_utf8_lossy(&output)
            .lines()
            .find(|line| !line.is_empty())
            .map(str::to_string))
    }

    fn commit_summary(&self, oid: &str) -> Result<CommitSummary, RepoError> {
        let args = [
            "log",
            "-1",
            "-z",
            LOG_DATE,
            LOG_FORMAT,
            "--no-show-signature",
            "--end-of-options",
            oid,
        ];
        let output = run_git(&self.path, &args)?;
        let mut commits = parse_log(&String::from_utf8_lossy(&output))?;
        if commits.len() != 1 {
            return Err(RepoError::Format(format!("expected one commit for {oid}, found {}", commits.len())));
        }
        Ok(commits.remove(0))
    }

    fn commit_body(&self, oid: &str) -> Result<String, RepoError> {
        let args = ["show", "-s", "--format=%B", "--end-of-options", oid];
        let output = run_git(&self.path, &args)?;
        let message = String::from_utf8(output).map_err(|_| RepoError::Format("commit message is not valid UTF-8".to_string()))?;
        Ok(strip_trailing_newlines(&message).to_string())
    }

    /// List the files changed relative to one parent in Git's original order.
    pub fn paths_against_parent(&self, commit: &CommitSummary, index: usize) -> Result<Vec<String>, RepoError> {
        let parent = commit
            .parents
            .get(index)
            .ok_or_else(|| RepoError::Format("Missing parent commit".into()))?;
        if !matches!(commit.oid.len(), 40 | 64)
            || parent.len() != commit.oid.len()
            || !commit.oid.bytes().chain(parent.bytes()).all(|b| b.is_ascii_hexdigit())
        {
            return Err(RepoError::Format("Invalid commit pair".into()));
        }
        let args = [
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--name-only",
            "-z",
            "--end-of-options",
            parent,
            &commit.oid,
            "--",
        ];
        let output = run_git(&self.path, &args)?;
        Ok(String::from_utf8_lossy(&output).split_terminator('\0').map(str::to_owned).collect())
    }

    fn commit_paths(&self, oid: &str) -> Result<Vec<String>, RepoError> {
        let range = format!("{oid}~0");
        let args = [
            "diff-tree",
            "--always",
            "--root",
            "-r",
            "--name-only",
            "-z",
            "--end-of-options",
            &range,
        ];
        let output = run_git(&self.path, &args)?;
        let text = String::from_utf8_lossy(&output);
        let mut fields = text.trim_end_matches('\0').split('\0');
        fields.next();
        Ok(fields.filter(|path| !path.is_empty()).map(str::to_string).collect())
    }
}

fn adapter_error(args: &str, message: String) -> RepoError {
    RepoError::Git {
        args: args.to_string(),
        stderr: message,
    }
}

/// Add the filters that both `log` and `rev-list` accept.
fn push_log_query_args(args: &mut Vec<String>, query: &LogQuery) {
    if let Some(text) = query.text.as_deref().filter(|text| !text.is_empty()) {
        if !query.regex {
            args.push("--fixed-strings".to_string());
        }
        if !query.match_case {
            args.push("-i".to_string());
        }
        args.push(format!("--grep={text}"));
    }
    for author in query.authors.iter().filter(|author| !author.is_empty()) {
        args.push(format!("--author={author}"));
    }
    if let Some(days) = query.since_days {
        args.push(format!("--since={days} days ago"));
    }
    if !query.paths.is_empty() {
        args.push("--".to_string());
        args.extend(query.paths.iter().cloned());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReferenceKind {
    Local,
    Remote,
    Tag,
}

pub enum LogTarget {
    Commit(String),
    ChildOf(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogReference {
    pub kind: ReferenceKind,
    pub name: String,
    pub refname: String,
    pub oid: String,
}

const LOG_DATE: &str = "--date=format-local:%Y/%m/%d %H:%M";
const LOG_FORMAT: &str = "--format=%H%x00%h%x00%s%x00%an%x00%ae%x00%aI%x00%ad%x00%cd%x00%P";

pub(crate) fn rebase_log(repo: &Path, head: &str, range: Option<&str>) -> Result<Vec<CommitSummary>, RepoError> {
    let mut args = vec![
        "log",
        "-z",
        LOG_DATE,
        LOG_FORMAT,
        "--no-show-signature",
        "--first-parent",
        "--reverse",
    ];
    if range.is_none() {
        args.push("--max-count=20");
    }
    args.extend([range.unwrap_or(head), "--"]);
    let output = run_git(repo, &args)?;
    parse_log(&String::from_utf8_lossy(&output))
}

fn log_args(start: &str, skip: usize, limit: usize) -> Vec<String> {
    vec![
        "log".to_string(),
        "-z".to_string(),
        LOG_DATE.to_string(),
        LOG_FORMAT.to_string(),
        "--no-show-signature".into(),
        format!("--skip={skip}"),
        format!("--max-count={limit}"),
        start.to_string(),
    ]
}

fn run_git(repo: &Path, args: &[&str]) -> Result<Vec<u8>, RepoError> {
    let output = crate::process::git_command()
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|error| RepoError::Spawn(format!("failed to run `git {}`: {error}", args.join(" "))))?;
    if !output.status.success() {
        return Err(RepoError::Git {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(output.stdout)
}

fn parse_status(text: &str) -> Result<Vec<StatusEntry>, RepoError> {
    let mut entries = Vec::new();
    let mut fields = text.split('\0');
    while let Some(field) = fields.next() {
        if field.is_empty() {
            continue;
        }
        let mut chars = field.chars();
        let (Some(index), Some(worktree), Some(_separator)) = (chars.next(), chars.next(), chars.next()) else {
            return Err(RepoError::Format(format!("unexpected status entry: {field}")));
        };
        let path = chars.as_str().strip_prefix(' ').unwrap_or(chars.as_str());
        if path.is_empty() {
            return Err(RepoError::Format(format!("unexpected status entry: {field}")));
        }
        let original_path = if index == 'R' || index == 'C' {
            let original = fields
                .next()
                .ok_or_else(|| RepoError::Format(format!("rename without an original path: {field}")))?;
            Some(original.to_string())
        } else {
            None
        };
        entries.push(StatusEntry {
            index,
            worktree,
            path: path.to_string(),
            original_path,
        });
    }
    Ok(entries)
}

fn parse_log(text: &str) -> Result<Vec<CommitSummary>, RepoError> {
    let mut fields = text.split_terminator('\0');
    let mut commits = Vec::new();
    while let Some(oid) = fields.next() {
        let mut field = || fields.next().ok_or_else(|| RepoError::Format("incomplete log record".into()));
        commits.push(CommitSummary {
            oid: oid.to_string(),
            short_oid: field()?.to_string(),
            subject: field()?.to_string(),
            author_name: field()?.to_string(),
            author_email: field()?.to_string(),
            author_time: field()?.to_string(),
            local_time: field()?.to_string(),
            commit_local_time: field()?.to_string(),
            parents: field()?.split_whitespace().map(str::to_string).collect(),
        });
    }
    Ok(commits)
}

fn strip_trailing_newlines(text: &str) -> &str {
    text.trim_end_matches('\n')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_compat::{
        host_git_version, init_bare_repo, init_repo, list_remotes, list_submodules, specialty_available, submodule_status,
    };
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock is after the epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased_core_repo_{label}_{}_{count}_{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temporary directory");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn raw_git(repo: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn raw_git_bytes(repo: &Path, args: &[&str]) -> Vec<u8> {
        let output = Command::new("git")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    fn commit_all(repo: &Path, message: &str) {
        raw_git(
            repo,
            &[
                "-c",
                "user.name=Maintainer",
                "-c",
                "user.email=maintainer@example.invalid",
                "add",
                "-A",
            ],
        );
        raw_git(
            repo,
            &[
                "-c",
                "user.name=Maintainer",
                "-c",
                "user.email=maintainer@example.invalid",
                "commit",
                "-q",
                "-m",
                message,
            ],
        );
    }

    fn init_with_commits(label: &str) -> (TempDir, RepositorySession) {
        let dir = TempDir::new(label);
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join("one.txt"), "one\n").expect("write one.txt");
        commit_all(dir.path(), "first commit");
        std::fs::write(dir.path().join("two.txt"), "two\n").expect("write two.txt");
        commit_all(dir.path(), "second commit\n\nsecond body");
        std::fs::write(dir.path().join("one.txt"), "one\nchanged\n").expect("change one.txt");
        commit_all(dir.path(), "third commit");
        let session = RepositorySession::open(dir.path()).expect("open the work tree");
        (dir, session)
    }

    fn host_supports_object_format(format: &str) -> bool {
        let probe = TempDir::new("object_format_probe");
        if init_repo(probe.path(), None, Some(format)).is_err() {
            return false;
        }
        let output = Command::new("git")
            .arg("-C")
            .arg(probe.path())
            .args(["rev-parse", "--show-object-format"])
            .output();
        match output {
            Ok(output) => output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == format,
            Err(_) => false,
        }
    }

    #[test]
    fn open_rejects_a_directory_that_is_not_a_repository() {
        let dir = TempDir::new("not_repo");
        let error = RepositorySession::open(dir.path()).expect_err("a plain directory is not a repository");
        assert!(matches!(error, RepoError::Git { .. }), "unexpected error: {error}");
    }

    #[test]
    fn open_reads_the_facts_of_a_worktree() {
        let (dir, session) = init_with_commits("worktree_facts");
        assert_eq!(session.path(), dir.path());
        assert_eq!(session.facts().ref_format, "files");
        assert_eq!(session.facts().object_format, "sha1");
        assert!(!session.facts().bare);
        assert_eq!(session.facts(), &detect_repo(dir.path()).unwrap());
    }

    #[test]
    fn viewer_keeps_full_context_literal_paths_and_unstaged_bytes() {
        let (dir, session) = init_with_commits("viewer_context");
        let text = (1..=60).map(|n| format!("column {n}\n")).collect::<String>();
        let file = dir.path().join("layout[1].ini");
        std::fs::write(&file, &text).unwrap();
        std::fs::write(dir.path().join("layout1.ini"), "other\n").unwrap();
        raw_git(dir.path(), &["add", "."]);
        raw_git(dir.path(), &["commit", "-qm", "Add preferences"]);
        let oid = raw_git(dir.path(), &["rev-parse", "HEAD"]);
        let edit = text.replace("column 16\n", "selected 16\n");
        std::fs::write(&file, &edit).unwrap();
        raw_git(dir.path(), &["--literal-pathspecs", "add", "layout[1].ini"]);
        let edit = edit.replace("column 48\n", "selected 48  \n");
        std::fs::write(&file, &edit).unwrap();
        std::fs::write(dir.path().join("layout1.ini"), "unrelated\n").unwrap();
        let before = raw_git(dir.path(), &["ls-files", "--stage"]);
        let (base, page) = session.worktree_view("layout[1].ini").unwrap();
        assert_eq!(base.as_deref(), Some(oid.trim()));
        assert_eq!(page.len(), 63);
        assert_eq!(page.coordinates[1], (Some(1), Some(1)));
        assert_eq!(page.coordinates.last(), Some(&(Some(60), Some(60))));
        assert!(page.lines.contains(&DiffLine::Added("selected 48  ".into())));
        assert!(page.lines.contains(&DiffLine::Added("selected 16".into())));
        assert_eq!(raw_git(dir.path(), &["ls-files", "--stage"]), before);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edit);
        assert!(session.viewer_patch("HEAD", None, "../escape").is_err());
        assert!(session.viewer_patch("HEAD", None, "").is_err());
        let committed = session.viewer_patch("HEAD^", Some("HEAD"), "layout[1].ini").unwrap();
        assert!(committed.contains("+column 60"));
        assert!(!committed.contains("other"));
    }

    #[test]
    fn status_matches_git_status_porcelain_v1() {
        let (dir, session) = init_with_commits("status");
        std::fs::write(dir.path().join("one.txt"), "one\nchanged again\n").expect("modify one.txt");
        std::fs::write(dir.path().join("new.txt"), "new\n").expect("write an untracked file");
        raw_git(dir.path(), &["mv", "two.txt", "renamed.txt"]);

        let entries = session.status().unwrap();
        assert_eq!(entries.len(), 3, "entries: {entries:?}");

        let mut expected = Vec::new();
        let null = raw_git_bytes(dir.path(), &["status", "--porcelain=v1", "-z", "--untracked-files=all"]);
        let text = String::from_utf8_lossy(&null);
        let mut fields = text.split('\0');
        while let Some(field) = fields.next() {
            if field.is_empty() {
                continue;
            }
            let code: Vec<char> = field.chars().take(2).collect();
            let path: String = field.chars().skip(3).collect();
            let original_path = if code[0] == 'R' || code[0] == 'C' {
                Some(fields.next().expect("rename source").to_string())
            } else {
                None
            };
            expected.push(StatusEntry {
                index: code[0],
                worktree: code[1],
                path,
                original_path,
            });
        }
        assert_eq!(entries, expected);

        let renamed = entries
            .iter()
            .find(|entry| entry.original_path.as_deref() == Some("two.txt"))
            .expect("the rename is in the status");
        assert_eq!(renamed.path, "renamed.txt");
        assert_eq!(renamed.code(), ['R', ' ']);
        assert_eq!(renamed.render(), "R  renamed.txt <- two.txt");

        let untracked = entries.iter().find(|entry| entry.path == "new.txt").expect("new.txt is untracked");
        assert_eq!(untracked.code(), ['?', '?']);
    }

    #[test]
    fn status_of_a_bare_repository_is_empty() {
        let dir = TempDir::new("bare_status");
        init_bare_repo(dir.path(), None, None).expect("git init --bare");
        let session = RepositorySession::open(dir.path()).expect("open the bare repository");
        assert!(session.facts().bare);
        assert!(session.status().unwrap().is_empty());
    }

    #[test]
    fn fast_commit_count_and_graph_use_the_commit_graph() {
        let (dir, session) = init_with_commits("graph");
        let plain = session.commit_count().unwrap();
        assert_eq!(session.commit_count_fast().unwrap(), plain, "the fallback path");
        assert!(session.commit_graph().unwrap().is_none());
        raw_git(dir.path(), &["commit-graph", "write", "--reachable"]);
        let graph = session.commit_graph().unwrap().expect("the graph exists");
        assert_eq!(graph.len(), plain);
        let head = session.head_revision().unwrap().unwrap();
        assert_eq!(graph.reachable_count(&head), Some(plain));
        assert_eq!(session.commit_count_fast().unwrap(), plain);
        let topology = session.disk_topology().unwrap();
        assert!(topology.commit_graph_bytes.expect("the size is reported") > 0);
        assert_eq!(topology.objects_dir, topology.common_dir.join("objects"));
    }

    #[test]
    fn m2_fast_count_excludes_other_tips_and_honors_replacements() {
        let (dir, session) = init_with_commits("graph_tips");
        raw_git(dir.path(), &["branch", "other", "HEAD"]);
        raw_git(dir.path(), &["switch", "--detach", "HEAD~1"]);
        raw_git(dir.path(), &["commit-graph", "write", "--reachable"]);
        assert_eq!(session.commit_graph().unwrap().unwrap().len(), 3);
        let graph = session.commit_graph().unwrap().unwrap();
        assert_eq!(graph.reachable_count(&session.head_revision().unwrap().unwrap()), Some(2));
        assert_eq!(session.commit_count_fast().unwrap(), 2);
        raw_git(dir.path(), &["replace", "HEAD", "HEAD~1"]);
        assert_eq!(session.commit_count_fast().unwrap(), session.commit_count().unwrap());
        assert_eq!(session.commit_count_fast().unwrap(), 1);
    }

    #[test]
    fn a_snapshot_reports_a_new_commit() {
        let (dir, session) = init_with_commits("snapshot");
        let before = session.snapshot().unwrap();
        std::fs::write(dir.join("notes.txt"), "alpha\nbeta\ngamma\ndelta\nepsilon\n").unwrap();
        commit_all(dir.path(), "fourth commit");
        let after = session.snapshot().unwrap();
        let plan = crate::refresh::refresh_plan(&before, &after);
        assert!(plan.head_changed);
        assert!(!plan.changed_refs.is_empty());
        assert!(plan.reload_log);
        assert!(plan.rebuild_index);
    }

    #[test]
    fn gc_201_log_keeps_local_and_original_time_and_control_characters() {
        let (dir, session) = init_with_commits("log-control");
        raw_git(
            dir.path(),
            &[
                "commit",
                "--allow-empty",
                "--date=2001-01-01T00:00:00Z",
                "-m",
                "subject\u{1f}part\u{1e}two",
            ],
        );
        let row = session.log(0, 1).unwrap().remove(0);
        assert_eq!(row.subject, "subject\u{1f}part\u{1e}two");
        assert_eq!(
            row.local_time,
            raw_git(dir.path(), &["log", "-1", "--date=format-local:%Y/%m/%d %H:%M", "--format=%ad"])
        );
        assert_eq!(
            row.commit_local_time,
            raw_git(dir.path(), &["log", "-1", "--date=format-local:%Y/%m/%d %H:%M", "--format=%cd"])
        );
        assert_ne!(row.local_time, row.commit_local_time);
        assert_eq!(row.author_time, raw_git(dir.path(), &["log", "-1", "--format=%aI"]));
        assert_eq!(row.author_email, raw_git(dir.path(), &["log", "-1", "--format=%ae"]));
        assert_eq!(session.commit_detail(&row.oid).unwrap().summary, row);
        assert!(parse_log("truncated\0record\0").is_err());
    }

    #[test]
    fn gc_205_log_signature_batches_keep_order_and_reject_invalid_input() {
        use CommitSignature::*;
        let (_dir, session) = init_with_commits("log-signature");
        let mut ids: Vec<_> = session.log(0, 3).unwrap().into_iter().map(|c| c.oid).collect();
        ids.swap(0, 1);
        assert_eq!(session.commit_signatures(&ids).unwrap(), vec![Unsigned; 3]);
        assert_eq!(session.commit_signatures(&[]).unwrap(), vec![]);
        assert!(session.commit_signatures(&vec![ids[0].clone(); 65]).is_err());
        assert!(session.commit_signatures(&["--all".into()]).is_err());
        for (code, verdict) in [
            ("B", Bad),
            ("X", Expired),
            ("Y", ExpiredKey),
            ("R", RevokedKey),
            ("U", UnknownTrust),
            ("E", Unavailable),
            ("?", Unavailable),
            ("G", Unavailable),
        ] {
            assert_eq!(CommitSignature::from_git(code, "Fixture", ""), verdict);
        }
        assert_eq!(
            CommitSignature::from_git("G", "Fixture\n", "1234"),
            Verified {
                signer: "Fixture".into(),
                fingerprint: "1234".into(),
            }
        );
    }

    #[test]
    fn gc_204_merge_detail_tracks_changes_relative_to_each_parent() {
        let (dir, session) = init_with_commits("log-merge-parents");
        let main = raw_git(dir.path(), &["branch", "--show-current"]);
        raw_git(dir.path(), &["switch", "-c", "submitted"]);
        std::fs::write(dir.join("change.txt"), "submitted\n").unwrap();
        commit_all(dir.path(), "submitted change");
        raw_git(dir.path(), &["switch", &main]);
        std::fs::write(dir.join("main file.txt"), "main\n").unwrap();
        commit_all(dir.path(), "main change");
        raw_git(dir.path(), &["merge", "--no-ff", "-m", "merge submitted", "submitted"]);
        let mut detail = session.commit_detail("HEAD").unwrap();
        assert_eq!(
            detail.parents,
            vec![
                raw_git(dir.path(), &["rev-parse", "HEAD^1"]),
                raw_git(dir.path(), &["rev-parse", "HEAD^2"]),
            ]
        );
        assert_eq!(detail.changed_paths, ["change.txt"]);
        for index in 0..2 {
            let names = session.paths_against_parent(&detail.summary, index).unwrap();
            assert_eq!(
                names,
                vec![raw_git(
                    dir.path(),
                    &["diff", "--name-only", &format!("HEAD^{}", index + 1), "HEAD"]
                )]
            );
        }
        assert!(session.paths_against_parent(&detail.summary, 2).is_err());
        detail.summary.parents[0] = "--stat".into();
        assert!(session.paths_against_parent(&detail.summary, 0).is_err());
    }

    #[test]
    fn gc_202_log_peels_tags_and_omits_remote_head_aliases() {
        let (dir, session) = init_with_commits("log-ref");
        let oid = raw_git(dir.path(), &["rev-parse", "HEAD"]);
        raw_git(dir.path(), &["tag", "-a", "release", "-m", "release"]);
        raw_git(dir.path(), &["branch", "topic"]);
        raw_git(dir.path(), &["update-ref", "refs/remotes/origin/topic", &oid]);
        raw_git(
            dir.path(),
            &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/topic"],
        );
        let refs = session.log_references().unwrap();
        assert!(refs
            .iter()
            .any(|r| r.name == "release" && r.kind == ReferenceKind::Tag && r.oid == oid));
        assert!(refs.iter().any(|r| r.name == "origin/topic" && r.kind == ReferenceKind::Remote));
        assert!(!refs.iter().any(|r| r.name == "origin/HEAD"));
        let containing = session.containing_branches(&oid).unwrap();
        assert!(containing.iter().any(|name| name == "topic"));
        assert!(containing.iter().any(|name| name == "origin/topic"));
        assert!(!containing.iter().any(|name| name == "release" || name == "origin/HEAD"));
        assert!(session.containing_branches("--all").is_err());
    }

    #[test]
    fn m2_jump_preserves_filters_and_resolves_children_and_ambiguous_refs() {
        let (dir, session) = init_with_commits("log-jump");
        let rows = session.log(0, 3).unwrap();
        let query = LogQuery::default();
        let jump = |name: &str| session.log_position(&query, LogTarget::Commit(name.into())).unwrap();
        assert_eq!(jump("HEAD"), Some((0, rows[0].oid.clone())));
        assert_eq!(jump(&rows[2].oid[..9]), Some((2, rows[2].oid.clone())));
        assert_eq!(
            session.log_position(&query, LogTarget::ChildOf(rows[2].oid.clone())).unwrap(),
            Some((1, rows[1].oid.clone()))
        );
        assert_eq!(jump("--all"), None);
        raw_git(dir.path(), &["branch", "shared", "HEAD~1"]);
        raw_git(dir.path(), &["tag", "shared", "HEAD~2"]);
        assert_eq!(jump("shared"), None);
        assert_eq!(jump("refs/heads/shared"), Some((1, rows[1].oid.clone())));
        assert_eq!(jump("refs/tags/shared"), Some((2, rows[2].oid.clone())));
        let filter = LogQuery {
            text: Some("second".into()),
            ..Default::default()
        };
        assert_eq!(session.log_position(&filter, LogTarget::Commit("HEAD".into())).unwrap(), None);
        assert_eq!(
            session.log_position(&filter, LogTarget::Commit(rows[1].oid.clone())).unwrap(),
            Some((0, rows[1].oid.clone()))
        );
    }

    #[test]
    fn gc_203_log_hash_search_uses_the_same_filter_for_counts_and_rows() {
        let (dir, session) = init_with_commits("hash-filter");
        let head = raw_git(dir.path(), &["rev-parse", "HEAD"]);
        let mut query = LogQuery {
            text: Some(head[..8].to_ascii_uppercase()),
            all_branches: true,
            ..Default::default()
        };
        assert_eq!(session.log_query_count(&query).unwrap(), 1);
        assert_eq!(session.log_query(0, 2, &query).unwrap()[0].oid, head);
        assert!(session.log_query(1, 1, &query).unwrap().is_empty());
        query.branches = vec!["HEAD~1".into()];
        assert_eq!(session.log_query_count(&query).unwrap(), 0);
        assert!(session.log_query(0, 1, &query).unwrap().is_empty());
        query.branches.clear();
        query.authors = vec!["absent".into()];
        assert_eq!(session.log_query_count(&query).unwrap(), 0);
        query.authors.clear();
        raw_git(dir.path(), &["commit", "--allow-empty", "-m", "deadbeefdeadbeef"]);
        query.text = Some("deadbeefdeadbeef".into());
        assert_eq!(session.log_query_count(&query).unwrap(), 1);
    }

    #[test]
    fn log_pages_match_git_log() {
        let (dir, session) = init_with_commits("log");
        let all = session.log(0, 1000).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(session.commit_count().unwrap(), 3);
        assert_eq!(raw_git(dir.path(), &["rev-list", "--count", "HEAD"]), "3");
        assert_eq!(all[0].oid, raw_git(dir.path(), &["rev-parse", "HEAD"]));
        assert_eq!(all[0].subject, "third commit");
        assert_eq!(all[0].author_name, "Maintainer");
        assert_eq!(all[2].subject, "first commit");

        let raw = raw_git(dir.path(), &["log", "--format=%H%x1f%h%x1f%s%x1f%an%x1f%aI%x1f%P%x1e", "HEAD"]);
        assert!(raw.contains('\u{1e}'), "the record marker separates the commits");
        let expected: Vec<String> = raw
            .split('\u{1e}')
            .filter(|record| !record.is_empty())
            .map(|record| record.trim_start_matches('\n').to_string())
            .collect();
        assert_eq!(
            expected,
            all.iter()
                .map(|commit| format!(
                    "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                    commit.oid,
                    commit.short_oid,
                    commit.subject,
                    commit.author_name,
                    commit.author_time,
                    commit.parents.join(" ")
                ))
                .collect::<Vec<_>>()
        );

        for commit in &all {
            assert_eq!(
                raw_git(dir.path(), &["rev-parse", &format!("{}^{{commit}}", commit.oid)]),
                commit.oid
            );
            assert_eq!(commit.short_oid, raw_git(dir.path(), &["rev-parse", "--short", &commit.oid]));
            assert!(commit.oid.starts_with(&commit.short_oid));
            assert_eq!(commit.author_time, raw_git(dir.path(), &["log", "-1", "--format=%aI", &commit.oid]));
            assert_eq!(raw_git(dir.path(), &["log", "-1", "--format=%s", &commit.oid]), commit.subject);
        }

        let page = session.log(1, 1).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0], all[1]);
        assert_eq!(session.log(2, 10).unwrap().len(), 1);
        assert_eq!(session.log(3, 10).unwrap().len(), 0);
        assert_eq!(session.log(0, 0).unwrap().len(), 0);
    }

    #[test]
    fn empty_repository_has_no_log() {
        let dir = TempDir::new("empty_log");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        let session = RepositorySession::open(dir.path()).expect("open the empty repository");
        assert!(session.log(0, 10).unwrap().is_empty());
        assert!(session.status().unwrap().is_empty());
    }

    #[test]
    fn selected_details_match_individual_reads_in_user_order() {
        let (dir, session) = init_with_commits("selection");
        let result = Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-qm",
                "empty",
            ])
            .status()
            .unwrap();
        assert!(result.success());
        let commits = session.log(0, 4).unwrap();
        let selected = [&commits[2], &commits[0], &commits[3], &commits[1]];
        let details = session.selected_details(&selected).unwrap();
        for (detail, summary) in details.iter().zip(selected) {
            assert_eq!(detail, &session.commit_detail(&summary.oid).unwrap());
        }
        assert!(session.selected_details(&[&commits[0]; 51]).is_err());
    }

    #[test]
    fn commit_detail_matches_git_show_and_cat_file() {
        let (dir, session) = init_with_commits("detail");
        let head = raw_git(dir.path(), &["rev-parse", "HEAD"]);
        let detail = session.commit_detail(&head).unwrap();
        assert_eq!(detail.summary.oid, head);
        assert_eq!(detail.summary.subject, "third commit");
        assert_eq!(detail.body, "third commit");
        assert_eq!(detail.parents, vec![raw_git(dir.path(), &["rev-parse", "HEAD~1"])]);
        assert_eq!(detail.changed_paths, vec!["one.txt"]);

        let first = raw_git(dir.path(), &["rev-parse", "HEAD~2"]);
        let detail = session.commit_detail(&first).unwrap();
        assert!(detail.parents.is_empty(), "a root commit has no parent: {:?}", detail.parents);
        assert_eq!(detail.changed_paths, vec!["one.txt"]);

        let second = raw_git(dir.path(), &["rev-parse", "HEAD~1"]);
        let detail = session.commit_detail(&second).unwrap();
        assert_eq!(detail.body, "second commit\n\nsecond body");
        let path_list = raw_git(dir.path(), &["diff-tree", "--always", "--root", "-r", "--name-only", &second]);
        let mut paths = path_list.lines();
        // The text form starts with the tree header, which the NUL form stores
        // as a field that the adapter skips.
        paths.next();
        assert_eq!(detail.changed_paths, paths.map(str::to_string).collect::<Vec<_>>());
        let cat_file = raw_git(dir.path(), &["cat-file", "-p", &second]);
        assert!(
            cat_file.contains(&format!("author Maintainer <maintainer@example.invalid>")),
            "cat-file lost the author line: {cat_file}"
        );
        assert!(cat_file.contains(&format!(
            "tree {}",
            raw_git(dir.path(), &["rev-parse", &format!("{second}^{{tree}}")])
        )));
        assert!(cat_file.ends_with("second commit\n\nsecond body"));
        let message = raw_git(dir.path(), &["show", "-s", "--format=%B", &second]);
        assert_eq!(detail.body, message.trim_end_matches('\n'));
    }

    #[test]
    fn worktree_diff_lines_read_head_to_worktree() {
        let (dir, session) = init_with_commits("worktree_diff");
        std::fs::write(dir.path().join("one.txt"), "one\nchanged\nworktree\n").expect("change one.txt");

        let lines = session.worktree_diff_lines("one.txt").unwrap();
        assert_eq!(
            lines,
            vec![
                crate::diff::DiffLine::Context("one".to_string()),
                crate::diff::DiffLine::Context("changed".to_string()),
                crate::diff::DiffLine::Added("worktree".to_string()),
            ]
        );
        assert!(session.worktree_diff_lines("two.txt").unwrap().is_empty());

        session.stage_path("one.txt", false).unwrap();
        let staged = session.worktree_diff_lines("one.txt").unwrap();
        assert!(
            staged
                .iter()
                .any(|line| matches!(line, crate::diff::DiffLine::Added(text) if text == "worktree")),
            "a staged change stays in the HEAD to work-tree diff: {staged:?}"
        );
    }

    #[test]
    fn text_diff_matches_git_diff() {
        let (dir, session) = init_with_commits("text_diff");
        std::fs::write(dir.path().join("three.txt"), "three\n").expect("write three.txt");
        commit_all(dir.path(), "fourth commit");

        let old = raw_git(dir.path(), &["rev-parse", "HEAD~1"]);
        let new = raw_git(dir.path(), &["rev-parse", "HEAD"]);

        for path in [None, Some("one.txt")] {
            let mut args = vec!["diff", "--no-ext-diff", "--no-color", old.as_str(), new.as_str(), "--"];
            if let Some(path) = path {
                args.push(path);
            }
            let expected = String::from_utf8(raw_git_bytes(dir.path(), &args)).unwrap();
            assert_eq!(session.text_diff(&old, &new, path).unwrap(), expected);
        }

        let none = session.text_diff(&old, &new, Some("two.txt")).unwrap();
        assert!(none.is_empty(), "a path without changes has an empty diff: {none:?}");
    }

    #[test]
    fn filtered_blob_matches_git_cat_file_filters() {
        let dir = TempDir::new("filters");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        raw_git(dir.path(), &["config", "core.autocrlf", "false"]);
        raw_git(dir.path(), &["config", "core.eol", "lf"]);
        std::fs::write(dir.path().join(".gitattributes"), "*.txt filter=upper\n").expect("write .gitattributes");
        raw_git(dir.path(), &["config", "filter.upper.clean", "tr a-z A-Z"]);
        raw_git(dir.path(), &["config", "filter.upper.smudge", "tr A-Z a-z"]);
        std::fs::write(dir.path().join("notes.txt"), "hello\n").expect("write notes.txt");
        commit_all(dir.path(), "filtered");

        let session = RepositorySession::open(dir.path()).unwrap();
        let blob = session.filtered_blob("HEAD", "notes.txt").unwrap();
        assert_eq!(blob, raw_git_bytes(dir.path(), &["cat-file", "--filters", "HEAD:notes.txt"]));
        assert_eq!(String::from_utf8(blob).unwrap(), "hello\n");
        assert_eq!(raw_git(dir.path(), &["show", "HEAD:notes.txt"]), "HELLO");
    }

    #[test]
    fn textconv_blob_matches_git_cat_file_textconv() {
        let dir = TempDir::new("textconv_blob");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join(".gitattributes"), "*.up diff=updrv\n").expect("write .gitattributes");
        raw_git(dir.path(), &["config", "diff.updrv.textconv", "git hash-object"]);
        std::fs::write(dir.path().join("a.up"), "HELLO\n").expect("write a.up");
        commit_all(dir.path(), "textconv");

        let session = RepositorySession::open(dir.path()).unwrap();
        let blob = session.textconv_blob("HEAD", "a.up").unwrap();
        assert_eq!(blob, raw_git_bytes(dir.path(), &["cat-file", "--textconv", "HEAD:a.up"]));
        let text = String::from_utf8(blob).unwrap();
        assert_eq!(text, format!("{}\n", raw_git(dir.path(), &["hash-object", "a.up"])));
        assert_ne!(text, "HELLO\n", "the textconv command replaced the plain content");
    }

    #[test]
    fn honoring_diff_runs_the_external_diff_command() {
        let dir = TempDir::new("external_diff");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join(".gitattributes"), "*.ext diff=myext\n").expect("write .gitattributes");
        std::fs::write(dir.path().join("a.ext"), "one\n").expect("write a.ext");
        commit_all(dir.path(), "one");
        std::fs::write(dir.path().join("a.ext"), "two\n").expect("change a.ext");
        commit_all(dir.path(), "two");
        raw_git(dir.path(), &["config", "diff.myext.command", "printf EXTERNAL-DIFF"]);

        let session = RepositorySession::open(dir.path()).unwrap();
        let old = raw_git(dir.path(), &["rev-parse", "HEAD~1"]);
        let new = raw_git(dir.path(), &["rev-parse", "HEAD"]);

        let honoring = session.text_diff_honoring_attributes(&old, &new, Some("a.ext")).unwrap();
        let expected = String::from_utf8(raw_git_bytes(dir.path(), &["diff", "--no-color", &old, &new, "--", "a.ext"])).unwrap();
        assert_eq!(honoring, expected);
        assert_eq!(honoring, "EXTERNAL-DIFF");

        let plain = session.text_diff(&old, &new, Some("a.ext")).unwrap();
        assert!(
            plain.starts_with("diff --git"),
            "the no-ext helper keeps a structural diff: {plain}"
        );
        assert!(!plain.contains("EXTERNAL-DIFF"));
    }

    #[test]
    fn textconv_diff_matches_git_diff_textconv() {
        let dir = TempDir::new("textconv_diff");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join(".gitattributes"), "*.up diff=updrv\n").expect("write .gitattributes");
        raw_git(dir.path(), &["config", "diff.updrv.textconv", "git hash-object"]);
        std::fs::write(dir.path().join("a.up"), "HELLO\n").expect("write a.up");
        commit_all(dir.path(), "old");
        std::fs::write(dir.path().join("a.up"), "BYE\n").expect("change a.up");
        commit_all(dir.path(), "new");

        let session = RepositorySession::open(dir.path()).unwrap();
        let old = raw_git(dir.path(), &["rev-parse", "HEAD~1"]);
        let new = raw_git(dir.path(), &["rev-parse", "HEAD"]);

        let text = session.text_diff_with_textconv(&old, &new, Some("a.up")).unwrap();
        let expected = String::from_utf8(raw_git_bytes(
            dir.path(),
            &["diff", "--textconv", "--no-color", &old, &new, "--", "a.up"],
        ))
        .unwrap();
        assert_eq!(text, expected);
        let old_blob = raw_git(dir.path(), &["rev-parse", "HEAD~1:a.up"]);
        let new_blob = raw_git(dir.path(), &["rev-parse", "HEAD:a.up"]);
        assert!(text.contains(&format!("-{old_blob}")), "textconv ran on the old blob: {text}");
        assert!(text.contains(&format!("+{new_blob}")), "textconv ran on the new blob: {text}");
    }

    #[test]
    fn parsed_diff_lines_match_the_diff_surface() {
        let repo = TempDir::new("parse_diff");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(repo.path().join("file.txt"), "a\nb\nc\n").expect("write the old blob");
        commit_all(repo.path(), "old");
        std::fs::write(repo.path().join("file.txt"), "a\nB\nc\nd\n").expect("write the new blob");
        commit_all(repo.path(), "new");

        let session = RepositorySession::open(repo.path()).unwrap();
        let old = raw_git(repo.path(), &["rev-parse", "HEAD~1"]);
        let new = raw_git(repo.path(), &["rev-parse", "HEAD"]);
        let parsed = RepoDiff::parse(&session.text_diff(&old, &new, None).unwrap()).unwrap();

        let expected = vec![
            DiffLine::Context("a".into()),
            DiffLine::Removed("b".into()),
            DiffLine::Added("B".into()),
            DiffLine::Context("c".into()),
            DiffLine::Added("d".into()),
        ];
        assert_eq!(parsed.diff_lines(), expected);
        assert_eq!(session.text_diff_lines(&old, &new, None).unwrap(), expected);
        let numbers: Vec<_> = parsed.lines.iter().map(|row| (row.old_line, row.new_line)).collect();
        assert_eq!(
            numbers,
            [
                (Some(1), Some(1)),
                (Some(2), None),
                (None, Some(2)),
                (Some(3), Some(3)),
                (None, Some(4))
            ]
        );
    }

    #[test]
    fn reftable_repository_reads_status_and_log() {
        let Ok(host) = host_git_version() else {
            return;
        };
        if !specialty_available("INIT_SUPPORTS_REFTABLE_FORMAT", &host).unwrap_or(false) {
            eprintln!("SKIP reftable read: host Git {} does not support reftable", host);
            return;
        }

        let dir = TempDir::new("reftable_read");
        assert!(
            init_repo(dir.path(), Some("reftable"), None).is_ok(),
            "host Git {} advertises reftable, so the fixture must exist",
            host
        );
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("write a.txt");
        commit_all(dir.path(), "reftable commit");
        std::fs::write(dir.path().join("a.txt"), "a\nb\n").expect("modify a.txt");

        let session = RepositorySession::open(dir.path()).expect("open the reftable repository");
        assert_eq!(session.facts().ref_format, "reftable");
        let entries = session.status().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].code(), [' ', 'M']);

        let log = session.log(0, 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "reftable commit");
        let detail = session.commit_detail(&log[0].oid).unwrap();
        assert_eq!(detail.changed_paths, vec!["a.txt"]);
    }

    #[test]
    fn sha256_repository_reads_status_and_log() {
        if !host_supports_object_format("sha256") {
            eprintln!("SKIP sha256 read: host Git does not support object format sha256");
            return;
        }
        let dir = TempDir::new("sha256_read");
        init_repo(dir.path(), None, Some("sha256")).expect("host Git supports sha256");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("write a.txt");
        commit_all(dir.path(), "sha256 commit");
        std::fs::write(dir.path().join("b.txt"), "b\n").expect("write b.txt");

        let session = RepositorySession::open(dir.path()).expect("open the sha256 repository");
        assert_eq!(session.facts().object_format, "sha256");
        let entries = session.status().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "b.txt");
        assert_eq!(entries[0].code(), ['?', '?']);

        let log = session.log(0, 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].oid.len(), 64);
        assert_eq!(log[0].subject, "sha256 commit");
        assert_eq!(log[0].oid, raw_git(dir.path(), &["rev-parse", "HEAD"]));
    }

    #[test]
    fn empty_tree_oid_matches_the_root_commit_diff() {
        let (dir, session) = init_with_commits("empty_tree");
        let oid = session.empty_tree_oid().unwrap();
        assert_eq!(raw_git(dir.path(), &["cat-file", "-t", &oid]), "tree");
        let oid_len = if session.facts().object_format == "sha256" { 64 } else { 40 };
        assert_eq!(oid.len(), oid_len);

        let root = raw_git(dir.path(), &["rev-list", "--max-parents=0", "HEAD"]);
        let expected = String::from_utf8(raw_git_bytes(
            dir.path(),
            &["diff-tree", "--no-commit-id", "--root", "-p", "--no-color", &root],
        ))
        .unwrap();
        assert_eq!(session.text_diff(&oid, &root, None).unwrap(), expected);
    }

    #[test]
    fn bare_repository_reads_the_log() {
        let dir = TempDir::new("bare_log_source");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("write a.txt");
        commit_all(dir.path(), "bare source");

        let bare = TempDir::new("bare_log");
        init_bare_repo(bare.path(), None, None).expect("git init --bare");
        raw_git(dir.path(), &["push", bare.path().to_str().unwrap(), "HEAD:refs/heads/main"]);

        let session = RepositorySession::open(bare.path()).expect("open the bare repository");
        assert!(session.facts().bare);
        let log = session.log(0, 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "bare source");
        let detail = session.commit_detail(&log[0].oid).unwrap();
        assert_eq!(detail.changed_paths, vec!["a.txt"]);
    }

    #[test]
    fn gc_013_worktree_list_and_linked_session_match_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let dir = TempDir::new("gc013_worktree");
        let main = dir.join("main");
        std::fs::create_dir_all(&main).expect("create the main work tree");
        init_repo(&main, None, None).expect("git init in the main work tree");
        std::fs::write(main.join("a.txt"), "a\n").expect("write a.txt");
        commit_all(&main, "base");

        let linked = dir.join("linked");
        raw_git(
            &main,
            &[
                "worktree",
                "add",
                "-b",
                "linked-branch",
                linked.to_str().expect("linked path is UTF-8"),
            ],
        );

        let session = RepositorySession::open(&main).expect("open the main work tree");
        let trees = session.worktrees().expect("list work trees");
        assert_eq!(trees.len(), 2);
        let main_root = raw_git(&main, &["rev-parse", "--show-toplevel"]);
        let linked_root = raw_git(&linked, &["rev-parse", "--show-toplevel"]);
        assert_eq!(trees[0].path, main_root);
        assert_eq!(trees[1].path, linked_root);
        assert_eq!(trees[1].branch.as_deref(), Some("linked-branch"));
        assert!(!trees[1].bare);

        let raw = raw_git(&main, &["worktree", "list", "--porcelain"]);
        assert_eq!(raw.matches("\nworktree ").count(), 1, "raw porcelain lost a work tree: {raw}");
        assert_eq!(raw, {
            let mut text = String::new();
            for tree in &trees {
                text.push_str(&format!("worktree {}\n", tree.path));
                if let Some(head) = &tree.head {
                    text.push_str(&format!("HEAD {head}\n"));
                }
                if let Some(branch) = &tree.branch {
                    text.push_str(&format!("branch refs/heads/{branch}\n"));
                }
                if tree.bare {
                    text.push_str("bare\n");
                }
                if tree.detached {
                    text.push_str("detached\n");
                }
                text.push('\n');
            }
            text.trim_end().to_string()
        });

        let linked_session = RepositorySession::open(&linked).expect("open the linked work tree");
        assert_eq!(linked_session.status().unwrap(), Vec::new());
        let log = linked_session.log(0, 1).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "base");
        assert_eq!(linked_session.worktrees().unwrap().len(), 2);
    }

    #[test]
    fn gc_014_submodule_list_and_status_match_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let dir = TempDir::new("gc014_submodule");
        let origin = dir.join("origin");
        std::fs::create_dir_all(&origin).expect("create the submodule origin");
        init_repo(&origin, None, None).expect("git init the submodule origin");
        std::fs::write(origin.join("sub.txt"), "sub\n").expect("write sub.txt");
        commit_all(&origin, "submodule base");

        let parent = dir.join("parent");
        std::fs::create_dir_all(&parent).expect("create the parent work tree");
        init_repo(&parent, None, None).expect("git init the parent work tree");
        std::fs::write(parent.join("parent.txt"), "parent\n").expect("write parent.txt");
        commit_all(&parent, "parent base");

        let add = Command::new("git")
            .arg("-C")
            .arg(&parent)
            .args(["-c", "protocol.file.allow=always", "submodule", "add"])
            .arg(&origin)
            .arg("modules/sub")
            .output()
            .expect("run git submodule add");
        assert!(
            add.status.success(),
            "git submodule add failed: {}",
            String::from_utf8_lossy(&add.stderr)
        );
        commit_all(&parent, "add submodule");

        let session = RepositorySession::open(&parent).expect("open the parent work tree");
        let modules = session.submodules().expect("list submodules");
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].name, "modules/sub");
        assert_eq!(modules[0].path, "modules/sub");
        assert_eq!(modules[0].url, origin.display().to_string());
        assert_eq!(list_submodules(&parent).unwrap(), modules);

        let status = session.submodule_status().expect("read submodule status");
        assert_eq!(status.len(), 1);
        assert_eq!(status[0].state, ' ');
        assert_eq!(status[0].path, "modules/sub");
        assert_eq!(status[0].oid, raw_git(&parent, &["rev-parse", "HEAD:modules/sub"]));
        assert_eq!(submodule_status(&parent).unwrap(), status);

        let raw = raw_git(&parent, &["submodule", "status"]);
        assert!(
            raw.trim_start().starts_with(&format!("{} modules/sub", status[0].oid)),
            "unexpected raw submodule status: {raw}"
        );
    }

    #[test]
    fn gc_011_partial_clone_detects_promisor_and_reads_bare_log() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let dir = TempDir::new("gc011_partial");
        let source = dir.join("source");
        std::fs::create_dir_all(&source).expect("create the source work tree");
        init_repo(&source, None, None).expect("git init the source");
        std::fs::write(source.join("a.txt"), "a\n").expect("write a.txt");
        commit_all(&source, "partial source");

        let origin = dir.join("origin.git");
        raw_git(&source, &["clone", "--bare", source.to_str().unwrap(), origin.to_str().unwrap()]);
        raw_git(&origin, &["config", "uploadpack.allowFilter", "true"]);

        let partial = dir.join("partial.git");
        let url = format!("file://{}", origin.display());
        raw_git(&source, &["clone", "--bare", "--filter=blob:none", &url, partial.to_str().unwrap()]);

        let session = RepositorySession::open(&partial).expect("open the partial clone");
        let facts = session.partial_clone().expect("detect partial clone");
        assert!(facts.partial);
        assert_eq!(facts.promisor_remotes, vec!["origin".to_string()]);
        assert_eq!(facts.filters, vec![("origin".to_string(), "blob:none".to_string())]);
        assert_eq!(session.status().unwrap(), Vec::new());
        let log = session.log(0, 1).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "partial source");

        let object = raw_git(&partial, &["rev-parse", "HEAD:a.txt"]);
        raw_git(&partial, &["remote", "remove", "origin"]);
        let missing = session.filtered_blob("HEAD", "a.txt");
        assert!(missing.is_err(), "a missing blob must return an error, got {missing:?}");
        assert!(!object.is_empty());
    }

    #[test]
    fn gc_009_alternates_match_the_shared_clone() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let dir = TempDir::new("gc009_alternates");
        let origin = dir.join("origin");
        std::fs::create_dir_all(&origin).expect("create the origin work tree");
        init_repo(&origin, None, None).expect("git init the origin");
        std::fs::write(origin.join("a.txt"), "a\n").expect("write a.txt");
        commit_all(&origin, "alternates source");

        let shared = dir.join("shared");
        raw_git(&origin, &["clone", "--shared", origin.to_str().unwrap(), shared.to_str().unwrap()]);
        let session = RepositorySession::open(&shared).expect("open the shared clone");
        let alternates = session.alternates().expect("read alternates");
        let alternates = alternates.expect("a shared clone has an alternates file");
        let raw_file = raw_git(&shared, &["rev-parse", "--git-path", "objects/info/alternates"]);
        let raw_file = if Path::new(&raw_file).is_absolute() {
            PathBuf::from(raw_file)
        } else {
            shared.join(raw_file)
        };
        let raw = std::fs::read_to_string(raw_file).expect("read the alternates file");
        assert_eq!(
            alternates,
            raw.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>()
        );
        assert_eq!(session.status().unwrap(), Vec::new());
        assert_eq!(session.log(0, 1).unwrap()[0].subject, "alternates source");
    }

    #[test]
    fn gc_020_multiple_remotes_match_git_remote_verbose() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let dir = TempDir::new("gc020_remotes");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        raw_git(dir.path(), &["remote", "add", "origin", "https://example.invalid/one.git"]);
        raw_git(dir.path(), &["remote", "add", "mirror", "https://example.invalid/two.git"]);
        raw_git(
            dir.path(),
            &["remote", "set-url", "--push", "origin", "ssh://example.invalid/one.git"],
        );

        let session = RepositorySession::open(dir.path()).expect("open the work tree");
        let remotes = session.remotes().expect("list remotes");
        assert_eq!(list_remotes(dir.path()).unwrap(), remotes);
        let raw = raw_git(dir.path(), &["remote", "-v"]);
        let rendered = remotes
            .iter()
            .map(|remote| format!("{}\t{} ({})", remote.name, remote.url, remote.direction))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(rendered, raw);
        assert!(remotes.iter().any(|remote| remote.name == "mirror"));
    }

    #[test]
    fn gc_028_crlf_attributes_match_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let dir = TempDir::new("gc028_crlf");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join(".gitattributes"), "*.txt text eol=crlf\n").expect("write .gitattributes");
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").expect("write a.txt");
        commit_all(dir.path(), "first");
        let session = RepositorySession::open(dir.path()).expect("open the work tree");

        let filtered = session.filtered_blob("HEAD", "a.txt").expect("read the filtered blob");
        assert_eq!(
            filtered,
            raw_git_bytes(dir.path(), &["cat-file", "--filters", "HEAD:a.txt"]),
            "the filtered read must match git cat-file --filters"
        );
        assert!(
            filtered.windows(2).any(|window| window == b"\r\n"),
            "eol=crlf must produce CRLF on checkout: {filtered:?}"
        );

        std::fs::write(dir.path().join("a.txt"), "one\ntwo\nthree\n").expect("extend a.txt");
        commit_all(dir.path(), "second");
        let text = session
            .text_diff_honoring_attributes("HEAD~1", "HEAD", Some("a.txt"))
            .expect("read the text diff");
        assert_eq!(
            text.trim_end_matches('\n'),
            raw_git(dir.path(), &["diff", "--no-color", "HEAD~1", "HEAD", "--", "a.txt"])
        );
        let lines = session
            .text_diff_lines_honoring_attributes("HEAD~1", "HEAD", Some("a.txt"))
            .expect("parse the text diff");
        assert!(
            lines.iter().any(|line| matches!(line, DiffLine::Added(text) if text == "three")),
            "the parsed diff must show the added line: {lines:?}"
        );
    }

    #[test]
    fn gc_017_replace_refs_choose_the_replaced_object() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let dir = TempDir::new("gc017_replace");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join("a.txt"), "original\n").expect("write a.txt");
        commit_all(dir.path(), "original subject");
        let original = raw_git(dir.path(), &["rev-parse", "HEAD"]);

        std::fs::write(dir.path().join("b.txt"), "replacement\n").expect("write b.txt");
        raw_git(dir.path(), &["add", "-A"]);
        let tree = raw_git(dir.path(), &["write-tree"]);
        let replacement = raw_git(
            dir.path(),
            &[
                "-c",
                "user.name=Maintainer",
                "-c",
                "user.email=maintainer@example.invalid",
                "commit-tree",
                &tree,
                "-m",
                "replacement subject",
            ],
        );
        raw_git(dir.path(), &["replace", &original, &replacement]);

        let refs = crate::git_compat::replace_refs(dir.path()).expect("list replace refs");
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].name, format!("refs/replace/{original}"));
        assert_eq!(refs[0].target, replacement);

        let session = RepositorySession::open(dir.path()).expect("open the work tree");
        let log = session.log(0, 1).expect("read the log through replacements");
        assert_eq!(log[0].oid, original, "git log keeps the original object ID");
        assert_eq!(log[0].subject, "replacement subject", "git log follows the replacement by default");
        assert_eq!(
            raw_git(dir.path(), &["--no-replace-objects", "log", "-1", "--format=%s"]),
            "original subject",
            "--no-replace-objects must show the original commit"
        );
    }

    #[test]
    fn gc_041_corrupt_blob_returns_an_error() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let (dir, session) = init_with_commits("gc041_corrupt_blob");
        let oid = raw_git(dir.path(), &["rev-parse", "HEAD:one.txt"]);
        corrupt_object(dir.path(), &oid);
        assert!(
            matches!(session.filtered_blob("HEAD", "one.txt"), Err(RepoError::Git { .. })),
            "a corrupt blob must return an error"
        );
        assert!(
            matches!(session.text_diff("HEAD~1", "HEAD", Some("one.txt")), Err(RepoError::Git { .. })),
            "a diff over a corrupt blob must return an error"
        );
    }

    #[test]
    fn gc_041_corrupt_commit_returns_an_error() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let dir = TempDir::new("gc041_corrupt_commit");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(dir.path().join("a.txt"), "data\n").expect("write a.txt");
        commit_all(dir.path(), "corrupt me");
        let oid = raw_git(dir.path(), &["rev-parse", "HEAD"]);
        corrupt_object(dir.path(), &oid);
        let session = RepositorySession::open(dir.path()).expect("open the work tree");
        assert!(
            matches!(session.log(0, 1), Err(RepoError::Git { .. })),
            "a corrupt commit must return an error from log"
        );
        assert!(
            matches!(session.commit_detail(&oid), Err(RepoError::Git { .. })),
            "a corrupt commit must return an error from commit_detail"
        );
    }

    #[test]
    fn gc_042_stale_index_lock_does_not_block_reads() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let (dir, session) = init_with_commits("gc042_lock");
        let git_dir = PathBuf::from(raw_git(dir.path(), &["rev-parse", "--git-dir"]));
        let git_dir = if git_dir.is_absolute() { git_dir } else { dir.path().join(git_dir) };
        let lock = git_dir.join("index.lock");
        std::fs::write(&lock, "stale lock\n").expect("write index.lock");
        std::fs::write(dir.path().join("untracked.txt"), "new\n").expect("write an untracked file");

        let status = session.status().expect("status must read with a stale index.lock");
        assert_eq!(status.len(), 1, "the untracked file must be reported: {status:?}");
        let log = session.log(0, 10).expect("log must read with a stale index.lock");
        assert_eq!(log.len(), 3);
        std::fs::remove_file(&lock).expect("remove index.lock");
    }

    #[test]
    fn gc_037_long_paths_match_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let dir = TempDir::new("gc037_long_path");
        init_repo(dir.path(), None, None).expect("git init in a fresh directory");
        raw_git(dir.path(), &["config", "core.autocrlf", "false"]);
        raw_git(dir.path(), &["config", "core.eol", "lf"]);
        #[cfg(windows)]
        raw_git(dir.path(), &["config", "core.longpaths", "true"]);
        let mut relative = PathBuf::new();
        for index in 0..22 {
            relative.push(format!("segment-{index:02}-padding"));
        }
        let file = relative.join("long.txt");
        let path = file.to_string_lossy().replace('\\', "/");
        assert!(
            path.len() > 260,
            "the fixture path must pass the Windows MAX_PATH limit: {}",
            path.len()
        );
        std::fs::create_dir_all(dir.path().join(&relative)).expect("create the long directory chain");
        std::fs::write(dir.path().join(&file), "long path\n").expect("write the long path");
        commit_all(dir.path(), "long path");

        let session = RepositorySession::open(dir.path()).expect("open the work tree");
        assert_eq!(session.status().expect("status of the long path"), Vec::new());
        assert_eq!(session.log(0, 10).expect("log of the long path").len(), 1);
        let files = crate::git_compat::ls_files(dir.path()).expect("ls-files");
        assert!(files.iter().any(|entry| entry == &path), "ls_files lost the long path");
        assert_eq!(session.filtered_blob("HEAD", &path).expect("read the long path"), b"long path\n");
    }

    fn corrupt_object(repo: &Path, oid: &str) {
        let git_dir = PathBuf::from(raw_git(repo, &["rev-parse", "--git-dir"]));
        let git_dir = if git_dir.is_absolute() { git_dir } else { repo.join(git_dir) };
        let path = git_dir.join("objects").join(&oid[..2]).join(&oid[2..]);
        let mut permissions = std::fs::metadata(&path).expect("read the object permissions").permissions();
        if permissions.readonly() {
            permissions.set_readonly(false);
            std::fs::set_permissions(&path, permissions).expect("make the object writable");
        }
        std::fs::write(&path, b"corrupt object\n").expect("overwrite the object file");
    }

    #[test]
    fn log_filtered_matches_the_subject() {
        let dir = TempDir::new("log_filter");
        init_repo(dir.path(), None, None).unwrap();
        for message in ["alpha", "beta", "gamma"] {
            std::fs::write(dir.path().join(format!("{message}.txt")), message).unwrap();
            commit_all(dir.path(), message);
        }
        let session = RepositorySession::open(dir.path()).unwrap();
        let matches = session.log_filtered(0, 10, "ET").unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].subject, "beta");
        assert!(session.log_filtered(0, 10, "missing").unwrap().is_empty());
    }

    #[test]
    fn log_query_applies_text_author_date_branch_and_path_filters() {
        let dir = TempDir::new("log_query");
        init_repo(dir.path(), None, None).unwrap();
        std::fs::write(dir.path().join("alpha.txt"), "alpha\n").unwrap();
        commit_all(dir.path(), "alpha");
        std::fs::write(dir.path().join("beta.txt"), "beta\n").unwrap();
        commit_all(dir.path(), "beta");
        let session = RepositorySession::open(dir.path()).unwrap();

        let text = LogQuery {
            text: Some("beta".into()),
            ..LogQuery::default()
        };
        let matches = session.log_query(0, 10, &text).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].subject, "beta");
        assert_eq!(session.log_query_count(&text).unwrap(), 1);

        let author = LogQuery {
            authors: vec!["Maintainer".into()],
            ..LogQuery::default()
        };
        assert_eq!(session.log_query(0, 10, &author).unwrap().len(), 2);

        let path = LogQuery {
            paths: vec!["alpha.txt".into()],
            ..LogQuery::default()
        };
        assert_eq!(session.log_query(0, 10, &path).unwrap().len(), 1);

        let many = LogQuery {
            authors: vec!["Maintainer".into(), "Nobody".into()],
            paths: vec!["alpha.txt".into(), "beta.txt".into()],
            ..LogQuery::default()
        };
        assert_eq!(session.log_query(0, 10, &many).unwrap().len(), 2);
        assert_eq!(session.log_query_count(&many).unwrap(), 2);

        let recent = LogQuery {
            since_days: Some(7),
            ..LogQuery::default()
        };
        assert_eq!(session.log_query(0, 10, &recent).unwrap().len(), 2);

        let branch = LogQuery {
            branches: vec!["HEAD".into()],
            ..LogQuery::default()
        };
        assert_eq!(session.log_query(0, 10, &branch).unwrap().len(), 2);
    }

    #[test]
    fn m1_all_branches_includes_other_tips_without_the_stash() {
        let (dir, session) = init_with_commits("all_tips");
        raw_git(dir.path(), &["switch", "--detach", "HEAD~1"]);
        std::fs::write(dir.join("side"), "new").unwrap();
        commit_all(dir.path(), "other tip");
        std::fs::write(dir.join("side"), "uncommitted").unwrap();
        raw_git(
            dir.path(),
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "stash",
                "push",
                "-m",
                "local draft",
            ],
        );
        let query = LogQuery {
            all_branches: true,
            ..Default::default()
        };
        let rows = session.log_query(0, 10, &query).unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(session.log_query_count(&query).unwrap(), 4);
        assert!(rows.iter().any(|row| row.subject == "third commit"));
        assert!(rows.iter().any(|row| row.subject == "other tip"));
        let filter = LogQuery {
            text: Some("third".into()),
            ..query.clone()
        };
        assert_eq!(session.log_query_count(&filter).unwrap(), 1);
        let head = LogQuery {
            branches: vec!["HEAD".into()],
            ..query
        };
        assert_eq!(session.log_query_count(&head).unwrap(), 3);
    }

    #[test]
    fn file_history_lists_only_commits_that_touched_the_path() {
        let dir = TempDir::new("file_history");
        init_repo(dir.path(), None, None).unwrap();
        std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        commit_all(dir.path(), "a one");
        std::fs::write(dir.path().join("b.txt"), "b\n").unwrap();
        commit_all(dir.path(), "b one");
        std::fs::write(dir.path().join("a.txt"), "two\n").unwrap();
        commit_all(dir.path(), "a two");

        let session = RepositorySession::open(dir.path()).unwrap();
        let history = session.file_history("a.txt", 10).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].subject, "a two");
        assert_eq!(history[1].subject, "a one");
    }

    #[test]
    fn gc_012_missing_objects_return_an_error() {
        let (_dir, session) = init_with_commits("gc012_missing");
        let missing_oid = "0123456789abcdef0123456789abcdef01234567";
        assert!(matches!(session.commit_detail(missing_oid), Err(RepoError::Git { .. })));
        assert!(matches!(session.filtered_blob("HEAD", "absent.txt"), Err(RepoError::Git { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn gc_043_read_only_work_tree_reads_status_and_log() {
        let Ok(_host) = host_git_version() else {
            return;
        };
        let uid = Command::new("id").arg("-u").output().expect("run id -u");
        if String::from_utf8_lossy(&uid.stdout).trim() == "0" {
            return;
        }

        let (dir, session) = init_with_commits("gc043_read_only");
        let root = dir.path().to_path_buf();
        set_write_mode(&root, false);
        let status = session.status();
        let log = session.log(0, 10);
        set_write_mode(&root, true);
        assert_eq!(status.expect("status of a read-only work tree"), Vec::new());
        assert_eq!(log.expect("log of a read-only work tree").len(), 3);
    }

    #[cfg(unix)]
    fn set_write_mode(path: &Path, writable: bool) {
        use std::os::unix::fs::PermissionsExt;
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            return;
        };
        let mut permissions = metadata.permissions();
        let mode = permissions.mode();
        let mode = if writable { mode | 0o200 } else { mode & !0o200 };
        permissions.set_mode(mode);
        let _ = std::fs::set_permissions(path, permissions);
        if metadata.is_dir() {
            let Ok(entries) = std::fs::read_dir(path) else {
                return;
            };
            for entry in entries.flatten() {
                set_write_mode(&entry.path(), writable);
            }
        }
    }
    #[test]
    fn merge_versions_reads_the_three_stages() {
        let dir = TempDir::new("merge_versions");
        init_repo(dir.path(), None, None).expect("init");
        raw_git(dir.path(), &["config", "user.email", "test@example.com"]);
        raw_git(dir.path(), &["config", "user.name", "Test"]);
        std::fs::write(dir.path().join("file.txt"), "base\n").expect("write base");
        raw_git(dir.path(), &["add", "file.txt"]);
        raw_git(dir.path(), &["commit", "-m", "base"]);
        let main = raw_git(dir.path(), &["branch", "--show-current"]);
        raw_git(dir.path(), &["switch", "-c", "side"]);
        std::fs::write(dir.path().join("file.txt"), "side\n").expect("write side");
        raw_git(dir.path(), &["commit", "-am", "side"]);
        raw_git(dir.path(), &["switch", &main]);
        std::fs::write(dir.path().join("file.txt"), "main\n").expect("write main");
        raw_git(dir.path(), &["commit", "-am", "main"]);

        let session = RepositorySession::open(dir.path()).expect("open");
        session.merge_branch("side", Some("merge")).expect("merge starts");
        assert_eq!(session.conflicted_paths().unwrap(), vec!["file.txt"]);
        let (base, ours, theirs) = session.merge_versions("file.txt").expect("stages");
        assert!(base.contains("base"), "base stage: {base:?}");
        assert!(ours.contains("main"), "ours stage: {ours:?}");
        assert!(theirs.contains("side"), "theirs stage: {theirs:?}");
    }
}
