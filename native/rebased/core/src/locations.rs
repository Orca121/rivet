//! Named directories and locations approved through the project picker.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locations {
    pub variables: BTreeMap<String, PathBuf>,
    pub trusted: BTreeSet<PathBuf>,
}

/// Read a branch label for a recent work tree without starting Git or following a linked Git directory.
pub fn recent_branch(root: &Path) -> Option<String> {
    use std::io::Read;
    let git = root.join(".git");
    if !git.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let head = git.join("HEAD");
    if !head.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(head).ok()?.take(4097).read_to_string(&mut text).ok()?;
    if text.len() > 4096 {
        return None;
    }
    let text = text.trim();
    if let Some(branch) = text.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty() && !branch.chars().any(char::is_control)).then(|| branch.into());
    }
    (matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())).then(|| text[..8].into())
}

pub fn valid_variable(name: &str) -> bool {
    !matches!(name, "USER_HOME" | "PROJECT_DIR" | "MODULE_DIR" | "APPLICATION_HOME_DIR")
        && (1..=128).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

pub fn valid_folder(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|s| s.len() <= 4096 && s.trim() == s && !s.chars().any(char::is_control))
}

pub fn canonical_folder(path: &Path) -> Option<PathBuf> {
    if !path.is_dir() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    #[cfg(windows)]
    let path = {
        let raw = path.to_str()?;
        if let Some(local) = raw.strip_prefix(r"\\?\").filter(|s| s.as_bytes().get(1) == Some(&b':')) {
            PathBuf::from(local)
        } else {
            path
        }
    };
    valid_folder(&path).then_some(path)
}

impl Locations {
    pub fn is_trusted(&self, path: &Path) -> bool {
        canonical_folder(path).is_some_and(|actual| self.trusted.iter().any(|root| actual.starts_with(root)))
    }

    /// Resolve a single leading path component. Never interpret shell syntax.
    pub fn expand(&self, raw: &str, project: Option<&Path>) -> Option<PathBuf> {
        if raw.trim().is_empty() || raw.chars().any(char::is_control) {
            return None;
        }
        let mut parts = Path::new(raw).components();
        let Some(Component::Normal(start)) = parts.next() else {
            return Some(PathBuf::from(raw));
        };
        let start = start.to_str()?;
        let name = if start == "~" {
            "USER_HOME"
        } else if let Some(name) = start.strip_prefix('$').and_then(|s| s.strip_suffix('$')) {
            name
        } else {
            return Some(PathBuf::from(raw));
        };
        let base = match name {
            "USER_HOME" => std::env::home_dir()?,
            "PROJECT_DIR" => project.filter(|p| !p.as_os_str().is_empty())?.to_owned(),
            other => self.variables.get(other)?.clone(),
        };
        let tail = parts.as_path();
        if tail.components().any(|c| matches!(c, Component::Prefix(_) | Component::RootDir)) {
            return None;
        }
        Some(if tail.as_os_str().is_empty() { base } else { base.join(tail) })
    }

    pub fn terminal_directory(&self, raw: &str, project: &Path) -> Option<PathBuf> {
        if raw.trim().is_empty() {
            return Some(project.to_owned());
        }
        let path = self.expand(raw.trim(), Some(project))?;
        let path = if path.is_absolute() || raw.starts_with("$PROJECT_DIR$") {
            path
        } else {
            project.join(path)
        };
        path.is_dir().then_some(path)
    }

    pub(crate) fn valid(&self) -> bool {
        self.variables.iter().all(|(name, path)| valid_variable(name) && valid_folder(path))
            && self.trusted.iter().all(|path| valid_folder(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn m5_directory_variables_round_trip_and_expand_only_complete_names() {
        let mut cfg = Settings::default();
        let root = std::env::temp_dir().join("工作 区=1");
        cfg.preferences.locations.variables.insert("MY_REPOS".into(), root.clone());
        cfg.preferences.terminal_directory = "$PROJECT_DIR$/src".into();
        let cfg2 = Settings::parse(&cfg.render());
        assert_eq!(cfg, cfg2);
        let vars = &cfg2.preferences.locations;
        assert_eq!(vars.expand("$MY_REPOS$/a b", None), Some(root.join("a b")));
        assert_eq!(vars.expand("$PROJECT_DIR$", Some(&root)), Some(root));
        assert_eq!(vars.expand("$PROJECT_DIR$", None), None);
        assert_eq!(vars.expand("$MY_REPOS$-other", None), Some("$MY_REPOS$-other".into()));
        assert_eq!(vars.expand("$MISSING$/path", None), None);
        assert_eq!(vars.expand("~/test", None), std::env::home_dir().map(|p| p.join("test")));
        for key in ["", "with space", "USER_HOME", "PROJECT_DIR", "A=B", "A$", "A\nB"] {
            assert!(!valid_variable(key));
        }
    }

    #[test]
    fn m5_recent_branch_reads_only_a_regular_local_head() {
        let dir = std::env::temp_dir().join(format!("rivet-recent-{}", std::process::id()));
        let git = dir.join(".git");
        std::fs::create_dir_all(&git).unwrap();
        let head = git.join("HEAD");
        std::fs::write(&head, "ref: refs/heads/feature/中文\n").unwrap();
        assert_eq!(recent_branch(&dir).as_deref(), Some("feature/中文"));
        std::fs::write(&head, "0123456789".repeat(4)).unwrap();
        assert_eq!(recent_branch(&dir).as_deref(), Some("01234567"));
        std::fs::write(&head, "ref: refs/heads/bad\nextra").unwrap();
        assert_eq!(recent_branch(&dir), None);
        std::fs::remove_dir_all(git).unwrap();
        std::fs::write(dir.join(".git"), "gitdir: ../unexpected").unwrap();
        assert_eq!(recent_branch(&dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m5_trust_is_component_bounded_and_uses_resolved_directories() {
        let dir = std::env::temp_dir().join(format!("rivet-locations-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let root = dir.join("safe");
        let other = dir.join("safely");
        std::fs::create_dir_all(root.join("work")).unwrap();
        std::fs::create_dir(&other).unwrap();
        let mut settings = Settings::default();
        settings.preferences.locations.trusted.insert(canonical_folder(&root).unwrap());
        let prefs = Settings::parse(&settings.render()).preferences;
        let vars = &prefs.locations;
        assert!(vars.is_trusted(&root));
        assert!(vars.is_trusted(&root.join("work")));
        assert!(!vars.is_trusted(&other));
        assert!(!vars.is_trusted(&root.join("../safely")));
        assert!(!vars.is_trusted(&root.join("missing")));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&other, root.join("link")).unwrap();
            assert!(!vars.is_trusted(&root.join("link")));
        }
        assert_eq!(vars.terminal_directory("work", &root), Some(root.join("work")));
        assert_eq!(vars.terminal_directory("$PROJECT_DIR$/work", &root), Some(root.join("work")));
        assert_eq!(vars.terminal_directory("$UNKNOWN$", &root), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
