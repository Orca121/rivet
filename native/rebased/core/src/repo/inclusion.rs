//! Match displayed changes to the index and apply one complete change at a time.
use super::{adapter_error, run_git, RepoError, RepositorySession};
use crate::RowPage;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeView {
    pub base: Option<String>,
    pub page: Arc<RowPage>,
    path: String,
    selection: Option<Selection>,
    other_index: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Selection {
    file: String,
    index: Option<String>,
    included: BTreeMap<usize, bool>,
    count: usize,
}

impl WorktreeView {
    /// A key is the first source row of a contiguous change in the full diff.
    pub fn included(&self, row: usize) -> Option<bool> {
        self.selection.as_ref()?.included.get(&row).copied()
    }

    pub fn included_count(&self) -> Option<usize> {
        Some(self.selection.as_ref()?.count)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Row<'a> {
    kind: u8,
    bytes: &'a str,
    no_newline: bool,
}

struct Block {
    old_offset: usize,
    rows: Range<usize>,
}

struct Patch<'a> {
    index: &'a str,
    paths: &'a str,
    rows: Vec<Row<'a>>,
    blocks: Vec<Block>,
}

impl<'a> Patch<'a> {
    fn parse(raw: &'a str) -> Option<Self> {
        let (header, hunk) = raw.split_once("\n@@ ")?;
        let (range, lines) = hunk.split_once('\n')?;
        let (a, old_count, b, new_count) = crate::diff::parse_hunk_range(&format!("@@ {range}"))?;
        if a != usize::from(old_count != 0) || b != usize::from(new_count != 0) {
            return None;
        }
        let (metadata, paths) = header.split_once("\n--- ")?;
        let mut fields = metadata.lines();
        fields.next()?.strip_prefix("diff --git ")?;
        let index = fields.next()?.strip_prefix("index ")?;
        if fields.next().is_some()
            || !matches!(index.split_ascii_whitespace().nth(1), Some("100644" | "100755"))
            || !paths.split_once('\n')?.1.starts_with("+++ ")
            || paths.lines().count() != 2
        {
            return None;
        }

        let mut rows = Vec::new();
        let mut blocks: Vec<Block> = Vec::new();
        let (mut old, mut new) = (0, 0);
        let mut raw = lines.split_inclusive('\n').peekable();
        while let Some(line) = raw.next() {
            let kind = *line.as_bytes().first()?;
            if !matches!(kind, b' ' | b'-' | b'+') || !line.ends_with('\n') {
                return None;
            }
            let no_newline = raw.next_if(|line| line.starts_with("\\ ")).is_some();
            if kind != b' ' {
                if let Some(current) = blocks.last_mut().filter(|block| block.rows.end == rows.len()) {
                    current.rows.end += 1;
                } else {
                    blocks.push(Block {
                        old_offset: old,
                        rows: rows.len()..rows.len() + 1,
                    });
                }
            }
            rows.push(Row {
                kind,
                bytes: &line[1..],
                no_newline,
            });
            old += usize::from(kind != b'+');
            new += usize::from(kind != b'-');
        }
        (old == old_count && new == new_count && !blocks.is_empty()).then_some(Self {
            index,
            paths,
            rows,
            blocks,
        })
    }

    fn selection(&self, cached: &str) -> Option<Selection> {
        let mut included: BTreeMap<usize, bool> = self.blocks.iter().map(|block| (block.rows.start + 1, false)).collect();
        let index = if cached.is_empty() {
            None
        } else {
            let staged = Patch::parse(cached)?;
            if self.paths != staged.paths {
                return None;
            }
            for block in staged.blocks {
                let i = self.blocks.binary_search_by_key(&block.old_offset, |b| b.old_offset).ok()?;
                let rows = self.blocks[i].rows.clone();
                if self.rows[rows.clone()] != staged.rows[block.rows] {
                    return None;
                }
                included.insert(rows.start + 1, true);
            }
            Some(staged.index.to_owned())
        };
        Some(Selection {
            file: self.index.to_owned(),
            index,
            count: included.values().filter(|v| **v).count(),
            included,
        })
    }

    fn single_change(&self, selected: usize, selection: &Selection) -> Option<String> {
        let mut body = String::new();
        let mut counts = [0usize; 2];
        let mut write = |kind: u8, row: Row<'_>| {
            counts[0] += usize::from(kind != b'+');
            counts[1] += usize::from(kind != b'-');
            body.push(kind as char);
            body.push_str(row.bytes);
            if row.no_newline {
                body.push_str("\\ No newline at end of file\n");
            }
        };
        let mut start = 0;
        for block in &self.blocks {
            for &row in &self.rows[start..block.rows.start] {
                write(b' ', row);
            }
            let key = block.rows.start + 1;
            let kept = if selection.included.get(&key).copied()? { b'+' } else { b'-' };
            for &row in &self.rows[block.rows.clone()] {
                if key == selected {
                    write(row.kind, row);
                } else if row.kind == kept {
                    write(b' ', row);
                }
            }
            start = block.rows.end;
        }
        for &row in &self.rows[start..] {
            write(b' ', row);
        }
        let [a, b] = counts.map(|n| format!("{},{n}", usize::from(n != 0)));
        Some(format!("--- {}\n@@ -{a} +{b} @@\n{body}", self.paths))
    }
}

