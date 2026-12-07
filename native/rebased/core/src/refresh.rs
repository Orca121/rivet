//! Incremental refresh for a read surface.
//!
//! A surface reads the head and the refs once, then asks for the difference
//! later. `snapshot` records the head, the refs and the index signature.
//! `refresh_plan` compares two snapshots and reports what the surface must
//! reload. The module does not reload anything; it costs one `git rev-parse`
//! and one `git for-each-ref` per snapshot.

use std::path::Path;
use std::process::Command;

/// One reference and the object that it points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefTip {
    /// Full reference name, for example `refs/heads/main`.
    pub name: String,
    /// Hex object ID of the tip.
    pub oid: String,
}

/// Head, refs and index signature at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepoSnapshot {
    /// Hex object ID of the head, or `None` for an unborn branch.
    pub head: Option<String>,
    /// Every ref in name order.
    pub refs: Vec<RefTip>,
    /// Modification time of the index file in nanoseconds since the epoch.
    pub index_stamp: Option<u128>,
}

/// Work that a surface must do after a refresh.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefreshPlan {
    /// True when the head moved or appeared.
    pub head_changed: bool,
    /// Reference names that changed, appeared, or disappeared.
    pub changed_refs: Vec<String>,
    /// True when the index file changed.
    pub index_changed: bool,
    /// True when the commit log surface must reload its page.
    pub reload_log: bool,
    /// True when a query index must be rebuilt.
    pub rebuild_index: bool,
}

impl RefreshPlan {
    /// True when the snapshot did not change.
    pub fn is_empty(&self) -> bool {
        !self.head_changed && self.changed_refs.is_empty() && !self.index_changed
    }
}

/// Read the head, the refs and the index signature of `repo`.
pub fn snapshot(repo: &Path) -> Result<RepoSnapshot, String> {
    let head = match git(repo, &["rev-parse", "--verify", "-q", "HEAD"]).map(|text| text.trim().to_string()) {
        Ok(text) if !text.is_empty() => Some(text),
        _ => None,
    };
    let listed = git(repo, &["for-each-ref", "--format=%(refname)%00%(objectname)", "refs/"])?;
    let mut refs = Vec::new();
    for line in listed.lines() {
        let Some((name, oid)) = line.split_once('\0') else {
            continue;
        };
        if name.is_empty() || oid.is_empty() {
            continue;
        }
        refs.push(RefTip {
            name: name.to_string(),
            oid: oid.to_string(),
        });
    }
    refs.sort_by(|left, right| left.name.cmp(&right.name));

    let index_path = git(repo, &["rev-parse", "--git-path", "index"])?;
    let index_path = {
        let path = Path::new(index_path.trim());
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            repo.join(path)
        }
    };
    let index_stamp = std::fs::metadata(&index_path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos());

    Ok(RepoSnapshot { head, refs, index_stamp })
}

