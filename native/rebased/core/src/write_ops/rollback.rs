use super::*;
use std::collections::BTreeMap;

/// A reverse patch from the working tree to the index. Only the worktree is written.
pub struct RollbackReview {
    repo: PathBuf,
    paths: Vec<String>,
    bytes: Vec<u8>,
    summary: String,
    hunks: Vec<DiffHunk>,
}

fn read(repo: &Path, paths: &[String]) -> Result<Vec<u8>, String> {
    if PendingOperation::read(repo)?.is_some() || !conflicted_paths(repo)?.is_empty() {
        return Err("Finish the pending Git operation before rolling back changes.".into());
    }
    let bytes = patch::selected_diff(repo, paths, false)?;
    if bytes.is_empty() {
        return Err("No unstaged changes in these files.".into());
    }
    if bytes.split(|&b| b == b'\n').any(|line| line.starts_with(b"new file mode ")) {
        return Err("Roll back tracked files only. New files must be handled separately.".into());
    }
    Ok(bytes)
}

fn selectable_hunks(bytes: &[u8]) -> Vec<DiffHunk> {
    if bytes.len() > 1024 * 1024 || bytes.contains(&b'\r') {
        return Vec::new();
    }
    let Ok(text) = std::str::from_utf8(bytes) else { return Vec::new() };
    let mut header = text.lines();
    if !header.next().is_some_and(|s| s.starts_with("diff --git "))
        || !header
            .next()
            .is_some_and(|s| s.starts_with("index ") && (s.ends_with(" 100644") || s.ends_with(" 100755")))
        || !header.next().is_some_and(|s| s.starts_with("--- "))
        || !header.next().is_some_and(|s| s.starts_with("+++ "))
        || text.contains("\n\\ ")
        || text.contains("\ndiff --git ")
        || text.lines().take(4097).count() > 4096
    {
        return Vec::new();
    }
    crate::diff::paged_hunks(text, 0, usize::MAX).hunks
}

impl RollbackReview {
    pub fn read(repo: &Path, paths: Vec<String>) -> Result<Self, String> {
        let bytes = read(repo, &paths)?;
        let stats = patch::apply(repo, &bytes, &["--reverse", "--check", "--numstat", "--summary"])?;
        let summary = String::from_utf8_lossy(&stats).trim_end().to_owned();
        if summary.is_empty() {
            return Err("No changes to roll back.".into());
        }
        let hunks = if paths.len() == 1 { selectable_hunks(&bytes) } else { Vec::new() };
        Ok(Self {
            repo: repo.into(),
            paths,
            bytes,
            summary,
            hunks,
        })
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn hunks(&self) -> &[DiffHunk] {
        &self.hunks
    }

    fn partial(&self, selected: BTreeMap<usize, Vec<usize>>) -> Result<Vec<u8>, String> {
        if self.hunks.is_empty() || selected.is_empty() {
            return Err("Select at least one changed line.".into());
        }
        let mut header = std::str::from_utf8(&self.bytes).map_err(|e| e.to_string())?.split_inclusive('\n');
        let mut body = String::new();
        for line in header.by_ref().take(4).enumerate().filter_map(|(n, line)| (n != 1).then_some(line)) {
            body.push_str(line);
        }
        for (i, lines) in selected {
            let hunk = self.hunks.get(i).ok_or("Invalid hunk selection")?;
            body.push_str(&selected_hunk(hunk, &lines, PatchDirection::Unstage)?);
        }
        Ok(body.into_bytes())
    }

    /// None requests the entire reviewed patch. A partial request must identify changed lines.
    pub fn confirm(self, selected: Option<BTreeMap<usize, Vec<usize>>>) -> Result<(), String> {
        let partial = selected.map(|rows| self.partial(rows)).transpose()?;
        if read(&self.repo, &self.paths)? != self.bytes {
            return Err("The files or index changed. Review the rollback again.".into());
        }
        let bytes = partial.as_deref().unwrap_or(&self.bytes);
        patch::apply(&self.repo, bytes, &["--reverse"]).map(|_| ())
    }
}
