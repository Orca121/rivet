//! Three-way text merge previews. Only ConflictFile::apply writes a result.
use crate::line_changes::{line_changes, LineChange};
use crate::write_ops::ConflictFile;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    fn index(self) -> usize {
        usize::from(self == Self::Right)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    One(Side),
    Same,
    Conflict,
}

impl Kind {
    fn clean_source(self, side: Option<Side>) -> Option<Side> {
        match self {
            Self::Conflict => None,
            Self::One(source) => side.is_none_or(|requested| source == requested).then_some(source),
            Self::Same => Some(side.unwrap_or(Side::Left)),
        }
    }
}

#[derive(Debug)]
pub struct Fragment {
    pub base: Range<usize>,
    pub sides: [Range<usize>; 2],
    pub kind: Kind,
    text: [String; 2],
}

#[derive(Debug)]
pub struct MergePlan {
    base: String,
    changes: Vec<Fragment>,
}

fn normalized_source(text: &str) -> Option<String> {
    if text.contains('\0') || ConflictFile::has_markers(text) {
        return None;
    }
    let value = text.replace("\r\n", "\n");
    (!value.contains('\r')).then_some(value)
}

fn take_conflict<'a>(text: &'a str, base: &str, parts: &[String; 2]) -> Option<&'a str> {
    let [left, block, right] = ConflictFile::conflicts(text).next()?;
    if block.start != 0 || text[left.clone()] != parts[0] || text[right.clone()] != parts[1] {
        return None;
    }
    let separator = &text[left.end..right.start];
    if separator != "=======\n" {
        let (label, body) = separator.split_once('\n')?;
        if !label.starts_with("|||||||") || body.strip_suffix("=======\n")? != base {
            return None;
        }
    }
    Some(&text[block.end..])
}

