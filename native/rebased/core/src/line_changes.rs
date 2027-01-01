//! Compare an unsaved result with its starting text without writing temporary files.
use std::ops::Range;

/// UTF-8 byte ranges of complete lines. An empty range marks an insertion or a deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub before: Range<usize>,
    pub after: Range<usize>,
}

struct Lines<'a> {
    text: &'a str,
    offsets: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut offsets = vec![0];
        offsets.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        if offsets.last() != Some(&text.len()) {
            offsets.push(text.len());
        }
        Self { text, offsets }
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    fn line(&self, i: usize) -> &str {
        &self.text[self.offsets[i]..self.offsets[i + 1]]
    }
}

fn step(previous: &[usize], diagonal: usize) -> (usize, usize) {
    if previous.is_empty() {
        (0, 0)
    } else if diagonal == 0 || (diagonal < previous.len() && previous[diagonal - 1] < previous[diagonal]) {
        (previous[diagonal], diagonal)
    } else {
        (previous[diagonal - 1] + 1, diagonal - 1)
    }
}

fn equal_runs(before: &Lines<'_>, after: &Lines<'_>, start: usize, n: usize, m: usize) -> Vec<(usize, usize, usize)> {
    const MAX_DISTANCE: usize = 512;
    const MAX_COMPARISONS: usize = 2_000_000;
    let mut remaining = MAX_COMPARISONS;
    let mut trace = Vec::<Vec<usize>>::new();
    for distance in 0..=(n + m).min(MAX_DISTANCE) {
        let prev = trace.last().map(Vec::as_slice).unwrap_or_default();
        let mut row = Vec::with_capacity(distance + 1);
        for i in 0..=distance {
            let (mut x, _) = step(prev, i);
            let mut y = x + distance - 2 * i;
            while x < n && y < m {
                if remaining == 0 {
                    return Vec::new();
                }
                remaining -= 1;
                if before.line(start + x) != after.line(start + y) {
                    break;
                }
                x += 1;
                y += 1;
            }
            row.push(x);
            if x == n && y == m {
                let mut runs = Vec::new();
                let mut index = i;
                for previous in trace.iter().rev() {
                    let (from, parent) = step(previous, index);
                    if x > from {
                        runs.push((start + from, start + y - (x - from), x - from));
                    }
                    let old = previous[parent];
                    y -= x - from + usize::from(parent == index);
                    x = old;
                    index = parent;
                }
                runs.reverse();
                return runs;
            }
        }
        trace.push(row);
    }
    Vec::new()
}

/// Compute a bounded Myers diff. Very large edit sets share one enclosing range.
pub fn line_changes(before: &str, after: &str) -> Vec<LineChange> {
    if before == after {
        return Vec::new();
    }
    let old = Lines::new(before);
    let new = Lines::new(after);
    let mut start = 0;
    let (mut n, mut m) = (old.len(), new.len());
    while start < n.min(m) && old.line(start) == new.line(start) {
        start += 1;
    }
    while n > start && m > start && old.line(n - 1) == new.line(m - 1) {
        n -= 1;
        m -= 1;
    }
    let mut runs = if n > start && m > start {
        equal_runs(&old, &new, start, n - start, m - start)
    } else {
        Vec::new()
    };
    runs.push((n, m, 0));
    let mut changes = Vec::with_capacity(runs.len());
    let (mut x, mut y) = (start, start);
    for (a, b, count) in runs {
        changes.push(LineChange {
            before: old.offsets[x]..old.offsets[a],
            after: new.offsets[y]..new.offsets[b],
        });
        x = a + count;
        y = b + count;
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_line_marks_use_byte_boundaries_and_keep_unmodified_lines_separate() {
        let before = "same\r\n猫\r\nspace\r\nold\r\nlast";
        let after = "🙂\r\nsame\r\nspace\r\nother\r\nlast";
        let changes = line_changes(before, after);
        let parts: Vec<_> = changes
            .iter()
            .map(|c| (&before[c.before.clone()], &after[c.after.clone()]))
            .collect();
        assert_eq!(parts, [("", "🙂\r\n"), ("猫\r\n", ""), ("old\r\n", "other\r\n")]);
        assert_eq!(line_changes("a\n", "a"), [LineChange { before: 0..2, after: 0..1 }]);
        assert!(line_changes("", "").is_empty());
    }

    #[test]
    fn m0_sparse_edits_across_long_files_use_independent_markers_and_large_rewrites_stay_bounded() {
        let middle = "unchanged\n".repeat(20_000);
        let a = format!("first\n{middle}last\n");
        let b = format!("new\n{middle}end\n");
        assert_eq!(line_changes(&a, &b).len(), 2);
        let old = format!("head\n{}tail\n", "a\n".repeat(600));
        let new = format!("head\n{}tail\n", "b\n".repeat(600));
        assert_eq!(
            line_changes(&old, &new),
            [LineChange {
                before: 5..1205,
                after: 5..1205
            }]
        );
    }

    #[test]
    fn m0_line_changes_reconstruct_every_short_result_with_a_minimal_edit_count() {
        let lines: Vec<String> = (1..64_u32)
            .map(|v| (0..v.ilog2()).map(|bit| if v & (1 << bit) == 0 { "a\n" } else { "b\n" }).collect())
            .collect();
        for a in &lines {
            for b in &lines {
                let mut costs: Vec<_> = (0..=b.len() / 2).collect();
                for (i, left) in a.lines().enumerate() {
                    let mut diagonal = i;
                    costs[0] = i + 1;
                    for (j, right) in b.lines().enumerate() {
                        let next = if left == right { diagonal } else { 1 + costs[j].min(costs[j + 1]) };
                        diagonal = std::mem::replace(&mut costs[j + 1], next);
                    }
                }
                let mut text = a.clone();
                let mut edits = 0;
                for hunk in line_changes(a, b).into_iter().rev() {
                    assert!(!hunk.before.is_empty() || !hunk.after.is_empty());
                    edits += (hunk.before.len() + hunk.after.len()) / 2;
                    text.replace_range(hunk.before, &b[hunk.after]);
                }
                assert_eq!(text, *b);
                assert_eq!(edits, *costs.last().unwrap());
            }
        }
    }
}