fn stale_view() -> RepoError {
    RepoError::Format("The change no longer matches the working file and index. Refresh the diff.".into())
}

impl RepositorySession {
    /// Read the complete worktree diff with an optional per-change index selection.
    pub fn worktree_view(&self, path: &str) -> Result<WorktreeView, RepoError> {
        self.read_view(path).map(|(view, _)| view)
    }

    fn read_view(&self, path: &str) -> Result<(WorktreeView, String), RepoError> {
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
        let page = crate::paged_rows(&text, 0, usize::MAX);
        let selection = if let Some(patch) = Patch::parse(&text) {
            let staged = self.file_patch(&base, None, path, &["--cached", "--no-textconv"])?;
            patch.selection(&staged)
        } else {
            None
        };
        let other_index = if selection.is_none() {
            Some(run_git(
                &self.path,
                &["--literal-pathspecs", "ls-files", "--stage", "-z", "--", path],
            )?)
        } else {
            None
        };
        Ok((
            WorktreeView {
                base: head,
                page: Arc::new(page),
                path: path.to_owned(),
                selection,
                other_index,
            },
            text,
        ))
    }

    /// Use the whole file only if its displayed selection still matches the index.
    pub fn set_view_included(&self, expected: &WorktreeView, include: bool) -> Result<(), RepoError> {
        if self.worktree_view(&expected.path)? != *expected {
            return Err(stale_view());
        }
        crate::write_ops::set_paths_staged(&self.path, &[expected.path.as_str()], include)
            .map_err(|e| adapter_error(if include { "add" } else { "reset" }, e))
    }

    /// Apply one complete change. Reject an old view or an index with unmatched changes.
    pub fn toggle_inclusion(&self, expected: &WorktreeView, row: usize) -> Result<(), RepoError> {
        let undo = expected.included(row).ok_or_else(stale_view)?;
        let (view, text) = self.read_view(&expected.path)?;
        if &view != expected {
            return Err(stale_view());
        }
        let base = view.base.as_deref().ok_or_else(stale_view)?;
        if self.file_patch(base, None, &expected.path, &["--no-textconv"])? != text {
            return Err(RepoError::Format("Only unconverted changes can be staged from this view.".into()));
        }
        let selection = view.selection.as_ref().ok_or_else(stale_view)?;
        let patch = Patch::parse(&text)
            .and_then(|patch| patch.single_change(row, selection))
            .ok_or_else(stale_view)?;
        if undo {
            crate::write_ops::unstage_patch(&self.path, &patch).map_err(|e| adapter_error("apply --cached --reverse", e))
        } else {
            crate::write_ops::stage_patch(&self.path, &patch).map_err(|e| adapter_error("apply --cached", e))
        }
    }
}
