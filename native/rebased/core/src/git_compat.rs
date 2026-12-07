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

use std::fmt;
use std::path::Path;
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

/// Read all repository facts that the `git-cli` adapter exposes.
pub fn detect_repo(repo: &Path) -> Result<RepoGitFacts, String> {
    Ok(RepoGitFacts {
        ref_format: detect_ref_format(repo)?,
        ref_storage_config: detect_ref_storage_config(repo)?,
        object_format: detect_object_format(repo)?,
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
}
