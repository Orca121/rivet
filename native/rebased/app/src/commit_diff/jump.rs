use super::*;
use crate::goto::{self, Address};
use rebased_core::diff::{page_for_line, DiffPane};
use selection::{Position, Selection};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Location {
    pub row: usize,
    pub side: usize,
    pub byte: Option<usize>,
}

impl Layout {
    fn pane(&self, side: usize) -> DiffPane {
        if self.format.options.unified {
            DiffPane::Unified
        } else if side == 0 {
            DiffPane::Left
        } else {
            DiffPane::Right
        }
    }

    fn relative_line(&self, side: usize, source: usize, distance: isize) -> Option<usize> {
        let lines = self.lines[side].iter().filter(|row| {
            (row.content == Content::Text && row.slice.start == 0 || matches!(row.content, Content::Fold(_)))
                && selection::belongs(&self.page, self.format.options.unified, side, row.source)
        });
        let mut remaining = distance.unsigned_abs();
        let mut target = source;
        if distance < 0 {
            for row in lines.rev().filter(|row| row.source < source).take(remaining) {
                target = row.source;
                remaining -= 1;
            }
        } else {
            for row in lines.filter(|row| row.source > source).take(remaining) {
                target = row.source;
                remaining -= 1;
            }
        }
        let line = self.page.line_at(self.pane(side), target)?;
        Some(if distance < 0 {
            line.saturating_sub(remaining)
        } else {
            line.saturating_add(remaining)
        })
    }

    fn destination(&self, location: Location, address: Address) -> Option<(usize, usize)> {
        let Location { row, side, .. } = location;
        match address {
            Address::Absolute { line, column } => Some((line.or_else(|| self.page.line_at(self.pane(side), row))?, column)),
            Address::Relative(distance) => Some((self.relative_line(side, row, distance)?, 0)),
        }
    }
}

impl Viewer {
    fn text_location(&self, data: &Layout) -> Option<Location> {
        let mut place = self.navigation_position();
        let side = place.side;
        let belongs = |source| selection::belongs(&data.page, data.format.options.unified, side, source);
        if place.row < data.page.len() && belongs(place.row) {
            return Some(place);
        }
        let lines = &data.lines[side];
        let from = data.locate(side, place.row);
        let row = lines
            .get(from..)?
            .iter()
            .chain(lines[..from].iter().rev())
            .find(|row| belongs(row.source))?;
        place.row = row.source;
        place.byte = None;
        Some(place)
    }

    pub(crate) fn coordinates(&self) -> Option<(usize, usize)> {
        let data = self.current()?;
        let place = self.text_location(&data)?;
        let line = data.page.line_at(data.pane(place.side), place.row)?;
        let raw = layout::text(&data.page.lines[place.row]);
        let byte = raw.floor_char_boundary(place.byte.unwrap_or(0).min(raw.len()));
        Some((line, goto::column(raw[..byte].chars(), data.format.tab_size)))
    }

    pub(super) fn unfold_target(&self, data: Rc<Layout>, place: Location, cx: &App) -> Rc<Layout> {
        let format = data.format;
        let side = place.side.min(usize::from(!format.options.unified));
        let Some(row) = data.lines[side].get(data.locate(side, place.row)) else {
            return data;
        };
        if matches!(row.content, Content::Fold(_)) && data.page.coordinates[row.source] != (None, None) {
            self.expand(row.source);
            return self.model(data.page.clone(), format.options, format.align, format.tab_size, cx);
        }
        data
    }

    pub(super) fn place_caret(&self, data: &Layout, place: Location) {
        let side = place.side.min(usize::from(!data.format.options.unified));
        let source = place.row.min(data.page.len().saturating_sub(1));
        self.clear_text();
        self.side.set(side);
        if let Some(byte) = place
            .byte
            .filter(|_| !data.page.is_empty() && selection::belongs(&data.page, data.format.options.unified, side, source))
        {
            let raw = layout::text(&data.page.lines[source]);
            let at = Position {
                source,
                byte: raw.floor_char_boundary(byte.min(raw.len())),
            };
            let selection = Selection {
                side,
                anchor: at,
                head: at,
            };
            self.reveal_selection(data, selection, ScrollStrategy::Center);
        } else {
            self.reveal(data, source, ScrollStrategy::Center);
        }
    }

    pub(crate) fn focus_text(&self, window: &mut Window, cx: &mut Context<RootView>) {
        window.focus(self.text_focus(self.side.get(), cx), cx);
    }
}

impl GitPanel {
    fn goto_page(&mut self, pane: DiffPane, line: usize) -> Option<usize> {
        let text = self.current_patch()?;
        let (page, source) = page_for_line(&text, pane, line, DIFF_ROW_PAGE)?;
        let state = self.diff_page.as_mut()?;
        if state.first_row != page.first_row {
            state.first_row = page.first_row;
            state.total_rows = page.total_rows;
            self.diff = page.into();
        }
        Some(source)
    }
}

