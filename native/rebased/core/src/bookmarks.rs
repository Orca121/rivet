//! Per-repository bookmarks.
//!
//! The list is one text file with one work tree path per line. A line that
//! starts with `#` and an empty line are ignored. The file is written to a
//! temporary file and renamed, so a failed write keeps the old list.

use std::fs;
use std::path::{Path, PathBuf};

/// Bookmarks of one repository.
#[derive(Debug, Clone)]
pub struct Bookmarks {
    path: PathBuf,
    paths: Vec<String>,
}

impl Bookmarks {
    /// Read the bookmark file. A missing file gives an empty list.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut bookmarks = Self {
            path: path.to_path_buf(),
            paths: Vec::new(),
        };
        if let Ok(text) = fs::read_to_string(path) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || bookmarks.paths.iter().any(|seen| seen == line) {
                    continue;
                }
                bookmarks.paths.push(line.to_string());
            }
        }
        Ok(bookmarks)
    }

    /// Bookmarked paths in file order.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// Add one path. Returns false when the path is empty or already present.
    pub fn add(&mut self, path: &str) -> Result<bool, String> {
        let path = path.trim();
        if path.is_empty() || self.paths.iter().any(|seen| seen == path) {
            return Ok(false);
        }
        self.paths.push(path.to_string());
        self.save()?;
        Ok(true)
    }

    /// Remove one path by index. Returns false when the index is out of range.
    pub fn remove_at(&mut self, index: usize) -> Result<bool, String> {
        if index >= self.paths.len() {
            return Ok(false);
        }
        self.paths.remove(index);
        self.save()?;
        Ok(true)
    }

    fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        let mut text = String::new();
        for path in &self.paths {
            text.push_str(path);
            text.push('\n');
        }
        let temporary = self.path.with_extension("tmp");
        fs::write(&temporary, text).map_err(|error| format!("write {}: {error}", temporary.display()))?;
        fs::rename(&temporary, &self.path).map_err(|error| format!("replace {}: {error}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir()
            .join(format!("rebased_bookmarks_{label}_{}_{count}_{nanos}", std::process::id()))
            .join("bookmarks.txt")
    }

    #[test]
    fn add_deduplicates_and_persists() {
        let path = temp_file("add");
        let mut bookmarks = Bookmarks::open(&path).unwrap();
        assert!(bookmarks.add("src/main.rs").unwrap());
        assert!(!bookmarks.add("src/main.rs").unwrap());
        assert!(!bookmarks.add("   ").unwrap());
        let reopened = Bookmarks::open(&path).unwrap();
        assert_eq!(reopened.paths(), ["src/main.rs"]);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn remove_at_rewrites_the_file() {
        let path = temp_file("remove");
        let mut bookmarks = Bookmarks::open(&path).unwrap();
        bookmarks.add("a.txt").unwrap();
        bookmarks.add("b.txt").unwrap();
        assert!(bookmarks.remove_at(0).unwrap());
        assert!(!bookmarks.remove_at(9).unwrap());
        let reopened = Bookmarks::open(&path).unwrap();
        assert_eq!(reopened.paths(), ["b.txt"]);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn comments_and_blank_lines_are_skipped() {
        let path = temp_file("parse");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "# note\n\na.txt\na.txt\nb.txt\n").unwrap();
        let bookmarks = Bookmarks::open(&path).unwrap();
        assert_eq!(bookmarks.paths(), ["a.txt", "b.txt"]);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
