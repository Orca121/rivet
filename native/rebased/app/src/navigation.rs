//! Keep navigation local to the current repository and window.
use super::*;
use commit_diff::Location;
use rebased_core::settings::DiffHistory;
use std::collections::VecDeque;

const LIMIT: usize = 150;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Revision {
    root: PathBuf,
    oid: String,
    parent: usize,
    path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Place {
    Log,
    File {
        path: PathBuf,
        position: Option<project_editor::Jump>,
    },
    Change {
        path: PathBuf,
        location: Location,
    },
    Commit {
        revision: Revision,
        index: usize,
        location: Location,
    },
}

impl Place {
    fn same_editor(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Log, Self::Log) => true,
            (Self::File { path: a, .. }, Self::File { path: b, .. }) | (Self::Change { path: a, .. }, Self::Change { path: b, .. }) => {
                a == b
            }
            (Self::Commit { revision: a, .. }, Self::Commit { revision: b, .. }) => a == b,
            _ => false,
        }
    }

    fn included(&self, state: Policy, project: &project::ProjectView) -> bool {
        match self {
            Self::Log => state.log_editor,
            Self::File { .. } => true,
            _ if state.mode == DiffHistory::Never => false,
            _ if state.mode == DiffHistory::Always => true,
            Self::Change { path, .. } => project.index_for(path, true).is_some(),
            Self::Commit { .. } => state.log_diff_open,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Policy {
    mode: DiffHistory,
    log_editor: bool,
    log_diff_open: bool,
    tabs: usize,
}

#[derive(Default)]
pub(super) struct History {
    back: VecDeque<Place>,
    forward: VecDeque<Place>,
    current: Option<Place>,
    policy: Policy,
}

fn push(queue: &mut VecDeque<Place>, place: Place) {
    if queue.back() == Some(&place) {
        queue.pop_back();
    }
    if queue.len() == LIMIT {
        queue.pop_front();
    }
    queue.push_back(place);
}

impl History {
    pub(super) fn track_viewport(&mut self, file: Option<&std::path::Path>, location: project_editor::Jump) {
        if let Some(Place::File { path, position }) = &mut self.current {
            if Some(path.as_path()) == file {
                *position = Some(location);
            }
        }
    }

    fn prune(&mut self, policy: Policy, project: &project::ProjectView) {
        if policy == self.policy {
            return;
        }
        self.policy = policy;
        let keep = |place: &Place| place.included(policy, project);
        self.back.retain(keep);
        self.forward.retain(keep);
        if self.current.as_ref().is_some_and(|place| !keep(place)) {
            self.current = None;
        }
        self.skip_current();
    }

    fn skip_current(&mut self) {
        if let Some(current) = &self.current {
            for stack in [&mut self.back, &mut self.forward] {
                while stack.back() == Some(current) {
                    stack.pop_back();
                }
            }
        }
    }

    fn visit(&mut self, next: Option<Place>) {
        let old = std::mem::replace(&mut self.current, next);
        if old.as_ref().zip(self.current.as_ref()).is_some_and(|(a, b)| a.same_editor(b)) {
            return;
        }
        if let Some(previous) = old {
            push(&mut self.back, previous);
        } else if self.current.is_none() {
            return;
        }
        self.forward.clear();
        self.skip_current();
    }

    fn jump(&mut self, next: Place) {
        let Some(previous) = self.current.as_ref() else { return };
        if previous != &next {
            push(&mut self.back, previous.clone());
            self.current = Some(next);
            self.forward.clear();
        }
    }

    pub(super) fn available(&self, forward: bool) -> bool {
        if forward {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }

    fn pop(&mut self, forward: bool) -> Option<Place> {
        if forward {
            self.forward.pop_back()
        } else {
            self.back.pop_back()
        }
    }

    fn moved(&mut self, place: Place, forward: bool) {
        if let Some(current) = self.current.replace(place) {
            push(if forward { &mut self.back } else { &mut self.forward }, current);
        }
        self.skip_current();
    }
}

impl GitPanel {
    fn navigation_root(&self, index: usize) -> Option<&Path> {
        match &self.multi {
            Some(history) => Some(&history.view.at(index)?.repo),
            None => Some(&self.repo_path),
        }
    }

    fn revision_index(&mut self, target: &Revision, index: usize) -> Option<usize> {
        let matches = |git: &Self, index: usize, commit: &CommitSummary| {
            commit.oid == target.oid && git.navigation_root(index) == Some(target.root.as_path())
        };
        if let Some((offset, _)) = self
            .commits
            .iter()
            .enumerate()
            .find(|(offset, c)| matches(self, self.log_start + offset, c))
        {
            return Some(self.log_start + offset);
        }
        if index >= self.log_total || self.navigation_root(index)? != target.root || !self.ensure_loaded(index) {
            return None;
        }
        matches(self, index, self.commits.get(index.checked_sub(self.log_start)?)?).then_some(index)
    }

    fn restore_revision(&mut self, target: &Revision, index: usize, row: usize) -> bool {
        let Some(index) = self.revision_index(target, index) else {
            return false;
        };
        let Some(session) = self.log_session(index) else { return false };
        let selected = self.selected_commits.len() == 1 && self.selected == Some(index) && self.diff_parent == target.parent;
        if !selected || !self.detail.as_ref().is_some_and(|d| d.summary.oid == target.oid) {
            let Ok(mut detail) = session.commit_detail(&target.oid) else {
                return false;
            };
            if target.parent != 0 {
                let Ok(paths) = session.paths_against_parent(&detail.summary, target.parent) else {
                    return false;
                };
                detail.changed_paths = paths;
            }
            if target.path.as_ref().is_some_and(|path| !detail.changed_paths.contains(path)) {
                return false;
            }
            self.detail = Some(detail);
        } else if let Some(path) = target.path.as_ref() {
            if !self.detail.as_ref().is_some_and(|detail| detail.changed_paths.contains(path)) {
                return false;
            }
        }
        self.selected = Some(index);
        self.log_anchor = self.selected;
        self.selected_commits = Rows::single(index);
        self.multi_detail.clear();
        self.diff_parent = target.parent;
        self.read_commit_diff(target.path.as_deref(), DiffStart::Row(row));
        true
    }
}

impl RootView {
    fn navigation_place(&self) -> Option<Place> {
        match self.surface {
            Surface::ProjectFile => {
                let tab = &self.project.active;
                let path = tab.file.clone()?;
                if tab.change {
                    Some(Place::Change {
                        path,
                        location: tab.diff_view.navigation_position(),
                    })
                } else {
                    let position = tab.jump.or_else(|| tab.editor.as_ref().map(|e| e.position));
                    Some(Place::File { path, position })
                }
            }
            Surface::CommitLog if self.log_layout == LogLayout::EditorArea => Some(Place::Log),
            Surface::CommitDiff if self.git.selected_commits.len() == 1 => {
                let index = self.git.selected?;
                let detail = self.git.detail.as_ref()?;
                let mut location = self.diff_view.navigation_position();
                location.row += self.git.diff.first_row;
                let revision = Revision {
                    root: self.git.navigation_root(index)?.to_path_buf(),
                    oid: detail.summary.oid.clone(),
                    parent: self.git.diff_parent,
                    path: self.detail_selected.clone(),
                };
                Some(Place::Commit { revision, index, location })
            }
            _ => None,
        }
    }

    pub(super) fn sync_navigation(&mut self) {
        let log_editor = self.log_layout == LogLayout::EditorArea;
        let policy = Policy {
            mode: self.settings.preferences.diff_history,
            log_editor,
            log_diff_open: !log_editor || self.diff_open,
            tabs: self.project.inactive.len() + usize::from(self.project.active.file.is_some()),
        };
        self.navigation.prune(policy, &self.project);
        if let Some(place) = self.navigation_place() {
            let included = place.included(policy, &self.project);
            self.navigation.visit(included.then_some(place));
        }
    }

    pub(super) fn record_editor_jump(&mut self) {
        if let Some(place) = self.navigation_place() {
            self.navigation.jump(place);
        }
    }

    fn restore_place(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match place {
            Place::Log => self.workspace_selected(WorkspacePanelKind::Log, window, cx),
            Place::File { path, position } => {
                if self.project.index_for(path, false).is_none() && !self.git.repo_path.join(path).is_file() {
                    return false;
                }
                self.open_project_file(path.clone(), window, cx);
                self.project.active.jump = *position;
            }
            Place::Change { path, location } => {
                let Some(name) = project::git_path(path) else { return false };
                let Some(&index) = self.git.status_by_path.get(&name) else {
                    return false;
                };
                let entry = &self.git.status[index];
                if entry.is_unmerged() || matches!(entry.index, '?' | '!') {
                    return false;
                }
                self.open_neighbor_diff(index, window, cx);
                self.project.active.diff_view.restore_position(*location);
            }
            Place::Commit { revision, index, location } => {
                if revision.parent != 0 && !self.settings.preferences.log_merge_parents {
                    return false;
                }
                if !self.git.restore_revision(revision, *index, location.row) {
                    return false;
                }
                self.cancel_log_jump(cx);
                self.detail_selected.clone_from(&revision.path);
                self.diff_view.restore_position(Location {
                    row: location.row.saturating_sub(self.git.diff.first_row),
                    ..*location
                });
                self.reveal_log_selection(cx);
                self.workspace_selected(WorkspacePanelKind::Diff, window, cx);
            }
        }
        true
    }

    pub(super) fn navigate_editor(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.surface.workspace() || self.project.leave.is_some() {
            return;
        }
        self.sync_navigation();
        while let Some(place) = self.navigation.pop(forward) {
            if self.restore_place(&place, window, cx) {
                self.navigation.moved(place, forward);
                break;
            }
        }
        cx.notify();
    }

    pub(super) fn navigation_mouse(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let MouseButton::Navigate(direction) = event.button else { return };
        if !self.surface.workspace()
            || self.menu.is_some()
            || self.preferences.is_some()
            || self.finder.visible()
            || self.input.is_some()
            || self.commit_dialog.is_some()
            || self.new_entry.is_some()
            || self.goto.is_some()
            || self.project.leave.is_some()
            || self.file_prompt.is_some()
            || self.list_prompt.is_some()
            || self.patch_prompt.is_some()
            || self.reset_prompt.is_some()
            || self.reference_prompt.is_some()
            || self.rebase_prompt.is_some()
            || self.rollback_prompt.is_some()
            || ui::popup_open(window)
        {
            return;
        }
        self.navigate_editor(direction == gpui::NavigationDirection::Forward, window, cx);
        window.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Place {
        Place::File {
            path: name.into(),
            position: None,
        }
    }

    fn change(row: usize) -> Place {
        Place::Change {
            path: "display.ini".into(),
            location: Location { row, side: 1, byte: None },
        }
    }

    fn revision(root: &Path, oid: &str) -> Revision {
        Revision {
            root: root.into(),
            oid: oid.into(),
            path: None,
            parent: 0,
        }
    }

    #[test]
    fn m0_history_captures_last_position_and_repeated_renders_keep_forward() {
        let mut history = History::default();
        history.visit(Some(Place::Log));
        history.visit(Some(change(5)));
        history.visit(Some(change(20)));
        history.visit(Some(file("display.ini")));
        assert_eq!(history.back.len(), 2);
        let target = history.pop(false).unwrap();
        assert_eq!(target, change(20));
        history.moved(target, false);
        history.visit(Some(change(20)));
        history.visit(Some(change(9)));
        assert_eq!(history.forward.back(), Some(&file("display.ini")));
        let target = history.pop(true).unwrap();
        history.moved(target, true);
        assert_eq!(history.back.back(), Some(&change(9)));
        let target = history.pop(false).unwrap();
        history.moved(target, false);
        history.visit(Some(file("toolbar.ini")));
        assert!(!history.available(true));
        assert_eq!(history.pop(false), Some(change(9)));
        assert_eq!(history.pop(false), Some(Place::Log));
    }

    #[test]
    fn m0_only_the_current_source_tab_tracks_scroll_and_existing_history_stays_fixed() {
        let mut history = History::default();
        let file_at = |line| Place::File {
            path: PathBuf::from("main.rs"),
            position: Some(project_editor::Jump::line(line)),
        };
        history.visit(Some(file_at(5)));
        history.track_viewport(Some(std::path::Path::new("other.rs")), project_editor::Jump::line(18));
        assert_eq!(history.current, Some(file_at(5)));
        history.track_viewport(Some(std::path::Path::new("main.rs")), project_editor::Jump::line(7));
        assert_eq!(history.current, Some(file_at(7)));
        history.jump(file_at(20));
        history.track_viewport(Some(std::path::Path::new("main.rs")), project_editor::Jump::line(21));
        assert_eq!(history.pop(false), Some(file_at(7)));
    }

    #[test]
    fn m0_explicit_jumps_within_one_editor_keep_distinct_positions() {
        let mut history = History::default();
        history.visit(Some(change(1)));
        history.jump(change(25));
        history.visit(Some(change(25)));
        history.jump(change(25));
        history.jump(change(4));
        assert_eq!(history.back, [change(1), change(25)]);
        let previous = history.pop(false).unwrap();
        history.moved(previous, false);
        history.visit(Some(change(25)));
        assert_eq!(history.forward, [change(4)]);
        let other = Place::Change {
            path: "display.ini".into(),
            location: Location {
                row: 25,
                side: 1,
                byte: Some(12),
            },
        };
        history.jump(other.clone());
        assert!(!history.available(true));
        assert_eq!(history.current, Some(other));
        assert_eq!(history.pop(false), Some(change(25)));
        assert_eq!(history.pop(false), Some(change(1)));
    }

    #[test]
    fn m0_closed_diffs_leave_both_stacks_and_a_reopened_tab_starts_fresh() {
        let mut project = project::ProjectView::default();
        project.active.file = Some("display.ini".into());
        project.active.change = true;
        let policy = Policy {
            tabs: 1,
            log_editor: true,
            log_diff_open: true,
            ..Policy::default()
        };
        let mut history = History::default();
        history.prune(policy, &project);
        history.visit(Some(Place::Log));
        history.visit(Some(change(2)));
        history.visit(Some(file("display.ini")));
        let commit = Place::Commit {
            revision: revision(Path::new("repo"), "abc"),
            index: 2,
            location: Location {
                row: 0,
                side: 0,
                byte: None,
            },
        };
        history.visit(Some(commit.clone()));
        let target = history.pop(false).unwrap();
        history.moved(target, false);
        assert_eq!(history.forward.back(), Some(&commit));
        assert_eq!(history.back.back(), Some(&change(2)));
        project.active = project::FileTab::default();
        let closed = Policy {
            tabs: 0,
            log_diff_open: false,
            ..policy
        };
        history.prune(closed, &project);
        assert_eq!(history.current, Some(file("display.ini")));
        assert!(!history.available(true));
        assert_eq!(history.back, [Place::Log]);
        history.prune(policy, &project);
        assert_eq!(history.back, [Place::Log]);
        assert!(commit.included(
            Policy {
                mode: DiffHistory::Always,
                ..closed
            },
            &project
        ));
        assert!(change(3).included(
            Policy {
                mode: DiffHistory::Always,
                ..closed
            },
            &project
        ));
        assert!(!commit.included(
            Policy {
                mode: DiffHistory::Never,
                ..policy
            },
            &project
        ));
        assert!(!change(3).included(
            Policy {
                mode: DiffHistory::Never,
                ..policy
            },
            &project
        ));
    }

    #[test]
    fn m0_never_can_return_to_the_source_and_does_not_restore_the_diff() {
        let mut history = History::default();
        history.visit(Some(Place::Log));
        history.visit(Some(change(3)));
        history.visit(Some(file("display.ini")));
        history.prune(
            Policy {
                mode: DiffHistory::Never,
                log_editor: true,
                ..Policy::default()
            },
            &Default::default(),
        );
        history.visit(None);
        history.visit(None);
        assert_eq!(history.back, [Place::Log, file("display.ini")]);
        let target = history.pop(false).unwrap();
        history.moved(target, false);
        assert!(!history.available(true));
        assert_eq!(history.current, Some(file("display.ini")));
        assert_eq!(history.back, [Place::Log]);
    }

    #[test]
    fn m0_navigation_limits_both_queues_and_skips_adjacent_duplicates() {
        let mut history = History::default();
        for i in 0..LIMIT + 19 {
            history.visit(Some(file(&i.to_string())));
        }
        assert_eq!(history.back.len(), LIMIT);
        assert_eq!(history.back.front(), Some(&file("18")));
        while let Some(place) = history.pop(false) {
            history.moved(place, false);
        }
        assert_eq!(history.forward.len(), LIMIT);
        assert!(!history.available(false));
        assert_eq!(history.pop(true), Some(file("19")));
    }

    #[test]
    fn m0_revision_navigation_checks_the_root_and_object_before_changing_selection() {
        let home = create_fixture().unwrap();
        let other = home.with_extension("other");
        let mut git = GitPanel::empty();
        let session = RepositorySession::open(&home).unwrap();
        git.repo_path = home.clone();
        git.commits = session.log(0, 3).unwrap();
        git.log_total = git.commits.len();
        git.session = Some(session);
        git.load_commit(0);
        let first = git.detail.as_ref().unwrap().summary.oid.clone();
        let mut target = revision(&other, &git.commits[1].oid);
        assert!(!git.restore_revision(&target, 1, 0));
        assert_eq!(git.detail.as_ref().unwrap().summary.oid, first);
        target.root.clone_from(&home);
        target.path = Some("gone.ini".into());
        assert!(!git.restore_revision(&target, 1, 0));
        assert_eq!(git.selected, Some(0));
        target.path = None;
        assert!(git.restore_revision(&target, 0, 0));
        assert_eq!(git.selected, Some(1));
        assert_eq!(git.detail.as_ref().unwrap().summary.oid, target.oid);
        target.oid = "unavailable".into();
        assert!(!git.restore_revision(&target, 0, 0));
        assert_eq!(git.selected, Some(1));
        drop(git);
        std::fs::remove_dir_all(home).unwrap();
    }
}
