//! Two dock groups share file identities and keep one focused editor.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum CloseTabs {
    One(usize),
    Others(usize),
    Right(usize),
    Left(usize),
    Pane(bool),
    All,
}

impl CloseTabs {
    fn contains(self, index: usize) -> bool {
        match self {
            Self::One(i) => index == i,
            Self::Others(i) => index != i,
            Self::Right(i) => index > i,
            Self::Left(i) => index < i,
            Self::All | Self::Pane(_) => true,
        }
    }
}

impl ProjectView {
    pub(crate) fn all_tabs_mut(&mut self) -> impl Iterator<Item = &mut FileTab> {
        std::iter::once(&mut self.active).chain(self.inactive.iter_mut())
    }

    pub(crate) fn tabs(&self) -> impl Iterator<Item = &FileTab> {
        self.inactive[..self.tab_index]
            .iter()
            .chain(std::iter::once(&self.active).filter(|t| t.file.is_some()))
            .chain(self.inactive[self.tab_index..].iter())
    }

    pub(crate) fn index_for(&self, path: &Path, change: bool) -> Option<usize> {
        self.tabs()
            .position(|tab| tab.file.as_deref() == Some(path) && tab.change == change)
    }

    pub(crate) fn file_panel(&self) -> WorkspacePanelKind {
        if self.active.right {
            WorkspacePanelKind::RightFile
        } else {
            WorkspacePanelKind::File
        }
    }

    pub(crate) fn front_index(&self, right: bool) -> Option<usize> {
        if self.active.file.is_some() && self.active.right == right {
            return Some(self.tab_index);
        }
        self.tabs()
            .position(|tab| tab.right == right && tab.front)
            .or_else(|| self.tabs().position(|tab| tab.right == right))
    }

    pub(crate) fn front(&self, right: bool) -> Option<&FileTab> {
        self.tabs().nth(self.front_index(right)?)
    }

    fn mark_active(&mut self) {
        let side = self.active.right;
        for tab in &mut self.inactive {
            if tab.right == side {
                tab.front = false;
            }
        }
        self.active.front = true;
        let pos = self.tabs().take(self.tab_index).filter(|t| t.right == side).count();
        self.tab_scroll[side as usize].scroll_to_item(pos);
    }

    pub(crate) fn move_to_pane(&mut self, index: usize, right: bool) {
        if index > self.inactive.len() || self.active.file.is_none() {
            return;
        }
        if index == self.tab_index {
            self.active.right = right;
        } else {
            let parked = index - usize::from(index > self.tab_index);
            self.inactive[parked].right = right;
        }
        self.activate(index);
    }

    fn drop_tab(&mut self, from: usize, right: bool, target: Option<usize>) -> bool {
        let Some(source) = self.tabs().nth(from) else { return false };
        let crossing = source.right != right;
        let to = match target {
            Some(i) if self.tabs().nth(i).is_some_and(|t| t.right == right) => i,
            Some(_) => return false,
            None => self.tabs().count() - 1,
        };
        if crossing {
            self.move_to_pane(from, right);
        }
        self.move_tab(from, to);
        crossing
    }

    fn unsplit(&mut self, index: usize) {
        self.activate(index);
        let side = self.active.right;
        let prior = self.tabs().take(index).filter(|tab| tab.right == side).count();
        self.inactive.sort_by_key(|tab| tab.right);
        let left = self.inactive.partition_point(|tab| !tab.right);
        self.tab_index = if side { left + prior } else { prior };
        for tab in self.all_tabs_mut() {
            tab.right = false;
        }
        self.mark_active();
    }

    fn closing_indices(&self, closing: CloseTabs) -> Vec<usize> {
        let side = match closing {
            CloseTabs::Others(i) | CloseTabs::Left(i) | CloseTabs::Right(i) => self.tabs().nth(i).map(|tab| tab.right),
            CloseTabs::Pane(right) => Some(right),
            _ => None,
        };
        self.tabs()
            .enumerate()
            .filter_map(|(i, t)| (closing.contains(i) && side.is_none_or(|s| t.right == s)).then_some(i))
            .collect()
    }

    pub(crate) fn guarded_tab(&self, closing: CloseTabs, cx: &App) -> Option<usize> {
        let indices = self.closing_indices(closing);
        let protect = |i: usize, tab: &FileTab| {
            indices.binary_search(&i).is_ok() && !tab.confirmed && tab.editor.as_ref().is_some_and(|editor| editor.needs_guard(cx))
        };
        if protect(self.tab_index, &self.active) {
            return Some(self.tab_index);
        }
        self.tabs().enumerate().find_map(|(i, tab)| protect(i, tab).then_some(i))
    }

