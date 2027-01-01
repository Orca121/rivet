//! Move through visible Diff rows. Keep selections in the source text.
use super::*;

fn word_boundary(text: &str, byte: usize, forward: bool) -> usize {
    if forward {
        let next = if text[byte..].starts_with(char::is_whitespace) {
            byte
        } else {
            word(text, byte).end
        };
        text.len() - text[next..].trim_start().len()
    } else {
        let end = text[..byte].trim_end().len();
        if end == 0 {
            0
        } else {
            word(text, text.floor_char_boundary(end - 1)).start
        }
    }
}

pub(super) fn visual_index(data: &Layout, side: usize, head: Position) -> usize {
    let index = data.locate(side, head.source);
    let Some(rest) = data.lines[side].get(index + 1..) else {
        return index;
    };
    index + rest.partition_point(|row| row.content == Content::Text && row.source == head.source && row.slice.start <= head.byte)
}

fn nearest_text(rows: &[Line], start: usize, forward: bool) -> Option<usize> {
    if forward {
        (start..rows.len()).find(|&i| rows[i].content == Content::Text)
    } else {
        (0..=start).rev().find(|&i| rows[i].content == Content::Text)
    }
}

fn move_vertically(data: &Layout, side: usize, head: Position, distance: isize, goal: Option<usize>) -> Option<(Position, usize)> {
    let rows = &data.lines[side];
    let current = visual_index(data, side, head);
    let row = rows.get(current)?;
    let advance = |column, ch| column + layout::width(ch, column, data.format.tab_size);
    let goal = goal.unwrap_or_else(|| {
        if row.source != head.source || row.content != Content::Text {
            return 0;
        }
        let text = layout::text(&data.page.lines[row.source]);
        text[row.slice.start..head.byte].chars().fold(0, advance)
    });
    let target = current.saturating_add_signed(distance).min(rows.len() - 1);
    let index = nearest_text(rows, target, distance > 0).or_else(|| nearest_text(rows, target, distance < 0))?;
    if current == index {
        return Some((head, goal));
    }
    let row = &rows[index];
    let raw = layout::text(&data.page.lines[row.source]);
    let mut column = 0;
    let mut byte = row.slice.start;
    for ch in raw[row.slice.clone()].chars() {
        let next = advance(column, ch);
        if next > goal {
            break;
        }
        column = next;
        byte += ch.len_utf8();
    }
    if byte == row.slice.end && byte < raw.len() && byte > row.slice.start {
        byte = raw.floor_char_boundary(byte - 1);
    }
    Some((Position { source: row.source, byte }, goal))
}

fn page_motion(top: f32, height: f32, pitch: f32, direction: isize) -> (f32, isize) {
    let rows = (height / pitch).max(1.);
    let position = (top / pitch).floor() + direction as f32 * rows.floor();
    (position.max(0.) * pitch, direction * rows.ceil() as isize)
}

