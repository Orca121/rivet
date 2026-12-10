//! Safe path resolution inside a work tree.
//!
//! A relative path from the index, a bookmark, or a snapshot must not escape
//! the repository. An absolute path, a root, a Windows prefix, or a `..`
//! component is rejected.

use std::path::{Component, Path, PathBuf};

/// Join `relative` to `repo`, or fail when the path leaves the repository.
pub fn resolve_inside(repo: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative = relative.trim();
    if relative.is_empty() {
        return Err("the path is empty".to_string());
    }
    let candidate = Path::new(relative);
    if candidate.is_absolute() {
        return Err(format!("{relative} is absolute"));
    }
    for component in candidate.components() {
        match component {
            Component::ParentDir => return Err(format!("{relative} leaves the repository")),
            Component::RootDir | Component::Prefix(_) => return Err(format!("{relative} is not relative")),
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(repo.join(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_are_joined() {
        let repo = Path::new("/repo");
        assert_eq!(resolve_inside(repo, "src/main.rs").unwrap(), repo.join("src/main.rs"));
        assert_eq!(resolve_inside(repo, "./a.txt").unwrap(), repo.join("./a.txt"));
        assert!(resolve_inside(repo, "").is_err());
        assert!(resolve_inside(repo, "../outside.txt").is_err());
        assert!(resolve_inside(repo, "a/../../outside.txt").is_err());
    }

    #[test]
    fn absolute_paths_are_rejected() {
        let repo = Path::new("/repo");
        assert!(resolve_inside(repo, "/etc/passwd").is_err());
        let absolute = std::env::temp_dir().to_string_lossy().to_string();
        assert!(resolve_inside(repo, &absolute).is_err());
        #[cfg(windows)]
        assert!(resolve_inside(repo, r"C:\Windows\win.ini").is_err());
    }
}
