use super::*;
use gpui::component::menu::{PopupMenu, PopupMenuItem as Item};
use rebased_core::{
    multi_repo::{CombinedLog, LogRoot},
    repo::LogTarget,
    CancelToken, LogReference,
};
use std::sync::Arc;
use ui::message as tr;

const PAGE: usize = 100;

pub(super) fn root_color(recent: &[PathBuf], path: &Path) -> u32 {
    const COLORS: [u32; 10] = [
        0x417ca5, 0x967044, 0x457e52, 0x8a62a9, 0xb04e68, 0x347a7b, 0x6768b5, 0xb75f36, 0x65793b, 0x905967,
    ];
    let order = recent.iter().position(|p| p == path).unwrap_or(0);
    COLORS[order % COLORS.len()]
}

#[derive(Clone, Default)]
pub(super) struct Roots {
    pub roots: Arc<Vec<LogRoot>>,
    pub indices: Vec<usize>,
    pub labels: Vec<String>,
    pub names: bool,
}

impl Roots {
    pub fn at(&self, index: usize) -> Option<&LogRoot> {
        self.roots.get(*self.indices.get(index)?)
    }

    pub fn graph(&self, start: usize, commits: &[CommitSummary]) -> Vec<GraphRow> {
        let keys: Vec<_> = commits
            .iter()
            .zip(self.indices.iter().skip(start))
            .map(|(c, root)| {
                let key = |id: &str| format!("{root}/{id}");
                (key(&c.oid), c.parents.iter().map(|p| key(p)).collect::<Vec<_>>())
            })
            .collect();
        layout_graph_lanes(
            &keys
                .iter()
                .map(|(id, parents)| (id.as_str(), parents.as_slice()))
                .collect::<Vec<_>>(),
        )
    }

    pub fn page(&self, start: usize) -> Result<(Vec<CommitSummary>, Vec<GraphRow>), String> {
        let rows = LogRoot::window(&self.roots, &self.indices, start, COMMIT_LOG_PAGE)?;
        let graph = self.graph(start, &rows);
        Ok((rows, graph))
    }
}

#[derive(Default)]
pub(super) struct History {
    paths: Vec<PathBuf>,
    pub view: Roots,
    reader: Option<CombinedLog>,
    loading: Option<CancelToken>,
    jump: Option<CancelToken>,
    deferred: Option<(LogTarget, bool)>,
    pending: bool,
    pub problem: Option<String>,
}

impl Drop for History {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl History {
    pub fn cancel_jump(&mut self) {
        self.deferred = None;
        if let Some(token) = self.jump.take() {
            token.cancel();
        }
    }

    fn cancel(&mut self) {
        self.cancel_jump();
        if let Some(token) = self.loading.take() {
            token.cancel();
        }
    }

    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.pending
    }
    pub fn seeking(&self) -> bool {
        self.jump.is_some() || self.deferred.is_some()
    }
    pub fn more(&self) -> bool {
        self.problem.is_none() && !self.busy() && self.jump.is_none() && self.reader.as_ref().is_some_and(CombinedLog::has_more)
    }
}

pub(super) fn unique_name<'a>(repo: &'a Path, paths: &[PathBuf]) -> &'a Path {
    for parent in repo.ancestors().skip(1) {
        if let Ok(suffix) = repo.strip_prefix(parent) {
            if !paths.iter().any(|path| path != repo && path.ends_with(suffix)) {
                return suffix;
            }
        }
    }
    repo
}