impl Viewer {
    pub(super) fn adjust_selection(&self, key: &str, extend: bool, primary: bool) -> bool {
        let Some(data) = self.current() else { return false };
        let side = self.side.get();
        let previous = self.selection.get().filter(|s| s.side == side);
        let Some(mut head) = previous
            .map(|s| s.head)
            .or_else(|| self.active_line(&data, side).map(|source| Position { source, byte: 0 }))
        else {
            return false;
        };
        let anchor = previous.map_or(head, |s| s.anchor);
        let page = &data.page;
        let raw = layout::text(&page.lines[head.source]);
        let mut goal = None;
        if !extend && head != anchor && matches!(key, "left" | "right") {
            head = if key == "left" { anchor.min(head) } else { anchor.max(head) };
        } else {
            match key {
                "home" | "end" if primary => {
                    let Some(range) = Selection::all(&data, side) else { return false };
                    head = if key == "home" { range.anchor } else { range.head };
                }
                "home" => head.byte = 0,
                "end" => head.byte = raw.len(),
                "left" if primary && head.byte > 0 => head.byte = word_boundary(raw, head.byte, false),
                "right" if primary && head.byte < raw.len() => head.byte = word_boundary(raw, head.byte, true),
                "left" if head.byte > 0 => head.byte = raw.floor_char_boundary(head.byte - 1),
                "right" if head.byte < raw.len() => head.byte += raw[head.byte..].chars().next().unwrap().len_utf8(),
                "left" | "right" => {
                    let rows = &data.lines[side];
                    let index = visual_index(&data, side, head);
                    let forward = key == "right";
                    let start = if forward { Some(index + 1) } else { index.checked_sub(1) };
                    if let Some(i) = start.and_then(|i| nearest_text(rows, i, forward)) {
                        let range = whole_line(page, rows[i].source);
                        head = if forward { range.0 } else { range.1 };
                    }
                }
                "up" | "down" | "pageup" | "pagedown" => {
                    let direction = if matches!(key, "up" | "pageup") { -1 } else { 1 };
                    let distance = if matches!(key, "pageup" | "pagedown") {
                        let scroll = self.scroll(side);
                        let offset = scroll.offset();
                        let (top, step) = page_motion(
                            -f32::from(offset.y),
                            f32::from(scroll.bounds().size.height),
                            ui::editor_height(),
                            direction,
                        );
                        scroll.set_offset(point(offset.x, -px(top).min(scroll.max_offset().y.max(px(0.)))));
                        step
                    } else {
                        direction
                    };
                    if let Some((position, column)) = move_vertically(&data, side, head, distance, self.goal_column.get()) {
                        head = position;
                        goal = Some(column);
                    }
                }
                _ => return false,
            }
        }
        let index = visual_index(&data, side, head);
        self.set_selection(
            Selection {
                side,
                anchor: if extend { anchor } else { head },
                head,
            },
            index,
        );
        self.goal_column.set(goal);
        self.reveal_caret.set(true);
        self.lists[side].scroll_to_item(index, ScrollStrategy::Nearest);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_page_motion_aligns_scroll_and_crosses_partial_rows() {
        assert_eq!(page_motion(9., 673., 21., 1), (672., 33));
        assert_eq!(page_motion(672., 673., 21., -1), (0., -33));
        assert_eq!(page_motion(42., 630., 21., 1), (672., 30));
        assert_eq!(page_motion(0., 0., 21., -1), (0., -1));
    }

    #[test]
    fn m0_tab_stops_agree_for_display_wrap_and_vertical_movement() {
        let data = Layout::new(
            paged_rows("@@ -1,3 +1,3 @@\n abc\tX\n 12345\n 猫\tZ\n", 0, 100).into(),
            Format {
                options: DiffOptions {
                    wrap: true,
                    ..Default::default()
                },
                columns: [5, 4],
                align: false,
                tab_size: 4,
            },
            &BTreeSet::new(),
        );
        assert_eq!(panes::display_text(&data, &data.lines[0][0]).0, "abc X");
        assert_eq!(panes::display_text(&data, &data.lines[0][2]).0, "猫  Z");
        assert_eq!(panes::display_text(&data, &data.lines[1][0]).0, "abc ");
        assert_eq!(panes::display_text(&data, &data.lines[1][1]).0, "X");
        let (next, goal) = move_vertically(&data, 0, Position { source: 1, byte: 4 }, 1, None).unwrap();
        assert_eq!((next, goal), (Position { source: 2, byte: 4 }, 4));
        let (last, _) = move_vertically(&data, 0, next, 1, Some(goal)).unwrap();
        assert_eq!(
            last,
            Position {
                source: 3,
                byte: "猫\t".len()
            }
        );
    }

    #[test]
    fn m0_arrows_follow_visual_rows_and_keep_the_target_column() {
        let data = Layout::new(
            paged_rows("@@ -1,4 +1,4 @@\n abcdefgh\n z\n 123456\n last\n", 0, 100).into(),
            Format {
                options: DiffOptions {
                    wrap: true,
                    ..Default::default()
                },
                columns: [8, 4],
                align: true,
                tab_size: 4,
            },
            &BTreeSet::new(),
        );
        let at = Position { source: 1, byte: 3 };
        let (next, column) = move_vertically(&data, 1, at, 1, None).unwrap();
        assert_eq!(next, Position { source: 1, byte: 7 });
        let (short, column) = move_vertically(&data, 1, next, 1, Some(column)).unwrap();
        assert_eq!(short, Position { source: 2, byte: 1 });
        assert_eq!(
            move_vertically(&data, 1, short, 1, Some(column)).unwrap().0,
            Position { source: 3, byte: 3 }
        );
        assert_eq!(move_vertically(&data, 0, at, 1, None).unwrap().0, short);
        assert_eq!(move_vertically(&data, 1, short, -2, Some(column)).unwrap().0, at);
    }

    #[test]
    fn m0_selection_shortcuts_preserve_source_text_and_respect_the_active_side() {
        let patch = "@@ -1,3 +1,3 @@\n start\n-old\n+\t代码  hi🙂\n last\n";
        let view = Viewer::with_layout(Layout::new(
            paged_rows(patch, 0, 100).into(),
            Format {
                options: DiffOptions::default(),
                columns: [100; 2],
                tab_size: 4,
                align: true,
            },
            &BTreeSet::new(),
        ));
        view.select_text(1, 0, 0, None);
        assert!(view.adjust_selection("right", true, true));
        assert_eq!(view.copy_text(1).unwrap(), "start");
        assert!(view.adjust_selection("end", true, true));
        assert_eq!(view.copy_text(1).unwrap(), "start\n\t代码  hi🙂\nlast");
        assert!(view.adjust_selection("home", false, true));
        assert_eq!(view.selection.get().unwrap().head, Position { source: 1, byte: 0 });
        assert!(view.adjust_selection("down", false, false));
        assert!(view.adjust_selection("end", false, false));
        assert!(view.adjust_selection("left", true, false));
        assert_eq!(view.copy_text(1).unwrap(), "🙂");
        assert!(view.adjust_selection("home", true, false));
        assert_eq!(view.copy_text(1).unwrap(), "\t代码  hi🙂");
        assert!(view.adjust_selection("left", false, false));
        let selection = view.selection.get().unwrap();
        assert_eq!(selection.anchor, selection.head);
        assert_eq!(selection.head, Position { source: 3, byte: 0 });
        assert!(view.adjust_selection("left", false, false));
        assert_eq!(view.selection.get().unwrap().head, Position { source: 1, byte: 5 });
        assert!(view.selecting.get().is_none());
    }

    #[test]
    fn m0_vertical_selection_crosses_hidden_lines_and_padding_without_losing_text() {
        let patch = "@@ -1,5 +1,6 @@\n-a\n+one\n+two\n b\n c\n d\n-e\n+last\n";
        let view = Viewer::with_layout(Layout::new(
            paged_rows(patch, 0, 100).into(),
            Format {
                options: DiffOptions {
                    context: Some(0),
                    expand: false,
                    ..Default::default()
                },
                columns: [100; 2],
                tab_size: 4,
                align: true,
            },
            &BTreeSet::new(),
        ));
        view.select_text(0, 0, 0, None);
        assert!(view.adjust_selection("down", true, false));
        assert_eq!(view.copy_text(0).unwrap(), "a\nb\nc\nd\n");
        assert!(view.adjust_selection("up", true, false));
        assert_eq!(view.selection.get().unwrap().head, Position { source: 1, byte: 0 });
    }

    #[test]
    fn m0_word_movement_respects_unicode_and_spaces() {
        let raw = "a_1  色彩 = blue";
        assert_eq!(&raw[word_boundary(raw, 0, true)..], "色彩 = blue");
        assert_eq!(&raw[word_boundary(raw, raw.len(), false)..], "blue");
        assert_eq!(word_boundary(raw, 5, false), 0);
        assert_eq!(word_boundary("  ", 0, true), 2);
    }
}
