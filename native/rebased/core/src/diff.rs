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

/// One page of rendered diff rows.
///
/// A row is a hunk header or one content line. The page holds only the
/// requested rows, so a diff with one huge hunk still stays bounded.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RowPage {
    /// Number of rendered rows in the whole text.
    pub total_rows: usize,
    /// Index of the first row in this page.
    pub first_row: usize,
    /// The requested rows.
    pub lines: Vec<DiffLine>,
    /// Old and new file coordinates for each row. Hunk headers have neither.
    pub coordinates: Vec<(Option<usize>, Option<usize>)>,
    /// File labels keyed by the local row of each hunk header.
    pub files: std::collections::BTreeMap<usize, String>,
    paths: std::collections::BTreeMap<usize, Option<std::path::PathBuf>>,
}

impl RowPage {
    /// Return the work tree path, including on a page that starts inside a hunk.
    pub fn file_at(&self, row: usize) -> Option<&std::path::Path> {
        if row >= self.lines.len() {
            return None;
        }
        self.paths.range(..=row).next_back()?.1.as_deref()
    }

    /// True when the page holds no row.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Number of rows in this page.
    pub fn len(&self) -> usize {
        self.lines.len()
    }
}

fn diff_path(raw: &str) -> Option<std::path::PathBuf> {
    let name = raw.split('\t').next()?;
    if name == "/dev/null" {
        return None;
    }
    let decoded;
    let text = if let Some(quoted) = name.strip_prefix('"') {
        let mut bytes = quoted.strip_suffix('"')?.bytes();
        let mut out = Vec::new();
        while let Some(b) = bytes.next() {
            if b != b'\\' {
                out.push(b);
                continue;
            }
            out.push(match bytes.next()? {
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'a' => 7,
                b'b' => 8,
                b'f' => 12,
                b'v' => 11,
                b'\\' => b'\\',
                b'"' => b'"',
                a @ b'0'..=b'3' => {
                    let b = bytes.next()?.checked_sub(b'0')?;
                    let c = bytes.next()?.checked_sub(b'0')?;
                    if b > 7 || c > 7 {
                        return None;
                    }
                    ((a - b'0') << 6) | (b << 3) | c
                }
                _ => return None,
            });
        }
        decoded = String::from_utf8(out).ok()?;
        decoded.as_str()
    } else {
        name
    };
    let path = text.strip_prefix("a/").or_else(|| text.strip_prefix("b/")).unwrap_or(text);
    let path = std::path::Path::new(path);
    (!path.as_os_str().is_empty() && path.components().all(|p| matches!(p, std::path::Component::Normal(_)))).then(|| path.to_owned())
}