impl GitPanel {
    pub(super) fn load_combined_window(&mut self, index: usize) -> bool {
        let Some(h) = &self.multi else { return false };
        if index >= h.view.indices.len() {
            return false;
        }
        let start = index
            .saturating_sub(COMMIT_LOG_PAGE / 2)
            .min(self.log_total.saturating_sub(COMMIT_LOG_PAGE));
        match h.view.page(start) {
            Ok((commits, graph)) => {
                self.commits = commits;
                self.graph_rows = graph;
                self.log_start = start;
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    pub(super) fn same_log_root(&self, index: usize) -> bool {
        self.multi
            .as_ref()
            .is_none_or(|h| self.selected.is_none_or(|s| h.view.indices.get(s) == h.view.indices.get(index)))
    }

    pub(super) fn one_log_root(&self, indices: &Rows) -> bool {
        self.multi.as_ref().is_none_or(|h| {
            let root = indices.first().and_then(|i| h.view.indices.get(i));
            indices.iter().all(|i| h.view.indices.get(i) == root)
        })
    }

    pub(super) fn log_session(&self, index: usize) -> Option<RepositorySession> {
        match &self.multi {
            Some(h) => h.view.at(index).map(|root| root.session.clone()),
            None => self.session.clone(),
        }
    }

    pub(super) fn selected_root(&self) -> Option<&LogRoot> {
        self.multi.as_ref()?.view.at(self.selected?)
    }

    pub(super) fn selected_root_name(&self) -> Option<&str> {
        let view = &self.multi.as_ref()?.view;
        view.labels.get(*view.indices.get(self.selected?)?).map(String::as_str)
    }

    pub(super) fn log_choices(&self) -> Vec<&LogReference> {
        if let Some(h) = &self.multi {
            let mut seen = HashSet::new();
            h.view
                .roots
                .iter()
                .flat_map(|r| &r.refs)
                .filter(|r| seen.insert(&r.refname))
                .collect()
        } else {
            self.log_refs.iter().collect()
        }
    }

    pub(super) fn leave_combined_log(&mut self) {
        if self.multi.take().is_some() {
            self.clear_log_rows();
        }
    }

    pub(super) fn reset_combined_log(&mut self, mode: LogLoad) {
        let Some(h) = &mut self.multi else { return };
        h.cancel();
        h.problem = None;
        h.pending = true;
        if mode == LogLoad::Preserve && !self.commits.is_empty() {
            return;
        }
        h.reader = None;
        h.view.indices.clear();
        self.clear_log_rows();
    }

    fn clear_log_rows(&mut self) {
        self.clear_commit_selection();
        self.log_start = 0;
        self.log_total = 0;
        self.commits.clear();
        self.graph_rows.clear();
        self.preserve_log_view = false;
        self.log_revision += 1;
    }

    fn install_page(&mut self, reader: CombinedLog, batch: Batch, append: bool) {
        let restore = (!append && !self.commits.is_empty()).then(|| log_refresh::Selection::capture(self));
        let Some(h) = &mut self.multi else { return };
        self.preserve_log_view = !self.commits.is_empty();
        if !append {
            self.refs_revision += 1;
            self.commits = batch.commits;
            self.log_start = batch.start;
            h.view.indices = batch.indices;
            h.view.roots = Arc::new(reader.roots().cloned().collect());
            h.view.labels = h
                .paths
                .iter()
                .map(|path| unique_name(path, &h.paths).display().to_string())
                .collect();
        } else {
            if self.log_start + self.commits.len() == self.log_total {
                self.commits
                    .extend(batch.commits.into_iter().take(COMMIT_LOG_PAGE.saturating_sub(self.commits.len())));
            }
            h.view.indices.extend(batch.indices);
        }
        h.reader = Some(reader);
        self.log_total = h.view.indices.len();
        self.graph_rows = h.view.graph(self.log_start, &self.commits);
        self.log_revision += 1;
        if let Some(selection) = restore {
            selection.restore(self);
        }
    }
}

struct Batch {
    indices: Vec<usize>,
    start: usize,
    commits: Vec<CommitSummary>,
}

impl Batch {
    fn read(log: &mut CombinedLog, limit: usize, start: usize, token: &CancelToken) -> Result<Self, String> {
        let mut indices = Vec::new();
        let mut commits = Vec::new();
        while indices.len() < limit && log.has_more() {
            for (slot, row) in log.read_rows(PAGE.min(limit - indices.len()), Some(token))? {
                if indices.len() >= start && commits.len() < COMMIT_LOG_PAGE {
                    commits.push(row);
                }
                indices.push(slot);
            }
        }
        if commits.is_empty() && !indices.is_empty() {
            let start = indices.len().saturating_sub(COMMIT_LOG_PAGE);
            commits = LogRoot::window(&log.roots().cloned().collect::<Vec<_>>(), &indices, start, COMMIT_LOG_PAGE)?;
            return Ok(Self { indices, start, commits });
        }
        let start = if indices.is_empty() { 0 } else { start };
        Ok(Self { indices, start, commits })
    }
}

impl RootView {
    pub(super) fn seek_combined(&mut self, target: LogTarget, related: bool, cx: &mut Context<Self>) {
        self.cancel_log_jump(cx);
        let Some(h) = &mut self.git.multi else { return };
        let Some(ui) = &mut self.log_ui else { return };
        ui.jump_status = Some(tr("log.finding"));
        cx.notify();
        if h.busy() {
            h.deferred = Some((target, related));
            return;
        }
        let Some(mut reader) = h.reader.clone() else {
            ui.jump_status = Some(tr("log.missing"));
            return;
        };
        let selected = self.git.selected;
        let preferred = selected.and_then(|i| h.view.indices.get(i).copied());
        let mut view = h.view.clone();
        let token = CancelToken::new();
        h.jump = Some(token.clone());
        cx.spawn(async move |owner, cx| {
            let cancel = token.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let Some((index, oid)) = reader.seek(&mut view.indices, &target, preferred, related, &cancel)? else {
                        return Ok(None);
                    };
                    if cancel.is_cancelled() {
                        return Ok(None);
                    }
                    let start = index
                        .saturating_sub(COMMIT_LOG_PAGE / 2)
                        .min(view.indices.len().saturating_sub(COMMIT_LOG_PAGE));
                    let (rows, graph) = view.page(start)?;
                    if rows.get(index - start).is_none_or(|row| row.oid != oid) {
                        return Ok(None);
                    }
                    Ok::<_, String>(Some((reader, view.indices, index, start, rows, graph)))
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if token.is_cancelled() {
                    return;
                }
                let Some(h) = &mut this.git.multi else { return };
                h.jump = None;
                let Some(ui) = &mut this.log_ui else { return };
                ui.jump_status = None;
                cx.notify();
                if this.git.selected != selected {
                    return;
                }
                match result {
                    Ok(Some((reader, order, index, start, rows, graph))) => {
                        h.reader = Some(reader);
                        h.view.indices = order;
                        this.git.log_total = h.view.indices.len();
                        this.git.log_start = start;
                        this.git.commits = rows;
                        this.git.graph_rows = graph;
                        this.git.log_revision += 1;
                        this.git.preserve_log_view = false;
                        this.select_commit(index, cx);
                    }
                    Ok(None) => ui.jump_status = Some(tr("log.missing")),
                    Err(error) => h.problem = Some(error),
                }
            });
        })
        .detach();
    }

    pub(super) fn root_menu(&self, mut menu: PopupMenu, owner: &WeakEntity<Self>) -> PopupMenu {
        let mut paths = self.settings.recent.clone();
        let active = &self.git.repo_path;
        if self.git.session.is_none() {
            return menu;
        }
        if !paths.contains(active) {
            paths.push(active.clone());
        }
        if paths.len() < 2 {
            return menu;
        }
        paths.sort_by_key(|p| p.file_name().unwrap_or_default().to_ascii_lowercase());
        menu = menu.separator().label(tr("multi.roots"));
        let all = paths.clone();
        let select = owner.clone();
        menu = menu.item(
            Item::new(tr("multi.all"))
                .checked(self.git.multi.as_ref().is_some_and(|h| h.paths.len() == paths.len()))
                .on_click(move |_, window, cx| {
                    let _ = select.update(cx, |this, cx| this.set_log_roots(all.clone(), window, cx));
                }),
        );
        for path in &paths {
            let mut next = self.git.multi.as_ref().map_or_else(|| vec![active.clone()], |h| h.paths.clone());
            let checked = next.contains(path);
            if checked {
                next.retain(|p| p != path);
            } else {
                next.push(path.clone());
            }
            let select = owner.clone();
            let single = path.clone();
            let label = unique_name(path, &paths).display().to_string();
            let name = label.clone();
            let color = root_color(&self.settings.recent, path);
            menu = menu.item(
                Item::element(move |_, _| {
                    let mark = div()
                        .flex_none()
                        .size(px(14.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(rgb(color))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(checked, |el| {
                            el.bg(rgb(color)).child(ui::tinted_icon("icons/checked.svg", 13., 0xffffff))
                        });
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(ui::body()))
                        .child(mark)
                        .child(div().max_w(px(280.)).truncate().child(name.clone()))
                })
                .accessibility_label(label)
                .checked(checked)
                .disabled(next.is_empty())
                .on_click(move |_, window, cx| {
                    let _ = select.update(cx, |this, cx| {
                        let paths = if window.modifiers().secondary(cx) || !this.git.log_paths_filter.is_empty() {
                            this.git.log_paths_filter.clear();
                            vec![single.clone()]
                        } else {
                            next.clone()
                        };
                        this.set_log_roots(paths, window, cx);
                    });
                }),
            );
        }
        let reset = owner.clone();
        menu.item(
            Item::new(tr("multi.current"))
                .disabled(self.git.multi.is_none())
                .on_click(move |_, window, cx| {
                    let _ = reset.update(cx, |this, cx| this.set_log_roots(vec![this.git.repo_path.clone()], window, cx));
                }),
        )
        .separator()
    }

    fn set_log_roots(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_log_jump(cx);
        window.focus(&self.focus_handle, cx);
        self.log_focused = true;
        let names = self.git.multi.as_ref().is_some_and(|h| h.view.names);
        self.git.leave_combined_log();
        self.git.multi = if paths.as_slice() == std::slice::from_ref(&self.git.repo_path) {
            None
        } else {
            let mut h = History::default();
            h.paths = paths;
            h.view.names = names;
            Some(h)
        };
        self.git.clear_commit_selection();
        self.git.refresh_log(LogLoad::Unselected);
        cx.notify();
    }

    pub(super) fn stop_combined_read(&mut self, cx: &mut Context<Self>) {
        self.cancel_log_jump(cx);
        if let Some(h) = &mut self.git.multi {
            h.pending = false;
            h.cancel();
            h.problem = Some(tr("multi.cancelled").into());
            self.git.log_revision += 1;
            self.git.preserve_log_view = true;
            cx.notify();
        }
    }

    pub(super) fn read_combined_page(&mut self, more: bool, cx: &mut Context<Self>) {
        let Some(h) = &mut self.git.multi else { return };
        if h.loading.is_some() || (if more { !h.more() } else { !h.pending }) {
            return;
        }
        h.pending = false;
        let token = CancelToken::new();
        h.loading = Some(token.clone());
        let reader = if more { h.reader.clone() } else { None };
        let paths = h.paths.clone();
        let limit = if more { PAGE } else { self.git.log_total.max(PAGE) };
        let start = if more { 0 } else { self.git.log_start };
        let query = self.git.log_query();
        cx.spawn(async move |owner, cx| {
            let cancel = token.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut log = match reader {
                        Some(log) => log,
                        None => CombinedLog::open_filtered(&paths, (limit / 2).clamp(50, 1024), &query, Some(&cancel))?,
                    };
                    let page = Batch::read(&mut log, limit, start, &cancel)?;
                    Ok::<_, String>((log, page))
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if token.is_cancelled() {
                    return;
                }
                let Some(h) = &mut this.git.multi else { return };
                h.loading = None;
                let deferred = h.deferred.take();
                match result {
                    Ok((log, page)) => {
                        this.git.install_page(log, page, more);
                        if let Some((target, related)) = deferred {
                            this.seek_combined(target, related, cx);
                        }
                    }
                    Err(error) => {
                        h.problem = Some(error);
                        this.cancel_log_jump(cx);
                        this.git.log_revision += 1;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_root_labels_and_cancellation_follow_the_paths_filter() {
        let paths = ["work/a/shared/same", "work/b/shared/same", "other/project"].map(PathBuf::from);
        assert_eq!(unique_name(&paths[0], &paths), Path::new("a/shared/same"));
        assert_eq!(unique_name(&paths[2], &paths), Path::new("project"));
        let mut panel = GitPanel::empty();
        let token = CancelToken::new();
        let mut h = History::default();
        h.loading = Some(token.clone());
        panel.multi = Some(h);
        panel.reset_combined_log(LogLoad::Unselected);
        assert!(token.is_cancelled());
        assert!(panel.multi.as_ref().unwrap().pending);
    }

    #[test]
    fn m5_combined_log_uses_the_selected_repository_for_details_and_diff() {
        let home = create_fixture().unwrap();
        let other = create_fixture().unwrap();
        std::fs::write(other.join("other.txt"), "only in the other repository\n").unwrap();
        fixture_commit(&other, "Unique change").unwrap();
        let mut panel = GitPanel::empty();
        panel.session = Some(RepositorySession::open(&home).unwrap());
        panel.repo_path = home.clone();
        let mut h = History::default();
        h.paths = vec![home.clone(), other.clone()];
        let mut reader = CombinedLog::open_filtered(&h.paths, 2, &panel.log_query(), None).unwrap();
        panel.multi = Some(h);
        let rows = Batch::read(&mut reader, 20, 0, &CancelToken::new()).unwrap();
        panel.install_page(reader, rows, false);
        assert_eq!(panel.commits.len(), 7);
        assert_eq!(panel.graph_rows.len(), 7);
        let i = panel.commits.iter().position(|c| c.subject == "Unique change").unwrap();
        panel.load_commit(i);
        assert_eq!(panel.selected_root().unwrap().repo, other);
        assert!(panel.detail.as_ref().unwrap().changed_paths.iter().any(|p| p == "other.txt"));
        panel.load_file_diff("other.txt");
        assert!(!panel.diff.is_empty());
        assert!(panel.selected_commit_oid().is_none());
        assert!(!panel.one_log_root(&Rows::all(7)));
        assert_eq!(panel.repo_path, home);
        assert_eq!(panel.selected_root_name(), other.file_name().unwrap().to_str());
        let history = panel.multi.as_ref().unwrap();
        let last = history.view.indices.len() - 1;
        let tail = panel.commits[last].clone();
        panel.commits.truncate(1);
        assert!(panel.ensure_loaded(last));
        assert_eq!(panel.commits[last].oid, tail.oid);
        panel.refresh_log(LogLoad::Preserve);
        assert_eq!(panel.selected, Some(i));
        let mut reader = CombinedLog::open_filtered(&[home.clone(), other.clone()], 2, &panel.log_query(), None).unwrap();
        let rows = Batch::read(&mut reader, 20, 0, &CancelToken::new()).unwrap();
        panel.install_page(reader, rows, false);
        assert_eq!(panel.commits.len(), 7);
        assert_eq!(panel.selected_root().unwrap().repo, other);
        assert_eq!(panel.detail.as_ref().unwrap().summary.subject, "Unique change");
        panel.leave_combined_log();
        assert!(panel.commits.is_empty() && panel.detail.is_none() && panel.diff.is_empty());
        assert!(panel.selected_commit_oid().is_none());
        std::fs::remove_dir_all(home).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }
}
