//! File tabs share a dock panel. The active file and parked editors retain their own GPUI state.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum CloseTabs {
    One(usize),
    Others(usize),
    Right(usize),
    Left(usize),
    All,
}

impl CloseTabs {
    fn contains(self, index: usize) -> bool {
        match self {
            Self::One(i) => index == i,
            Self::Others(i) => index != i,
            Self::Right(i) => index > i,
            Self::Left(i) => index < i,
            Self::All => true,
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

    fn index_for(&self, path: &Path, change: bool) -> Option<usize> {
        self.tabs()
            .position(|tab| tab.file.as_deref() == Some(path) && tab.change == change)
    }

    pub(crate) fn guarded_tab(&self, closing: CloseTabs, cx: &App) -> Option<usize> {
        let protect = |i: usize, tab: &FileTab| {
            closing.contains(i) && !tab.confirmed && tab.editor.as_ref().is_some_and(|editor| editor.needs_guard(cx))
        };
        if protect(self.tab_index, &self.active) {
            return Some(self.tab_index);
        }
        self.tabs().enumerate().find_map(|(i, tab)| protect(i, tab).then_some(i))
    }

    fn park_current(&mut self) {
        self.read = None;
        if self.active.file.is_some() {
            self.active.content = None;
            self.active.diff = None;
            self.inactive.insert(self.tab_index, std::mem::take(&mut self.active));
        }
    }

    fn insert_tab(&mut self, path: PathBuf, change: bool) {
        self.park_current();
        self.active = FileTab {
            file: Some(path),
            change,
            ..Default::default()
        };
        self.tab_index = self.inactive.len();
        self.tab_scroll.scroll_to_item(self.tab_index);
    }

    pub(crate) fn activate(&mut self, index: usize) {
        if index != self.tab_index && index <= self.inactive.len() {
            self.park_current();
            self.active = self.inactive.remove(index);
            self.tab_index = index;
        }
        self.tab_scroll.scroll_to_item(self.tab_index);
    }

    fn remove_tab(&mut self, index: usize) {
        if index == self.tab_index {
            self.read = None;
            if self.inactive.is_empty() {
                self.active = FileTab::default();
                self.tab_index = 0;
                return;
            }
            self.tab_index = index.min(self.inactive.len() - 1);
            self.active = self.inactive.remove(self.tab_index);
        } else if index < self.tab_index {
            self.inactive.remove(index);
            self.tab_index -= 1;
        } else if index <= self.inactive.len() {
            self.inactive.remove(index - 1);
        }
        self.tab_scroll.scroll_to_item(self.tab_index);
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
        self.tab_scroll.scroll_to_item(self.tab_index);
    }
}

impl RootView {
    pub(super) fn open_project_tab(&mut self, path: PathBuf, change: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel_visible(WorkspacePanelKind::File, cx) {
            self.project.return_to_diff = self.panel_visible(WorkspacePanelKind::Diff, cx);
        }
        self.project.query.clear();
        if let Some(index) = self.project.index_for(&path, change) {
            self.project.activate(index);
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
        } else if tab.editor.is_none() && tab.pending.is_none() {
            self.read_project_file(path, cx);
        }
        self.workspace_selected(WorkspacePanelKind::File, window, cx);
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
        let selected = closing.contains(self.project.tab_index);
        for i in (0..=self.project.inactive.len()).rev().filter(|&i| closing.contains(i)) {
            self.project.remove_tab(i);
        }
        if !selected || !self.panel_visible(WorkspacePanelKind::File, cx) {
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
