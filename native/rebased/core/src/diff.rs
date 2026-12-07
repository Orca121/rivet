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