    fn park_current(&mut self) {
        if self.active.file.is_some() {
            self.inactive.insert(self.tab_index, std::mem::take(&mut self.active));
        }
    }

    fn insert_tab(&mut self, path: PathBuf, change: bool) {
        self.insert_in_pane(path, change, false);
    }
    fn insert_in_pane(&mut self, path: PathBuf, change: bool, right: bool) {
        self.park_current();
        self.active = FileTab {
            file: Some(path),
            change,
            right,
            ..Default::default()
        };
        self.tab_index = self.inactive.len();
        self.mark_active();
    }

    pub(crate) fn activate(&mut self, index: usize) {
        if index != self.tab_index && index <= self.inactive.len() {
            self.park_current();
            self.active = self.inactive.remove(index);
            self.tab_index = index;
        }
        self.mark_active();
    }

    fn remove_tab(&mut self, index: usize) {
        if index == self.tab_index {
            if self.inactive.is_empty() {
                self.active = FileTab::default();
                self.tab_index = 0;
                return;
            }
            let same_side = |i: &usize| self.inactive[*i].right == self.active.right;
            self.tab_index = (index..self.inactive.len())
                .find(same_side)
                .or_else(|| (0..index).rev().find(same_side))
                .or_else(|| self.inactive.iter().position(|t| t.front))
                .unwrap_or(0);
            self.active = self.inactive.remove(self.tab_index);
        } else if index < self.tab_index {
            self.inactive.remove(index);
            self.tab_index -= 1;
        } else if index <= self.inactive.len() {
            self.inactive.remove(index - 1);
        }
        self.mark_active();
    }

    pub(crate) fn move_tab(&mut self, from: usize, to: usize) {
        if from == to || from > self.inactive.len() || to > self.inactive.len() {
            return;
        }
        self.inactive.insert(self.tab_index, std::mem::take(&mut self.active));
        let tab = self.inactive.remove(from);
        self.inactive.insert(to, tab);
        self.tab_index = if from == self.tab_index {
            to
        } else if from < self.tab_index && to >= self.tab_index {
            self.tab_index - 1
        } else if from > self.tab_index && to <= self.tab_index {
            self.tab_index + 1
        } else {
            self.tab_index
        };
        self.active = self.inactive.remove(self.tab_index);
        self.mark_active();
    }
}

impl RootView {
    pub(super) fn open_project_tab(&mut self, path: PathBuf, change: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab_at(path, change, false, window, cx);
    }

    pub(crate) fn open_tab_at(&mut self, path: PathBuf, change: bool, split: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel_visible(self.project.file_panel(), cx) {
            self.project.return_to_diff = self.panel_visible(WorkspacePanelKind::Diff, cx);
        }
        self.project.query.clear();
        if let Some(index) = self.project.index_for(&path, change) {
            if split {
                self.project.move_to_pane(index, true);
            } else {
                self.project.activate(index);
            }
        } else if split {
            self.project.insert_in_pane(path, change, true);
        } else {
            self.project.insert_tab(path, change);
        }
        self.show_project_tab(window, cx);
    }

