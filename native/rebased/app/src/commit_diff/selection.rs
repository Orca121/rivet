//! Text selections use source bytes, independent of visual wrapping and whitespace markers.
mod navigation;
use super::*;
use layout::Line;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Position {
    pub(super) source: usize,
    pub(super) byte: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Selection {
    pub(super) side: usize,
    pub(super) anchor: Position,
    pub(super) head: Position,
}

pub(super) fn belongs(page: &RowPage, unified: bool, side: usize, source: usize) -> bool {
    let (left, right) = page.coordinates[source];
    (left.is_some() && (unified || side == 0)) || (right.is_some() && (unified || side == 1))
}

fn whole_line(page: &RowPage, source: usize) -> (Position, Position) {
    let len = layout::text(&page.lines[source]).len();
    (Position { source, byte: 0 }, Position { source, byte: len })
}

fn word(text: &str, byte: usize) -> Range<usize> {
    let class = |ch: char| {
        if ch.is_whitespace() {
            0
        } else if ch.is_alphanumeric() || ch == '_' || matches!(ch, '\u{0300}'..='\u{036f}') {
            1
        } else {
            2
        }
    };
    let mut left = text[..byte].char_indices().rev();
    let mut right = text[byte..].chars();
    let Some(ch) = right.next().or_else(|| text.chars().next_back()) else {
        return 0..0;
    };
    let start = left.find(|&(_, c)| class(c) != class(ch)).map_or(0, |(i, c)| i + c.len_utf8());
    let end = text[byte..]
        .char_indices()
        .find(|&(_, c)| class(c) != class(ch))
        .map_or(text.len(), |(i, _)| byte + i);
    start..end
}

impl Selection {
    fn all(data: &Layout, side: usize) -> Option<Self> {
        let include = |&i: &usize| belongs(&data.page, data.format.options.unified, side, i);
        let first = (0..data.page.len()).find(include)?;
        let last = (first..data.page.len()).rfind(include)?;
        Some(Self {
            side,
            anchor: whole_line(&data.page, first).0,
            head: whole_line(&data.page, last).1,
        })
    }

    pub(super) fn endpoints(self) -> (Position, Position) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    pub(super) fn first_row(self, data: &Layout) -> usize {
        navigation::visual_index(data, self.side, self.endpoints().0)
    }

    pub(super) fn range(self, side: usize, row: &Line) -> Option<Range<usize>> {
        let (start, end) = self.endpoints();
        if side != self.side || !(start.source..=end.source).contains(&row.source) {
            return None;
        }
        let mut range = row.slice.clone();
        if start.source == row.source {
            range.start = range.start.max(start.byte);
        }
        if end.source == row.source {
            range.end = range.end.min(end.byte);
        }
        (!range.is_empty()).then_some(range)
    }

    pub(super) fn caret(self, side: usize, row: &Line, map: &DisplayMap, line_len: usize) -> Option<usize> {
        let at = self.head.byte;
        if self.side == side && self.head.source == row.source && (row.slice.contains(&at) || (at == line_len && row.slice.end == at)) {
            Some(map.display(at))
        } else {
            None
        }
    }

    pub(super) fn copy(self, data: &Layout) -> String {
        let (start, end) = self.endpoints();
        let mut text = String::new();
        let mut first = true;
        for i in start.source..=end.source {
            if !belongs(&data.page, data.format.options.unified, self.side, i) {
                continue;
            }
            if !first {
                text.push('\n');
            }
            first = false;
            let raw = layout::text(&data.page.lines[i]);
            let from = if start.source == i { start.byte } else { 0 };
            let to = if end.source == i { end.byte } else { raw.len() };
            text.push_str(&raw[from..to]);
        }
        text
    }
}

#[derive(Default)]
pub(super) struct DisplayMap {
    first: usize,
    replacements: Vec<(usize, Range<usize>)>,
}

impl DisplayMap {
    pub(super) fn new(row: &Line) -> Self {
        Self {
            first: row.slice.start,
            ..Default::default()
        }
    }

    pub(super) fn replace(&mut self, offset: usize, shown: Range<usize>) {
        if shown.len() > 1 {
            self.replacements.push((offset, shown));
        }
    }

    fn display(&self, byte: usize) -> usize {
        let local = byte - self.first;
        let n = self.replacements.partition_point(|(source, _)| *source < local);
        if n == 0 {
            return local;
        }
        let (source, shown) = &self.replacements[n - 1];
        shown.end + (local - source - 1)
    }

    pub(super) fn display_range(&self, bytes: Range<usize>) -> Range<usize> {
        self.display(bytes.start)..self.display(bytes.end)
    }

    pub(super) fn visible_range(&self, row: &Line, source: &Range<usize>) -> Option<Range<usize>> {
        let clipped = source.start.max(row.slice.start)..source.end.min(row.slice.end);
        (!clipped.is_empty()).then(|| self.display_range(clipped))
    }

    fn source(&self, byte: usize) -> usize {
        let n = self.replacements.partition_point(|(_, shown)| shown.start <= byte);
        if n == 0 {
            return self.first + byte;
        }
        let (source, shown) = &self.replacements[n - 1];
        let extra = if byte >= shown.end {
            1 + byte - shown.end
        } else {
            usize::from((byte - shown.start) * 2 >= shown.len())
        };
        self.first + source + extra
    }

    pub(super) fn hit(&self, layout: &gpui::TextLayout, point: gpui::Point<gpui::Pixels>) -> usize {
        let middle = gpui::point(point.x, layout.bounds().center().y);
        let byte = layout.index_for_position(middle).unwrap_or_else(|i| i);
        self.source(byte)
    }
}

impl Viewer {
    fn set_selection(&self, selection: Selection, index: usize) {
        self.select_row(selection.side, index, selection.head.source);
        self.selection.set(Some(selection));
    }

    pub(super) fn reveal_match(&self, data: &Layout, hit: Selection) {
        self.reveal_selection(data, hit, ScrollStrategy::Nearest);
    }

    pub(super) fn reveal_selection(&self, data: &Layout, hit: Selection, how: ScrollStrategy) {
        let index = navigation::visual_index(data, hit.side, hit.head);
        self.set_selection(hit, index);
        self.reveal_caret.set(true);
        if matches!(how, ScrollStrategy::Center) {
            self.lists[hit.side].scroll_to_item_strict(index, how);
        } else {
            self.lists[hit.side].scroll_to_item(index, how);
        }
    }

    pub(super) fn select_text(&self, side: usize, index: usize, byte: usize, press: Option<&MouseDownEvent>) {
        let Some(data) = self.current() else { return };
        let row = &data.lines[side][index];
        let source = row.source;
        let raw = layout::text(&data.page.lines[source]);
        let at = Position {
            source,
            byte: raw.floor_char_boundary(byte.clamp(row.slice.start, row.slice.end)),
        };
        let prev = self.selection.get().filter(|s| s.side == side);
        let (anchor, head) = match press {
            Some(event) if event.click_count >= 3 => whole_line(&data.page, source),
            Some(event) if event.click_count == 2 => {
                let range = word(raw, at.byte);
                (Position { source, byte: range.start }, Position { source, byte: range.end })
            }
            Some(event) if !event.modifiers.shift => (at, at),
            _ => (prev.map_or(at, |selection| selection.anchor), at),
        };
        self.set_selection(Selection { side, anchor, head }, index);
        self.selecting.set(Some(side));
    }

    pub(super) fn select_all_text(&self, side: usize) {
        let Some(data) = self.current() else { return };
        self.side.set(side);
        self.selection.set(Selection::all(&data, side));
    }

    fn active_line(&self, data: &Layout, side: usize) -> Option<usize> {
        let row = data.lines[side].get(data.locate(side, self.cursor.get()))?;
        (row.content == Content::Text).then_some(row.source)
    }

    pub(super) fn copy_text(&self, side: usize) -> Option<String> {
        let data = self.current()?;
        if let Some(selection) = self.selection.get().filter(|s| s.side == side && s.anchor != s.head) {
            return Some(selection.copy(&data));
        }
        let source = self.active_line(&data, side)?;
        Some(layout::text(&data.page.lines[source]).to_owned())
    }
}

impl RootView {
    pub(crate) fn diff_text_key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.active_diff() else { return false };
        if ui::popup_open(window) {
            return false;
        }
        if !(self.focus_handle.is_focused(window) || view.text_focused(window, cx)) {
            return false;
        }
        let mods = event.keystroke.modifiers;
        if mods.alt {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let side = view.side.get();
        let primary = mods.secondary(cx);
        match key {
            "a" if primary && !mods.shift => view.select_all_text(side),
            "c" if primary && !mods.shift => {
                if let Some(text) = view.copy_text(side) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            }
            "escape" if view.selection.get().is_some_and(|s| s.head != s.anchor) => {
                if let Some(mut selection) = view.selection.get() {
                    selection.anchor = selection.head;
                    view.selection.set(Some(selection));
                    view.select_change(selection.head.source);
                }
            }
            "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown"
                if (mods.shift
                    || matches!(key, "left" | "right")
                    || view.selection.get().is_some()
                    || primary && matches!(key, "home" | "end"))
                    && (!primary || matches!(key, "home" | "end" | "left" | "right")) =>
            {
                if !view.adjust_selection(key, mods.shift, primary) {
                    return false;
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "@@ -1,4 +1,4 @@\n start\n-old\n+\t代码  hi🙂\n \n last\n";

    fn layout(unified: bool, width: usize) -> Layout {
        Layout::new(
            paged_rows(SAMPLE, 0, 100).into(),
            Format {
                options: DiffOptions {
                    unified,
                    whitespace: true,
                    guides: true,
                    ..Default::default()
                },
                align: true,
                columns: [width; 2],
                tab_size: 4,
            },
            &BTreeSet::new(),
        )
    }

    #[test]
    fn m0_copy_reads_source_bytes_from_one_side_without_padding_or_wraps() {
        let split = layout(false, 6);
        assert!(split.lines[1].len() > 4);
        assert_eq!(Selection::all(&split, 0).unwrap().copy(&split), "start\nold\n\nlast");
        assert_eq!(Selection::all(&split, 1).unwrap().copy(&split), "start\n\t代码  hi🙂\n\nlast");
        let unified = layout(true, 6);
        assert_eq!(
            Selection::all(&unified, 0).unwrap().copy(&unified),
            "start\nold\n\t代码  hi🙂\n\nlast"
        );
        let backwards = Selection {
            side: 1,
            anchor: Position { source: 3, byte: 7 },
            head: Position { source: 1, byte: 3 },
        };
        assert_eq!(backwards.copy(&split), "rt\n\t代码");
        assert_eq!(backwards.range(1, &split.lines[1][1]), Some(0..4));
        assert_eq!(backwards.range(1, &split.lines[1][2]), Some(4..7));
        assert_eq!(backwards.range(0, &split.lines[0][1]), None);
    }

    #[test]
    fn m0_display_positions_round_trip_with_unicode_tabs_and_visible_spaces() {
        for width in [6, 100] {
            let data = layout(false, width);
            for row in data.lines[1].iter().filter(|r| r.content == Content::Text) {
                let (shown, map) = panes::display_text(&data, row);
                let raw = layout::text(&data.page.lines[row.source]);
                for byte in row
                    .slice
                    .clone()
                    .chain(std::iter::once(row.slice.end))
                    .filter(|&i| raw.is_char_boundary(i))
                {
                    let rendered = map.display(byte);
                    assert!(shown.is_char_boundary(rendered));
                    assert_eq!(map.source(rendered), byte);
                }
                assert_eq!(map.display(row.slice.end), shown.len());
            }
        }
    }

    #[test]
    fn m0_wrapped_syntax_clips_before_mapping_tabs_and_unicode() {
        use rebased_core::language::Language;
        let patch = "@@ -1 +1 @@\n-a=b\n+\t色彩.name = example\n";
        let data = Layout::new(
            paged_rows(patch, 0, 100).into(),
            Format {
                options: DiffOptions {
                    wrap: true,
                    whitespace: true,
                    guides: true,
                    ..Default::default()
                },
                columns: [7; 2],
                tab_size: 4,
                align: true,
            },
            &BTreeSet::new(),
        );
        let mut painted = String::new();
        let raw = "\t色彩.name = example";
        let spans = colors::Syntax::native(Language::Ini).spans(raw, colors::Editor::from_name("Islands Dark"));
        for row in data.lines[1].iter().filter(|row| row.content == Content::Text) {
            let (shown, map) = panes::display_text(&data, row);
            for (r, _) in &spans {
                if let Some(bounds) = map.visible_range(row, r) {
                    painted.push_str(&shown[bounds]);
                }
            }
        }
        assert_eq!(painted, "色彩.name");
    }

    #[test]
    fn m0_double_click_picks_complete_identifiers_and_unicode_words() {
        let text = "line_02  标题 = e\u{0301}";
        assert_eq!(&text[word(text, 5)], "line_02");
        assert_eq!(&text[word(text, 8)], "  ");
        assert_eq!(&text[word(text, 9)], "标题");
        assert_eq!(&text[word(text, text.len())], "e\u{0301}");
        assert_eq!(word("", 0), 0..0);
    }
}
