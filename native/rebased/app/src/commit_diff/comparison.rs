//! Compare the text for display. Git still supplies the original working and staged bytes.
use super::{layout, DiffHighlight, DiffIgnore, RowPage};
use std::ops::Range;

pub(super) struct Pair {
    pub sources: [Option<usize>; 2],
    pub visible: bool,
}

pub(super) fn pairs<'a>(page: &'a RowPage, rows: &'a [Vec<usize>; 2], ignore: DiffIgnore) -> impl Iterator<Item = Pair> + 'a {
    let mut pending = rows.each_ref().map(|lines| lines.iter().copied().peekable());
    std::iter::from_fn(move || {
        let mut sources = pending.each_mut().map(|next| next.peek().copied());
        if sources == [None, None] {
            return None;
        }
        let texts = sources.map(|source| source.map(|i| layout::text(&page.lines[i])));
        let blank = texts.map(|line| line.is_some_and(|s| s.trim().is_empty()));
        let visible = if ignore == DiffIgnore::EmptyLines && blank[0] != blank[1] {
            sources[usize::from(blank[0])] = None;
            false
        } else {
            ignore == DiffIgnore::None || !texts[0].zip(texts[1]).is_some_and(|(a, b)| equivalent(a, b, ignore))
        };
        for (source, next) in sources.into_iter().zip(&mut pending) {
            if source.is_some() {
                next.next();
            }
        }
        Some(Pair { sources, visible })
    })
}

fn equivalent(a: &str, b: &str, ignore: DiffIgnore) -> bool {
    match ignore {
        DiffIgnore::None => a == b,
        DiffIgnore::Trim => a.trim() == b.trim(),
        DiffIgnore::Whitespaces | DiffIgnore::EmptyLines => {
            let visible = |c: &char| !c.is_whitespace();
            a.chars().filter(visible).eq(b.chars().filter(visible))
        }
    }
}

fn tokens(text: &str, mode: DiffHighlight, ignore: DiffIgnore) -> Vec<Range<usize>> {
    let mut tokens: Vec<Range<usize>> = Vec::new();
    let mut previous_word = false;
    let from = if ignore == DiffIgnore::Trim {
        text.len() - text.trim_start().len()
    } else {
        0
    };
    let to = if ignore == DiffIgnore::Trim {
        text.trim_end().len().max(from)
    } else {
        text.len()
    };
    for (at, c) in text[from..to].char_indices() {
        let start = from + at;
        let end = start + c.len_utf8();
        if matches!(ignore, DiffIgnore::Whitespaces | DiffIgnore::EmptyLines) && c.is_whitespace() {
            previous_word = false;
            continue;
        }
        let word = mode != DiffHighlight::Characters && (c.is_alphanumeric() || c == '_' || matches!(c, '\u{0300}'..='\u{036f}'));
        if previous_word && word {
            tokens.last_mut().unwrap().end = end;
        } else {
            tokens.push(start..end);
        }
        previous_word = word;
    }
    tokens
}

fn changed_ranges(tokens: &[Range<usize>], matching: &[usize]) -> Vec<Range<usize>> {
    let mut start = 0;
    let mut changed = Vec::new();
    for end in matching.iter().copied().chain(std::iter::once(tokens.len())) {
        if end > start {
            changed.push(tokens[start].start..tokens[end - 1].end);
        }
        start = end + 1;
    }
    changed
}

pub(super) fn emphasis(a: &str, b: &str, mode: DiffHighlight, ignore: DiffIgnore) -> [Vec<Range<usize>>; 2] {
    if matches!(mode, DiffHighlight::Lines | DiffHighlight::Off) || equivalent(a, b, ignore) {
        return Default::default();
    }
    if a.len().max(b.len()) > 32_768 {
        return [a, b].map(|line| std::iter::once(0..line.len()).filter(|r| !r.is_empty()).collect());
    }
    let left = tokens(a, mode, ignore);
    let right = tokens(b, mode, ignore);
    let equal = |x: &Range<usize>, y: &Range<usize>| a[x.clone()] == b[y.clone()];
    let common = left.iter().zip(&right).take_while(|(x, y)| equal(x, y)).count();
    let suffix = left[common..]
        .iter()
        .rev()
        .zip(right[common..].iter().rev())
        .take_while(|(x, y)| equal(x, y))
        .count();
    let left = &left[common..left.len() - suffix];
    let right = &right[common..right.len() - suffix];
    let mut matching = [Vec::new(), Vec::new()];
    let cols = right.len() + 1;
    if !left.is_empty() && !right.is_empty() && (left.len() + 1).saturating_mul(cols) <= 16_384 {
        let mut lengths = vec![0u16; (left.len() + 1) * cols];
        for i in (0..left.len()).rev() {
            for j in (0..right.len()).rev() {
                let pos = i * cols + j;
                lengths[pos] = if equal(&left[i], &right[j]) {
                    1 + lengths[pos + cols + 1]
                } else {
                    lengths[pos + cols].max(lengths[pos + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            let pos = i * cols + j;
            if equal(&left[i], &right[j]) {
                matching[0].push(i);
                matching[1].push(j);
                i += 1;
                j += 1;
            } else if lengths[pos + cols] >= lengths[pos + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    [changed_ranges(left, &matching[0]), changed_ranges(right, &matching[1])]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_inline_comparison_splits_unrelated_edits() {
        let old = "用户 red keep blue";
        let new = "用户 redder keep gold";
        let [a, b] = emphasis(old, new, DiffHighlight::Words, DiffIgnore::None);
        assert_eq!(a.into_iter().map(|r| &old[r]).collect::<Vec<_>>(), ["red", "blue"]);
        assert_eq!(b.into_iter().map(|r| &new[r]).collect::<Vec<_>>(), ["redder", "gold"]);
        let [a, b] = emphasis("a汉b", "a界b", DiffHighlight::Characters, DiffIgnore::None);
        assert_eq!(a, [1..4]);
        assert_eq!(b, [1..4]);
        let [a, b] = emphasis("old", "new", DiffHighlight::Lines, DiffIgnore::None);
        assert!(a.is_empty() && b.is_empty());
    }

    #[test]
    fn m0_inline_comparison_bounds_dissimilar_long_lines() {
        let [a, b] = emphasis(&"x".repeat(35000), &"漢".repeat(40000), DiffHighlight::Characters, DiffIgnore::None);
        assert_eq!(a, [0..35000]);
        assert_eq!(b, [0..120000]);
    }

    #[test]
    fn m0_spaces_are_compared_separately_from_whitespace_markers() {
        assert!(equivalent("\tleft ", "left", DiffIgnore::Trim));
        assert!(!equivalent("a\tb", "ab", DiffIgnore::Trim));
        assert!(equivalent("a\tb", "ab", DiffIgnore::Whitespaces));
        let [a, b] = emphasis("  a x", "a  y ", DiffHighlight::Words, DiffIgnore::Whitespaces);
        assert_eq!(a, [4..5]);
        assert_eq!(b, [3..4]);
    }
}