/// Compare two snapshots and report the work that the difference needs.
pub fn refresh_plan(old: &RepoSnapshot, new: &RepoSnapshot) -> RefreshPlan {
    let head_changed = old.head != new.head;

    let mut changed_refs = Vec::new();
    let mut old_index = 0;
    let mut new_index = 0;
    while old_index < old.refs.len() || new_index < new.refs.len() {
        match (old.refs.get(old_index), new.refs.get(new_index)) {
            (Some(left), Some(right)) if left.name == right.name => {
                if left.oid != right.oid {
                    changed_refs.push(left.name.clone());
                }
                old_index += 1;
                new_index += 1;
            }
            (Some(left), Some(right)) if left.name < right.name => {
                changed_refs.push(left.name.clone());
                old_index += 1;
            }
            (Some(left), None) => {
                changed_refs.push(left.name.clone());
                old_index += 1;
            }
            (_, Some(right)) => {
                changed_refs.push(right.name.clone());
                new_index += 1;
            }
            (None, None) => break,
        }
    }

    let index_changed = old.index_stamp != new.index_stamp;
    let rebuild_index = head_changed || !changed_refs.is_empty();
    RefreshPlan {
        head_changed,
        changed_refs,
        index_changed,
        reload_log: rebuild_index,
        rebuild_index,
    }
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .map_err(|error| format!("cannot run `git {}`: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is after 1970")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased-refresh-{label}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create the fixture");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args(args)
            .output()
            .expect("git starts");
        assert!(
            output.status.success(),
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn fixture(label: &str) -> TempDir {
        let dir = TempDir::new(label);
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.name", "Refresh Fixture"]);
        git(dir.path(), &["config", "user.email", "refresh@example.invalid"]);
        git(dir.path(), &["config", "commit.gpgsign", "false"]);
        std::fs::write(dir.path().join("file.txt"), "one\n").expect("write the file");
        git(dir.path(), &["add", "file.txt"]);
        git(dir.path(), &["commit", "-q", "-m", "first"]);
        dir
    }

    #[test]
    fn the_same_repository_has_no_planned_work() {
        let dir = fixture("same");
        let first = snapshot(dir.path()).expect("the first snapshot");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let second = snapshot(dir.path()).expect("the second snapshot");
        assert_eq!(first.refs, second.refs);
        let plan = refresh_plan(&first, &second);
        assert!(plan.is_empty(), "{plan:?}");
        assert!(!plan.reload_log);
        assert!(!plan.rebuild_index);
    }

    #[test]
    fn a_new_commit_moves_the_head_and_the_branch() {
        let dir = fixture("commit");
        let before = snapshot(dir.path()).expect("the first snapshot");
        std::fs::write(dir.path().join("file.txt"), "two\n").expect("write the file");
        git(dir.path(), &["add", "file.txt"]);
        git(dir.path(), &["commit", "-q", "-m", "second"]);
        let after = snapshot(dir.path()).expect("the second snapshot");
        let plan = refresh_plan(&before, &after);
        assert!(plan.head_changed);
        assert_eq!(plan.changed_refs.len(), 1);
        assert!(plan.changed_refs[0].starts_with("refs/heads/"));
        assert!(plan.reload_log);
        assert!(plan.rebuild_index);
    }

    #[test]
    fn a_new_branch_is_a_changed_ref() {
        let dir = fixture("branch");
        let before = snapshot(dir.path()).expect("the first snapshot");
        git(dir.path(), &["branch", "feature"]);
        let after = snapshot(dir.path()).expect("the second snapshot");
        let plan = refresh_plan(&before, &after);
        assert!(!plan.head_changed);
        assert_eq!(plan.changed_refs, vec!["refs/heads/feature".to_string()]);
        assert!(plan.reload_log);
    }

    #[test]
    fn a_deleted_branch_is_a_changed_ref() {
        let dir = fixture("delete");
        git(dir.path(), &["branch", "gone"]);
        let before = snapshot(dir.path()).expect("the first snapshot");
        git(dir.path(), &["branch", "-D", "gone"]);
        let after = snapshot(dir.path()).expect("the second snapshot");
        let plan = refresh_plan(&before, &after);
        assert_eq!(plan.changed_refs, vec!["refs/heads/gone".to_string()]);
    }

    #[test]
    fn a_tracked_edit_changes_the_index_stamp() {
        let dir = fixture("index");
        let before = snapshot(dir.path()).expect("the first snapshot");
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.path().join("file.txt"), "changed\n").expect("write the file");
        git(dir.path(), &["add", "file.txt"]);
        let after = snapshot(dir.path()).expect("the second snapshot");
        let plan = refresh_plan(&before, &after);
        assert!(plan.index_changed);
        assert!(!plan.head_changed);
    }

    #[test]
    fn an_unborn_branch_has_no_head() {
        let dir = TempDir::new("unborn");
        git(dir.path(), &["init", "-q"]);
        let snapshot = snapshot(dir.path()).expect("the snapshot");
        assert!(snapshot.head.is_none());
        assert!(snapshot.refs.is_empty());
    }
}
