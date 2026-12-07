//! Three-way merge with a conflict resolution entry.
//!
//! The merge computes two diffs against a common base, groups the edits that
//! touch the same base region, and either resolves them or records a conflict.
//! A caller resolves each conflict before it can read the merged text.

use crate::diff::{diff_slices, DiffLine};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Ours,
    Theirs,
}

#[derive(Debug, Clone)]
struct Chunk {
    start: usize,
    end: usize,
    replacement: Vec<String>,
}

#[derive(Debug, Clone)]
struct Tagged {
    side: Side,
    chunk: Chunk,
}

/// How to resolve one conflict hunk.
#[derive(Debug, Clone)]
pub enum Resolution {
    /// Keep our version of the region.
    Ours,
    /// Keep their version of the region.
    Theirs,
    /// Keep the common base of the region.
    Base,
    /// Replace the region with custom text.
    Custom(String),
}

impl Resolution {
    fn lines(&self, base: &[String], ours: &[String], theirs: &[String]) -> Vec<String> {
        match self {
            Resolution::Ours => ours.to_vec(),
            Resolution::Theirs => theirs.to_vec(),
            Resolution::Base => base.to_vec(),
            Resolution::Custom(s) => s.lines().map(|x| x.to_string()).collect(),
        }
    }
}

/// One hunk of a merge result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeHunk {
    /// Agreed text lines.
    Resolved(Vec<String>),
    /// A conflict that a caller must resolve.
    Conflict {
        /// Base lines of the region.
        base: Vec<String>,
        /// Our lines of the region.
        ours: Vec<String>,
        /// Their lines of the region.
        theirs: Vec<String>,
        /// The chosen replacement, once resolved.
        resolution: Option<Vec<String>>,
    },
}

/// A merge result that may still hold unresolved conflicts.
#[derive(Debug, Clone)]
pub struct MergeResult {
    hunks: Vec<MergeHunk>,
}

/// An error from merging or resolving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeError {
    /// Some conflicts remain unresolved.
    UnresolvedConflicts(usize),
    /// No hunk at the given index.
    NoHunkAtIndex(usize),
    /// The hunk at the given index is not a conflict.
    NotAConflict(usize),
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MergeError::UnresolvedConflicts(n) => write!(f, "{n} conflict(s) remain unresolved"),
            MergeError::NoHunkAtIndex(i) => write!(f, "no hunk at index {i}"),
            MergeError::NotAConflict(i) => write!(f, "hunk {i} is not a conflict"),
        }
    }
}

impl std::error::Error for MergeError {}

impl MergeResult {
    /// All hunks in order.
    pub fn hunks(&self) -> &[MergeHunk] {
        &self.hunks
    }

    /// Number of conflicts that still need a resolution.
    pub fn conflict_count(&self) -> usize {
        self.hunks
            .iter()
            .filter(|h| matches!(h, MergeHunk::Conflict { resolution: None, .. }))
            .count()
    }

    /// True when every conflict has a resolution.
    pub fn is_clean(&self) -> bool {
        self.conflict_count() == 0
    }

    /// Resolve the conflict at `hunk_index`. This is the conflict resolution
    /// entry that the merge surface calls.
    pub fn resolve_conflict(&mut self, hunk_index: usize, r: Resolution) -> Result<(), MergeError> {
        let h = self.hunks.get_mut(hunk_index).ok_or(MergeError::NoHunkAtIndex(hunk_index))?;
        match h {
            MergeHunk::Conflict {
                base,
                ours,
                theirs,
                resolution,
            } => {
                *resolution = Some(r.lines(base, ours, theirs));
                Ok(())
            }
            MergeHunk::Resolved(_) => Err(MergeError::NotAConflict(hunk_index)),
        }
    }

