//! Navigate between differences, pages and adjacent files in that order.
use super::*;
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Arrival {
    First,
    Last,
    Restore(Location),
}

#[derive(Default)]
pub(super) struct Crossing {
    pending: RefCell<Option<(bool, String)>>,
    arrival: Cell<Option<Arrival>>,
}

impl Crossing {
    fn confirm(&self, forward: bool, path: &str) -> bool {
        if self
            .pending
            .take()
            .is_some_and(|(direction, target)| direction == forward && target == path)
        {
            return true;
        }
        self.pending.replace(Some((forward, path.to_owned())));
        false
    }

    pub(super) fn cancel(&self) -> bool {
        self.pending.take().is_some()
    }

    fn direction(&self) -> Option<bool> {
        self.pending.borrow().as_ref().map(|(forward, _)| *forward)
    }
}

pub(super) struct Files<'a> {
    pub len: usize,
    pub position: Option<usize>,
    pub previous: Option<&'a str>,
    pub next: Option<&'a str>,
}

impl<'a> Files<'a> {
    pub(super) fn new(mut names: impl Iterator<Item = &'a str> + Clone, current: Option<&str>) -> Self {
        let len = names.clone().count();
        let position = current.and_then(|path| names.clone().position(|name| name == path));
        let previous = position.and_then(|i| i.checked_sub(1)).and_then(|i| names.clone().nth(i));
        let next = names.nth(position.map_or(0, |i| i + 1));
        Self {
            len,
            position,
            previous,
            next,
        }
    }

    pub(super) fn adjacent(&self, forward: bool) -> Option<&'a str> {
        if forward {
            self.next
        } else {
            self.previous
        }
    }

    fn destination(&self, forward: bool, enabled: bool) -> Option<&'a str> {
        self.adjacent(forward).filter(|_| enabled && self.position.is_some())
    }
}

impl Viewer {
    pub(crate) fn navigation_position(&self) -> Location {
        if let Some(Arrival::Restore(place)) = self.crossing.arrival.get() {
            return place;
        }
        let row = self.cursor.get();
        let side = self.side.get();
        let byte = self
            .selection
            .get()
            .filter(|s| s.side == side && s.head.source == row)
            .map(|s| s.head.byte);
        Location { row, side, byte }
    }

    pub(crate) fn restore_position(&self, location: Location) {
        self.crossing.arrival.set(Some(Arrival::Restore(location)));
    }

    pub(super) fn arrive_in(&self, mut data: Rc<Layout>, cx: &App) -> Rc<Layout> {
        if let Some(Arrival::Restore(place)) = self.crossing.arrival.get() {
            data = self.unfold_target(data, place, cx);
        }
        self.arrive(&data);
        data
    }

    pub(super) fn arrive(&self, data: &Layout) {
        let Some(arrival) = self.crossing.arrival.take() else { return };
        let target = match arrival {
            Arrival::Restore(place) => {
                if self.navigation_position() == place {
                    self.crossing.cancel();
                    return;
                }
                self.place_caret(data, place);
                return;
            }
            Arrival::First => data.regions.first().map_or(0, |r| r.source),
            Arrival::Last => data.regions.last().map_or_else(|| data.page.len().saturating_sub(1), |r| r.source),
        };
        self.clear_text();
        self.reveal(data, target, ScrollStrategy::Center);
    }