    fn show_project_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = &self.project.active;
        let Some(path) = tab.file.clone() else { return };
        if tab.change {
            if let Some(path) = git_path(&path) {
                self.read_change_diff(path, cx);
            }
        } else if tab.editor.is_none() && tab.pending.is_none() && tab.read.is_none() && tab.picture.is_none() {
            self.read_project_file(path, cx);
        }
        self.workspace_selected(self.project.file_panel(), window, cx);
    }

    pub(crate) fn drop_project_tab(
        &mut self,
        from: usize,
        right: bool,
        target: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project.leave.is_some() {
            return;
        }
        if self.project.drop_tab(from, right, target) {
            self.show_project_tab(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn unsplit_project_tabs(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.leave.is_some() || self.project.tabs().nth(index).is_none() {
            return;
        }
        self.project.unsplit(index);
        self.show_project_tab(window, cx);
    }

    pub(crate) fn select_project_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index > self.project.inactive.len() || self.project.leave.is_some() {
            return;
        }
        self.project.activate(index);
        self.show_project_tab(window, cx);
    }

    pub(crate) fn cycle_project_tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.project.inactive.len() + 1;
        let index = (self.project.tab_index + if back { count - 1 } else { 1 }) % count;
        self.select_project_tab(index, window, cx);
    }

    pub(crate) fn close_project_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_project_tab(self.project.tab_index, window, cx);
    }

    pub(crate) fn close_project_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_project_tabs(CloseTabs::One(index), window, cx);
    }

    pub(crate) fn close_project_tabs(&mut self, closing: CloseTabs, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.active.file.is_none() || self.protect_editor(Leave::Close(closing), cx) {
            return;
        }
        let targets = self.project.closing_indices(closing);
        let selected = targets.contains(&self.project.tab_index);
        let visible = self.panel_visible(self.project.file_panel(), cx);
        for i in targets.into_iter().rev() {
            self.project.remove_tab(i);
        }
        if !selected || !visible {
            cx.notify();
        } else if self.project.active.file.is_some() {
            self.show_project_tab(window, cx);
        } else {
            let previous = if self.project.return_to_diff || self.log_layout == LogLayout::ToolWindow {
                WorkspacePanelKind::Diff
            } else {
                WorkspacePanelKind::Log
            };
            self.workspace_selected(previous, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(view: &ProjectView) -> Vec<&str> {
        view.tabs().map(|tab| tab.file.as_ref().unwrap().to_str().unwrap()).collect()
    }

    #[test]
    fn m5_unsplit_keeps_both_tab_orders_and_the_requested_editor() {
        for selected in 0..4 {
            let mut view = ProjectView::default();
            let paths = ["first", "a", "second", "b"];
            for (i, path) in paths.iter().enumerate() {
                view.insert_in_pane((*path).into(), false, i % 2 == 0);
                view.active.line = 10 + i;
            }
            view.unsplit(selected);
            assert_eq!(names(&view), ["a", "b", "first", "second"]);
            assert_eq!(view.active.file.as_deref(), Some(Path::new(paths[selected])));
            assert_eq!(view.active.line, 10 + selected);
            assert_eq!(view.front_index(true), None);
            assert_eq!(view.tabs().filter(|tab| tab.front).count(), 1);
            assert_eq!(view.front_index(false), Some(view.tab_index));
        }
    }

    #[test]
    fn m5_drop_on_empty_strip_appends_the_draft_and_preserves_the_other_group() {
        let mut view = ProjectView::default();
        view.insert_tab("moved".into(), false);
        view.active.line = 38;
        view.insert_in_pane("target".into(), false, true);
        view.insert_tab("left".into(), false);
        assert!(view.drop_tab(0, true, None));
        assert_eq!(view.front(false).unwrap().file.as_deref(), Some(Path::new("left")));
        assert_eq!(view.front(true).unwrap().line, 38);
        assert_eq!(view.tab_index, 2);
        assert!(!view.drop_tab(0, true, None));
        assert_eq!(view.active.line, 38);
        assert_eq!(names(&view), ["left", "moved", "target"]);
        assert!(view.drop_tab(1, false, Some(0)));
        assert_eq!(view.tab_index, 0);
        assert_eq!(view.active.line, 38);
        assert_eq!(view.front(true).unwrap().file.as_deref(), Some(Path::new("target")));
        assert!(view.drop_tab(2, false, None));
        assert_eq!(view.front_index(true), None);
        assert_eq!(names(&view), ["moved", "left", "target"]);
        assert!(!view.drop_tab(99, true, None));
        assert!(!view.drop_tab(0, true, Some(1)));
        assert_eq!(view.front_index(true), None);
    }

    #[test]
    fn m5_split_tabs_keep_pane_selection_and_close_ranges_independent() {
        let mut view = ProjectView::default();
        view.insert_tab("left".into(), false);
        view.active.line = 21;
        view.insert_in_pane("right".into(), false, true);
        view.active.line = 93;
        view.insert_tab("another".into(), false);
        view.insert_in_pane("second".into(), false, true);
        assert_eq!(view.front_index(false), Some(2));
        assert_eq!(view.front_index(true), Some(3));
        view.activate(0);
        assert_eq!(view.front_index(true), Some(3));
        view.activate(1);
        assert_eq!(view.front(false).unwrap().line, 21);
        assert_eq!(view.front(true).unwrap().line, 93);
        assert_eq!(view.closing_indices(CloseTabs::Others(0)), [2]);
        assert_eq!(view.closing_indices(CloseTabs::Right(1)), [3]);
        assert_eq!(view.closing_indices(CloseTabs::Left(2)), [0]);
        assert_eq!(view.closing_indices(CloseTabs::Pane(true)), [1, 3]);
        assert_eq!(view.closing_indices(CloseTabs::All), [0, 1, 2, 3]);
        view.remove_tab(1);
        assert_eq!(view.active.file.as_deref(), Some(Path::new("second")));
        view.remove_tab(2);
        assert_eq!(view.front_index(true), None);
        assert_eq!(view.active.line, 21);
    }

    #[test]
    fn m5_splitting_a_background_tab_preserves_the_left_editor() {
        let mut view = ProjectView::default();
        for name in ["first", "other", "active"] {
            view.insert_tab(name.into(), false);
        }
        view.move_to_pane(1, true);
        assert_eq!(view.front_index(false), Some(2));
        assert_eq!(view.front_index(true), Some(1));
        view.activate(0);
        view.move_to_pane(2, true);
        assert_eq!(view.front_index(false), Some(0));
        assert_eq!(view.front_index(true), Some(2));
    }

    #[test]
    fn m5_moving_tabs_between_panes_does_not_duplicate_or_reset_them() {
        let mut view = ProjectView::default();
        view.insert_tab("file".into(), false);
        view.active.line = 18;
        view.insert_tab("file".into(), true);
        view.move_to_pane(0, true);
        assert_eq!(view.front(true).unwrap().line, 18);
        assert!(view.front(false).unwrap().change);
        assert_eq!(view.tabs().count(), 2);
        view.move_to_pane(0, false);
        assert_eq!(view.front_index(true), None);
        assert_eq!(view.active.line, 18);
        assert_eq!(view.index_for(Path::new("file"), false), Some(0));
    }

    #[test]
    fn m5_tabs_distinguish_diff_and_file_and_keep_order_on_reopen() {
        let mut view = ProjectView::default();
        assert!(names(&view).is_empty());
        view.insert_tab("src/app.rs".into(), false);
        view.active.line = 17;
        view.insert_tab("src/app.rs".into(), true);
        view.insert_tab("src/other.rs".into(), false);
        let path = Path::new("src/app.rs");
        assert_eq!(view.index_for(path, false), Some(0));
        assert_eq!(view.index_for(path, true), Some(1));
        view.activate(0);
        assert_eq!(view.active.line, 17);
        assert_eq!(names(&view), ["src/app.rs", "src/app.rs", "src/other.rs"]);
        view.remove_tab(0);
        assert!(view.active.change);
        view.remove_tab(1);
        view.remove_tab(0);
        assert!(names(&view).is_empty());
        assert_eq!(view.tab_index, 0);
    }

    #[test]
    fn m5_bulk_close_uses_original_tab_positions() {
        for (action, expected) in [
            (CloseTabs::Others(1), vec!["b"]),
            (CloseTabs::Right(1), vec!["a", "b"]),
            (CloseTabs::Left(1), vec!["b", "c", "d"]),
            (CloseTabs::All, vec![]),
        ] {
            for selected in 0..4 {
                let mut view = ProjectView::default();
                for path in ["a", "b", "c", "d"] {
                    view.insert_tab(path.into(), false);
                }
                view.activate(selected);
                for i in (0..4).rev().filter(|&i| action.contains(i)) {
                    view.remove_tab(i);
                }
                assert_eq!(names(&view), expected);
            }
        }
    }

    #[test]
    fn m5_drag_preserves_selected_file_and_closing_selects_a_neighbor() {
        for selected in 0..4 {
            for from in 0..4 {
                for to in 0..4 {
                    let mut view = ProjectView::default();
                    let mut order = vec!["a", "b", "c", "d"];
                    for path in &order {
                        view.insert_tab((*path).into(), false);
                    }
                    view.activate(selected);
                    let current = order[selected];
                    let moved = order.remove(from);
                    order.insert(to, moved);
                    view.move_tab(from, to);
                    assert_eq!(names(&view), order);
                    assert_eq!(order[view.tab_index], current);
                    for i in [1, 2, 0, 0] {
                        let active = order[view.tab_index];
                        let closed = order.remove(i);
                        view.remove_tab(i);
                        assert_eq!(names(&view), order);
                        if closed != active {
                            assert_eq!(order[view.tab_index], active);
                        } else if !order.is_empty() {
                            assert_eq!(view.tab_index, i.min(order.len() - 1));
                        }
                    }
                }
            }
        }
    }
}
