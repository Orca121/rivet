//! Match the original text and keep byte offsets in the Diff page.
use super::*;
use regex::RegexBuilder;

const LIMIT: usize = 10_000;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Options {
    pub case: bool,
    pub words: bool,
    pub regex: bool,
    pub within: bool,
    pub all: bool,
}

#[derive(Default)]
pub(super) struct Matches {
    pub hits: Vec<Selection>,
    pub truncated: bool,
}

impl Matches {
    pub(super) fn search(
        page: &RowPage,
        unified: bool,
        side: usize,
        text: &str,
        options: Options,
        selected: Option<Selection>,
    ) -> Result<Self, regex::Error> {
        let mut result = Self::default();
        if text.is_empty() {
            return Ok(result);
        }
        let mut pattern = if options.regex { text.to_owned() } else { regex::escape(text) };
        if options.words {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        let matcher = RegexBuilder::new(&pattern)
            .case_insensitive(!options.case)
            .multi_line(true)
            .size_limit(2 << 20)
            .build()?;
        let scope = selected.filter(|_| options.within).map(Selection::endpoints);
        let mut scan = |chunk: &str, starts: &[(usize, usize)]| {
            let point = |at| {
                let (start, source) = starts[starts.partition_point(|&(offset, _)| offset <= at) - 1];
                Position { source, byte: at - start }
            };
            for m in matcher.find_iter(chunk).filter(|m| !m.is_empty()) {
                let anchor = point(m.start());
                let head = point(m.end());
                if scope.is_some_and(|(lo, hi)| anchor < lo || head > hi) {
                    continue;
                }
                if !options.all && result.hits.len() == LIMIT {
                    result.truncated = true;
                    return false;
                }
                result.hits.push(Selection { side, anchor, head });
            }
            true
        };
        let multiline = options.regex || text.contains('\n');
        let mut chunk = String::new();
        let mut starts = Vec::new();
        for i in 0..=page.len() {
            if i == page.len() || page.coordinates[i] == (None, None) {
                if !starts.is_empty() && !scan(&chunk, &starts) {
                    break;
                }
                starts.clear();
                chunk.clear();
                continue;
            }
            if !selection::belongs(page, unified, side, i) {
                continue;
            }
            let raw = layout::text(&page.lines[i]);
            if multiline {
                if !starts.is_empty() {
                    chunk.push('\n');
                }
                starts.push((chunk.len(), i));
                chunk.push_str(raw);
            } else if !scan(raw, &[(0, i)]) {
                break;
            }
        }
        Ok(result)
    }

    pub(super) fn initial(&self, start: Position) -> Option<usize> {
        let index = self.hits.partition_point(|hit| hit.head <= start);
        (!self.hits.is_empty()).then_some(if index == self.hits.len() { 0 } else { index })
    }

    pub(super) fn step(&self, start: Position, forward: bool) -> Option<usize> {
        let n = self.hits.len();
        if n == 0 {
            None
        } else if forward {
            Some(self.hits.partition_point(|hit| hit.anchor <= start) % n)
        } else {
            Some((self.hits.partition_point(|hit| hit.anchor < start) + n - 1) % n)
        }
    }

    pub(super) fn ranges(&self, row: &layout::Line, side: usize, map: &selection::DisplayMap) -> Vec<std::ops::Range<usize>> {
        let from = Position {
            source: row.source,
            byte: row.slice.start,
        };
        let to = Position {
            source: row.source,
            byte: row.slice.end,
        };
        let first = self.hits.partition_point(|hit| hit.head <= from);
        self.hits[first..]
            .iter()
            .take_while(|hit| hit.anchor < to)
            .filter_map(|hit| hit.range(side, row).map(|r| map.display_range(r)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "@@ -1,4 +1,4 @@\n 首项\n-old item\n+New\tITEM\n item items item_2\n 末项🙂\n";

    #[test]
    fn m0_find_reads_the_requested_revision_and_uses_original_utf8_offsets() {
        let page = paged_rows(PATCH, 0, 100);
        let search = |side, unified, text: &str, options| Matches::search(&page, unified, side, text, options, None).unwrap();
        let plain = Options::default();
        assert_eq!(search(0, false, "new", plain).hits.len(), 0);
        assert_eq!(search(1, false, "old", plain).hits.len(), 0);
        assert_eq!(search(0, true, "item", plain).hits.len(), 5);
        assert_eq!(search(1, false, "item", Options { case: true, ..plain }).hits.len(), 3);
        assert_eq!(search(1, false, "item", Options { words: true, ..plain }).hits.len(), 2);
        let emoji = search(1, false, "🙂", plain).hits[0];
        assert_eq!((emoji.anchor.byte, emoji.head.byte), (6, 10));
        assert_eq!(search(1, false, ".*", plain).hits.len(), 0);
    }

    #[test]
    fn m0_find_honors_hunk_boundaries_and_multiline_expressions() {
        let data = super::super::super::tests::sample(PATCH, DiffOptions::default(), false);
        let opts = Options {
            regex: true,
            ..Default::default()
        };
        let search = |pattern| Matches::search(&data.page, false, 1, pattern, opts, None);
        let hit = search(r"^New\s+item\nitem\b").unwrap().hits[0];
        assert_eq!(hit.copy(&data), "New\tITEM\nitem");
        assert!(search("[").is_err());
        assert!(search("^").unwrap().hits.is_empty());
        let page = paged_rows("@@ -1 +1 @@\n hello\n@@ -9 +9 @@\n world\n", 0, 100);
        let gaps = Matches::search(&page, true, 0, r"hello\nworld", opts, None).unwrap();
        assert!(gaps.hits.is_empty());
        let two_files = paged_rows(
            "diff --git a/a b/a\n@@ -1 +1 @@\n hello\ndiff --git a/b b/b\n@@ -1 +1 @@\n world\n",
            0,
            100,
        );
        assert!(Matches::search(&two_files, false, 1, r"hello\nworld", opts, None)
            .unwrap()
            .hits
            .is_empty());
    }

    #[test]
    fn m0_find_wraps_in_both_directions_and_keeps_a_reverse_selection_scope() {
        let page = paged_rows(PATCH, 0, 100);
        let all = Matches::search(&page, false, 1, "item", Options::default(), None).unwrap();
        let first = all.hits[0];
        let last = all.hits[3];
        assert_eq!(all.initial(first.anchor), Some(0));
        assert_eq!(all.initial(first.head), Some(1));
        assert_eq!(all.initial(last.head), Some(0));
        assert_eq!(all.step(first.anchor, false), Some(3));
        assert_eq!(all.step(last.anchor, true), Some(0));
        assert_eq!(all.step(last.anchor, false), Some(2));
        let backwards = Selection {
            side: 1,
            anchor: last.anchor,
            head: first.head,
        };
        let opts = Options {
            within: true,
            ..Default::default()
        };
        let some = Matches::search(&page, false, 1, "item", opts, Some(backwards)).unwrap();
        assert_eq!(some.hits, all.hits[1..3]);
    }

    #[test]
    fn m0_find_limits_results_for_a_repeated_character() {
        let page = paged_rows(&format!("@@ -1 +1 @@\n {}\n", "x".repeat(LIMIT + 1)), 0, 5);
        let hits = Matches::search(&page, false, 0, "x", Options::default(), None).unwrap();
        assert!(hits.truncated);
        assert_eq!(hits.hits.len(), LIMIT);
        let expanded = Matches::search(
            &page,
            false,
            0,
            "x",
            Options {
                all: true,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(!expanded.truncated);
        assert_eq!(expanded.hits.len(), LIMIT + 1);
    }
}
