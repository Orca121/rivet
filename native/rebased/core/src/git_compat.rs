//! Git CLI compatibility adapter for the M0 kill-gate slice.
//!
//! This module detects the host Git version and the refs and object formats of
//! a repository through the `git` executable. It is the adapter named
//! `git-cli`. It does not link `gix`.
//!
//! Detection is read-only. The write helpers (`init_repo`, `init_bare_repo`,
//! and `migrate_ref_format`) drive the Git CLI to scaffold matrix fixtures.
//! They are not a Rust reimplementation of repository writes.
//!
//! The version gates match `GitVersionSpecialty.kt` for the rows of the Git
//! compatibility matrix that need one.
//!
//! Every Git invocation of this adapter sets `GIT_OPTIONAL_LOCKS=0`, so a read
//! cannot take an optional lock.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A Git version with four numeric components.
///
/// The original parser ignores a suffix such as `.windows.1`. Missing
/// components become zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub revision: u32,
    pub patch: u32,
}

impl GitVersion {
    /// Build a version from its four numeric components.
    pub const fn new(major: u32, minor: u32, revision: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            revision,
            patch,
        }
    }

    /// Parse the output of `git --version`.
    ///
    /// The accepted form is the original Java pattern
    /// `git version (\d+)\.(\d+)(?:\.(\d+))?(?:\.(\d+))?(.*)`, matched case
    /// insensitively over the whole trimmed output. A non-numeric suffix after
    /// the version components is ignored.
    pub fn parse(output: &str) -> Result<Self, String> {
        let text = output.trim();
        if text.is_empty() {
            return Err("empty git --version output".to_string());
        }

        let prefix = "git version ";
        let matches_prefix = text.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix));
        if !matches_prefix {
            return Err(unsupported(output));
        }

        let rest = &text[prefix.len()..];
        let bytes = rest.as_bytes();
        let (major, pos) = parse_digits(bytes, 0).map_err(|_| unsupported(output))?;
        if bytes.get(pos) != Some(&b'.') {
            return Err(unsupported(output));
        }
        let (minor, mut pos) = parse_digits(bytes, pos + 1).map_err(|_| unsupported(output))?;

        let mut revision = 0;
        if let Some((value, next)) = parse_dot_digits(bytes, pos) {
            revision = value;
            pos = next;
        }

        let mut patch = 0;
        if let Some((value, _)) = parse_dot_digits(bytes, pos) {
            patch = value;
        }

        Ok(Self::new(major, minor, revision, patch))
    }

    /// True when this version is equal to or later than `other`.
    pub fn is_at_least(&self, other: &GitVersion) -> bool {
        (self.major, self.minor, self.revision, self.patch) >= (other.major, other.minor, other.revision, other.patch)
    }
}

impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}.{}", self.major, self.minor, self.revision, self.patch)
    }
}

fn unsupported(output: &str) -> String {
    format!("unsupported git --version output: {output}")
}

fn parse_digits(bytes: &[u8], start: usize) -> Result<(u32, usize), String> {
    let mut end = start;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == start {
        return Err("expected a numeric version component".to_string());
    }
    let value = std::str::from_utf8(&bytes[start..end])
        .map_err(|_| "version component is not valid UTF-8".to_string())?
        .parse::<u32>()
        .map_err(|_| "version component does not fit in u32".to_string())?;
    Ok((value, end))
}

/// Parse `.digits` at `pos`. Returns `None` when the group is absent or is not
/// numeric, which matches the optional capture groups and the trailing `(.*)`.
fn parse_dot_digits(bytes: &[u8], pos: usize) -> Option<(u32, usize)> {
    if bytes.get(pos) != Some(&b'.') {
        return None;
    }
    parse_digits(bytes, pos + 1).ok()
}

