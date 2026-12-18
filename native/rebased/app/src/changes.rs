//! Changes and unversioned files share selection, scrolling and keyboard focus.
use super::*;
use gpui::{
    component::{
        menu::{ContextMenuExt, DropdownMenu, PopupMenuItem as Item},
        scroll::Scrollbar,
        tooltip::Tooltip,
    },
    AnyElement, ClipboardItem,
};
use ui::message as tr;

pub(super) struct ChangeList {
    open: [bool; 2],
    pub(super) directories: bool,
    pub(super) show_unversioned: bool,
    pub(super) cursor: usize,
}

impl Default for ChangeList {
    fn default() -> Self {
        Self {
            open: [true, false],
            directories: false,
            show_unversioned: true,
            cursor: 0,
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Group(usize),
    Directory(usize, String, String, usize, usize),
    File(usize, String, usize),
}

impl Node {
    fn file(&self) -> Option<usize> {
        match self {
            Self::File(index, ..) => Some(*index),
            _ => None,
        }
    }
}

fn flat(status: &[StatusEntry], indices: &[usize]) -> Vec<ChangeRow> {
    let mut rows = indices
        .iter()
        .map(|&index| ChangeRow::File {
            index,
            name: status[index].path.rsplit('/').next().unwrap_or_default().to_owned(),
            depth: 0,
        })
        .collect::<Vec<_>>();
    rows.sort_by_cached_key(|row| match row {
        ChangeRow::File { name, .. } => name.to_lowercase(),
        _ => String::new(),
    });
    rows
}

fn checked(entry: &StatusEntry) -> bool {
    !entry.is_unmerged() && !matches!(entry.index, ' ' | '?' | '!')
}

impl GitPanel {
    pub(super) fn rebuild_change_tree(&mut self) {
        if self.changes.directories {
            self.change_rows = build_change_rows(&self.status, &self.status_changes, &self.expanded_change_dirs);
            self.untracked_rows = build_change_rows(&self.status, &self.status_untracked, &self.expanded_untracked_dirs);
        } else {
            self.change_rows = flat(&self.status, &self.status_changes);
            self.untracked_rows = flat(&self.status, &self.status_untracked);
        }
        self.changes.cursor = self.changes.cursor.min(self.change_count().saturating_sub(1));
    }
    fn group_rows(&self, group: usize) -> &[ChangeRow] {
        if group == 0 {
            &self.change_rows
        } else {
            &self.untracked_rows
        }
    }
    fn group_count(&self, group: usize) -> usize {
        if group == 1 && (!self.changes.show_unversioned || self.status_untracked.is_empty()) {
            return 0;
        }
        1 + if self.changes.open[group] {
            self.group_rows(group).len()
        } else {
            0
        }
    }
    fn change_count(&self) -> usize {
        self.group_count(0) + self.group_count(1)
    }
    fn change_node(&self, position: usize) -> Option<Node> {
        let first = self.group_count(0);
        let (group, relative) = if position < first { (0, position) } else { (1, position - first) };
        if relative >= self.group_count(group) {
            return None;
        }
        if relative == 0 {
            return Some(Node::Group(group));
        }
        Some(match self.group_rows(group).get(relative - 1)? {
            ChangeRow::Dir { path, name, depth, count } => Node::Directory(group, path.clone(), name.clone(), *depth, *count),
            ChangeRow::File { index, name, depth } => Node::File(*index, name.clone(), *depth),
        })
    }
    fn members(&self, node: &Node) -> Vec<usize> {
        let (group, prefix) = match node {
            Node::Group(group) => (*group, None),
            Node::Directory(group, path, ..) => (*group, Some(format!("{path}/"))),
            Node::File(index, ..) => return vec![*index],
        };
        let rows = if group == 0 { &self.status_changes } else { &self.status_untracked };
        rows.iter()
            .copied()
            .filter(|&i| prefix.as_ref().is_none_or(|pre| self.status[i].path.starts_with(pre)))
            .collect()
    }
    fn expanded(&self, node: &Node) -> bool {
        match node {
            Node::Group(group) => self.changes.open[*group],
            Node::Directory(0, path, ..) => self.expanded_change_dirs.contains(path),
            Node::Directory(_, path, ..) => self.expanded_untracked_dirs.contains(path),
            Node::File(..) => false,
        }
    }
    fn toggle_node(&mut self, node: &Node) {
        match node {
            Node::Group(group) => self.changes.open[*group] = !self.changes.open[*group],
            Node::Directory(group, path, ..) => self.toggle_change_dir(path, *group == 1),
            Node::File(..) => {}
        }
        self.changes.cursor = self.changes.cursor.min(self.change_count().saturating_sub(1));
    }
    fn select_change(&mut self, row: usize) {
        self.changes.cursor = row.min(self.change_count().saturating_sub(1));
        if let Some(index) = self.change_node(self.changes.cursor).and_then(|node| node.file()) {
            self.status_selected = Some(index);
        }
    }
    fn check_change(&mut self, node: &Node) {
        let indices = self.members(node);
        let enabled = indices.iter().any(|&i| !self.status[i].is_unmerged() && !checked(&self.status[i]));
        let paths = indices
            .into_iter()
            .map(|i| &self.status[i])
            .filter(|entry| !entry.is_unmerged() && checked(entry) != enabled)
            .map(|entry| entry.path.as_str())
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        if let Err(error) = rebased_core::write_ops::set_paths_staged(&self.repo_path, &paths, enabled) {
            self.last_write_note = Some(error);
        } else {
            self.refresh();
        }
    }
    fn all_changes(&mut self, expand: bool) {
        self.changes.open = [expand, expand];
        self.expanded_change_dirs.clear();
        self.expanded_untracked_dirs.clear();
        if expand && self.changes.directories {
            for entry in &self.status {
                let set = if entry.index == '?' {
                    &mut self.expanded_untracked_dirs
                } else {
                    &mut self.expanded_change_dirs
                };
                for (end, _) in entry.path.match_indices('/') {
                    set.insert(entry.path[..end].into());
                }
            }
        }
        self.changes.cursor = 0;
        self.rebuild_change_tree();
    }
}

impl RootView {
    fn focus_change(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.git.select_change(index);
        self.surface = Surface::Status;
        self.log_focused = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }
    fn activate_change(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_change(index, window, cx);
        let Some(node) = self.git.change_node(index) else { return };
        if let Some(i) = node.file() {
            self.open_change(i, window, cx);
        } else {
            self.git.toggle_node(&node);
        }
        cx.notify();
    }
    fn open_change(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.git.status.get(index) else { return };
        let path = entry.path.clone();
        if entry.is_unmerged() {
            self.open_conflict_path(path, cx);
        } else if entry.index == '?' {
            self.open_project_file(path.into(), window, cx);
        } else {
            self.open_change_diff(path, window, cx);
        }
    }
    pub(super) fn changes_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.surface != Surface::Status
            || self.log_focused
            || self.input.is_some()
            || !self.panel_visible(WorkspacePanelKind::Commit, cx)
        {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if mods.secondary(cx) && key == "d" {
            if let Some(node) = self.git.change_node(self.git.changes.cursor) {
                if let Some(index) = self.git.members(&node).first().copied() {
                    self.open_change(index, window, cx);
                }
            }
            return true;
        }
        if mods.alt || mods.platform || mods.control {
            return false;
        }
        let index = self.git.changes.cursor;
        let Some(node) = self.git.change_node(index) else { return false };
        let open = self.git.expanded(&node);
        let mut target = index;
        match key {
            "space" => self.git.check_change(&node),
            "enter" | "f4" => {
                self.activate_change(index, window, cx);
                return true;
            }
            "up" => target = index.saturating_sub(1),
            "down" => target = index + 1,
            "home" => target = 0,
            "end" => target = usize::MAX,
            "pageup" => target = index.saturating_sub(16),
            "pagedown" => target = index + 16,
            "left" if open => self.git.toggle_node(&node),
            "right" if !open && node.file().is_none() => self.git.toggle_node(&node),
            "right" if open => {
                if !matches!(self.git.change_node(index + 1), Some(Node::Group(_)) | None) {
                    target = index + 1;
                }
            }
            "left" => {
                for i in (0..index).rev() {
                    match self.git.change_node(i) {
                        Some(Node::Group(_)) => {
                            target = i;
                            break;
                        }
                        Some(Node::Directory(_, path, ..))
                            if match &node {
                                Node::Directory(_, child, ..) => child.starts_with(&format!("{path}/")),
                                Node::File(i, ..) => self.git.status[*i].path.starts_with(&format!("{path}/")),
                                _ => false,
                            } =>
                        {
                            target = i;
                            break;
                        }
                        _ => {}
                    }
                }
            }
            _ => return false,
        }
        self.git.select_change(target);
        self.status_scroll.scroll_to_item(self.git.changes.cursor, ScrollStrategy::Center);
        cx.notify();
        true
    }

    fn change_row(&self, pos: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(node) = self.git.change_node(pos) else {
            return div().h(px(ui::tree_row())).into_any_element();
        };
        let p = ui::palette();
        let members = self.git.members(&node);
        let checked_count = members.iter().filter(|&&i| checked(&self.git.status[i])).count();
        let all = checked_count != 0 && checked_count == members.len();
        let partial = checked_count != 0 && !all;
        let repo = self.git.repo_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let group = matches!(node, Node::Group(_));
        let folder = node.file().is_none();
        let expanded = self.git.expanded(&node);
        let file = node.file().map(|i| &self.git.status[i]);
        let conflict = file.is_some_and(StatusEntry::is_unmerged);
        let count = |n: usize| format!("{n} {}", tr(if n == 1 { "file" } else { "files" }));
        let (name, hint, depth, color) = match &node {
            Node::Group(g) => (
                tr(if *g == 0 { "changes.title" } else { "changes.untracked" }).into(),
                count(members.len()),
                0,
                p.fg,
            ),
            Node::Directory(_, _, name, depth, n) => (name.clone(), count(*n), depth + 1, p.fg),
            Node::File(i, name, depth) => {
                let entry = &self.git.status[*i];
                let parent = if self.git.changes.directories && *depth > 0 {
                    String::new()
                } else {
                    entry.path.rsplit_once('/').map_or(repo, |(parent, _)| parent.to_string())
                };
                (name.clone(), parent, depth + 1, ui::status_color(entry))
            }
        };
        let selected = pos == self.git.changes.cursor;
        let active = self.surface == Surface::Status && !self.log_focused;
        let owner = cx.weak_entity();
        let copy = file.map(|entry| entry.path.clone());
        let tip = copy.clone().unwrap_or_else(|| name.clone());
        let arrow = if expanded {
            "icons/chevronDown.svg"
        } else {
            "icons/chevronRight.svg"
        };
        let row = div()
            .id(("commit-row", pos))
            .h(px(ui::tree_row()))
            .w_full()
            .flex()
            .items_center()
            .rounded(px(4.))
            .overflow_hidden()
            .pl(px(19. * depth as f32))
            .pr(px(4.))
            .text_size(px(ui::body()))
            .text_color(rgb(color))
            .when(selected, |el| el.bg(rgb(if active { p.selection } else { p.inactive })))
            .when(!selected, |el| el.hover(move |s| s.bg(rgb(p.hover))))
            .child(div().id(("commit-disclosure", pos)).w(px(23.)).flex_none().when(folder, |el| {
                el.cursor_pointer()
                    .child(ui::icon(arrow))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if event.click_count() < 2 {
                            this.activate_change(pos, window, cx);
                        }
                    }))
            }))
            .child(div().id(("commit-toggle", pos)).w(px(23.)).flex_none().when(!conflict, |el| {
                el.cursor_pointer()
                    .child(ui::check_state(all, partial))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.focus_change(pos, window, cx);
                        if let Some(item) = this.git.change_node(pos) {
                            this.git.check_change(&item);
                        }
                        cx.notify();
                    }))
            }))
            .when(!group, |el| {
                el.child(
                    div()
                        .w(px(18.))
                        .flex_none()
                        .child(if folder { ui::folder() } else { ui::file_type(&name) }),
                )
            })
            .child(
                div()
                    .truncate()
                    .when(matches!(node, Node::Group(0)), |el| el.font_weight(gpui::FontWeight::BOLD))
                    .child(name),
            )
            .when(!hint.is_empty(), |el| {
                el.child(
                    div()
                        .ml(px(6.))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(ui::secondary()))
                        .child(hint),
                )
            })
            .when(conflict, |el| el.child(div().text_color(rgb(p.accent)).child(tr("merge.open"))))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| this.focus_change(pos, window, cx)),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if conflict || event.click_count() == 2 {
                    this.activate_change(pos, window, cx);
                } else {
                    this.focus_change(pos, window, cx);
                }
            }));
        row.context_menu(move |menu, _, _| {
            let action = owner.clone();
            let open = owner.clone();
            let stage = owner.clone();
            let label = if folder {
                if expanded {
                    "project.collapse"
                } else {
                    "project.expand"
                }
            } else if conflict {
                "merge.open"
            } else {
                "show.diff"
            };
            let mut menu = menu.item(Item::new(tr(label)).on_click(move |_, window, cx| {
                let _ = action.update(cx, |this, cx| this.activate_change(pos, window, cx));
            }));
            if !conflict {
                menu = menu.item(
                    Item::new(tr(if all { "changes.exclude" } else { "changes.include" })).on_click(move |_, _, cx| {
                        let _ = stage.update(cx, |this, cx| {
                            if let Some(node) = this.git.change_node(pos) {
                                this.git.check_change(&node);
                                cx.notify();
                            }
                        });
                    }),
                );
            }
            if let Some(path) = copy.clone() {
                let file = PathBuf::from(&path);
                menu = menu
                    .separator()
                    .item(Item::new(tr("project.open")).on_click(move |_, window, cx| {
                        let _ = open.update(cx, |this, cx| this.open_project_file(file.clone(), window, cx));
                    }))
                    .item(
                        Item::new(tr("copy.path")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))),
                    );
            }
            menu
        })
        .into_any_element()
    }

    fn changes_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = cx.weak_entity();
        let dirs = self.git.changes.directories;
        let untracked = self.git.changes.show_unversioned;
        let options = shell::trigger("change-view", tr("view.options"))
            .size(px(26.))
            .px_0()
            .child(ui::icon("icons/show.svg"))
            .dropdown_menu(move |menu, _, _| {
                let tree = root.clone();
                let visibility = root.clone();
                menu.item(Item::new(tr("changes.directories")).checked(dirs).on_click(move |_, _, cx| {
                    let _ = tree.update(cx, |this, cx| {
                        this.git.changes.directories = !dirs;
                        this.git.rebuild_change_tree();
                        cx.notify();
                    });
                }))
                .item(
                    Item::new(tr("changes.show.untracked"))
                        .checked(untracked)
                        .on_click(move |_, _, cx| {
                            let _ = visibility.update(cx, |this, cx| {
                                this.git.changes.show_unversioned = !untracked;
                                this.git.rebuild_change_tree();
                                cx.notify();
                            });
                        }),
                )
            });
        let files = self.project.active.file.clone();
        let active = files
            .as_ref()
            .and_then(|path| self.git.status.iter().position(|e| Path::new(&e.path) == path));
        div()
            .flex()
            .flex_none()
            .h(px(38.))
            .items_center()
            .px(px(8.))
            .overflow_hidden()
            .child(
                ui::action("changes-refresh", "icons/refresh.svg", tr("refresh"), false).on_click(cx.listener(|this, _, _, cx| {
                    this.git.refresh();
                    this.refresh_project(cx);
                    cx.notify();
                })),
            )
            .child(
                ui::action("changes-unstage", "icons/undo.svg", tr("changes.exclude"), false).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(node) = this.git.change_node(this.git.changes.cursor) {
                        let paths = this
                            .git
                            .members(&node)
                            .into_iter()
                            .map(|i| &this.git.status[i])
                            .filter(|e| checked(e))
                            .map(|e| e.path.as_str())
                            .collect::<Vec<_>>();
                        if !paths.is_empty() {
                            if let Err(error) = rebased_core::write_ops::set_paths_staged(&this.git.repo_path, &paths, false) {
                                this.git.last_write_note = Some(error);
                            } else {
                                this.git.refresh();
                            }
                        }
                        cx.notify();
                    }
                })),
            )
            .child(
                ui::action("changes-diff", "icons/diff.svg", tr("show.diff"), false).on_click(cx.listener(|this, _, window, cx| {
                    let row = this.git.changes.cursor;
                    if let Some(node) = this.git.change_node(row) {
                        if let Some(index) = this.git.members(&node).first().copied() {
                            this.open_change(index, window, cx);
                        }
                    }
                })),
            )
            .child(
                ui::action("changes-shelve", "icons/shelve.svg", tr("shelf"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.set_surface(Surface::Shelf, cx))),
            )
            .child(options)
            .child(div().w(px(1.)).h(px(20.)).mx(px(3.)).bg(rgb(ui::border())))
            .child(
                ui::action("changes-locate", "icons/locate.svg", tr("project.locate"), false)
                    .when(active.is_none(), |el| el.opacity(0.4))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(index) = active {
                            this.git.all_changes(true);
                            if let Some(row) =
                                (0..this.git.change_count()).find(|i| this.git.change_node(*i).and_then(|n| n.file()) == Some(index))
                            {
                                this.focus_change(row, window, cx);
                                this.status_scroll.scroll_to_item(row, ScrollStrategy::Center);
                            }
                        }
                    })),
            )
            .child(
                ui::action("changes-expand", "icons/expandAll.svg", tr("expand"), false).on_click(cx.listener(|this, _, window, cx| {
                    this.git.all_changes(true);
                    this.focus_change(0, window, cx);
                })),
            )
            .child(
                ui::action("changes-collapse", "icons/collapseAll.svg", tr("collapse"), false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.git.all_changes(false);
                        this.focus_change(0, window, cx);
                    },
                )),
            )
    }

    pub(super) fn commit_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = uniform_list(
            "commit-change-list",
            self.git.change_count(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|pos| this.change_row(pos, cx)).collect::<Vec<_>>()),
        )
        .track_scroll(&self.status_scroll)
        .h_full();
        let owner = cx.weak_entity();
        let recent = self.git.commits.iter().take(12).map(|c| c.subject.clone()).collect::<Vec<_>>();
        let history = shell::trigger("commit-history", tr("changes.recent"))
            .px_0()
            .size(px(26.))
            .child(ui::icon("icons/history.svg"))
            .dropdown_menu(move |mut menu, _, _| {
                for message in &recent {
                    let owner = owner.clone();
                    let message = message.clone();
                    menu = menu.item(Item::new(message.clone()).on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            this.git.write_message = message.clone();
                            this.focus_commit = true;
                            cx.notify();
                        });
                    }));
                }
                menu
            });
        let amend = self.git.amend.is_some();
        let remote = self.git.remote_running || self.git.remote_review.is_some();
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(ui::panel()))
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .text_color(rgb(ui::fg()))
            .when(self.settings.preferences.show_toolbars, |el| el.child(self.changes_toolbar(cx)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .pt(px(2.))
                    .px(px(13.))
                    .child(rows)
                    .child(self.status_wheel.list(&self.status_scroll))
                    .child(Scrollbar::vertical(&self.status_scroll).viewport_from_layout()),
            )
            .child(self.pane_split("split-message", ui::SplitHandle::Message, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(35.))
                    .pb(px(6.))
                    .flex_none()
                    .px(px(13.))
                    .gap(px(4.))
                    .child(
                        div()
                            .id("workspace-amend")
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .cursor_pointer()
                            .child(div().mr(px(3.)).child(ui::checkbox(amend)))
                            .child(tr("changes.amend"))
                            .child(div().text_color(rgb(ui::link())).child(tr("changes.last")))
                            .child(ui::icon("icons/chevronDown.svg"))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_commit_amend(cx))),
                    )
                    .child(history),
            )
            .child(self.commit_message_field(cx))
            .when_some(
                commit::inspection(&self.git.write_message, &self.settings.preferences),
                |el, issue| {
                    el.child(
                        div()
                            .mx(px(12.))
                            .mb(px(6.))
                            .text_size(px(ui::small()))
                            .text_color(rgb(if ui::is_dark() { 0xe4b668 } else { 0x996700 }))
                            .truncate()
                            .child(issue),
                    )
                },
            )
            .when(remote, |el| el.child(self.remote_controls(cx)))
            .when(!remote, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .h(px(35.))
                        .items_start()
                        .px(px(13.))
                        .gap(px(6.))
                        .child(
                            ui::button(
                                "workspace-commit-button",
                                if amend { commit::label("amend.action") } else { tr("commit") },
                                true,
                            )
                            .font_weight(gpui::FontWeight::BOLD)
                            .h(px(28.))
                            .px(px(11.))
                            .min_w(px(73.))
                            .rounded(px(4.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input = None;
                                this.submit_commit(false);
                                cx.notify();
                            })),
                        )
                        .child(
                            ui::button(
                                "workspace-commit-push",
                                if amend { commit::label("amend.push") } else { tr("changes.push") },
                                false,
                            )
                            .h(px(28.))
                            .px(px(12.))
                            .min_w(px(140.))
                            .rounded(px(4.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input = None;
                                this.submit_commit(true);
                                cx.notify();
                            })),
                        )
                        .child(div().flex_1())
                        .child(
                            ui::action("commit-settings", "icons/settings.svg", tr("settings"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.open_settings("commit", cx))),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3_commit_groups_share_one_navigation_order() {
        let mut panel = GitPanel::empty();
        for (index, path) in [('?', "local.txt"), (' ', "src/z.txt"), ('A', "alpha.txt")] {
            panel.status.push(StatusEntry {
                index,
                worktree: if index == '?' { '?' } else { 'M' },
                path: path.into(),
                original_path: None,
            });
        }
        panel.rebuild_status_groups();
        assert_eq!(panel.change_count(), 4);
        assert!(matches!(panel.change_node(0), Some(Node::Group(0))));
        assert_eq!(panel.change_node(1).unwrap().file(), Some(2));
        assert_eq!(panel.change_node(2).unwrap().file(), Some(1));
        assert!(matches!(panel.change_node(3), Some(Node::Group(1))));
        panel.toggle_node(&Node::Group(1));
        panel.select_change(4);
        assert_eq!(panel.status_selected, Some(0));
        panel.changes.directories = true;
        panel.all_changes(true);
        let folder = panel.change_node(1).unwrap();
        assert_eq!(panel.members(&folder), vec![1]);
        panel.all_changes(false);
        assert_eq!(panel.change_count(), 2);
    }
}