    pub(super) fn crossing_hint(&self) -> Option<AnyElement> {
        let forward = self.crossing.direction()?;
        let p = ui::palette();
        let message = tr(if forward { "diff.cross.next" } else { "diff.cross.previous" });
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .when(forward, |el| el.bottom(px(32.)))
                .when(!forward, |el| el.top(px(32.)))
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(gpui::relative(0.96))
                        .rounded(px(6.))
                        .bg(rgb(p.panel))
                        .text_color(rgb(p.fg))
                        .px(px(10.))
                        .py(px(7.))
                        .border_1()
                        .border_color(rgb(p.outline))
                        .shadow_md()
                        .child(message)
                        .child(
                            div()
                                .text_size(px(ui::small()))
                                .text_color(rgb(p.muted))
                                .child(tr("diff.cross.settings")),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl RootView {
    fn another_page(&self, source: Source, forward: bool) -> bool {
        source == Source::Log
            && self.git.diff_page.as_ref().is_some_and(|page| {
                if forward {
                    page.first_row + self.git.diff.len() < page.total_rows
                } else {
                    page.first_row > 0
                }
            })
    }

    pub(super) fn can_step(&self, doc: &Document, files: &Files<'_>, forward: bool) -> bool {
        doc.view.step(forward).is_some()
            || self.another_page(doc.source, forward)
            || files.destination(forward, self.settings.preferences.diff_next_file).is_some()
    }

    pub(super) fn move_difference(&mut self, source: Source, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.active_diff().cloned() else { return };
        if let Some(next) = view.step(forward) {
            if let Some(data) = view.current() {
                view.clear_text();
                view.reveal(&data, next, ScrollStrategy::Center);
            }
            return;
        }
        let arrival = if forward { Arrival::First } else { Arrival::Last };
        if self.another_page(source, forward) {
            if self.git.load_diff_page(forward) {
                view.crossing.arrival.set(Some(arrival));
            }
            return;
        }
        let files = self.diff_neighbors(source);
        let Some(path) = files.destination(forward, self.settings.preferences.diff_next_file) else {
            view.crossing.cancel();
            return;
        };
        if view.crossing.confirm(forward, path) {
            self.switch_diff_file(source, &path.to_owned(), Some(arrival), window, cx);
        }
    }

    pub(super) fn diff_neighbors(&self, source: Source) -> Files<'_> {
        let current = self.current_diff_path(source).as_deref().and_then(project::git_path);
        Files::new(self.diff_file_names(source, current.as_deref()), current.as_deref())
    }

    pub(super) fn switch_diff_file(
        &mut self,
        source: Source,
        path: &str,
        arrival: Option<Arrival>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activate_diff(source, window, cx);
        if let Some(view) = self.active_diff() {
            view.crossing.cancel();
        }
        match source {
            Source::Log => {
                self.detail_selected = Some(path.to_owned());
                let start = if arrival == Some(Arrival::Last) {
                    DiffStart::Last
                } else {
                    DiffStart::Row(0)
                };
                self.git.read_commit_diff(Some(path), start);
                self.diff_view.crossing.arrival.set(arrival);
            }
            Source::Change(_) => {
                if let Some(&i) = self.git.status_by_path.get(path) {
                    self.open_neighbor_diff(i, window, cx);
                    self.project.active.diff_view.crossing.arrival.set(arrival);
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_manual_navigation_and_difference_boundaries_use_the_same_chain() {
        let paths = ["a", "b", "c"];
        for current in [None, Some("gone"), Some("a"), Some("b"), Some("c")] {
            let files = Files::new(paths.into_iter(), current);
            assert_eq!(files.len, 3);
            assert_eq!(files.position, paths.iter().position(|&p| Some(p) == current));
            assert_eq!(files.destination(true, false), None);
            assert_eq!(files.destination(false, false), None);
            if files.position.is_some() {
                assert_eq!(files.destination(false, true), files.previous);
                assert_eq!(files.destination(true, true), files.next);
            } else {
                assert_eq!(files.next, Some("a"));
                assert_eq!(files.destination(true, true), None);
            }
        }
        let mid = Files::new(paths.into_iter(), Some("b"));
        assert_eq!((mid.previous, mid.next), (Some("a"), Some("c")));
        assert!(Files::new(paths.into_iter(), Some("a")).previous.is_none());
        assert!(Files::new(paths.into_iter(), Some("c")).next.is_none());
    }

    #[test]
    fn m0_crossing_confirms_the_same_direction_and_target_only() {
        let view = Viewer::default();
        let crossing = &view.crossing;
        assert!(!crossing.confirm(true, "next.ini"));
        assert!(!crossing.confirm(false, "previous.ini"));
        assert!(!crossing.confirm(false, "renamed.ini"));
        assert!(crossing.confirm(false, "renamed.ini"));
        assert_eq!(crossing.direction(), None);
        assert!(!crossing.confirm(true, "next.ini"));
        view.clear_text();
        assert!(!crossing.confirm(true, "next.ini"));
        assert!(crossing.cancel());
        assert!(!crossing.cancel());
    }

    #[test]
    fn m0_returning_to_the_same_open_diff_keeps_the_viewport_and_text_selection() {
        let data = super::super::tests::sample("@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n", DiffOptions::default(), false);
        let view = Viewer::with_layout(data);
        let data = view.current().unwrap();
        view.select_text(0, data.locate(0, 2), 1, None);
        let before = view.selection.get().unwrap();
        let previous = view.navigation_position();
        view.restore_position(previous);
        view.arrive(&data);
        assert_eq!(view.selection.get(), Some(before));
        assert_eq!(view.navigation_position(), previous);
    }

    #[test]
    fn m0_restoring_a_diff_clamps_the_row_and_keeps_the_valid_side() {
        let patch = "@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n";
        let view = Viewer::default();
        for unified in [false, true] {
            let options = DiffOptions {
                unified,
                ..Default::default()
            };
            let data = super::super::tests::sample(patch, options, false);
            let target = Location {
                row: 200,
                side: 1,
                byte: None,
            };
            view.restore_position(target);
            assert_eq!(view.navigation_position(), target);
            view.arrive(&data);
            assert_eq!(
                view.navigation_position(),
                Location {
                    row: data.page.len() - 1,
                    side: usize::from(!unified),
                    byte: None
                }
            );
            let target = Location {
                row: 2,
                side: 0,
                byte: None,
            };
            view.restore_position(target);
            view.arrive(&data);
            assert_eq!(view.navigation_position(), target);
        }
    }

    #[test]
    fn m0_crossing_lands_on_the_visible_boundary_once() {
        let data = super::super::tests::sample("@@ -1,5 +1,5 @@\n a\n-b\n+B\n c\n-d\n+D\n e\n", DiffOptions::default(), false);
        let view = Viewer::default();
        for (arrival, target) in [(Arrival::Last, 5), (Arrival::First, 2)] {
            view.crossing.arrival.set(Some(arrival));
            view.arrive(&data);
            assert_eq!(view.cursor.get(), target);
            view.select_change(1);
            view.arrive(&data);
            assert_eq!(view.cursor.get(), 1);
        }
    }
}