impl RootView {
    pub(crate) fn goto_diff_line(&mut self, address: Address, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.active_diff().cloned() else { return false };
        let Some(mut data) = view.current() else { return false };
        let Some(place) = view.text_location(&data) else { return false };
        let Some((line, column)) = data.destination(place, address) else {
            return false;
        };
        let pane = data.pane(place.side);
        let row = if let Some(row) = data.page.row_at(pane, line) {
            row
        } else if self.surface == Surface::CommitDiff && self.git.diff_page.is_some() {
            let Some(row) = self.git.goto_page(pane, line) else { return false };
            data = self.commit_layout(cx);
            row
        } else {
            let belongs = |&source: &usize| selection::belongs(&data.page, data.format.options.unified, place.side, source);
            let Some(last) = (0..data.page.len()).rev().find(belongs) else {
                return false;
            };
            last
        };
        let raw = layout::text(&data.page.lines[row]);
        let ch = goto::character(raw.chars(), column, data.format.tab_size);
        let byte = raw.char_indices().nth(ch).map_or(raw.len(), |(i, _)| i);
        let target = Location {
            row,
            byte: Some(byte),
            ..place
        };
        let data = view.unfold_target(data, target, cx);
        view.place_caret(&data, target);
        view.focus_text(window, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(row: usize, side: usize) -> Location {
        Location { row, side, byte: None }
    }

    #[test]
    fn m0_go_to_skips_opposite_changes_and_tracks_a_logical_column_in_tabs() {
        let text = "@@ -1,3 +1,4 @@\n first\n-old\n+new\n+extra\n a\t猫🙂z\n";
        let view = Viewer::with_layout(super::super::tests::sample(text, DiffOptions::default(), false));
        let data = view.current().unwrap();
        for (side, line) in [(0, 2), (1, 3)] {
            let at = Location {
                row: 5,
                side,
                byte: Some("a\t猫🙂".len()),
            };
            view.place_caret(&data, at);
            assert_eq!(view.navigation_position(), at);
            assert_eq!(view.coordinates(), Some((line, 6)));
            assert_eq!(data.destination(at, Address::Absolute { line: None, column: 2 }), Some((line, 2)));
        }
        view.place_caret(&data, here(2, 1));
        assert_eq!(view.coordinates(), Some((1, 0)));
        let view = Viewer::with_layout(super::super::tests::sample(
            text,
            DiffOptions {
                unified: true,
                ..Default::default()
            },
            false,
        ));
        view.place_caret(&view.current().unwrap(), here(5, 0));
        assert_eq!(view.coordinates(), Some((4, 0)));
        assert_eq!(view.current().unwrap().page.row_at(DiffPane::Unified, 2), Some(3));
    }

    #[test]
    fn m0_relative_lines_count_one_fold_and_ignore_continuations_and_spacers() {
        let patch = "@@ -1,10 +1,10 @@\n-old\n+long replacement\n b\n c\n d\n e\n f\n g\n h\n i\n-x\n+y\n";
        let data = Layout::new(
            paged_rows(patch, 0, 100).into(),
            Format {
                options: DiffOptions {
                    expand: false,
                    context: Some(1),
                    wrap: true,
                    ..Default::default()
                },
                columns: [7, 4],
                align: true,
                tab_size: 4,
            },
            &BTreeSet::new(),
        );
        for side in 0..2 {
            assert!(data.lines[side].iter().any(|r| r.content == Content::Fold(6)));
            let first = here(1 + side, side);
            let last = here(11 + side, side);
            for (distance, line) in [(1, 1), (2, 2), (3, 8), (4, 9)] {
                assert_eq!(data.destination(first, Address::Relative(distance)), Some((line, 0)));
            }
            assert_eq!(data.destination(last, Address::Relative(-2)), Some((2, 0)));
            assert_eq!(data.destination(last, Address::Relative(-3)), Some((1, 0)));
            assert_eq!(data.destination(first, Address::Relative(-100)), Some((0, 0)));
            let target = data.page.row_at(data.pane(side), 5).unwrap();
            assert_eq!(data.lines[side][data.locate(side, target)].content, Content::Fold(6));
        }
    }

    #[test]
    fn m0_line_jump_reloads_only_the_target_page_and_clamps_at_the_last_line() {
        let dir = create_fixture().unwrap();
        let text = (1..=4500).map(|line| format!("line {line}\n")).collect::<String>();
        std::fs::write(dir.join("lines.txt"), text).unwrap();
        fixture_commit(&dir, "Add lines").unwrap();
        let session = RepositorySession::open(&dir).unwrap();
        let mut panel = GitPanel::empty();
        panel.log_total = session.commit_count().unwrap();
        panel.commits = session.log(0, 1).unwrap();
        panel.session = Some(session);
        panel.load_commit(0);
        panel.load_file_diff("lines.txt");
        for (line, pane, page, expected) in [
            (3200, DiffPane::Right, 2000, 3201),
            (4401, DiffPane::Unified, 4000, 4402),
            (50000, DiffPane::Right, 4000, 4500),
            (0, DiffPane::Right, 0, 1),
        ] {
            let row = panel.goto_page(pane, line).unwrap();
            assert_eq!(panel.diff.first_row, page);
            assert_eq!(panel.diff_page.as_ref().unwrap().first_row, page);
            assert_eq!(panel.diff.lines[row], DiffLine::Added(format!("line {expected}")));
            assert_eq!(panel.diff.line_at(pane, row), Some(expected - 1));
        }
        assert!(panel.goto_page(DiffPane::Left, 0).is_none());
        assert_eq!(panel.diff.first_row, 0);
        assert!(panel.load_diff_page(true));
        assert_eq!(panel.diff.first_row, 2000);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