impl MergePlan {
    pub(crate) fn verified(base: &str, sides: &[String; 2], original: &str, reverse: bool) -> Option<Self> {
        let base = normalized_source(base)?;
        let sources = [normalized_source(&sides[0])?, normalized_source(&sides[1])?];
        let normalized = original.replace("\r\n", "\n");
        if original.contains("\r\n") && normalized.matches('\n').count() != original.matches("\r\n").count() {
            return None;
        }
        let mut remaining = normalized.as_str();
        let mut edits: Vec<(usize, LineChange)> = sources
            .iter()
            .enumerate()
            .flat_map(|(side, text)| line_changes(&base, text).into_iter().map(move |change| (side, change)))
            .collect();
        edits.sort_by_key(|(_, change)| change.before.start);
        let mut edits = edits.into_iter().peekable();
        let mut changes = Vec::new();
        let mut cursor = 0;
        let mut offsets = [0usize; 2];
        let mut conflicts = 0;
        while let Some((_, first)) = edits.peek() {
            let start = first.before.start;
            let mut end = start;
            remaining = remaining.strip_prefix(&base[cursor..start])?;
            let starts = offsets.map(|pos| pos + (start - cursor));
            offsets = starts;
            let mut boundaries = [start; 2];
            while let Some((side, change)) = edits.next_if(|(_, change)| change.before.start <= end) {
                if offsets[side] + change.before.start.checked_sub(boundaries[side])? != change.after.start {
                    return None;
                }
                end = end.max(change.before.end);
                offsets[side] = change.after.end;
                boundaries[side] = change.before.end;
            }
            for side in 0..2 {
                offsets[side] += end - boundaries[side];
            }
            let mut ranges = [starts[0]..offsets[0], starts[1]..offsets[1]];
            let mut text = [
                sources[0].get(ranges[0].clone())?.to_owned(),
                sources[1].get(ranges[1].clone())?.to_owned(),
            ];
            let old = &base[start..end];
            let kind = if text[0] == text[1] {
                Kind::Same
            } else if text[0] == old {
                Kind::One(Side::Right)
            } else if text[1] == old {
                Kind::One(Side::Left)
            } else {
                Kind::Conflict
            };
            if let Some(source) = kind.clean_source(None) {
                remaining = remaining.strip_prefix(text[source.index()].as_str())?;
            } else {
                remaining = take_conflict(remaining, old, &text)?;
                conflicts += 1;
            }
            let kind = if reverse {
                text.swap(0, 1);
                ranges.swap(0, 1);
                match kind {
                    Kind::One(Side::Left) => Kind::One(Side::Right),
                    Kind::One(Side::Right) => Kind::One(Side::Left),
                    other => other,
                }
            } else {
                kind
            };
            changes.push(Fragment {
                base: start..end,
                sides: ranges,
                text,
                kind,
            });
            cursor = end;
        }
        if conflicts == 0 || remaining != &base[cursor..] {
            return None;
        }
        Some(Self { base, changes })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn changes(&self) -> &[Fragment] {
        &self.changes
    }

    pub fn initial(&self) -> Progress {
        Progress {
            entries: self
                .changes
                .iter()
                .map(|change| Entry {
                    range: change.base.clone(),
                    resolved: false,
                    manual: false,
                })
                .collect(),
        }
    }

    pub fn can_apply(&self, progress: &Progress, side: Option<Side>) -> bool {
        self.changes
            .iter()
            .zip(&progress.entries)
            .any(|(change, state)| !state.resolved && !state.manual && change.kind.clean_source(side).is_some())
    }

    /// Apply one command to the current draft. Replacements use input offsets from the same revision.
    pub fn apply(&self, progress: &Progress, current: &str, action: Action) -> Option<(String, Progress)> {
        if self.changes.len() != progress.entries.len() {
            return None;
        }
        let mut next = progress.clone();
        let mut output = String::with_capacity(current.len());
        let mut position = 0;
        let mut any = false;
        for (index, (change, entry)) in self.changes.iter().zip(&mut next.entries).enumerate() {
            let prior = &entry.range;
            output.push_str(current.get(position..prior.start)?);
            position = prior.end;
            let old = current.get(prior.clone())?;
            let original = &self.base[change.base.clone()];
            let replacement = match action {
                Action::Accept(n, side) if index == n && !entry.resolved && !entry.manual && old == original => {
                    Some(change.text[side.index()].as_str())
                }
                Action::Keep(n) if index == n && !entry.resolved => Some(old),
                Action::Apply(side) if !entry.resolved && !entry.manual && old == original => {
                    change.kind.clean_source(side).map(|s| change.text[s.index()].as_str())
                }
                _ => None,
            };
            let start = output.len();
            output.push_str(replacement.unwrap_or(old));
            entry.range = start..output.len();
            if replacement.is_some() {
                entry.resolved = true;
                any = true;
            }
        }
        output.push_str(current.get(position..)?);
        any.then_some((output, next))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Accept(usize, Side),
    Keep(usize),
    Apply(Option<Side>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub range: Range<usize>,
    pub resolved: bool,
    pub manual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    entries: Vec<Entry>,
}

impl Progress {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn complete(&self) -> bool {
        self.entries.iter().all(|entry| entry.resolved)
    }

    /// Keep ranges ordered after an editor transaction. Never auto-apply over a manual change.
    pub fn edit(&mut self, old: Range<usize>, new_end: usize) {
        let mut assigned = false;
        for state in &mut self.entries {
            let range = &mut state.range;
            let at_start = old.is_empty() && old.start == range.start;
            if !at_start && old.end <= range.start {
                range.start = new_end + (range.start - old.end);
                range.end = new_end + (range.end - old.end);
            } else if at_start || old.start < range.end || (range.start == range.end && old.contains(&range.start)) {
                let start = if assigned { new_end } else { range.start.min(old.start) };
                range.end = new_end + range.end.saturating_sub(old.end);
                range.start = start.min(range.end);
                state.manual = true;
                assigned = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "one\nlocal base\ntwo\nancestor\nthree\nincoming base\nfour\n";
    const LEFT: &str = "one\nlocal edit\ntwo\nours\nthree\nincoming base\nfour\n";
    const RIGHT: &str = "one\nlocal base\ntwo\ntheirs\nthree\nincoming edit\nfour\n";
    const WORKTREE: &str =
        "one\nlocal edit\ntwo\n<<<<<<< HEAD\nours\n||||||| ancestor\nancestor\n=======\ntheirs\n>>>>>>> feature\nthree\nincoming edit\nfour\n";

    fn plan(reverse: bool) -> MergePlan {
        MergePlan::verified(BASE, &[LEFT.into(), RIGHT.into()], WORKTREE, reverse).unwrap()
    }

    #[test]
    fn m0_verified_diff3_starts_from_the_common_ancestor_and_applies_only_requested_clean_sides() {
        let plan = plan(false);
        assert_eq!(plan.base(), BASE);
        let changes = plan.changes();
        assert_eq!(changes.len(), 3);
        for change in changes {
            assert_eq!(LEFT[change.sides[0].clone()], change.text[0]);
            assert_eq!(RIGHT[change.sides[1].clone()], change.text[1]);
        }
        let progress = plan.initial();
        assert!(plan.can_apply(&progress, None));
        let (left, progress) = plan.apply(&progress, BASE, Action::Apply(Some(Side::Left))).unwrap();
        assert_eq!(left, BASE.replace("local base", "local edit"));
        assert!(!plan.can_apply(&progress, Some(Side::Left)));
        assert!(plan.can_apply(&progress, Some(Side::Right)));
        let (both, progress) = plan.apply(&progress, &left, Action::Apply(None)).unwrap();
        assert_eq!(both, left.replace("incoming base", "incoming edit"));
        assert!(!progress.complete());
        assert!(!plan.can_apply(&progress, None));
        assert!(plan.apply(&progress, &both, Action::Apply(None)).is_none());
        let (accepted, progress) = plan.apply(&progress, &both, Action::Accept(1, Side::Right)).unwrap();
        assert_eq!(accepted, both.replace("ancestor", "theirs"));
        assert!(progress.complete());
        assert_eq!(&accepted[progress.entries()[1].range.clone()], "theirs\n");
    }

    #[test]
    fn m0_preexisting_edits_malformed_markers_and_non_text_input_keep_the_original_preview() {
        for original in [
            WORKTREE.replace("one", "manual"),
            WORKTREE.replace("theirs", "manual"),
            WORKTREE.replace("ancestor\n=======", "manual\n======="),
            WORKTREE.replace("ours\n", ""),
            WORKTREE.replace("four", "extra"),
            WORKTREE.replace(">>>>>>>", ">>"),
            WORKTREE.replacen('\n', "\r\n", 1),
            LEFT.into(),
        ] {
            assert!(
                MergePlan::verified(BASE, &[LEFT.into(), RIGHT.into()], &original, false).is_none(),
                "{original:?}"
            );
        }
        for base in ["a\0b", "bad\rline\n", "<<<<<<< base\n"] {
            assert!(MergePlan::verified(base, &[LEFT.into(), RIGHT.into()], WORKTREE, false).is_none());
        }
    }

    #[test]
    fn m0_rebase_swaps_the_replayed_side_and_respects_crlf_and_two_way_markers() {
        let original = WORKTREE.replace("||||||| ancestor\nancestor\n", "").replace('\n', "\r\n");
        let plan = MergePlan::verified(BASE, &[LEFT.into(), RIGHT.into()], &original, true).unwrap();
        let (replayed, progress) = plan.apply(&plan.initial(), BASE, Action::Apply(Some(Side::Left))).unwrap();
        assert_eq!(replayed, BASE.replace("incoming base", "incoming edit"));
        let (accepted, _) = plan.apply(&progress, &replayed, Action::Accept(1, Side::Left)).unwrap();
        assert_eq!(accepted, RIGHT);
        assert_eq!(&RIGHT[plan.changes()[1].sides[0].clone()], "theirs\n");
    }

    #[test]
    fn m0_manual_overrides_are_never_replaced_by_a_batch_and_shift_later_ranges() {
        let plan = plan(false);
        let mut progress = plan.initial();
        let edit = BASE.find("local").unwrap();
        let mut text = BASE.to_owned();
        text.insert_str(edit, "猫\n");
        progress.edit(edit..edit, edit + "猫\n".len());
        let (mut next, mut progress) = plan.apply(&progress, &text, Action::Apply(None)).unwrap();
        assert_eq!(next, text.replace("incoming base", "incoming edit"));
        assert!(progress.entries()[0].manual);
        assert!(!progress.complete());
        assert!(plan.apply(&progress, &next, Action::Accept(0, Side::Left)).is_none());
        let range = progress.entries()[1].range.clone();
        next.replace_range(range.clone(), "manual\n");
        progress.edit(range.clone(), range.start + 7);
        assert!(!plan.can_apply(&progress, None));
        for index in [0, 1] {
            (next, progress) = plan.apply(&progress, &next, Action::Keep(index)).unwrap();
        }
        assert!(progress.complete());
        assert_eq!(next, "one\n猫\nlocal base\ntwo\nmanual\nthree\nincoming edit\nfour\n");
    }

    #[test]
    fn m0_identical_insertions_deletions_and_adjacent_conflicts_reconstruct_exactly() {
        let base = "a\nb\nc\nd\ne\nf\ng\n";
        let sides = ["a\nsame\nb\nc\nD\ne\nf\ng\n".into(), "a\nsame\nb\nc\nd\nE\nf\n".into()];
        let raw = "a\nsame\nb\nc\n<<<<<<< HEAD\nD\ne\n=======\nd\nE\n>>>>>>> branch\nf\n";
        let plan = MergePlan::verified(base, &sides, raw, false).unwrap();
        assert_eq!(plan.changes()[0].kind, Kind::Same);
        assert!(plan.changes()[0].base.is_empty());
        let (clean, progress) = plan.apply(&plan.initial(), base, Action::Apply(None)).unwrap();
        assert_eq!(clean, "a\nsame\nb\nc\nd\ne\nf\n");
        let (result, progress) = plan.apply(&progress, &clean, Action::Accept(1, Side::Right)).unwrap();
        assert!(progress.complete());
        assert_eq!(result, sides[1]);
        assert_eq!(progress.entries()[2].range, result.len()..result.len());
    }

    #[test]
    fn m0_overlapping_edits_keep_ranges_ordered_and_disable_automatic_replacement() {
        let plan = plan(false);
        for start in 0..=BASE.len() {
            for end in start..=BASE.len() {
                let mut text = BASE.to_string();
                text.replace_range(start..end, "new");
                let mut progress = plan.initial();
                progress.edit(start..end, start + 3);
                let mut last = 0;
                for entry in progress.entries() {
                    assert!(last <= entry.range.start, "overlap {start} {end}");
                    assert!(text.get(entry.range.clone()).is_some(), "bounds {start} {end}");
                    last = entry.range.end;
                }
                if let Some((output, _)) = plan.apply(&progress, &text, Action::Apply(None)) {
                    assert!(output.contains("new"), "lost edit {start} {end}");
                }
            }
        }
    }
}
