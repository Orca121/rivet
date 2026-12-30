//! Changes and unversioned files share selection, scrolling and keyboard focus.
use super::*;
use gpui::{
    component::{menu::PopupMenuItem as Item, scroll::Scrollbar, tooltip::Tooltip},
    AnyElement, ClipboardItem,
};
use ui::{message as tr, ContextMenuExt, DropdownMenu};

mod lists;
mod patch;
mod rollback;
pub(super) use lists::ListPrompt;
pub(super) use patch::PatchPrompt;
pub(super) use rollback::RollbackPrompt;

const UNTRACKED: usize = 1;

#[derive(Default)]
struct Group {
    closed: bool,
    expanded: HashSet<String>,
    indices: Vec<usize>,
    diff_indices: std::cell::OnceCell<Vec<usize>>,
    rows: Vec<ChangeRow>,
}

pub(super) struct ChangeList {
    lists: lists::Lists,
    groups: Vec<Group>,
    offsets: Vec<(usize, usize)>,
    count: usize,
    pub(super) directories: bool,
    pub(super) show_unversioned: bool,
    cursor: usize,
    anchor: usize,
    selection: Rows,
    included: [usize; 3],
    compact: bool,
}

impl Default for ChangeList {
    fn default() -> Self {
        Self {
            lists: Default::default(),
            groups: vec![
                Group::default(),
                Group {
                    closed: true,
                    ..Default::default()
                },
            ],
            offsets: vec![(0, 0)],
            count: 1,
            directories: false,
            show_unversioned: true,
            cursor: 0,
            anchor: 0,
            selection: Rows::single(0),
            included: [0; 3],
            compact: false,
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Group(usize),
    Directory(usize, String, String, usize, usize),
    File(usize, String, usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ChangeKey {
    Group(usize),
    Folder(usize, String),
    File(String),
}

enum Select {
    Single,
    Extend { range: bool, toggle: bool },
    Preserve,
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

pub(super) fn checked(entry: &StatusEntry) -> bool {
    !entry.is_unmerged() && !matches!(entry.index, ' ' | '?' | '!')
}

pub(super) fn fully_included(entry: &StatusEntry) -> bool {
    checked(entry) && entry.worktree == ' '
}

fn can_add(entry: &StatusEntry, count: usize) -> bool {
    !entry.is_unmerged() && if count == 1 { !fully_included(entry) } else { !checked(entry) }
}

impl GitPanel {
    fn change_key(&self, row: usize) -> Option<ChangeKey> {
        Some(match self.change_node(row)? {
            Node::Group(group) => ChangeKey::Group(group),
            Node::Directory(group, path, ..) => ChangeKey::Folder(group, path),
            Node::File(index, ..) => ChangeKey::File(self.status[index].path.clone()),
        })
    }

    pub(super) fn update_changes(&mut self, update: impl FnOnce(&mut Self)) {
        let selected: HashSet<_> = self.changes.selection.iter().filter_map(|row| self.change_key(row)).collect();
        let cursor = self.change_key(self.changes.cursor);
        let anchor = self.change_key(self.changes.anchor);
        update(self);
        let mut lead = None;
        let mut start = None;
        let mut restored = Rows::default();
        if selected.len() == 1 && selected.contains(&ChangeKey::Group(0)) {
            restored = Rows::single(0);
        } else if !selected.is_empty() {
            restored = (0..self.change_count())
                .filter(|&row| {
                    let Some(key) = self.change_key(row) else { return false };
                    if cursor.as_ref() == Some(&key) {
                        lead = Some(row);
                    }
                    if anchor.as_ref() == Some(&key) {
                        start = Some(row);
                    }
                    selected.contains(&key)
                })
                .collect();
        }
        self.changes.cursor = lead.or(restored.first()).unwrap_or(0);
        self.changes.anchor = start.unwrap_or(self.changes.cursor);
        self.changes.selection = restored;
        self.sync_change_cursor();
    }

    pub(super) fn count_included(&mut self) {
        self.changes.included = [0; 3];
        for entry in self.status.iter().filter(|entry| checked(entry)) {
            let kind = match entry.index {
                'A' | 'C' => 0,
                'D' => 2,
                _ => 1,
            };
            self.changes.included[kind] += 1;
        }
    }

    pub(super) fn commit_problem(&self) -> Option<&'static str> {
        if self.amend.is_none() && self.changes.included == [0; 3] {
            Some(commit::label("empty.selection"))
        } else if self.write_message.trim().is_empty() {
            Some(commit::label("empty.message"))
        } else {
            None
        }
    }

    pub(super) fn rebuild_change_tree(&mut self) {
        let view = &mut self.changes;
        view.groups.resize_with(view.lists.len(), Group::default);
        for group in &mut view.groups {
            group.indices.clear();
            group.diff_indices.take();
        }
        for (index, entry) in self.status.iter().enumerate() {
            view.groups[view.lists.group(entry)].indices.push(index);
        }
        for group in &mut view.groups {
            group.rows = if view.directories {
                build_change_rows(&self.status, &group.indices, &group.expanded)
            } else {
                flat(&self.status, &group.indices)
            };
        }
        self.reindex_changes();
        let cursor = self.changes.cursor.min(self.change_count().saturating_sub(1));
        self.changes.cursor = cursor;
        self.changes.anchor = cursor;
        self.changes.selection = Rows::single(cursor);
    }
    fn reindex_changes(&mut self) {
        let view = &mut self.changes;
        view.offsets.clear();
        view.count = 0;
        for id in std::iter::once(0).chain(2..view.groups.len()).chain([UNTRACKED]) {
            let group = &view.groups[id];
            if id == UNTRACKED && (!view.show_unversioned || group.indices.is_empty()) {
                continue;
            }
            view.offsets.push((view.count, id));
            view.count += 1 + if group.closed { 0 } else { group.rows.len() };
        }
    }
    fn change_count(&self) -> usize {
        self.changes.count
    }
    fn change_node(&self, position: usize) -> Option<Node> {
        if position >= self.change_count() {
            return None;
        }
        let offsets = &self.changes.offsets;
        let (start, group) = offsets[offsets.partition_point(|&(start, _)| start <= position) - 1];
        let relative = position - start;
        if relative == 0 {
            return Some(Node::Group(group));
        }
        Some(match self.changes.groups[group].rows.get(relative - 1)? {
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
        let rows = &self.changes.groups[group].indices;
        rows.iter()
            .copied()
            .filter(|&i| prefix.as_ref().is_none_or(|pre| self.status[i].path.starts_with(pre)))
            .collect()
    }
    fn expanded(&self, node: &Node) -> bool {
        match node {
            Node::Group(group) => !self.changes.groups[*group].closed,
            Node::Directory(group, path, ..) => self.changes.groups[*group].expanded.contains(path),
            Node::File(..) => false,
        }
    }
    fn toggle_node(&mut self, node: &Node) {
        match node {
            Node::Group(group) => {
                self.changes.groups[*group].closed ^= true;
                self.reindex_changes();
            }
            Node::Directory(group, path, ..) => {
                let dirs = &mut self.changes.groups[*group].expanded;
                if !dirs.remove(path) {
                    dirs.insert(path.clone());
                }
                self.rebuild_change_tree();
            }
            Node::File(..) => {}
        }
        self.select_change(self.changes.cursor);
    }
    fn select_change(&mut self, row: usize) {
        self.select_rows(row, Select::Single);
    }
    fn select_rows(&mut self, row: usize, mode: Select) {
        let row = row.min(self.change_count().saturating_sub(1));
        let view = &mut self.changes;
        view.cursor = row;
        match mode {
            Select::Preserve if view.selection.contains(row) => {}
            Select::Extend { range, toggle } => {
                view.selection = view.selection.select(view.anchor, row, range, toggle);
                if !range {
                    view.anchor = row;
                }
            }
            _ => {
                view.selection = Rows::single(row);
                view.anchor = row;
            }
        }
        self.sync_change_cursor();
    }
    fn sync_change_cursor(&mut self) {
        if let Some(index) = self.change_node(self.changes.cursor).and_then(|node| node.file()) {
            self.status_selected = Some(index);
        }
    }
    fn selected_changes(&self) -> Vec<usize> {
        let mut files = HashSet::new();
        let mut whole = vec![false; self.changes.groups.len()];
        let mut folders = vec![HashSet::new(); self.changes.groups.len()];
        for row in self.changes.selection.iter() {
            match self.change_node(row) {
                Some(Node::Group(group)) => whole[group] = true,
                Some(Node::Directory(group, path, ..)) => {
                    folders[group].insert(path);
                }
                Some(Node::File(i, ..)) => {
                    files.insert(i);
                }
                None => {}
            }
        }
        for (group, list) in self.changes.groups.iter().enumerate() {
            let indices = &list.indices;
            if whole[group] {
                files.extend(indices.iter().copied());
            } else if !folders[group].is_empty() {
                files.extend(indices.iter().copied().filter(|&i| {
                    let path = &self.status[i].path;
                    path.match_indices('/').any(|(end, _)| folders[group].contains(&path[..end]))
                }));
            }
        }
        let mut result = files.into_iter().collect::<Vec<_>>();
        result.sort_unstable();
        result
    }
    fn can_include(&self, indices: &[usize]) -> bool {
        indices.iter().any(|&i| can_add(&self.status[i], indices.len()))
    }
    fn check_selection(&mut self, stage: Option<bool>) {
        let indices = self.selected_changes();
        let count = indices.len();
        let enabled = stage.unwrap_or_else(|| self.can_include(&indices));
        let paths = indices
            .into_iter()
            .map(|i| &self.status[i])
            .filter(|entry| if enabled { can_add(entry, count) } else { checked(entry) })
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
        for group in &mut self.changes.groups {
            group.closed = !expand;
            group.expanded.clear();
            if expand && self.changes.directories {
                for &index in &group.indices {
                    let path = &self.status[index].path;
                    for (end, _) in path.match_indices('/') {
                        group.expanded.insert(path[..end].into());
                    }
                }
            }
        }
        self.changes.cursor = 0;
        self.rebuild_change_tree();
    }
}

impl RootView {
    pub(super) fn diff_files(&self, path: &str) -> &[usize] {
        let Some(&current) = self.git.status_by_path.get(path) else {
            return &[];
        };
        let changes = &self.git.changes;
        let id = changes.lists.group(&self.git.status[current]);
        let Some(group) = changes.groups.get(id) else { return &[] };
        group.diff_indices.get_or_init(|| {
            let mut indices = group
                .indices
                .iter()
                .copied()
                .filter(|&i| {
                    let e = &self.git.status[i];
                    !e.is_unmerged() && !matches!(e.index, '?' | '!')
                })
                .collect::<Vec<_>>();
            if !changes.directories {
                indices.sort_by_cached_key(|&i| self.git.status[i].path.rsplit('/').next().unwrap_or_default().to_lowercase());
            }
            indices
        })
    }

    pub(super) fn open_neighbor_diff(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(position) = (0..self.git.change_count()).find(|&row| self.git.change_node(row).and_then(|n| n.file()) == Some(index)) {
            self.git.select_change(position);
            self.change_scroll().scroll_to_item(position, ScrollStrategy::Center);
        }
        self.open_change(index, window, cx);
    }

    fn focus_change(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_rows(index, Select::Single, window, cx);
    }
    fn focus_rows(&mut self, index: usize, mode: Select, window: &mut Window, cx: &mut Context<Self>) {
        self.git.select_rows(index, mode);
        if self.commit_dialog.is_none() {
            self.surface = Surface::Status;
            self.log_focused = false;
        }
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
        self.close_commit_dialog(window, cx);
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
        if self.commit_dialog.is_none()
            && (self.surface != Surface::Status
                || self.log_focused
                || self.input.is_some()
                || !self.panel_visible(WorkspacePanelKind::Commit, cx))
        {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if mods.secondary(cx) && !mods.alt && !mods.shift && key == "a" {
            self.git.changes.selection = (0..self.git.change_count())
                .filter(|&i| matches!(self.git.change_node(i), Some(Node::File(..))))
                .collect();
            if let Some(first) = self.git.changes.selection.first() {
                self.git.changes.cursor = first;
                self.git.changes.anchor = first;
                self.git.sync_change_cursor();
            }
            cx.notify();
            return true;
        }
        if self.shortcut_action(event, cx) == Some("diff.edit") {
            if let Some(index) = self.git.change_node(self.git.changes.cursor).and_then(|node| node.file()) {
                self.open_project_file(self.git.status[index].path.clone().into(), window, cx);
            }
            return true;
        }
        if self.shortcut_action(event, cx) == Some("changes.diff") {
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
            "space" => {
                self.git.check_selection(None);
                cx.notify();
                return true;
            }
            "enter" => {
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
        self.git.select_rows(
            target,
            Select::Extend {
                range: mods.shift,
                toggle: false,
            },
        );
        self.change_scroll().scroll_to_item(self.git.changes.cursor, ScrollStrategy::Center);
        cx.notify();
        true
    }

    fn change_row(&self, pos: usize, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(node) = self.git.change_node(pos) else {
            return div().h(px(ui::tree_row())).into_any_element();
        };
        let p = ui::palette();
        let members = self.git.members(&node);
        let empty = members.is_empty();
        let can_include = self.git.can_include(&members);
        let all = !empty && members.iter().all(|&i| fully_included(&self.git.status[i]));
        let partial = !all && members.iter().any(|&i| checked(&self.git.status[i]));
        let repo = self.git.repo_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let group = matches!(node, Node::Group(_));
        let folder = node.file().is_none();
        let expanded = self.git.expanded(&node);
        let file = node.file().map(|i| &self.git.status[i]);
        let conflict = file.is_some_and(StatusEntry::is_unmerged);
        let count = |n: usize| format!("{n} {}", tr(if n == 1 { "file" } else { "files" }));
        let (name, hint, depth, color) = match &node {
            Node::Group(g) => (self.git.changes.lists.title(*g).to_owned(), count(members.len()), 0, p.fg),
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
        let selected = self.git.changes.selection.contains(pos);
        let active = focused && (self.commit_dialog.is_some() || self.surface == Surface::Status && !self.log_focused);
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
            .child(
                div()
                    .id(("commit-disclosure", pos))
                    .w(px(23.))
                    .flex_none()
                    .when(folder && !empty, |el| {
                        el.cursor_pointer().child(ui::icon(arrow)).on_click(cx.listener(
                            move |this, event: &gpui::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                if event.click_count() < 2 {
                                    this.activate_change(pos, window, cx);
                                }
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .id(("commit-toggle", pos))
                    .w(px(23.))
                    .flex_none()
                    .when(!conflict && !empty, |el| {
                        el.cursor_pointer()
                            .child(ui::check_state(all, partial))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.focus_rows(pos, Select::Preserve, window, cx);
                                this.git.check_selection(None);
                                cx.notify();
                            }))
                    }),
            )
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
                    .when(matches!(node, Node::Group(id) if id == self.git.changes.lists.active), |el| {
                        el.font_weight(gpui::FontWeight::BOLD)
                    })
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
            .tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| this.focus_rows(pos, Select::Preserve, window, cx)),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                let mods = window.modifiers();
                let toggle = mods.secondary(cx);
                if mods.shift || toggle {
                    this.focus_rows(pos, Select::Extend { range: mods.shift, toggle }, window, cx);
                } else if conflict || event.click_count() == 2 {
                    this.activate_change(pos, window, cx);
                } else {
                    this.focus_change(pos, window, cx);
                }
            }));
        row.context_menu(move |menu, window, cx| {
            let include = owner.upgrade().is_some_and(|root| {
                let git = &root.read(cx).git;
                if git.changes.selection.contains(pos) {
                    git.can_include(&git.selected_changes())
                } else {
                    can_include
                }
            });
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
            let mut menu = menu.item(Item::new(tr(label)).disabled(empty).on_click(move |_, window, cx| {
                let _ = action.update(cx, |this, cx| this.activate_change(pos, window, cx));
            }));
            if !conflict {
                menu = menu.item(
                    Item::new(tr(if include || empty { "changes.include" } else { "changes.exclude" }))
                        .disabled(empty)
                        .on_click(move |_, _, cx| {
                            let _ = stage.update(cx, |this, cx| {
                                this.git.check_selection(Some(include));
                                cx.notify();
                            });
                        }),
                );
            }
            menu = Self::list_menu(menu, &owner, pos, window, cx);
            if let Some(path) = copy.clone() {
                let file = PathBuf::from(&path);
                menu = menu
                    .separator()
                    .item(Item::new(tr("project.open")).on_click(move |_, window, cx| {
                        let _ = open.update(cx, |this, cx| {
                            this.close_commit_dialog(window, cx);
                            this.open_project_file(file.clone(), window, cx);
                        });
                    }))
                    .item(
                        Item::new(tr("copy.path")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))),
                    );
            }
            let menu = Self::patch_menu(menu, &owner, cx);
            let enabled = owner.upgrade().is_some_and(|root| root.read(cx).git.rollback_paths().is_some());
            let root = owner.clone();
            let menu = menu
                .separator()
                .item(Item::new(tr("rollback.menu")).disabled(!enabled).on_click(move |_, window, cx| {
                    let _ = root.update(cx, |this, cx| this.begin_rollback(window, cx));
                }));
            let Some(view) = owner.upgrade() else { return menu };
            let git = &view.read(cx).git;
            let paths = git.selected_changes().into_iter().map(|i| git.status[i].path.clone()).collect();
            Self::git_file_menu(menu, &owner, paths, window, cx)
        })
        .into_any_element()
    }

    fn changes_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = cx.weak_entity();
        let dirs = self.git.changes.directories;
        let untracked = self.git.changes.show_unversioned;
        let dialog = self.settings.preferences.commit_dialog;
        let options = shell::trigger("change-view", tr("view.options"))
            .size(px(26.))
            .px_0()
            .child(ui::icon("icons/show.svg"))
            .dropdown_menu(move |menu, _, cx| {
                let tree = root.clone();
                let visibility = root.clone();
                let new_list = root.clone();
                let menu = menu
                    .item(Item::new(tr("changes.directories")).checked(dirs).on_click(move |_, _, cx| {
                        let _ = tree.update(cx, |this, cx| {
                            this.change_view_options("commit", |s| s.preferences.group_changes = !dirs, cx);
                        });
                    }))
                    .item(
                        Item::new(tr("changes.show.untracked"))
                            .checked(untracked)
                            .on_click(move |_, _, cx| {
                                let _ = visibility.update(cx, |this, cx| {
                                    this.change_view_options("commit", |s| s.preferences.show_unversioned = !untracked, cx);
                                });
                            }),
                    )
                    .separator()
                    .item(Item::new(tr("list.new")).on_click(move |_, window, cx| {
                        let _ = new_list.update(cx, |this, cx| this.new_changelist(window, cx));
                    }));
                let mode = root.clone();
                Self::patch_menu(menu, &root, cx)
                    .separator()
                    .item(
                        Item::new(preferences::tr("commitDialog"))
                            .checked(dialog)
                            .on_click(move |_, _, cx| {
                                let _ = mode.update(cx, |this, cx| {
                                    this.change_view_options("commit", |s| s.preferences.commit_dialog = !dialog, cx);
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
                ui::action("changes-rollback", "icons/undo.svg", tr("rollback.menu"), false)
                    .when(!self.git.rollback_available(), |button| button.opacity(0.4))
                    .on_click(cx.listener(|this, _, window, cx| this.begin_rollback(window, cx))),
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
                ui::action("changes-shelve", "icons/shelve.svg", tr("shelf"), false).on_click(cx.listener(|this, _, window, cx| {
                    this.close_commit_dialog(window, cx);
                    this.set_surface(Surface::Shelf, cx);
                })),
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
                                this.change_scroll().scroll_to_item(row, ScrollStrategy::Center);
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

    fn included_legend(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let compact = self.git.changes.compact;
        let mut legend = div().absolute().right_0().flex().items_center().whitespace_nowrap();
        let mut labels = Vec::new();
        for (count, (key, symbol, color)) in self.git.changes.included.into_iter().zip([
            ("changes.added", "+", ui::success()),
            ("changes.modified", "*", ui::link()),
            ("changes.deleted", "-", ui::muted()),
        ]) {
            if count == 0 {
                continue;
            }
            if !labels.is_empty() {
                legend = legend.child("   ");
            }
            let full = format!("{count} {}", tr(key));
            let text = if compact { format!("{symbol}{count}") } else { full.clone() };
            legend = legend.child(div().text_color(rgb(color)).child(text));
            labels.push(full);
        }
        let container = div().relative().flex_1().h_full().min_w_0().flex().items_center().overflow_hidden();
        if labels.is_empty() {
            return container.into_any_element();
        }
        let full = labels.join("   ");
        let font = cx.text_system().resolve_font(&gpui::font(ui::font()));
        let required: f32 = full
            .chars()
            .map(|ch| f32::from(cx.text_system().layout_width(font, px(ui::body()), ch)))
            .sum();
        let owner = cx.weak_entity();
        container
            .id("commit-included-count")
            .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
            .child(legend)
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let narrow = f32::from(bounds.size.width) < required;
                        if compact != narrow {
                            window.on_next_frame(move |_, cx| {
                                let _ = owner.update(cx, |root, cx| {
                                    root.git.changes.compact = narrow;
                                    cx.notify();
                                });
                            });
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    fn change_scroll(&self) -> &UniformListScrollHandle {
        self.commit_dialog.as_ref().map_or(&self.status_scroll, |dialog| &dialog.scroll)
    }

    pub(super) fn commit_dialog_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let form = div()
            .id("commit-dialog")
            .flex()
            .flex_col()
            .w(px(760.))
            .h(px(680.))
            .max_w(gpui::relative(0.95))
            .max_h(gpui::relative(0.92))
            .bg(rgb(ui::panel()))
            .rounded(px(8.))
            .shadow_xl()
            .border_1()
            .border_color(rgb(ui::palette().outline))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .h(px(38.))
                    .pl(px(13.))
                    .pr(px(7.))
                    .border_b_1()
                    .border_color(rgb(ui::border()))
                    .child(div().font_weight(gpui::FontWeight::BOLD).child(commit::label("dialog.title")))
                    .child(
                        ui::action("close-commit", "icons/close.svg", tr("close"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.close_commit_dialog(window, cx))),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.commit_content(true, cx)));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(gpui::rgba(0x00000044))
            .flex()
            .items_center()
            .justify_center()
            .child(form)
            .into_any_element()
    }

    pub(super) fn commit_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        self.commit_content(false, cx)
    }

    fn commit_content(&self, modal: bool, cx: &mut Context<Self>) -> AnyElement {
        let dialog = self.commit_dialog.as_ref().filter(|_| modal);
        let scroll = dialog.map_or(&self.status_scroll, |d| &d.scroll);
        let wheel = dialog.map_or(&self.status_wheel, |d| &d.wheel);
        let launcher = self.settings.preferences.commit_dialog && !modal;
        let rows = uniform_list(
            if modal { "dialog-change-list" } else { "commit-change-list" },
            self.git.change_count(),
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                let focused = this.commit_dialog.is_some() == modal && this.focus_handle.is_focused(window);
                range.map(|pos| this.change_row(pos, focused, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(scroll)
        .h_full();
        let owner = cx.weak_entity();
        let recent = self.git.recent_messages.entries.clone();
        let history = shell::trigger("commit-history", tr("changes.recent"))
            .px_0()
            .size(px(26.))
            .child(ui::icon("icons/history.svg"));
        let history = if recent.is_empty() {
            history.opacity(0.4).into_any_element()
        } else {
            history
                .dropdown_menu(move |mut menu, _, _| {
                    for message in recent.iter() {
                        let owner = owner.clone();
                        let message = message.clone();
                        let preview = message.split_whitespace().collect::<Vec<_>>().join(" ");
                        let mut title = preview.chars().take(72).collect::<String>();
                        if title.len() < preview.len() {
                            title.push('…');
                        }
                        menu = menu.item(Item::new(title).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.git.write_message = message.clone();
                                if let Some(dialog) = &mut this.commit_dialog {
                                    dialog.error = None;
                                }
                                this.focus_commit = true;
                                cx.notify();
                            });
                        }));
                    }
                    menu
                })
                .into_any_element()
        };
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
                    .child(wheel.list(scroll))
                    .child(Scrollbar::vertical(scroll).viewport_from_layout()),
            )
            .when(self.git.recovery.active(), |el| el.child(self.recovery_controls(cx)))
            .when(launcher && !self.git.recovery.active(), |el| {
                if remote {
                    return el.child(self.remote_controls(cx));
                }
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_none()
                        .px(px(13.))
                        .py(px(9.))
                        .border_t_1()
                        .border_color(rgb(ui::border()))
                        .child(
                            ui::button("open-commit-dialog", commit::label("dialog.open"), true)
                                .on_click(cx.listener(|this, _, window, cx| this.open_commit_editor(window, cx))),
                        )
                        .child(div().flex_1())
                        .child(
                            ui::action("commit-preferences", "icons/settings.svg", tr("settings"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.open_settings("commit", cx))),
                        ),
                )
            })
            .when(!launcher && !self.git.recovery.active(), |el| {
                el.child(self.pane_split("split-message", ui::SplitHandle::Message, cx))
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
                            .child(history)
                            .child(self.included_legend(cx)),
                    )
                    .child(self.commit_message_field(cx))
                    .when_some(
                        dialog
                            .and_then(|d| d.error.as_ref())
                            .filter(|(revision, _)| *revision == self.git.status_revision),
                        |el, (_, error)| {
                            el.child(
                                div()
                                    .id("commit-error")
                                    .max_h(px(60.))
                                    .overflow_y_scroll()
                                    .px(px(13.))
                                    .pb_1()
                                    .text_color(rgb(ui::palette().error))
                                    .whitespace_normal()
                                    .child(error.clone()),
                            )
                        },
                    )
                    .when_some(
                        commit::inspection(&self.git.write_message, &self.settings.preferences),
                        |el, issue| el.child(self.inspection_notice(issue, cx)),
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
                                .when(modal, |row| row.child(div().flex_1()))
                                .child(
                                    ui::button(
                                        "workspace-commit-button",
                                        if amend { commit::label("amend.action") } else { tr("commit") },
                                        true,
                                    )
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .h(px(ui::metrics::FIELD))
                                    .px(px(11.))
                                    .min_w(px(73.))
                                    .rounded(px(ui::metrics::FIELD_RADIUS))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_commit(false, window, cx);
                                    })),
                                )
                                .child(
                                    ui::button(
                                        "workspace-commit-push",
                                        if amend { commit::label("amend.push") } else { tr("changes.push") },
                                        false,
                                    )
                                    .h(px(ui::metrics::FIELD))
                                    .px(px(12.))
                                    .min_w(px(140.))
                                    .bg(rgb(ui::panel()))
                                    .rounded(px(ui::metrics::FIELD_RADIUS))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_commit(true, window, cx);
                                    })),
                                )
                                .when(modal, |row| {
                                    row.child(
                                        ui::button("cancel-commit-dialog", tr("cancel"), false)
                                            .on_click(cx.listener(|this, _, window, cx| this.close_commit_dialog(window, cx))),
                                    )
                                })
                                .when(!modal, |row| row.child(div().flex_1()))
                                .child(
                                    ui::action("commit-settings", "icons/settings.svg", tr("settings"), false)
                                        .on_click(cx.listener(|this, _, _, cx| this.open_settings("commit", cx))),
                                ),
                        )
                    })
            })
            .relative()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded_b(px(ui::metrics::ISLAND))
                    .border_x_1()
                    .border_b_1()
                    .border_color(gpui::rgba((ui::chrome() << 8) | 0x80)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel_with(entries: &[(char, char, &str)]) -> GitPanel {
        let mut panel = GitPanel::empty();
        for &(index, worktree, path) in entries {
            panel.status.push(StatusEntry {
                index,
                worktree,
                path: path.into(),
                original_path: None,
            });
        }
        panel.rebuild_status_groups();
        panel
    }

    const TOGGLE: Select = Select::Extend {
        range: false,
        toggle: true,
    };

    #[test]
    fn m5_commit_needs_an_index_change_and_nonblank_message() {
        let mut panel = panel_with(&[(' ', 'M', "edited"), ('?', '?', "local")]);
        panel.write_message = "Draft".into();
        assert_eq!(panel.commit_problem(), Some(commit::label("empty.selection")));
        panel.status[0].index = 'M';
        panel.count_included();
        assert_eq!(panel.commit_problem(), None);
        panel.write_message = " \t\n".into();
        assert_eq!(panel.commit_problem(), Some(commit::label("empty.message")));
    }
    const RANGE: Select = Select::Extend {
        range: true,
        toggle: false,
    };

    #[test]
    fn m5_rollback_group_keeps_only_unstaged_tracked_changes() {
        let mut panel = panel_with(&[
            ('M', ' ', "staged"),
            ('M', 'M', "both"),
            (' ', 'D', "deleted"),
            ('U', 'U', "conflict"),
            ('?', '?', "local"),
        ]);
        panel.select_change(0);
        assert_eq!(panel.rollback_paths().unwrap(), ["both", "deleted"]);
        panel.select_change(2);
        assert!(panel.rollback_paths().is_none());
        panel.select_change(5);
        assert!(panel.rollback_paths().is_none());
        panel.select_change(1);
        assert_eq!(panel.rollback_paths().unwrap(), ["both"]);
        panel.remote_running = true;
        assert!(panel.rollback_paths().is_none());
    }

    #[test]
    fn m5_patch_selection_includes_rename_sources_and_rejects_mixed_groups() {
        let mut panel = panel_with(&[('R', ' ', "new"), (' ', 'M', "other"), ('U', 'U', "conflict"), ('?', '?', "local")]);
        panel.status[0].original_path = Some("old".into());
        panel.select_change(2);
        assert_eq!(panel.patch_paths().unwrap(), ["old", "new"]);
        panel.select_rows(3, RANGE);
        assert_eq!(panel.patch_paths().unwrap(), ["old", "new", "other"]);
        panel.select_rows(1, TOGGLE);
        assert!(panel.patch_paths().is_none());
        panel.select_rows(1, TOGGLE);
        panel.select_rows(4, TOGGLE);
        assert!(panel.patch_paths().is_none());
    }

    #[test]
    fn m5_project_status_refresh_keeps_the_active_path_and_drops_missing_files() {
        let mut panel = panel_with(&[(' ', 'M', "src/one"), (' ', 'M', "src/two"), ('?', '?', "old")]);
        panel.select_change(2);
        let selected = panel.selected_status_path().unwrap();
        let next = panel_with(&[(' ', 'M', "src/two"), (' ', 'M', "src/one"), ('?', '?', "new")]);
        panel.install_status(next.status.clone());
        assert_eq!(panel.selected_status_path().as_deref(), Some(selected.as_str()));
        assert_eq!(panel.status_by_path.get(&selected), panel.status_selected.as_ref());
        assert!(!panel.status_by_path.contains_key("old"));
        assert_eq!(panel.status_by_path["new"], 2);
        panel.install_status(vec![]);
        assert!(panel.status_by_path.is_empty());
        assert!(panel.selected_status_path().is_none());
    }

    #[test]
    fn m3_change_ranges_shrink_and_preserve_the_anchor_after_reordering() {
        let mut panel = panel_with(&[(' ', 'M', "a"), ('M', ' ', "b"), (' ', 'M', "c"), (' ', 'D', "d")]);
        panel.select_change(4);
        panel.select_rows(2, RANGE);
        assert_eq!(panel.selected_changes(), [1, 2, 3]);
        panel.select_rows(3, RANGE);
        assert_eq!(panel.selected_changes(), [2, 3]);
        panel.select_rows(1, TOGGLE);
        panel.select_rows(3, Select::Preserve);
        assert_eq!(panel.selected_changes(), [0, 2, 3]);
        panel.update_changes(|panel| {
            panel.status.remove(1);
            panel.status.reverse();
            panel.rebuild_status_groups();
        });
        assert_eq!(panel.changes.cursor, 2);
        assert_eq!(panel.changes.anchor, 1);
        assert_eq!(panel.status_selected, Some(1));
        panel.select_rows(2, RANGE);
        assert_eq!(panel.selected_changes(), [1, 2]);
        panel.select_rows(1, TOGGLE);
        panel.select_rows(2, TOGGLE);
        assert!(panel.selected_changes().is_empty());
    }

    #[test]
    fn m3_selection_omits_hidden_rows_and_deduplicates_nested_folders() {
        let mut panel = panel_with(&[
            ('A', 'M', "src/a"),
            ('D', ' ', "src/sub/b"),
            ('U', 'U', "src/c"),
            ('M', 'D', "src2/d"),
            ('?', '?', "src/e"),
        ]);
        assert_eq!(panel.changes.included, [1, 1, 1]);
        panel.changes.directories = true;
        panel.all_changes(true);
        panel.select_change(1);
        panel.select_rows(3, RANGE);
        assert_eq!(panel.selected_changes(), [0, 1, 2]);
        assert!(!panel.can_include(&panel.selected_changes()));
        panel.select_rows(panel.change_count() - 1, TOGGLE);
        assert_eq!(panel.selected_changes(), [0, 1, 2, 4]);
        panel.update_changes(|panel| {
            panel.changes.show_unversioned = false;
            panel.rebuild_change_tree();
        });
        assert_eq!(panel.selected_changes(), [0, 1, 2]);
    }

    #[test]
    fn m3_partial_file_checks_include_the_rest_only_when_targeted_alone() {
        let panel = panel_with(&[('M', 'M', "partial"), ('M', ' ', "complete"), (' ', 'M', "new")]);
        assert!(checked(&panel.status[0]));
        assert!(!fully_included(&panel.status[0]));
        assert!(fully_included(&panel.status[1]));
        assert!(panel.can_include(&[0]));
        assert!(!panel.can_include(&[0, 1]));
        assert!(panel.can_include(&[0, 2]));
        assert!(!can_add(&panel.status[0], 2));
    }

    #[test]
    fn m3_batch_staging_keeps_partial_contents_and_follows_files_between_groups() {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let repo = Fixture(create_fixture().unwrap());
        fixture_git(&repo.0, &["add", "notes.txt"]).unwrap();
        std::fs::write(repo.0.join("notes.txt"), "keep this out of the index\n").unwrap();
        std::fs::write(repo.0.join("other.txt"), "do not include\n").unwrap();
        let mut panel = GitPanel::empty();
        panel.repo_path = repo.0.clone();
        panel.session = Some(RepositorySession::open(&repo.0).unwrap());
        panel.refresh();
        panel.all_changes(true);
        panel.select_change(1);
        panel.select_rows(4, TOGGLE);
        panel.check_selection(None);
        assert_eq!(panel.changes.included, [1, 1, 0], "{:?}", panel.last_write_note);
        assert_eq!(panel.changes.selection.iter().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(panel.changes.cursor, 2);
        let data = std::process::Command::new("git")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .current_dir(&repo.0)
            .args(["show", ":notes.txt"])
            .output()
            .unwrap();
        assert!(data.status.success());
        assert_eq!(String::from_utf8(data.stdout).unwrap().lines().last(), Some("delta"));
        panel.check_selection(None);
        assert_eq!(panel.changes.included, [0, 0, 0]);
        assert_eq!(panel.changes.selection.iter().collect::<Vec<_>>(), [1, 4]);
        fixture_git(&repo.0, &["diff", "--cached", "--exit-code"]).unwrap();
    }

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