    /// The merged text. It fails while any conflict is unresolved.
    pub fn merged_text(&self) -> Result<String, MergeError> {
        let n = self.conflict_count();
        if n > 0 {
            return Err(MergeError::UnresolvedConflicts(n));
        }
        let mut lines = Vec::new();
        for h in &self.hunks {
            match h {
                MergeHunk::Resolved(v) => lines.extend(v.iter().cloned()),
                MergeHunk::Conflict { resolution: Some(v), .. } => lines.extend(v.iter().cloned()),
                MergeHunk::Conflict { resolution: None, .. } => unreachable!("checked above"),
            }
        }
        if lines.is_empty() {
            Ok(String::new())
        } else {
            Ok(lines.join("\n") + "\n")
        }
    }
}

/// Merge `ours` and `theirs` against the common `base`.
pub fn merge(base: &str, ours: &str, theirs: &str) -> MergeResult {
    let b: Vec<&str> = base.lines().collect();
    let o: Vec<&str> = ours.lines().collect();
    let t: Vec<&str> = theirs.lines().collect();

    let mut tagged: Vec<Tagged> = Vec::new();
    for c in chunks(&b, &o) {
        tagged.push(Tagged {
            side: Side::Ours,
            chunk: c,
        });
    }
    for c in chunks(&b, &t) {
        tagged.push(Tagged {
            side: Side::Theirs,
            chunk: c,
        });
    }
    tagged.sort_by_key(|x| (x.chunk.start, x.chunk.end));

    let regions = group_overlapping(tagged);
    let mut hunks = Vec::new();
    let mut cursor = 0usize;
    for (rs, re, group) in regions {
        if rs > cursor {
            hunks.push(MergeHunk::Resolved(base_lines(&b, cursor, rs)));
        }
        let has_ours = group.iter().any(|x| x.side == Side::Ours);
        let has_theirs = group.iter().any(|x| x.side == Side::Theirs);
        let ours_text = if has_ours {
            side_text(&b, &group, Side::Ours, rs, re)
        } else {
            base_lines(&b, rs, re)
        };
        let theirs_text = if has_theirs {
            side_text(&b, &group, Side::Theirs, rs, re)
        } else {
            base_lines(&b, rs, re)
        };
        hunks.push(match (has_ours, has_theirs) {
            (true, true) if ours_text == theirs_text => MergeHunk::Resolved(ours_text),
            (true, true) => MergeHunk::Conflict {
                base: base_lines(&b, rs, re),
                ours: ours_text,
                theirs: theirs_text,
                resolution: None,
            },
            (true, false) => MergeHunk::Resolved(ours_text),
            (false, true) => MergeHunk::Resolved(theirs_text),
            (false, false) => MergeHunk::Resolved(base_lines(&b, rs, re)),
        });
        cursor = re.max(cursor);
    }
    if cursor < b.len() {
        hunks.push(MergeHunk::Resolved(base_lines(&b, cursor, b.len())));
    }
    MergeResult { hunks }
}

fn base_lines(b: &[&str], start: usize, end: usize) -> Vec<String> {
    b[start.min(b.len())..end.min(b.len())].iter().map(|s| s.to_string()).collect()
}

fn side_text(b: &[&str], group: &[Tagged], side: Side, rs: usize, re: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut p = rs;
    for t in group.iter().filter(|t| t.side == side) {
        let c = &t.chunk;
        for line in &b[p..c.start.min(re)] {
            out.push((*line).to_string());
        }
        out.extend(c.replacement.iter().cloned());
        p = c.end.max(p).min(re);
    }
    for line in &b[p..re] {
        out.push((*line).to_string());
    }
    out
}

fn chunks(base: &[&str], variant: &[&str]) -> Vec<Chunk> {
    let ops = diff_slices(base, variant);
    let mut out = Vec::new();
    let mut base_pos = 0usize;
    let mut i = 0usize;
    while i < ops.len() {
        match &ops[i] {
            DiffLine::Context(_) => {
                base_pos += 1;
                i += 1;
            }
            _ => {
                let start = base_pos;
                let mut removed = 0usize;
                let mut added = Vec::new();
                while i < ops.len() {
                    match &ops[i] {
                        DiffLine::Removed(_) => {
                            removed += 1;
                            i += 1;
                        }
                        DiffLine::Added(s) => {
                            added.push(s.clone());
                            i += 1;
                        }
                        DiffLine::Context(_) => break,
                    }
                }
                base_pos += removed;
                out.push(Chunk {
                    start,
                    end: base_pos,
                    replacement: added,
                });
            }
        }
    }
    out
}

