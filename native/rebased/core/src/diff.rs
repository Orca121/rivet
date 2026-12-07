//! Line-based text diff for the plain-text diff surface.

/// One line of a diff result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    /// Present in both inputs.
    Context(String),
    /// Added in the new input.
    Added(String),
    /// Removed from the old input.
    Removed(String),
}

/// Diff two texts line by line.
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    diff_slices(&a, &b)
}

/// Diff two line slices. Shared with the three-way merge.
pub(crate) fn diff_slices(a: &[&str], b: &[&str]) -> Vec<DiffLine> {
    let mut out = Vec::new();

    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }

    for line in &a[..pre] {
        out.push(DiffLine::Context((*line).to_string()));
    }
    out.extend(lcs_diff(&a[pre..a.len() - suf], &b[pre..b.len() - suf]));
    for line in &a[a.len() - suf..] {
        out.push(DiffLine::Context((*line).to_string()));
    }
    out
}

/// Cells above this count fall back to one replace block. This keeps a
/// pathological input from allocating a huge DP table.
const MAX_CELLS: usize = 4_000_000;

fn lcs_diff(a: &[&str], b: &[&str]) -> Vec<DiffLine> {
    let n = a.len();
    let m = b.len();
    if (n + 1).saturating_mul(m + 1) > MAX_CELLS {
        let mut out = Vec::new();
        for x in a {
            out.push(DiffLine::Removed((*x).to_string()));
        }
        for x in b {
            out.push(DiffLine::Added((*x).to_string()));
        }
        return out;
    }
    let mut dp = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * (m + 1) + j] = if a[i] == b[j] {
                dp[(i + 1) * (m + 1) + j + 1] + 1
            } else {
                dp[(i + 1) * (m + 1) + j].max(dp[i * (m + 1) + j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine::Context(a[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * (m + 1) + j] >= dp[i * (m + 1) + j + 1] {
            out.push(DiffLine::Removed(a[i].to_string()));
            i += 1;
        } else {
            out.push(DiffLine::Added(b[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine::Removed(a[i].to_string()));
        i += 1;
    }
    while j < m {
        out.push(DiffLine::Added(b[j].to_string()));
        j += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added(v: &[DiffLine]) -> usize {
        v.iter().filter(|x| matches!(x, DiffLine::Added(_))).count()
    }
    fn removed(v: &[DiffLine]) -> usize {
        v.iter().filter(|x| matches!(x, DiffLine::Removed(_))).count()
    }

    #[test]
    fn identical_is_all_context() {
        let v = diff_lines("a\nb\nc", "a\nb\nc");
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|x| matches!(x, DiffLine::Context(_))));
    }

    #[test]
    fn pure_insert() {
        let v = diff_lines("a\nc", "a\nb\nc");
        assert_eq!(added(&v), 1);
        assert_eq!(removed(&v), 0);
    }

    #[test]
    fn pure_delete() {
        let v = diff_lines("a\nb\nc", "a\nc");
        assert_eq!(removed(&v), 1);
        assert_eq!(added(&v), 0);
    }

    #[test]
    fn middle_change() {
        let v = diff_lines("a\nb\nc", "a\nB\nc");
        assert_eq!(removed(&v), 1);
        assert_eq!(added(&v), 1);
    }

    #[test]
    fn empty_inputs() {
        assert!(diff_lines("", "").is_empty());
        assert_eq!(added(&diff_lines("", "x")), 1);
        assert_eq!(removed(&diff_lines("x", "")), 1);
    }
}

/// One hunk of a unified diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    /// File path from the `diff --git` line, when the text has one.
    pub path: Option<String>,
    /// The `@@` header line.
    pub header: String,
    /// First old line number.
    pub old_start: usize,
    /// Old line count from the header.
    pub old_lines: usize,
    /// First new line number.
    pub new_start: usize,
    /// New line count from the header.
    pub new_lines: usize,
    /// Content lines of this hunk only.
    pub lines: Vec<DiffLine>,
}

/// One page of hunks of a unified diff.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffPage {
    /// Number of hunks in the whole text.
    pub total_hunks: usize,
    /// Index of the first hunk in this page.
    pub first_hunk: usize,
    /// The requested hunks.
    pub hunks: Vec<DiffHunk>,
}

impl DiffPage {
    /// True when the page holds at least one hunk.
    pub fn is_empty(&self) -> bool {
        self.hunks.is_empty()
    }

    /// Sum of the contex, added and removed lines of the page.
    pub fn line_count(&self) -> usize {
        self.hunks.iter().map(|hunk| hunk.lines.len()).sum()
    }
}

/// Parse one page of hunks from a unified diff.
///
/// The function reads the text once. It builds content lines only for the
/// requested hunks, so memory stays at one page plus the input text. A caller
/// that keeps the text on disk can pass a large diff.
pub fn paged_hunks(text: &str, first_hunk: usize, max_hunks: usize) -> DiffPage {
    let mut page = DiffPage {
        first_hunk,
        ..DiffPage::default()
    };
    let mut path: Option<String> = None;
    let mut current: Option<DiffHunk> = None;
    let mut want_current = false;

    let mut flush = |hunk: &mut Option<DiffHunk>, page: &mut DiffPage, want: bool| {
        if let Some(hunk) = hunk.take() {
            if want {
                page.hunks.push(hunk);
            }
        }
    };

    for raw in text.lines() {
        if let Some(rest) = raw.strip_prefix("diff --git ") {
            flush(&mut current, &mut page, want_current);
            path = rest.split(" b/").nth(1).map(str::to_string);
            continue;
        }
        if raw.starts_with("@@ ") {
            flush(&mut current, &mut page, want_current);
            let Some((old_start, old_lines, new_start, new_lines)) = parse_hunk_range(raw) else {
                continue;
            };
            let index = page.total_hunks;
            page.total_hunks += 1;
            want_current = index >= first_hunk && index < first_hunk.saturating_add(max_hunks);
            current = Some(DiffHunk {
                path: path.clone(),
                header: raw.to_string(),
                old_start,
                old_lines,
                new_start,
                new_lines,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = current.as_mut() else {
            continue;
        };
        if !want_current {
            continue;
        }
        match raw.chars().next() {
            Some('+') => hunk.lines.push(DiffLine::Added(raw[1..].to_string())),
            Some('-') => hunk.lines.push(DiffLine::Removed(raw[1..].to_string())),
            Some(' ') => hunk.lines.push(DiffLine::Context(raw[1..].to_string())),
            _ => {}
        }
    }
    flush(&mut current, &mut page, want_current);
    page
}

/// Parse `@@ -a,b +c,d @@` into the four numbers.
fn parse_hunk_range(header: &str) -> Option<(usize, usize, usize, usize)> {
    let body = header.strip_prefix("@@ ")?;
    let body = body.split(" @@").next()?;
    let mut parts = body.split(' ');
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let (old_start, old_lines) = split_range(old)?;
    let (new_start, new_lines) = split_range(new)?;
    Some((old_start, old_lines, new_start, new_lines))
}

fn split_range(text: &str) -> Option<(usize, usize)> {
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

#[cfg(test)]
mod diff_page_tests {
    use super::*;

    #[test]
    fn paged_hunks_split_a_multi_file_diff() {
        let text = "diff --git a/one.txt b/one.txt\nindex 1..2 100644\n--- a/one.txt\n+++ b/one.txt\n@@ -1,2 +1,2 @@\n same\n-old\n+new\n@@ -10,1 +10,2 @@\n ten\n+eleven\ndiff --git a/two.txt b/two.txt\n--- a/two.txt\n+++ b/two.txt\n@@ -1 +1 @@\n-a\n+b\n";
        let page = paged_hunks(text, 0, 10);
        assert_eq!(page.total_hunks, 3);
        assert_eq!(page.hunks.len(), 3);
        assert_eq!(page.hunks[0].path.as_deref(), Some("one.txt"));
        assert_eq!(page.hunks[2].path.as_deref(), Some("two.txt"));
        assert_eq!(page.hunks[0].old_start, 1);
        assert_eq!(page.hunks[0].old_lines, 2);
        assert_eq!(page.hunks[1].new_start, 10);
        assert_eq!(page.hunks[2].old_lines, 1);
    }

    #[test]
    fn paged_hunks_return_only_the_requested_page() {
        let mut text = String::from("diff --git a/big.txt b/big.txt\n");
        for index in 0..50 {
            text.push_str(&format!("@@ -{index},1 +{index},1 @@\n-old {index}\n+new {index}\n"));
        }
        let page = paged_hunks(&text, 10, 3);
        assert_eq!(page.total_hunks, 50);
        assert_eq!(page.first_hunk, 10);
        assert_eq!(page.hunks.len(), 3);
        assert_eq!(page.line_count(), 6);
        assert_eq!(page.hunks[0].old_start, 10);
        assert_eq!(page.hunks[2].old_start, 12);
        assert!(matches!(&page.hunks[0].lines[0], DiffLine::Removed(line) if line == "old 10"));
        assert!(matches!(&page.hunks[0].lines[1], DiffLine::Added(line) if line == "new 10"));
    }

    #[test]
    fn a_page_past_the_end_is_empty() {
        let text = "diff --git a/a b/a\n@@ -1 +1 @@\n-a\n+b\n";
        let page = paged_hunks(text, 5, 10);
        assert_eq!(page.total_hunks, 1);
        assert!(page.is_empty());
        assert_eq!(page.line_count(), 0);
    }

    #[test]
    fn a_page_of_zero_hunks_keeps_the_total() {
        let text = "diff --git a/a b/a\n@@ -1 +1 @@\n-a\n+b\n@@ -5 +5 @@\n-c\n+d\n";
        let page = paged_hunks(text, 0, 0);
        assert_eq!(page.total_hunks, 2);
        assert!(page.is_empty());
    }
}