/// Parse one page of rendered rows from a unified diff.
///
/// Row zero of a hunk is the `@@` header. The remaining rows are the content
/// lines. The function reads the text once and builds only the requested
/// rows, so memory stays at one page.
pub fn paged_rows(text: &str, first_row: usize, max_rows: usize) -> RowPage {
    let mut page = RowPage {
        first_row,
        ..RowPage::default()
    };
    let end = first_row.saturating_add(max_rows);
    let mut row = 0usize;
    let mut in_hunk = false;
    let (mut old, mut new) = (1usize, 1usize);
    let mut file = None;
    let mut path = None;
    let mut new_file = true;

    for raw in text.lines() {
        if let Some(label) = raw.strip_prefix("diff --git ") {
            in_hunk = false;
            file = Some(label);
            path = None;
            new_file = true;
            continue;
        }
        if !in_hunk {
            if let Some(old_file) = raw.strip_prefix("--- ") {
                path = diff_path(old_file);
            }
            if let Some(new_name) = raw.strip_prefix("+++ ") {
                if new_name != "/dev/null" {
                    path = diff_path(new_name);
                }
            }
        }
        if raw.starts_with("@@ ") {
            in_hunk = true;
            if let Some((a, _, b, _)) = parse_hunk_range(raw) {
                (old, new) = (a, b);
            }
            if row >= first_row && row < end {
                if new_file {
                    page.paths.insert(page.len(), path.take());
                    new_file = false;
                }
                if let Some(label) = file {
                    page.files.insert(page.lines.len(), label.to_owned());
                }
                page.coordinates.push((None, None));
                page.lines.push(DiffLine::Context(raw.to_string()));
            }
            row += 1;
            continue;
        }
        if !in_hunk {
            continue;
        }
        let (left, right, make): (_, _, fn(String) -> DiffLine) = match raw.as_bytes().first() {
            Some(b'+') => (false, true, DiffLine::Added),
            Some(b'-') => (true, false, DiffLine::Removed),
            Some(b' ') => (true, true, DiffLine::Context),
            _ => continue,
        };
        if row >= first_row && row < end {
            if new_file {
                page.paths.insert(page.len(), path.take());
                new_file = false;
            }
            page.coordinates.push((left.then_some(old), right.then_some(new)));
            page.lines.push(make(raw[1..].to_string()));
        }
        old = old.saturating_add(usize::from(left));
        new = new.saturating_add(usize::from(right));
        row += 1;
    }
    page.total_rows = row;
    page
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

    let flush = |hunk: &mut Option<DiffHunk>, page: &mut DiffPage, want: bool| {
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

    #[test]
    fn paged_rows_bound_a_single_huge_hunk() {
        let mut text = String::from("diff --git a/huge b/huge\n@@ -1,3 +1,30000 @@\n");
        for index in 0..30000 {
            text.push_str(&format!("+line {index}\n"));
        }
        let page = paged_rows(&text, 100, 10);
        assert_eq!(page.total_rows, 30001);
        assert_eq!(page.lines.len(), 10);
        assert_eq!(page.first_row, 100);
        assert!(matches!(&page.lines[0], DiffLine::Added(line) if line == "line 99"));
    }

    #[test]
    fn m3_diff_coordinates_follow_hunks_files_and_page_boundaries() {
        let text =
            "diff --git a/a b/a\n@@ -80,2 +95,2 @@\n line\n-old\n+new\n@@ -160 +175 @@\n-xx\n+yy\ndiff --git a/b b/b\n@@ -0,0 +1 @@\n+z\n";
        let all = paged_rows(text, 0, 20);
        assert_eq!(
            all.coordinates,
            [
                (None, None),
                (Some(80), Some(95)),
                (Some(81), None),
                (None, Some(96)),
                (None, None),
                (Some(160), None),
                (None, Some(175)),
                (None, None),
                (None, Some(1))
            ]
        );
        for start in 0..all.len() {
            let page = paged_rows(text, start, 3);
            assert_eq!(page.coordinates, all.coordinates[start..start + page.len()]);
            assert_eq!(page.lines, all.lines[start..start + page.len()]);
        }
        assert_eq!(paged_rows(text, 6, 3).files[&1], "a/b b/b");
    }

    #[test]
    fn m5_diff_paths_follow_renames_deletions_unicode_and_partial_hunks() {
        let text = concat!(
            "diff --git a/old b/new name.py\n--- a/old\n+++ b/new name.py\t\n@@ -1 +1 @@\n-a\n+b\n",
            "diff --git a/out.rs b/out.rs\n--- a/out.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n--- a/also.txt\n",
            "diff --git a/u b/u\n--- /dev/null\n+++ \"b/\\344\\270\\255.rs\"\n@@ -0,0 +1 @@\n+++ b/foo\n",
        );
        let all = paged_rows(text, 0, 20);
        for (row, name) in ["new name.py", "new name.py", "new name.py", "out.rs", "out.rs", "中.rs", "中.rs"]
            .iter()
            .enumerate()
        {
            let expected = Some(std::path::Path::new(name));
            assert_eq!(all.file_at(row), expected);
            assert_eq!(paged_rows(text, row, 1).file_at(0), expected);
        }
        assert_eq!(all.file_at(7), None);
        assert_eq!(diff_path("b/../other"), None);
        assert_eq!(diff_path("\"b/\\555bad\""), None);
    }

    #[test]
    fn paged_rows_count_headers_and_context() {
        let text = "diff --git a/a b/a\n@@ -1 +1 @@\n-a\n+b\n@@ -9 +9 @@\n-c\n+d\n";
        let all = paged_rows(text, 0, 100);
        assert_eq!(all.total_rows, 6);
        assert_eq!(all.lines.len(), 6);
        assert!(matches!(&all.lines[0], DiffLine::Context(line) if line.starts_with("@@")));
        let tail = paged_rows(text, 4, 10);
        assert_eq!(tail.lines.len(), 2);
        assert_eq!(tail.total_rows, 6);
        let past = paged_rows(text, 6, 10);
        assert!(past.is_empty());
        assert_eq!(past.total_rows, 6);
    }
}