/// Group edits that touch the same base region. Adjacent edits from different
/// sides stay separate; overlapping edits merge into one conservative region.
fn group_overlapping(sorted: Vec<Tagged>) -> Vec<(usize, usize, Vec<Tagged>)> {
    let mut regions: Vec<(usize, usize, Vec<Tagged>)> = Vec::new();
    for t in sorted {
        let s = t.chunk.start;
        let e = t.chunk.end;
        let join = match regions.last() {
            None => false,
            Some((gs, ge, _)) => {
                let insertion = s == e;
                let same_point_insertion = insertion && *gs == s && *ge == s;
                let insertion_inside = insertion && *gs <= s && s <= *ge;
                same_point_insertion || insertion_inside || s < *ge
            }
        };
        if join {
            let last = regions.last_mut().unwrap();
            last.1 = last.1.max(e);
            last.0 = last.0.min(s);
            last.2.push(t);
        } else {
            regions.push((s, e, vec![t]));
        }
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_disjoint_edits() {
        let base = "a\nb\nc\nd\ne\nf\ng\nh";
        let ours = "a\nB\nc\nd\ne\nf\ng\nh";
        let theirs = "a\nb\nc\nd\ne\nf\nG\nh";
        let r = merge(base, ours, theirs);
        assert!(r.is_clean());
        let text = r.merged_text().unwrap();
        assert!(text.contains("B"));
        assert!(text.contains("G"));
    }

    #[test]
    fn same_line_same_change_is_clean() {
        let r = merge("a\nb\nc", "a\nB\nc", "a\nB\nc");
        assert!(r.is_clean());
        assert_eq!(r.merged_text().unwrap(), "a\nB\nc\n");
    }

    #[test]
    fn same_line_different_change_conflicts() {
        let r = merge("a\nb\nc", "a\nOURS\nc", "a\nTHEIRS\nc");
        assert_eq!(r.conflict_count(), 1);
        assert_eq!(r.merged_text(), Err(MergeError::UnresolvedConflicts(1)));
    }

    #[test]
    fn resolve_conflict_picks_ours() {
        let mut r = merge("a\nb\nc", "a\nOURS\nc", "a\nTHEIRS\nc");
        let idx = r.hunks().iter().position(|h| matches!(h, MergeHunk::Conflict { .. })).unwrap();
        r.resolve_conflict(idx, Resolution::Ours).unwrap();
        assert!(r.is_clean());
        assert_eq!(r.merged_text().unwrap(), "a\nOURS\nc\n");
    }

    #[test]
    fn resolve_conflict_custom_text() {
        let mut r = merge("a\nb\nc", "a\nOURS\nc", "a\nTHEIRS\nc");
        let idx = r.hunks().iter().position(|h| matches!(h, MergeHunk::Conflict { .. })).unwrap();
        r.resolve_conflict(idx, Resolution::Custom("MERGED".into())).unwrap();
        assert_eq!(r.merged_text().unwrap(), "a\nMERGED\nc\n");
    }

    #[test]
    fn one_side_insert_is_clean() {
        let r = merge("a\nc", "a\nb\nc", "a\nc");
        assert!(r.is_clean());
        assert_eq!(r.merged_text().unwrap(), "a\nb\nc\n");
    }

    #[test]
    fn both_insert_different_conflicts() {
        let r = merge("a\nc", "a\nOURS\nc", "a\nTHEIRS\nc");
        assert_eq!(r.conflict_count(), 1);
    }

    #[test]
    fn resolving_a_resolved_hunk_fails() {
        let mut r = merge("a\nb", "a\nb", "a\nb");
        assert_eq!(r.resolve_conflict(0, Resolution::Ours), Err(MergeError::NotAConflict(0)));
    }
}