/// Run `git --version` on this host and parse its output.
pub fn host_git_version() -> Result<GitVersion, String> {
    let output = Command::new("git")
        .arg("--version")
        .output()
        .map_err(|error| format!("failed to run `git --version`: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`git --version` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    GitVersion::parse(&String::from_utf8_lossy(&output.stdout))
}

/// Report whether a named Git specialty is available in `host`.
///
/// Only the gates that the Git compatibility matrix uses are supported.
/// An unknown name returns `None`.
pub fn specialty_available(name: &str, host: &GitVersion) -> Option<bool> {
    let required = match name {
        "INIT_SUPPORTS_REFTABLE_FORMAT" => GitVersion::new(2, 45, 0, 0),
        "ADD_REJECTS_SPARSE_FILES_FOR_CONFLICTS" => GitVersion::new(2, 34, 0, 0),
        "SUPPORTS_BOOLEAN_FSMONITOR_OPTION" => GitVersion::new(2, 36, 0, 0),
        "CAT_FILE_SUPPORTS_FILTERS" => GitVersion::new(2, 11, 0, 0),
        "CAT_FILE_SUPPORTS_TEXTCONV" => GitVersion::new(2, 2, 0, 0),
        "PRE_PUSH_HOOK" => GitVersion::new(1, 8, 2, 0),
        "CONFIG_BASED_HOOKS" => GitVersion::new(2, 54, 0, 0),
        "ENV_GIT_OPTIONAL_LOCKS_ALLOWED" => GitVersion::new(2, 15, 0, 0),
        _ => return None,
    };
    Some(host.is_at_least(&required))
}

/// Repository facts that the Git CLI adapter reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoGitFacts {
    /// Value of `git rev-parse --show-ref-format`, for example `files`.
    pub ref_format: String,
    /// Value of `extensions.refStorage` when the repository sets it.
    pub ref_storage_config: Option<String>,
    /// Value of `git rev-parse --show-object-format`, for example `sha1`.
    pub object_format: String,
    /// Value of `git rev-parse --is-bare-repository`.
    pub bare: bool,
    /// Value of `git rev-parse --is-shallow-repository`.
    pub shallow: bool,
}

/// Read the refs backend of `repo` with `git rev-parse --show-ref-format`.
pub fn detect_ref_format(repo: &Path) -> Result<String, String> {
    git_repo_output(repo, &["rev-parse", "--show-ref-format"])
}

/// Read `extensions.refStorage` of `repo`. `None` means the key is not set.
fn detect_ref_storage_config(repo: &Path) -> Result<Option<String>, String> {
    git_repo_output_optional(repo, &["config", "--get", "extensions.refStorage"])
}

/// Read the object format of `repo` with `git rev-parse --show-object-format`.
pub fn detect_object_format(repo: &Path) -> Result<String, String> {
    git_repo_output(repo, &["rev-parse", "--show-object-format"])
}

/// Read whether `repo` is bare with
/// `git rev-parse --is-bare-repository`.
pub fn is_bare_repository(repo: &Path) -> Result<bool, String> {
    let value = git_repo_output(repo, &["rev-parse", "--is-bare-repository"])?;
    parse_git_bool(&value, "rev-parse --is-bare-repository")
}

/// Read whether `repo` is shallow with
/// `git rev-parse --is-shallow-repository`.
///
/// Git before 2.15 has no such option. In that case the helper falls back to
/// checking whether `<git-dir>/shallow` exists.
pub fn is_shallow_repository(repo: &Path) -> Result<bool, String> {
    let output = run_git(repo, &["rev-parse", "--is-shallow-repository"])?;
    if output.status.success() {
        let value = String::from_utf8_lossy(&output.stdout);
        return parse_git_bool(value.trim(), "rev-parse --is-shallow-repository");
    }

    let git_dir = git_repo_output(repo, &["rev-parse", "--git-dir"])?;
    let git_dir = Path::new(&git_dir);
    let git_dir = if git_dir.is_absolute() {
        git_dir.to_path_buf()
    } else {
        repo.join(git_dir)
    };
    Ok(git_dir.join("shallow").exists())
}

fn parse_git_bool(value: &str, invocation: &str) -> Result<bool, String> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("unexpected `git {invocation}` output: {other}")),
    }
}

/// List the attributes that apply to `path` with
/// `git check-attr -a -- <path>`.
///
/// Each entry is `(attribute, value)`. Git reports `set`, `unset`,
/// `unspecified`, or the attribute value.
pub fn list_attributes(repo: &Path, path: &str) -> Result<Vec<(String, String)>, String> {
    let output = git_repo_output(repo, &["check-attr", "-a", "--", path])?;
    let mut attributes = Vec::new();
    for line in output.lines().filter(|line| !line.is_empty()) {
        let mut fields = line.splitn(3, ": ");
        let (Some(_path), Some(attribute), Some(value)) = (fields.next(), fields.next(), fields.next()) else {
            return Err(format!("unexpected `git check-attr -a` line: {line}"));
        };
        attributes.push((attribute.to_string(), value.to_string()));
    }
    Ok(attributes)
}

/// List the sparse-checkout paths of `repo`.
///
/// Returns `None` when sparse checkout is not enabled. An enabled checkout
/// with no listed paths returns `Some(vec![])`.
pub fn sparse_checkout_list(repo: &Path) -> Result<Option<Vec<String>>, String> {
    let output = run_git(repo, &["config", "--bool", "core.sparseCheckout"])?;
    match output.status.code() {
        Some(0) => {}
        Some(1) => return Ok(None),
        _ => {
            return Err(format!(
                "`git config --bool core.sparseCheckout` failed in {}: {}",
                repo.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }

    let enabled = String::from_utf8_lossy(&output.stdout);
    match parse_git_bool(enabled.trim(), "config --bool core.sparseCheckout")? {
        true => {}
        false => return Ok(None),
    }

    let listed = git_repo_output(repo, &["sparse-checkout", "list"])?;
    Ok(Some(listed.lines().filter(|line| !line.is_empty()).map(str::to_string).collect()))
}

/// One work tree entry of `git worktree list --porcelain`.
///
/// `path` is the work tree root. `branch` keeps the short branch name.
/// A locked work tree keeps its reason in `locked`. A prunable work tree
/// keeps the reason in `prunable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
    pub detached: bool,
    pub locked: Option<String>,
    pub prunable: Option<String>,
}

/// List the work trees of `repo` with `git worktree list --porcelain`.
///
/// The main work tree comes first. Git reports one block for each work tree.
pub fn list_worktrees(repo: &Path) -> Result<Vec<WorktreeEntry>, String> {
    let output = git_repo_output(repo, &["worktree", "list", "--porcelain"])?;
    parse_worktrees(&output)
}

fn parse_worktrees(text: &str) -> Result<Vec<WorktreeEntry>, String> {
    let mut entries = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    for line in text.lines() {
        if line.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "worktree" => {
                if value.is_empty() {
                    return Err(format!("worktree entry without a path: {line}"));
                }
                if let Some(entry) = current.take() {
                    entries.push(entry);
                }
                current = Some(WorktreeEntry {
                    path: value.to_string(),
                    head: None,
                    branch: None,
                    bare: false,
                    detached: false,
                    locked: None,
                    prunable: None,
                });
            }
            "HEAD" => {
                let entry = current.as_mut().ok_or_else(|| format!("HEAD before a worktree: {line}"))?;
                entry.head = Some(value.to_string());
            }
            "branch" => {
                let entry = current.as_mut().ok_or_else(|| format!("branch before a worktree: {line}"))?;
                entry.branch = Some(value.strip_prefix("refs/heads/").unwrap_or(value).to_string());
            }
            "bare" => {
                let entry = current.as_mut().ok_or_else(|| format!("bare before a worktree: {line}"))?;
                entry.bare = true;
            }
            "detached" => {
                let entry = current.as_mut().ok_or_else(|| format!("detached before a worktree: {line}"))?;
                entry.detached = true;
            }
            "locked" => {
                let entry = current.as_mut().ok_or_else(|| format!("locked before a worktree: {line}"))?;
                entry.locked = Some(value.to_string());
            }
            "prunable" => {
                let entry = current.as_mut().ok_or_else(|| format!("prunable before a worktree: {line}"))?;
                entry.prunable = Some(value.to_string());
            }
            _ => {}
        }
    }
    if let Some(entry) = current {
        entries.push(entry);
    }
    Ok(entries)
}

/// One submodule declaration of `.gitmodules`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmoduleInfo {
    pub name: String,
    pub path: String,
    pub url: String,
}

