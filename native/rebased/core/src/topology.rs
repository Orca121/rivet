//! Disk topology of a repository.
//!
//! The module reports the paths that a read surface needs, and the size of the
//! object stores. It uses `std::fs` metadata only; it does not walk the work
//! tree and does not read an object.

use std::path::{Path, PathBuf};
use std::process::Command;

/// One pack file and its byte length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackInfo {
    /// File name relative to the pack directory, for example `pack-<id>.pack`.
    pub name: String,
    /// File length in bytes.
    pub bytes: u64,
}

/// Paths and object-store sizes of one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskTopology {
    /// The path that the session was opened on.
    pub work_tree: PathBuf,
    /// Value of `git rev-parse --absolute-git-dir`.
    pub git_dir: PathBuf,
    /// Value of `git rev-parse --git-common-dir`, absolute.
    pub common_dir: PathBuf,
    /// The `objects` directory of the common directory.
    pub objects_dir: PathBuf,
    /// Pack files in the pack directory. Empty before the first pack.
    pub packs: Vec<PackInfo>,
    /// Number of two-hex loose object directories.
    pub loose_dirs: usize,
    /// Byte length of the commit graph when the repository has one.
    pub commit_graph_bytes: Option<u64>,
    /// Byte length of the multi-pack index when the repository has one.
    pub multi_pack_index_bytes: Option<u64>,
    /// Values of the alternates file when the repository has one.
    pub alternates: Option<Vec<String>>,
}

/// Read the topology of `repo`.
pub fn disk_topology(repo: &Path) -> Result<DiskTopology, String> {
    let git_dir = absolute_git_path(repo, &["rev-parse", "--absolute-git-dir"])?;
    let common_dir = absolute_git_path(repo, &["rev-parse", "--git-common-dir"])?;
    let objects_dir = common_dir.join("objects");

    let mut packs = Vec::new();
    let pack_dir = objects_dir.join("pack");
    if let Ok(entries) = std::fs::read_dir(&pack_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".pack") {
                continue;
            }
            let bytes = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            packs.push(PackInfo { name, bytes });
        }
    }
    packs.sort_by(|left, right| left.name.cmp(&right.name));

    let mut loose_dirs = 0;
    if let Ok(entries) = std::fs::read_dir(&objects_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_hex = name.len() == 2 && name.chars().all(|character| character.is_ascii_hexdigit());
            if is_hex && entry.path().is_dir() {
                loose_dirs += 1;
            }
        }
    }

    let commit_graph_bytes = file_len(&objects_dir.join("info").join("commit-graph"));
    let multi_pack_index_bytes = file_len(&objects_dir.join("pack").join("multi-pack-index"));
    let alternates = std::fs::read_to_string(objects_dir.join("info").join("alternates"))
        .ok()
        .map(|text| text.lines().filter(|line| !line.trim().is_empty()).map(str::to_string).collect());

    Ok(DiskTopology {
        work_tree: repo.to_path_buf(),
        git_dir,
        common_dir,
        objects_dir,
        packs,
        loose_dirs,
        commit_graph_bytes,
        multi_pack_index_bytes,
        alternates,
    })
}

fn file_len(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|meta| meta.len())
}

fn absolute_git_path(repo: &Path, args: &[&str]) -> Result<PathBuf, String> {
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
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        return Err(format!("`git {}` returned no path", args.join(" ")));
    }
    let path = PathBuf::from(text);
    Ok(if path.is_absolute() { path } else { repo.join(path) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is after 1970")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("rebased-topology-{label}-{}-{nanos}", std::process::id()));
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

    fn fixture(label: &str, commits: usize) -> TempDir {
        let dir = TempDir::new(label);
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.name", "Topology Fixture"]);
        git(dir.path(), &["config", "user.email", "topology@example.invalid"]);
        git(dir.path(), &["config", "commit.gpgsign", "false"]);
        for index in 0..commits {
            std::fs::write(dir.path().join("file.txt"), format!("line {index}\n")).expect("write the fixture file");
            git(dir.path(), &["add", "file.txt"]);
            git(dir.path(), &["commit", "-q", "-m", &format!("commit {index}")]);
        }
        dir
    }

    #[test]
    fn paths_match_git() {
        let dir = fixture("paths", 2);
        let topology = disk_topology(dir.path()).expect("topology");
        assert_eq!(
            std::fs::canonicalize(&topology.git_dir).expect("the git dir exists"),
            std::fs::canonicalize(git(dir.path(), &["rev-parse", "--absolute-git-dir"])).expect("git reports a dir")
        );
        assert_eq!(topology.work_tree, dir.path());
        assert_eq!(topology.objects_dir, topology.common_dir.join("objects"));
        assert!(topology.objects_dir.join("pack").is_dir());
        assert!(topology.alternates.is_none());
    }

    #[test]
    fn packs_and_loose_objects_are_reported() {
        let dir = fixture("packs", 3);
        let before = disk_topology(dir.path()).expect("topology before gc");
        assert!(before.packs.is_empty());
        assert!(before.loose_dirs >= 1);
        git(dir.path(), &["gc", "-q"]);
        let after = disk_topology(dir.path()).expect("topology after gc");
        assert_eq!(after.packs.len(), 1);
        assert!(after.packs[0].name.ends_with(".pack"));
        assert!(after.packs[0].bytes > 0);
        assert!(after.loose_dirs < before.loose_dirs);
        assert!(after.multi_pack_index_bytes.is_none());
        git(dir.path(), &["multi-pack-index", "write"]);
        let indexed = disk_topology(dir.path()).expect("topology after the multi-pack index");
        assert!(indexed.multi_pack_index_bytes.expect("the index exists") > 0);
    }

    #[test]
    fn commit_graph_size_is_reported() {
        let dir = fixture("graph", 2);
        git(dir.path(), &["commit-graph", "write", "--reachable"]);
        let topology = disk_topology(dir.path()).expect("topology");
        let expected = std::fs::metadata(dir.path().join(".git/objects/info/commit-graph"))
            .expect("the graph exists")
            .len();
        assert_eq!(topology.commit_graph_bytes, Some(expected));
    }
}
