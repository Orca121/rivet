//! A Git Log selection in global row coordinates. Ranges are disjoint and sorted.
use std::ops::Range;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Rows {
    spans: Vec<Range<usize>>,
}

impl Rows {
    pub fn all(total: usize) -> Self {
        if total == 0 {
            return Self::default();
        }
        let mut selected = Self::default();
        selected.spans.push(0..total);
        selected
    }

    pub fn single(index: usize) -> Self {
        let mut result = Self::default();
        result.spans.push(index..index + 1);
        result
    }

    pub fn len(&self) -> usize {
        self.spans.iter().map(Range::len).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
    pub fn clear(&mut self) {
        self.spans.clear();
    }
    pub fn first(&self) -> Option<usize> {
        self.spans.first().map(|r| r.start)
    }
    pub fn last(&self) -> Option<usize> {
        self.spans.last().map(|r| r.end - 1)
    }
    pub fn contains(&self, row: usize) -> bool {
        let index = self.spans.partition_point(|r| r.end <= row);
        self.spans.get(index).is_some_and(|r| r.start <= row)
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.spans.iter().cloned().flatten()
    }
    pub fn in_page(&self, start: usize, count: usize) -> impl Iterator<Item = usize> + '_ {
        let end = start.saturating_add(count);
        self.spans
            .iter()
            .filter(move |r| r.end > start && r.start < end)
            .flat_map(move |r| r.start.max(start)..r.end.min(end))
    }

    pub fn shifted(&self, delta: isize, total: usize) -> Self {
        let spans = self
            .spans
            .iter()
            .filter_map(|range| {
                let start = range.start.saturating_add_signed(delta).min(total);
                let end = range.end.saturating_add_signed(delta).min(total);
                (start < end).then_some(start..end)
            })
            .collect();
        Self { spans }
    }

    fn add(&mut self, mut span: Range<usize>) {
        let begin = self.spans.partition_point(|r| r.end < span.start);
        let end = self.spans.partition_point(|r| r.start <= span.end);
        if begin < end {
            span.start = span.start.min(self.spans[begin].start);
            span.end = span.end.max(self.spans[end - 1].end);
        }
        self.spans.splice(begin..end, std::iter::once(span));
    }

    pub fn select(&self, anchor: usize, target: usize, range: bool, toggle: bool) -> Self {
        let mut rows = if toggle { self.clone() } else { Self::default() };
        if range {
            rows.add(anchor.min(target)..anchor.max(target) + 1);
        } else if rows.contains(target) {
            let i = rows.spans.partition_point(|r| r.end <= target);
            let span = rows.spans.remove(i);
            if target + 1 < span.end {
                rows.spans.insert(i, target + 1..span.end);
            }
            if span.start < target {
                rows.spans.insert(i, span.start..target);
            }
        } else {
            rows.add(target..target + 1);
        }
        rows
    }
}

impl FromIterator<usize> for Rows {
    fn from_iter<T: IntoIterator<Item = usize>>(items: T) -> Self {
        let mut rows = Self::default();
        for index in items {
            rows.add(index..index + 1);
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m2_all_and_reverse_ranges_use_constant_space() {
        let all = Rows::all(1_000_000);
        assert_eq!(all.len(), 1_000_000);
        assert_eq!(all.spans.len(), 1);
        let middle = all.select(0, 598_333, false, true);
        assert_eq!(middle.spans.len(), 2);
        assert_eq!(middle.in_page(598_332, 3).collect::<Vec<_>>(), [598_332, 598_334]);
        assert_eq!(middle.select(598_334, 598_332, true, true), all);
        let reverse = Rows::default().select(999_999, 0, true, false);
        assert_eq!(reverse, all);
        assert_eq!(reverse.shifted(100, 1_000_100).first(), Some(100));
        assert!(reverse.shifted(-1_000_000, 0).is_empty());
    }
    #[test]
    fn m2_arbitrary_range_edits_match_an_explicit_selection() {
        let mut rows = Rows::default();
        let mut expected = std::collections::BTreeSet::new();
        for i in 0..220 {
            let anchor = (i * 17) % 93;
            let target = (i * 7) % 93;
            let extend = i % 7 == 1;
            let toggle = i % 19 != 0;
            rows = rows.select(anchor, target, extend, toggle);
            if !toggle {
                expected.clear();
            }
            if extend {
                expected.extend(anchor.min(target)..=anchor.max(target));
            } else if !expected.remove(&target) {
                expected.insert(target);
            }
            assert_eq!(rows.iter().collect::<Vec<_>>(), expected.iter().copied().collect::<Vec<_>>());
            assert_eq!(rows.len(), expected.len());
            assert!(rows.spans.windows(2).all(|pair| pair[0].end < pair[1].start));
        }
    }
}