/// List the submodules that `.gitmodules` declares.
///
/// The helper runs `git config -f .gitmodules --get-regexp` on the work tree
/// root. A bare repository and a work tree without `.gitmodules` return an
/// empty list. The result is sorted by name. An entry with a path but no URL
/// is skipped, as the original reader does.
pub fn list_submodules(repo: &Path) -> Result<Vec<SubmoduleInfo>, String> {
    let Ok(root) = git_repo_output(repo, &["rev-parse", "--show-toplevel"]) else {
        return Ok(Vec::new());
    };
    let file = PathBuf::from(root).join(".gitmodules");
    if !file.exists() {
        return Ok(Vec::new());
    }

    let output = run_git(
        repo,
        &[
            "config",
            "-f",
            &file.display().to_string(),
            "--get-regexp",
            r"^submodule\..*\.(path|url)$",
        ],
    )?;
    match output.status.code() {
        Some(0) => {}
        Some(1) => return Ok(Vec::new()),
        _ => {
            return Err(format!(
                "`git config -f .gitmodules` failed in {}: {}",
                repo.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let mut modules: std::collections::BTreeMap<String, (Option<String>, Option<String>)> = std::collections::BTreeMap::new();
    for line in text.lines() {
        let (key, value) = line.split_once(' ').ok_or_else(|| format!("unexpected .gitmodules line: {line}"))?;
        let Some(section) = key.strip_prefix("submodule.") else {
            continue;
        };
        let (name, field) = if let Some(name) = section.strip_suffix(".path") {
            (name, "path")
        } else if let Some(name) = section.strip_suffix(".url") {
            (name, "url")
        } else {
            continue;
        };
        let entry = modules.entry(name.to_string()).or_default();
        if field == "path" {
            entry.0 = Some(value.to_string());
        } else {
            entry.1 = Some(value.to_string());
        }
    }

    Ok(modules
        .into_iter()
        .filter_map(|(name, (path, url))| {
            let (Some(path), Some(url)) = (path, url) else {
                return None;
            };
            Some(SubmoduleInfo { name, path, url })
        })
        .collect())
}

/// One entry of `git submodule status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmoduleStatus {
    /// ` ` for an initialized submodule, `+` for a different commit,
    /// `-` for an uninitialized submodule, and `U` for a conflict.
    pub state: char,
    pub oid: String,
    pub path: String,
    pub describe: Option<String>,
}

/// Read `git submodule status` of `repo`.
///
/// The command does not recurse. A repository without submodules returns an
/// empty list.
pub fn submodule_status(repo: &Path) -> Result<Vec<SubmoduleStatus>, String> {
    let output = run_git(repo, &["submodule", "status"])?;
    if !output.status.success() {
        return Err(format!(
            "`git submodule status` failed in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let state = line.chars().next().ok_or_else(|| "empty submodule status line".to_string())?;
        if !matches!(state, ' ' | '+' | '-' | 'U') {
            return Err(format!("unexpected submodule status line: {line}"));
        }
        let rest = &line[state.len_utf8()..];
        let (oid, remainder) = rest
            .split_once(' ')
            .ok_or_else(|| format!("submodule status line without a path: {line}"))?;
        let (path, describe) = match remainder.rfind(" (") {
            Some(index) => (&remainder[..index], Some(remainder[index + 2..].trim_end_matches(')').to_string())),
            None => (remainder, None),
        };
        entries.push(SubmoduleStatus {
            state,
            oid: oid.to_string(),
            path: path.to_string(),
            describe,
        });
    }
    Ok(entries)
}

/// Partial clone facts of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartialCloneFacts {
    /// True when a promisor remote or `extensions.partialClone` is set.
    pub partial: bool,
    /// Value of `extensions.partialClone` when the key is set.
    pub extension_remote: Option<String>,
    /// Remotes with `remote.<name>.promisor = true`, in config order.
    pub promisor_remotes: Vec<String>,
    /// `(remote, filter)` pairs from `remote.<name>.partialclonefilter`.
    pub filters: Vec<(String, String)>,
}

/// Read the partial clone state of `repo` from its local config.
///
/// Host Git 2.47 has no `rev-parse --is-partial`. The detection therefore
/// reads `extensions.partialClone`, `remote.<name>.promisor`, and
/// `remote.<name>.partialclonefilter`.
pub fn detect_partial_clone(repo: &Path) -> Result<PartialCloneFacts, String> {
    let extension_remote = git_repo_output_optional(repo, &["config", "--local", "--get", "extensions.partialClone"])?;
    let promisor_remotes = config_entries(repo, r"^remote\..*\.promisor$")?
        .into_iter()
        .filter(|(_, value)| value == "true")
        .filter_map(|(key, _)| {
            key.strip_prefix("remote.")
                .and_then(|key| key.strip_suffix(".promisor"))
                .map(str::to_string)
        })
        .collect::<Vec<_>>();
    let filters = config_entries(repo, r"^remote\..*\.partialclonefilter$")?
        .into_iter()
        .filter_map(|(key, value)| {
            key.strip_prefix("remote.")
                .and_then(|key| key.strip_suffix(".partialclonefilter"))
                .map(|remote| (remote.to_string(), value))
        })
        .collect::<Vec<_>>();
    Ok(PartialCloneFacts {
        partial: extension_remote.is_some() || !promisor_remotes.is_empty(),
        extension_remote,
        promisor_remotes,
        filters,
    })
}

fn config_entries(repo: &Path, pattern: &str) -> Result<Vec<(String, String)>, String> {
    let output = run_git(repo, &["config", "--local", "--get-regexp", pattern])?;
    match output.status.code() {
        Some(0) => {}
        Some(1) => return Ok(Vec::new()),
        _ => {
            return Err(format!(
                "`git config --get-regexp` failed in {}: {}",
                repo.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(' ').ok_or_else(|| format!("unexpected config line: {line}"))?;
        entries.push((key.to_string(), value.to_string()));
    }
    Ok(entries)
}

/// Resolve the alternates file of `repo` with
/// `git rev-parse --git-path objects/info/alternates`.
pub fn alternates_file(repo: &Path) -> Result<PathBuf, String> {
    let path = PathBuf::from(git_repo_output(repo, &["rev-parse", "--git-path", "objects/info/alternates"])?);
    Ok(if path.is_absolute() { path } else { repo.join(path) })
}

/// Read the alternate object directories of `repo`.
///
/// `None` means the alternates file is absent or empty. Each entry is one
/// non-empty line of the file, unchanged.
pub fn detect_alternates(repo: &Path) -> Result<Option<Vec<String>>, String> {
    let file = alternates_file(repo)?;
    if !file.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let dirs = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    Ok(if dirs.is_empty() { None } else { Some(dirs) })
}

/// One URL of one remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    pub name: String,
    pub url: String,
    /// `fetch` or `push`, as `git remote -v` reports it.
    pub direction: String,
}

/// List the remote URLs of `repo` with `git remote -v`.
pub fn list_remotes(repo: &Path) -> Result<Vec<RemoteUrl>, String> {
    let output = git_repo_output(repo, &["remote", "-v"])?;
    let mut remotes = Vec::new();
    for line in output.lines() {
        if line.is_empty() {
            continue;
        }
        let (name, rest) = line
            .split_once('\t')
            .ok_or_else(|| format!("unexpected `git remote -v` line: {line}"))?;
        let (url, direction) = rest
            .rsplit_once(" (")
            .ok_or_else(|| format!("unexpected `git remote -v` line: {line}"))?;
        remotes.push(RemoteUrl {
            name: name.to_string(),
            url: url.to_string(),
            direction: direction.trim_end_matches(')').to_string(),
        });
    }
    Ok(remotes)
}

/// List tracked paths with `git ls-files`.
pub fn ls_files(repo: &Path) -> Result<Vec<String>, String> {
    let output = git_repo_output(repo, &["ls-files"])?;
    Ok(output.lines().filter(|line| !line.is_empty()).map(str::to_string).collect())
}

/// One `refs/replace/` reference.
///
/// `name` is the short reference name. `target` is the object that replaces
/// the original object named by the suffix of `name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceRef {
    pub name: String,
    pub target: String,
}

/// List the replace references of `repo`.
///
/// The helper runs `git for-each-ref refs/replace/`, so it works for the
/// `files` and `reftable` refs backends. An empty vector means Git reads the
/// original objects.
pub fn replace_refs(repo: &Path) -> Result<Vec<ReplaceRef>, String> {
    let output = git_repo_output(repo, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/replace/"])?;
    Ok(output
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (name, target) = line.split_once(' ').ok_or_else(|| format!("unexpected replace ref line: {line}"))?;
            Ok(ReplaceRef {
                name: name.to_string(),
                target: target.to_string(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?)
}

/// Read `core.fsmonitor` of `repo`. `None` means the key is not set.
///
/// Git 2.36 or later accepts the boolean form. An older Git accepts only a
/// hook path, so the value is returned unchanged.
pub fn detect_fsmonitor(repo: &Path) -> Result<Option<String>, String> {
    git_repo_output_optional(repo, &["config", "--get", "core.fsmonitor"])
}

/// Read all repository facts that the `git-cli` adapter exposes.
pub fn detect_repo(repo: &Path) -> Result<RepoGitFacts, String> {
    Ok(RepoGitFacts {
        ref_format: detect_ref_format(repo)?,
        ref_storage_config: detect_ref_storage_config(repo)?,
        object_format: detect_object_format(repo)?,
        bare: is_bare_repository(repo)?,
        shallow: is_shallow_repository(repo)?,
    })
}

/// Create a repository with `git init`.
///
/// `ref_format` becomes `--ref-format=<value>` and `object_format` becomes
/// `--object-format=<value>` when present. The Git CLI rejects a format that
/// the host does not support, and the error is returned to the caller.
pub fn init_repo(dir: &Path, ref_format: Option<&str>, object_format: Option<&str>) -> Result<(), String> {
    run_init(dir, false, ref_format, object_format)
}

/// Create a bare repository with `git init --bare`.
///
/// `ref_format` becomes `--ref-format=<value>` and `object_format` becomes
/// `--object-format=<value>` when present. The Git CLI rejects a format that
/// the host does not support, and the error is returned to the caller.
pub fn init_bare_repo(dir: &Path, ref_format: Option<&str>, object_format: Option<&str>) -> Result<(), String> {
    run_init(dir, true, ref_format, object_format)
}

fn run_init(dir: &Path, bare: bool, ref_format: Option<&str>, object_format: Option<&str>) -> Result<(), String> {
    let mut command = Command::new("git");
    command.arg("init");
    if bare {
        command.arg("--bare");
    }
    if let Some(value) = ref_format {
        command.arg(format!("--ref-format={value}"));
    }
    if let Some(value) = object_format {
        command.arg(format!("--object-format={value}"));
    }
    command.arg(dir);

    let invocation = if bare { "git init --bare" } else { "git init" };
    let output = command.output().map_err(|error| format!("failed to run `{invocation}`: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{invocation}` failed in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Migrate the refs backend of `repo` with
/// `git refs migrate --ref-format=<ref_format>`.
///
/// The Git CLI rejects an unsupported target format or a repository with
/// reflogs, and the failure carries both stderr and stdout to the caller.
pub fn migrate_ref_format(repo: &Path, ref_format: &str) -> Result<(), String> {
    let format_arg = format!("--ref-format={ref_format}");
    let args = ["refs", "migrate", format_arg.as_str()];
    let output = run_git(repo, &args)?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`git {}` failed in {}: stderr: {}; stdout: {}",
            args.join(" "),
            repo.display(),
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(())
}

fn git_repo_output(repo: &Path, args: &[&str]) -> Result<String, String> {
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

fn git_repo_output_optional(repo: &Path, args: &[&str]) -> Result<Option<String>, String> {
    let output = run_git(repo, args)?;
    if !output.status.success() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_string()))
}

fn run_git(repo: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(repo)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .map_err(|error| format!("failed to run `git {}`: {error}", args.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempRepo {
        path: PathBuf,
    }

    impl TempRepo {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock is after the epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased_core_git_compat_{label}_{}_{count}_{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temporary repository directory");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn raw_git(repo: &Path, args: &[&str]) -> String {
        let output = Command::new("git").arg("-C").arg(repo).args(args).output().expect("run git");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn commit_all(repo: &Path, message: &str) {
        raw_git(
            repo,
            &["-c", "user.name=Rebased", "-c", "user.email=rebased@example.invalid", "add", "-A"],
        );
        raw_git(
            repo,
            &[
                "-c",
                "user.name=Rebased",
                "-c",
                "user.email=rebased@example.invalid",
                "commit",
                "-m",
                message,
            ],
        );
    }

    fn render_attributes(path: &str, attributes: &[(String, String)]) -> String {
        attributes
            .iter()
            .map(|(attribute, value)| format!("{path}: {attribute}: {value}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn parses_version_output() {
        let version = GitVersion::parse("git version 2.47.3").unwrap();
        assert_eq!(version, GitVersion::new(2, 47, 3, 0));
        assert_eq!(version.to_string(), "2.47.3.0");

        let windows = GitVersion::parse("git version 2.56.1.windows.1\n").unwrap();
        assert_eq!(windows, GitVersion::new(2, 56, 1, 0));
        assert_eq!(windows.to_string(), "2.56.1.0");

        let four = GitVersion::parse("GIT VERSION 1.8.2.3").unwrap();
        assert_eq!(four, GitVersion::new(1, 8, 2, 3));

        let two = GitVersion::parse("git version 2.45").unwrap();
        assert_eq!(two, GitVersion::new(2, 45, 0, 0));

        let suffix = GitVersion::parse("git version 2.47.3.beta").unwrap();
        assert_eq!(suffix, GitVersion::new(2, 47, 3, 0));

        assert!(GitVersion::parse("").is_err());
        assert!(GitVersion::parse("git version").is_err());
        assert!(GitVersion::parse("git 2.47.3").is_err());
        assert!(GitVersion::parse("git version 2").is_err());
    }

    #[test]
    fn specialty_thresholds() {
        assert_eq!(
            specialty_available("INIT_SUPPORTS_REFTABLE_FORMAT", &GitVersion::new(2, 45, 0, 0)),
            Some(true)
        );
        assert_eq!(
            specialty_available("INIT_SUPPORTS_REFTABLE_FORMAT", &GitVersion::new(2, 44, 9, 0)),
            Some(false)
        );
        assert_eq!(
            specialty_available("CAT_FILE_SUPPORTS_FILTERS", &GitVersion::new(2, 11, 0, 0)),
            Some(true)
        );
        assert_eq!(
            specialty_available("CAT_FILE_SUPPORTS_FILTERS", &GitVersion::new(2, 10, 9, 9)),
            Some(false)
        );
        assert_eq!(
            specialty_available("CAT_FILE_SUPPORTS_TEXTCONV", &GitVersion::new(2, 2, 0, 0)),
            Some(true)
        );
        assert_eq!(
            specialty_available("CAT_FILE_SUPPORTS_TEXTCONV", &GitVersion::new(2, 1, 9, 0)),
            Some(false)
        );
        assert_eq!(specialty_available("PRE_PUSH_HOOK", &GitVersion::new(1, 8, 1, 9)), Some(false));
        assert_eq!(specialty_available("CONFIG_BASED_HOOKS", &GitVersion::new(2, 54, 0, 0)), Some(true));
        assert_eq!(
            specialty_available("ENV_GIT_OPTIONAL_LOCKS_ALLOWED", &GitVersion::new(2, 14, 9, 0)),
            Some(false)
        );
        assert_eq!(specialty_available("UNKNOWN_SPECIALTY", &GitVersion::new(9, 9, 9, 9)), None);
    }

    #[test]
    fn default_repo_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("default");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");

        let ref_format = detect_ref_format(repo.path()).unwrap();
        assert_eq!(ref_format, raw_git(repo.path(), &["rev-parse", "--show-ref-format"]));
        assert_eq!(ref_format, "files");

        let object_format = detect_object_format(repo.path()).unwrap();
        assert_eq!(object_format, raw_git(repo.path(), &["rev-parse", "--show-object-format"]));
        assert_eq!(object_format, "sha1");

        let facts = detect_repo(repo.path()).unwrap();
        assert_eq!(facts.ref_format, ref_format);
        assert_eq!(facts.object_format, object_format);
        assert_eq!(facts.ref_storage_config, None);
        assert!(!facts.bare);
        assert!(!facts.shallow);
    }

    #[test]
    fn reftable_repo_matches_git_cli() {
        let Ok(host) = host_git_version() else {
            return;
        };
        if !specialty_available("INIT_SUPPORTS_REFTABLE_FORMAT", &host).unwrap_or(false) {
            return;
        }

        let repo = TempRepo::new("reftable");
        if init_repo(repo.path(), Some("reftable"), None).is_err() {
            return;
        }

        let ref_format = detect_ref_format(repo.path()).unwrap();
        assert_eq!(ref_format, raw_git(repo.path(), &["rev-parse", "--show-ref-format"]));
        assert_eq!(ref_format, "reftable");

        let facts = detect_repo(repo.path()).unwrap();
        assert_eq!(facts.ref_format, "reftable");
        assert_eq!(facts.ref_storage_config.as_deref(), Some("reftable"));
        assert_eq!(facts.object_format, "sha1");
    }

    #[test]
    fn sha256_repo_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("sha256");
        if init_repo(repo.path(), None, Some("sha256")).is_err() {
            return;
        }

        let object_format = detect_object_format(repo.path()).unwrap();
        assert_eq!(object_format, raw_git(repo.path(), &["rev-parse", "--show-object-format"]));
        assert_eq!(object_format, "sha256");
        assert_eq!(detect_repo(repo.path()).unwrap().object_format, "sha256");
    }

    #[test]
    fn gc_005_write_reftable_repo_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc005_write_reftable");
        if init_repo(repo.path(), Some("reftable"), None).is_err() {
            return;
        }

        let facts = detect_repo(repo.path()).unwrap();
        assert_eq!(facts.ref_format, "reftable");
        assert_eq!(facts.ref_format, raw_git(repo.path(), &["rev-parse", "--show-ref-format"]));
        assert_eq!(facts.object_format, raw_git(repo.path(), &["rev-parse", "--show-object-format"]));
    }

    #[test]
    fn gc_006_write_migrate_ref_format_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc006_write_migrate");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        assert_eq!(detect_ref_format(repo.path()).unwrap(), "files");

        if migrate_ref_format(repo.path(), "reftable").is_err() {
            // A host whose `git refs migrate` cannot run on an empty repository
            // may still support migration once a commit exists.
            raw_git(
                repo.path(),
                &["-c", "user.email=a@b.c", "-c", "user.name=t", "commit", "--allow-empty", "-m", "t"],
            );
            if migrate_ref_format(repo.path(), "reftable").is_err() {
                return;
            }
        }

        let facts = detect_repo(repo.path()).unwrap();
        assert_eq!(facts.ref_format, "reftable");
        assert_eq!(facts.ref_format, raw_git(repo.path(), &["rev-parse", "--show-ref-format"]));
    }

    #[test]
    fn gc_007_write_sha256_reftable_repo_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc007_write_sha256_reftable");
        if init_repo(repo.path(), Some("reftable"), Some("sha256")).is_err() {
            return;
        }

        let facts = detect_repo(repo.path()).unwrap();
        assert_eq!(facts.ref_format, "reftable");
        assert_eq!(facts.object_format, "sha256");
        assert_eq!(facts.ref_format, raw_git(repo.path(), &["rev-parse", "--show-ref-format"]));
        assert_eq!(facts.object_format, raw_git(repo.path(), &["rev-parse", "--show-object-format"]));
    }

    #[test]
    fn gc_008_write_bare_repo_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc008_write_bare");
        init_bare_repo(repo.path(), None, None).expect("git init --bare in a fresh directory");
        assert_eq!(raw_git(repo.path(), &["rev-parse", "--is-bare-repository"]), "true");

        let facts = detect_repo(repo.path()).unwrap();
        assert_eq!(facts.ref_format, raw_git(repo.path(), &["rev-parse", "--show-ref-format"]));
        assert_eq!(facts.ref_format, "files");
        assert_eq!(facts.object_format, raw_git(repo.path(), &["rev-parse", "--show-object-format"]));
        assert_eq!(facts.object_format, "sha1");
    }

    #[test]
    fn gc_008_detection_bare_repository_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc008_detect_bare");
        init_bare_repo(repo.path(), None, None).expect("git init --bare in a fresh directory");

        assert!(is_bare_repository(repo.path()).unwrap());
        assert_eq!(raw_git(repo.path(), &["rev-parse", "--is-bare-repository"]), "true");

        let facts = detect_repo(repo.path()).unwrap();
        assert!(facts.bare);
        assert!(!facts.shallow);
        assert_eq!(raw_git(repo.path(), &["rev-parse", "--is-shallow-repository"]), "false");
    }

    #[test]
    fn shallow_clone_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let source = TempRepo::new("shallow_source");
        init_repo(source.path(), None, None).expect("git init the shallow source");
        std::fs::write(source.path().join("file.txt"), "history\n").expect("write the source file");
        commit_all(source.path(), "first");

        let origin = TempRepo::new("shallow_origin");
        init_bare_repo(origin.path(), None, None).expect("git init --bare the shallow origin");
        let push = Command::new("git")
            .arg("-C")
            .arg(source.path())
            .arg("push")
            .arg(origin.path())
            .arg("HEAD:refs/heads/main")
            .output()
            .expect("run git push");
        if !push.status.success() {
            return;
        }

        let clone_root = TempRepo::new("shallow_clone");
        let clone = clone_root.path().join("clone");
        let url = format!("file://{}", origin.path().display());
        let output = Command::new("git")
            .args(["clone", "--depth", "1", "--branch", "main"])
            .arg(&url)
            .arg(&clone)
            .output()
            .expect("run git clone --depth 1");
        if !output.status.success() {
            return;
        }

        assert!(is_shallow_repository(&clone).unwrap());
        assert_eq!(raw_git(&clone, &["rev-parse", "--is-shallow-repository"]), "true");

        let facts = detect_repo(&clone).unwrap();
        assert!(facts.shallow);
        assert!(!facts.bare);
    }

    #[test]
    fn gc_026_027_029_attributes_match_git_cli() {
        let Ok(host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc026_027_029_attributes");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(
            repo.path().join(".gitattributes"),
            "*.txt text\nsecret.bin filter=identity\n*.md diff=foo\n",
        )
        .expect("write .gitattributes");
        std::fs::write(repo.path().join("a.txt"), "hello\n").expect("write a.txt");
        std::fs::write(repo.path().join("secret.bin"), "secret").expect("write secret.bin");
        std::fs::write(repo.path().join("note.md"), "note\n").expect("write note.md");
        commit_all(repo.path(), "attributes");

        let text = list_attributes(repo.path(), "a.txt").unwrap();
        assert_eq!(text, vec![("text".to_string(), "set".to_string())]);
        assert_eq!(
            render_attributes("a.txt", &text),
            raw_git(repo.path(), &["check-attr", "-a", "--", "a.txt"])
        );

        let filter = list_attributes(repo.path(), "secret.bin").unwrap();
        assert_eq!(filter, vec![("filter".to_string(), "identity".to_string())]);
        assert_eq!(
            render_attributes("secret.bin", &filter),
            raw_git(repo.path(), &["check-attr", "-a", "--", "secret.bin"])
        );

        let diff = list_attributes(repo.path(), "note.md").unwrap();
        assert_eq!(diff, vec![("diff".to_string(), "foo".to_string())]);
        assert_eq!(
            render_attributes("note.md", &diff),
            raw_git(repo.path(), &["check-attr", "-a", "--", "note.md"])
        );

        assert!(list_attributes(repo.path(), "unmatched.bin").unwrap().is_empty());
        assert_eq!(raw_git(repo.path(), &["check-attr", "-a", "--", "unmatched.bin"]), "");

        let filters = specialty_available("CAT_FILE_SUPPORTS_FILTERS", &host).unwrap();
        assert_eq!(filters, host.is_at_least(&GitVersion::new(2, 11, 0, 0)));
        if filters {
            let output = Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(["cat-file", "--filters", "HEAD:a.txt"])
                .output()
                .expect("run git cat-file --filters");
            assert!(
                output.status.success(),
                "git cat-file --filters failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout), "hello\n");
        }

        let textconv = specialty_available("CAT_FILE_SUPPORTS_TEXTCONV", &host).unwrap();
        assert_eq!(textconv, host.is_at_least(&GitVersion::new(2, 2, 0, 0)));
        if textconv {
            raw_git(repo.path(), &["config", "diff.foo.textconv", "cat"]);
            let output = Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(["cat-file", "--textconv", "HEAD:note.md"])
                .output()
                .expect("run git cat-file --textconv");
            assert!(
                output.status.success(),
                "git cat-file --textconv failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout), "note\n");
        }
    }

    #[test]
    fn gc_036_unicode_path_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc036_unicode_path");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        let name = "你好.txt";
        std::fs::write(repo.path().join(name), "unicode\n").expect("write the unicode path");
        commit_all(repo.path(), "unicode path");

        let files = ls_files(repo.path()).unwrap();
        assert!(files.iter().any(|path| path == name), "ls_files lost {name}: {files:?}");
        assert_eq!(files.join("\n"), raw_git(repo.path(), &["ls-files"]));
    }

    #[test]
    fn gc_039_symlink_mode_matches_git_cli() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc039_symlink");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(repo.path().join("target.txt"), "target\n").expect("write the symlink target");

        #[cfg(unix)]
        {
            if std::os::unix::fs::symlink("target.txt", repo.path().join("link.txt")).is_err() {
                return;
            }
        }
        #[cfg(not(unix))]
        {
            return;
        }

        commit_all(repo.path(), "symlink");
        let listed = raw_git(repo.path(), &["ls-files", "-s"]);
        let link = listed
            .lines()
            .find(|line| line.ends_with("\tlink.txt"))
            .expect("link.txt is tracked");
        assert!(link.starts_with("120000 "), "unexpected symlink mode: {link}");
    }

    #[test]
    fn gc_015_sparse_checkout_list_matches_git_cli() {
        let Ok(host) = host_git_version() else {
            return;
        };
        if !host.is_at_least(&GitVersion::new(2, 25, 0, 0)) {
            return;
        }

        let repo = TempRepo::new("gc015_sparse");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        std::fs::create_dir_all(repo.path().join("keep")).expect("create the keep directory");
        std::fs::write(repo.path().join("keep/file.txt"), "keep\n").expect("write the kept file");
        std::fs::write(repo.path().join("outside.txt"), "outside\n").expect("write the outside file");
        commit_all(repo.path(), "sparse source");

        assert_eq!(sparse_checkout_list(repo.path()).unwrap(), None);

        let init = Command::new("git")
            .arg("-C")
            .arg(repo.path())
            .args(["sparse-checkout", "init", "--cone"])
            .output()
            .expect("run git sparse-checkout init");
        if !init.status.success() {
            return;
        }

        let set = Command::new("git")
            .arg("-C")
            .arg(repo.path())
            .args(["sparse-checkout", "set", "keep"])
            .output()
            .expect("run git sparse-checkout set");
        if !set.status.success() {
            return;
        }

        let listed = sparse_checkout_list(repo.path()).unwrap().expect("sparse checkout is enabled");
        assert_eq!(listed, vec!["keep".to_string()]);
        assert_eq!(listed.join("\n"), raw_git(repo.path(), &["sparse-checkout", "list"]));
    }

    #[test]
    fn gc_021_fsmonitor_matches_git_config() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc021_fsmonitor");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        assert_eq!(detect_fsmonitor(repo.path()).unwrap(), None);

        raw_git(repo.path(), &["config", "core.fsmonitor", "true"]);
        assert_eq!(detect_fsmonitor(repo.path()).unwrap(), Some("true".to_string()));
        assert_eq!(
            detect_fsmonitor(repo.path()).unwrap().unwrap(),
            raw_git(repo.path(), &["config", "--get", "core.fsmonitor"])
        );

        raw_git(repo.path(), &["config", "core.fsmonitor", ".git/hooks/fsmonitor-watchman"]);
        assert_eq!(
            detect_fsmonitor(repo.path()).unwrap(),
            Some(".git/hooks/fsmonitor-watchman".to_string())
        );
    }

    #[test]
    fn gc_017_replace_refs_match_git_for_each_ref() {
        let Ok(_host) = host_git_version() else {
            return;
        };

        let repo = TempRepo::new("gc017_replace_refs");
        init_repo(repo.path(), None, None).expect("git init in a fresh directory");
        std::fs::write(repo.path().join("a.txt"), "original\n").expect("write a.txt");
        commit_all(repo.path(), "original subject");
        let original = raw_git(repo.path(), &["rev-parse", "HEAD"]);

        std::fs::write(repo.path().join("b.txt"), "replacement\n").expect("write b.txt");
        raw_git(repo.path(), &["add", "-A"]);
        let tree = raw_git(repo.path(), &["write-tree"]);
        let replacement = raw_git(
            repo.path(),
            &[
                "-c",
                "user.name=Rebased",
                "-c",
                "user.email=rebased@example.invalid",
                "commit-tree",
                &tree,
                "-m",
                "replacement subject",
            ],
        );
        raw_git(repo.path(), &["replace", &original, &replacement]);

        let refs = replace_refs(repo.path()).unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].name, format!("refs/replace/{original}"));
        assert_eq!(refs[0].target, replacement);
        assert_eq!(
            refs.iter()
                .map(|reference| format!("{} {}", reference.name, reference.target))
                .collect::<Vec<_>>()
                .join("\n"),
            raw_git(repo.path(), &["for-each-ref", "--format=%(refname) %(objectname)", "refs/replace/"])
        );
    }
}
