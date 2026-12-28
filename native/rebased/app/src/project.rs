//! Project tool window, file previews and change diffs.
use super::*;
use gpui::{
    component::{menu::PopupMenuItem as Item, scroll::Scrollbar},
    AnyElement, ClipboardItem,
};
use project_editor::{FileEditor, Leave};
use rebased_core::project::{preview_for_tab, DirectoryCache, EntryKind, Preview, ProjectTree};
use std::collections::BTreeSet;
use ui::{message as tr, metrics as m, ContextMenuExt};

#[derive(Default)]
pub(super) struct ProjectView {
    tree: ProjectTree,
    expanded: BTreeSet<PathBuf>,
    expand_all: bool,
    scratch_root: PathBuf,
    widest: usize,
    selected: usize,
    reveal: Option<PathBuf>,
    query: String,
    scan: Option<gpui::Task<()>>,
    scroll: UniformListScrollHandle,
    tree_wheel: wheel::Wheel,
    pub(super) active: FileTab,
    pub(super) inactive: Vec<FileTab>,
    pub(super) tab_index: usize,
    pub(super) tab_scroll: [ScrollHandle; 2],
    pub(super) leave: Option<Leave>,
    return_to_diff: bool,
}

pub(super) mod image_view;
mod tabs;
pub(super) use tabs::CloseTabs;

#[derive(Default)]
pub(super) struct FileTab {
    pub(super) right: bool,
    front: bool,
    read: Option<gpui::Task<()>>,
    pub(super) change: bool,
    pub(super) confirmed: bool,
    preview_wheel: wheel::Wheel,
    lines: UniformListScrollHandle,
    pub(crate) file: Option<PathBuf>,
    pub(crate) diff: Option<rebased_core::RowPage>,
    content: Option<Result<Preview, String>>,
    picture: Option<image_view::Picture>,
    parked_image: Option<image_view::View>,
    pub(crate) editor: Option<FileEditor>,
    pub(crate) pending: Option<rebased_core::project::Document>,
    line: usize,
    pub(super) jump: Option<usize>,
}

impl FileTab {
    pub(super) fn reader_size(&self) -> Option<(usize, usize)> {
        let Some(Ok(Preview::Text { file, truncated: false })) = &self.content else {
            return None;
        };
        Some((file.byte_len(), file.line_count()))
    }
}

pub(super) fn git_path(path: &Path) -> Option<String> {
    if path.is_absolute() {
        return None;
    }
    path.components()
        .map(|component| component.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

fn find_name(tree: &ProjectTree, start: usize, query: &str, forward: bool) -> Option<usize> {
    let count = tree.rows.len();
    let query = query.to_lowercase();
    (0..count)
        .map(|n| {
            if forward {
                (start + n) % count
            } else {
                (start + count - n) % count
            }
        })
        .find(|&i| {
            tree.rows[i]
                .path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().to_lowercase().contains(&query))
        })
}

impl RootView {
    pub(super) fn project_path(&self) -> Option<&Path> {
        if self.surface == Surface::ProjectFile {
            self.project.active.file.as_deref()
        } else {
            self.project.tree.rows.get(self.project.selected).map(|entry| entry.path.as_path())
        }
    }

    pub(super) fn project_selection(&self) -> Option<PathBuf> {
        let entry = self.project.tree.rows.get(self.project.selected)?;
        if entry.directory() {
            Some(entry.path.clone())
        } else {
            entry.path.parent().map(Path::to_path_buf)
        }
    }
    pub(super) fn expand_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project.expand_all = true;
        self.select_project(0, window, cx);
        self.scan_project(false, cx);
    }
    pub(super) fn project_created(&mut self, path: PathBuf, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        if path.is_absolute() {
            self.project.expanded.insert(self.project.scratch_root.clone());
        } else {
            self.project.expanded.extend(path.ancestors().skip(1).map(Path::to_owned));
        }
        self.project.query.clear();
        self.project.reveal = Some(path.clone());
        self.scan_project(true, cx);
        if !folder {
            self.open_project_file(path, window, cx);
        }
    }

    pub(super) fn ensure_project(&mut self, cx: &mut Context<Self>) {
        if self.project.tree.rows.is_empty() && self.project.scan.is_none() && self.git.session.is_some() {
            self.project.expanded.insert(PathBuf::new());
            self.scan_project(false, cx);
        }
    }

    fn scan_project(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if self.git.session.is_none() {
            return;
        }
        let repo = self.git.repo_path.clone();
        let expanded = self.project.expanded.clone();
        let all = std::mem::take(&mut self.project.expand_all);
        let show_hidden = self.settings.preferences.show_hidden;
        let masks = self.settings.preferences.file_masks();
        let scratch = project_new::scratch_root(&self.settings_path);
        self.project.scratch_root = scratch.clone();
        let cache = if fresh {
            DirectoryCache::default()
        } else {
            self.project.tree.cache.clone()
        };
        self.project.scan = Some(cx.spawn(async move |owner, cx| {
            let tree = cx
                .background_executor()
                .spawn(async move {
                    let mut tree = ProjectTree::read_filtered(&repo, &expanded, cache, show_hidden, all, &masks);
                    let open = all || expanded.contains(&scratch);
                    project_new::append_scratches(&mut tree, scratch, open);
                    tree
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                let view = &mut this.project;
                let reveal = view.reveal.take();
                let chosen = reveal
                    .as_deref()
                    .or_else(|| view.tree.rows.get(view.selected).map(|e| e.path.as_path()));
                view.selected = chosen.map_or(0, |path| tree.nearest(path));
                this.git.project_files = tree
                    .rows
                    .iter()
                    .filter(|e| e.kind == EntryKind::File)
                    .filter_map(|e| git_path(&e.path))
                    .take(300)
                    .collect();
                if all {
                    view.expanded = tree.loaded_directories();
                    view.expanded.insert(view.scratch_root.clone());
                }
                view.widest = tree
                    .rows
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, entry)| {
                        if entry.path.as_os_str().is_empty() {
                            return this.git.repo_path.as_os_str().len() + this.git.repo_path.file_name().unwrap_or_default().len();
                        }
                        let depth = if entry.path.is_absolute() {
                            1
                        } else {
                            entry.path.components().count()
                        };
                        depth * 3 + entry.path.file_name().unwrap_or_default().len()
                    })
                    .map_or(0, |(i, _)| i);
                view.tree = tree;
                view.scan = None;
                if reveal.is_some() {
                    view.scroll.scroll_to_item(view.selected, ScrollStrategy::Center);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn refresh_project(&mut self, cx: &mut Context<Self>) {
        if !self.project.tree.rows.is_empty() || self.project.scan.is_some() {
            self.scan_project(true, cx);
        }
        if self.project.active.editor.is_some() || self.project.active.pending.is_some() {
            return;
        }
        if let Some(file) = self.project.active.file.clone() {
            if self.project.active.change {
                if let Some(path) = git_path(&file) {
                    self.read_change_diff(path, cx);
                }
            } else {
                self.read_project_file(file, cx);
            }
        }
    }

    pub(super) fn locate_project_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.project.active.file.clone() {
            if path.is_absolute() {
                self.project.expanded.insert(self.project.scratch_root.clone());
            } else {
                self.project.expanded.extend(path.ancestors().skip(1).map(Path::to_owned));
            }
            self.project.reveal = Some(path);
            self.project.query.clear();
            self.workspace_selected(WorkspacePanelKind::Project, window, cx);
            self.scan_project(true, cx);
        }
    }

    pub(super) fn collapse_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project.expanded.clear();
        self.project.expanded.insert(PathBuf::new());
        self.select_project(0, window, cx);
        self.scan_project(false, cx);
    }

    fn select_project(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.project.selected = index.min(self.project.tree.rows.len().saturating_sub(1));
        self.project.reveal = None;
        self.project.query.clear();
        self.surface = Surface::Project;
        self.log_focused = false;
        self.input = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn activate_project(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_project(index, window, cx);
        let Some(entry) = self.project.tree.rows.get(index) else { return };
        let path = entry.path.clone();
        if entry.directory() {
            let retry = self.project.tree.errors.contains_key(&path);
            if retry || !self.project.expanded.remove(&path) {
                self.project.expanded.insert(path);
            }
            self.scan_project(false, cx);
        } else {
            self.open_project_file(path, window, cx);
        }
    }

    pub(super) fn open_project_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_project_tab(path, false, window, cx);
    }

    pub(super) fn read_project_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let repo = self.git.repo_path.clone();
        let renderer = cx.svg_renderer();
        let target = Some(path.clone());
        let (repo, path) = if path.is_absolute() && path.parent() == Some(self.project.scratch_root.as_path()) {
            (
                self.project.scratch_root.clone(),
                PathBuf::from(path.file_name().unwrap_or_default()),
            )
        } else {
            (repo, path)
        };
        let Some(tab) = self.project.all_tabs_mut().find(|t| !t.change && t.file == target) else {
            return;
        };
        tab.editor = None;
        tab.pending = None;
        let previous = tab.parked_image.take().or_else(|| tab.picture.take().map(|pic| pic.snapshot()));
        tab.diff = None;
        tab.content = None;
        tab.read = Some(cx.spawn(async move |owner, cx| {
            let (data, document, image) = cx
                .background_executor()
                .spawn(async move {
                    let mut data = preview_for_tab(&repo, &path).map_err(|e| e.to_string());
                    let image = match &mut data {
                        Ok(Preview::Image(raster)) => image_view::Decoded::read(raster, renderer),
                        _ => None,
                    };
                    let document = data
                        .as_ref()
                        .ok()
                        .and_then(|view| rebased_core::project::Document::from_preview(&repo, &path, view));
                    (document.is_none().then_some(data), document, image)
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                let Some(tab) = this.project.all_tabs_mut().find(|t| !t.change && t.file == target) else {
                    return;
                };
                if let Some(Ok(Preview::Text { file, .. })) = &data {
                    tab.line = tab.jump.take().unwrap_or(tab.line).min(file.line_count().saturating_sub(1));
                    tab.lines.scroll_to_item(tab.line, ScrollStrategy::Center);
                }
                tab.pending = document;
                tab.picture = image.map(|decoded| image_view::Picture::new(decoded, previous, cx));
                tab.content = data;
                tab.read = None;
                this.project.trim_images(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn project_speed_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        let view = &mut self.project;
        let count = view.tree.rows.len();
        if count != 0 && !view.query.is_empty() {
            let start = (view.selected as isize + delta).rem_euclid(count as isize) as usize;
            if let Some(hit) = find_name(&view.tree, start, &view.query, delta >= 0) {
                view.selected = hit;
                view.scroll.scroll_to_item(hit, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    pub(super) fn project_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !matches!(self.surface, Surface::Project | Surface::ProjectFile) {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if self.surface == Surface::Project && key == "insert" && mods.alt {
            self.new_project_entry(project_new::Kind::File, window, cx);
            return true;
        }
        if self.shortcut_action(event, cx) == Some("menu.reload") {
            self.refresh_project(cx);
            return true;
        }
        if self.surface == Surface::ProjectFile && self.image_key(event, cx) {
            return true;
        }
        if key == "tab" || mods.alt {
            return false;
        }
        if mods.secondary(cx) && key == "c" {
            if let Some(path) = self.project_path() {
                let text = if mods.shift {
                    self.git.repo_path.join(path)
                } else {
                    path.to_owned()
                };
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string_lossy().into_owned()));
            }
            return true;
        }
        if mods.control || mods.platform {
            return false;
        }
        let delta = match key {
            "down" => Some(1),
            "up" => Some(-1),
            "pagedown" => Some(20),
            "pageup" => Some(-20),
            "home" => Some(isize::MIN),
            "end" => Some(isize::MAX),
            _ => None,
        };
        if self.surface == Surface::ProjectFile {
            if key == "escape" && self.panel_visible(WorkspacePanelKind::Project, cx) {
                self.workspace_selected(WorkspacePanelKind::Project, window, cx);
            } else if let (Some(delta), Some(Ok(Preview::Text { file, .. }))) = (delta, &self.project.active.content) {
                self.project.active.line = self
                    .project
                    .active
                    .line
                    .saturating_add_signed(delta)
                    .min(file.line_count().saturating_sub(1));
                self.project
                    .active
                    .lines
                    .scroll_to_item(self.project.active.line, ScrollStrategy::Center);
                cx.notify();
            }
            return true;
        }
        let index = self.project.selected;
        let Some(entry) = self.project.tree.rows.get(index) else {
            return true;
        };
        let folder = entry.directory();
        let open = folder && self.project.expanded.contains(&entry.path);
        match key {
            "escape" if !self.project.query.is_empty() => {
                self.project.query.clear();
                cx.notify();
            }
            "escape" => {
                let focus = if self.panel_visible(self.project.file_panel(), cx) {
                    self.project.file_panel()
                } else if self.panel_visible(WorkspacePanelKind::Diff, cx) {
                    WorkspacePanelKind::Diff
                } else {
                    WorkspacePanelKind::Log
                };
                self.workspace_selected(focus, window, cx);
            }
            "enter" | "f4" => self.activate_project(index, window, cx),
            "right" if folder && !open => self.activate_project(index, window, cx),
            "left" if open => self.activate_project(index, window, cx),
            "left" => {
                if let Some(parent) = entry.path.parent() {
                    self.project.selected = self.project.tree.nearest(parent);
                }
            }
            "right" => {
                if open
                    && self
                        .project
                        .tree
                        .rows
                        .get(index + 1)
                        .is_some_and(|child| child.path.parent() == Some(&entry.path))
                {
                    self.project.selected += 1;
                }
            }
            "backspace" => {
                self.project.query.pop();
                self.project_speed_search(0, cx);
                return true;
            }
            "up" | "down" if !self.project.query.is_empty() => {
                self.project_speed_search(delta.unwrap(), cx);
                return true;
            }
            _ if delta.is_some() => {
                self.project.selected = index.saturating_add_signed(delta.unwrap()).min(self.project.tree.rows.len() - 1)
            }
            _ => {
                let text = event.keystroke.key_char.as_deref().unwrap_or(key);
                if text.chars().count() == 1 && !text.chars().any(char::is_control) {
                    self.project.query.push_str(text);
                    self.project_speed_search(0, cx);
                }
                return true;
            }
        }
        self.project.scroll.scroll_to_item(self.project.selected, ScrollStrategy::Center);
        cx.notify();
        true
    }

    fn project_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.project.tree.rows.get(index) else {
            return div().h(px(ui::tree_row())).into_any_element();
        };
        let path = &entry.path;
        let root = path.as_os_str().is_empty();
        let scratch = path == &self.project.scratch_root;
        let name = if scratch {
            std::ffi::OsStr::new(tr("project.scratches"))
        } else if root {
            self.git.repo_path.file_name().unwrap_or(self.git.repo_path.as_os_str())
        } else {
            path.file_name().unwrap_or_default()
        }
        .to_string_lossy()
        .into_owned();
        let full = self.git.repo_path.join(path).to_string_lossy().into_owned();
        let relative = git_path(path);
        let git_file = relative.clone().filter(|_| !scratch && entry.kind == EntryKind::File);
        let depth = if scratch {
            0
        } else if path.is_absolute() {
            1
        } else {
            path.components().count()
        };
        let folder = entry.directory();
        let expanded = folder && self.project.expanded.contains(path);
        let p = ui::palette();
        let selected = index == self.project.selected;
        let error = self.project.tree.errors.get(path);
        let color = if error.is_some() {
            p.error
        } else {
            relative
                .as_ref()
                .and_then(|key| self.git.status_by_path.get(key).and_then(|&i| self.git.status.get(i)))
                .map_or_else(|| ui::project_color(folder, scratch || path.is_absolute()), ui::status_color)
        };
        let tip = error.map_or_else(|| full.clone(), |reason| format!("{full}\n{reason}"));
        let action = cx.weak_entity();
        let target = path.clone();
        let history = cx.weak_entity();
        let copy = relative.clone().unwrap_or_else(|| path.to_string_lossy().into_owned());
        let log = cx.weak_entity();
        let mut toggle = div().id(("project-toggle", index)).size(px(16.)).flex_none();
        if folder && (!scratch || expanded || self.project.tree.errors.contains_key(path)) {
            toggle = toggle
                .cursor_pointer()
                .child(ui::icon(if expanded {
                    "icons/chevronDown.svg"
                } else {
                    "icons/chevronRight.svg"
                }))
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if ev.click_count() < 2 {
                        this.activate_project(index, window, cx);
                    }
                }));
        }
        div()
            .id(("project-row", index))
            .flex()
            .items_center()
            .h(px(ui::tree_row()))
            .w_full()
            .rounded(px(4.))
            .pl(px(if self.settings.preferences.tree_guides {
                0.
            } else {
                depth as f32 * 19.
            }))
            .when(self.settings.preferences.tree_guides, |el| {
                el.children((0..depth).map(|_| {
                    div()
                        .flex_none()
                        .w(px(19.))
                        .h_full()
                        .pl(px(8.))
                        .child(div().h_full().w(px(1.)).bg(rgb(p.outline)))
                }))
            })
            .pr_1()
            .gap_0()
            .overflow_hidden()
            .text_size(px(ui::body()))
            .text_color(rgb(color))
            .when(selected, |el| {
                el.bg(rgb(if self.surface == Surface::Project {
                    p.selection
                } else {
                    p.inactive
                }))
            })
            .when(!selected, |el| el.hover(move |s| s.bg(rgb(p.hover))))
            .child(div().w(px(21.)).flex_none().child(toggle))
            .child(div().w(px(19.)).flex_none().child(if scratch {
                ui::file_type("scratches")
            } else if folder {
                ui::folder()
            } else {
                ui::file_type(&name)
            }))
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .when(root, |el| el.font_weight(gpui::FontWeight::BOLD))
                    .child(name),
            )
            .when(root, |el| {
                el.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(ui::body()))
                        .ml(px(6.))
                        .text_color(rgb(ui::secondary()))
                        .child(self.git.repo_path.to_string_lossy().into_owned()),
                )
            })
            .when(entry.kind == EntryKind::Link, |el| {
                el.child(div().text_color(rgb(p.muted)).child(tr("project.link")))
            })
            .when(error.is_some(), |el| el.child(div().truncate().child(tr("project.unavailable"))))
            .tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| this.select_project(index, window, cx)),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if event.click_count() == 2
                    || !folder && this.settings.preferences.single_click
                    || matches!(event, gpui::ClickEvent::Keyboard(_))
                {
                    this.activate_project(index, window, cx);
                } else {
                    this.select_project(index, window, cx);
                }
            }))
            .context_menu(move |menu, window, cx| {
                let owner = action.clone();
                let path = target.clone();
                let history = history.clone();
                let log = log.clone();
                let relative = relative.clone();
                let full = full.clone();
                let copy = copy.clone();
                let label = if folder {
                    if expanded {
                        "project.collapse"
                    } else {
                        "project.expand"
                    }
                } else {
                    "project.open"
                };
                let mut menu = menu.item(Item::new(tr(label)).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        if let Some(i) = this.project.tree.rows.iter().position(|e| e.path == path) {
                            this.activate_project(i, window, cx);
                        }
                    });
                }));
                if folder {
                    for kind in [project_new::Kind::File, project_new::Kind::Directory, project_new::Kind::Scratch] {
                        if scratch && kind != project_new::Kind::Scratch {
                            continue;
                        }
                        let root = action.clone();
                        let selected = target.clone();
                        menu = menu.item(Item::new(kind.title()).on_click(move |_, window, cx| {
                            let _ = root.update(cx, |this, cx| {
                                if let Some(i) = this.project.tree.rows.iter().position(|e| e.path == selected) {
                                    this.select_project(i, window, cx);
                                    this.new_project_entry(kind, window, cx);
                                }
                            });
                        }));
                    }
                }
                if let Some(file) = relative.filter(|s| !s.is_empty()) {
                    if !folder {
                        menu = menu.item(Item::new(tr("file.history")).on_click(move |_, window, cx| {
                            let _ = history.update(cx, |this, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.set_surface(Surface::History, cx);
                            });
                        }));
                    }
                    menu = menu.item(Item::new(tr("branch.show")).on_click(move |_, window, cx| {
                        let _ = log.update(cx, |this, cx| {
                            this.git.log_paths_filter = vec![file.clone()];
                            this.git.reload_log_query();
                            this.workspace_selected(WorkspacePanelKind::Log, window, cx);
                        });
                    }));
                }
                let menu = menu
                    .separator()
                    .item(
                        Item::new(tr("copy.path")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(full.clone()))),
                    )
                    .item(
                        Item::new(tr("project.copy.relative"))
                            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))),
                    );
                match &git_file {
                    Some(path) => Self::git_file_menu(menu, &action, vec![path.clone()], window, cx),
                    None => menu,
                }
            })
            .into_any_element()
    }

    pub(super) fn project_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.project;
        let rows = uniform_list(
            "project-tree",
            view.tree.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|i| this.project_row(i, cx)).collect::<Vec<_>>()),
        )
        .track_scroll(&view.scroll)
        .with_width_from_item(Some(view.widest))
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .h_full();
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .pt(px(5.))
            .px(px(13.))
            .bg(rgb(ui::panel()))
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .when(!view.query.is_empty(), |el| {
                let found = find_name(&view.tree, view.selected, &view.query, true).is_some();
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(m::CONTROL))
                        .flex_none()
                        .border_1()
                        .border_color(rgb(if found { ui::accent() } else { ui::error() }))
                        .rounded(px(m::RADIUS))
                        .px_2()
                        .gap_2()
                        .child(ui::icon("icons/search.svg"))
                        .child(div().truncate().child(view.query.clone())),
                )
            });
        if view.tree.rows.is_empty() {
            return panel
                .child(div().p_2().text_color(rgb(ui::muted())).child(tr(if view.scan.is_some() {
                    "project.loading"
                } else {
                    "project.empty"
                })))
                .into_any_element();
        }
        panel
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows)
                    .child(view.tree_wheel.list(&view.scroll))
                    .child(Scrollbar::vertical(&view.scroll).viewport_from_layout())
                    .child(Scrollbar::horizontal(&view.scroll).viewport_from_layout()),
            )
            .into_any_element()
    }

    pub(super) fn open_change_diff(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_project_tab(path.into(), true, window, cx);
    }

    fn read_change_diff(&mut self, path: String, cx: &mut Context<Self>) {
        self.project.active.editor = None;
        self.project.active.pending = None;
        self.project.active.file = Some(path.clone().into());
        self.project.active.picture = None;
        self.project.active.content = None;
        self.project.active.diff = None;
        let root = self.git.repo_path.clone();
        let target = self.project.active.file.clone();
        self.project.active.read = Some(cx.spawn(async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { rebased_core::worktree_unified_diff(&root, &path).map(|patch| paged_rows(&patch, 0, usize::MAX)) })
                .await;
            let _ = owner.update(cx, |this, cx| {
                let Some(tab) = this.project.all_tabs_mut().find(|t| t.change && t.file == target) else {
                    return;
                };
                match result {
                    Ok(page) => tab.diff = Some(page),
                    Err(reason) => tab.content = Some(Err(reason)),
                }
                tab.read = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn change_diff_panel(&self, view: &FileTab, page: &rebased_core::RowPage, cx: &mut Context<Self>) -> AnyElement {
        let unified = self.unified_diff;
        let rows = commit_diff::rows(page, unified);
        let language = self.file_language(view.file.as_deref());
        let mut toolbar = div()
            .bg(rgb(ui::panel()))
            .flex()
            .items_center()
            .gap_1()
            .h(px(m::ACTION_BAR))
            .px_3()
            .flex_none()
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .child(view.file.as_deref().unwrap_or(Path::new("")).to_string_lossy().into_owned()),
            );
        for mode in [false, true] {
            let label = if mode { "diff.unified" } else { "diff.split" };
            toolbar = toolbar.child(
                ui::interactive(label)
                    .px_2()
                    .h(px(28.))
                    .when(unified == mode, |el| el.bg(rgb(ui::selection_dim())))
                    .child(tr(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.unified_diff = mode;
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(rgb(ui::diff().bg))
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .bg(rgb(ui::panel()))
                    .text_color(rgb(ui::muted()))
                    .h(px(28.))
                    .flex_none()
                    .child(div().flex_1().pl_3().child(tr("changes.head")))
                    .child(div().flex_1().pl_3().child(tr("changes.working"))),
            )
            .when(rows.is_empty(), |el| el.child(div().p_3().child(tr("diff.empty"))))
            .child(
                uniform_list(
                    "changes-diff",
                    rows.len(),
                    cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                        range
                            .map(|i| commit_diff::render_row(&rows[i], unified, &language))
                            .collect::<Vec<_>>()
                    }),
                )
                .bg(rgb(ui::diff().bg))
                .track_scroll(&view.lines)
                .flex_1()
                .min_h_0()
                .w_full(),
            )
            .into_any_element()
    }

    pub(super) fn project_file_panel(&mut self, right: bool, cx: &mut Context<Self>) -> AnyElement {
        if let Some(path) = self
            .project
            .front(right)
            .filter(|t| t.parked_image.is_some())
            .and_then(|t| t.file.clone())
        {
            self.read_project_file(path, cx);
        }
        let Some(view) = self.project.front(right) else {
            return div().into_any_element();
        };
        if let Some(editor) = &view.editor {
            return self.project_editor_panel(editor, right, cx);
        }
        if let Some(page) = &view.diff {
            return self.change_diff_panel(view, page, cx);
        }
        let p = ui::palette();
        let container = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .bg(rgb(p.bg))
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    if let Some(index) = this.project.front_index(right) {
                        this.project.activate(index);
                    }
                    window.focus(&this.focus_handle, cx);
                    this.surface = Surface::ProjectFile;
                    this.log_focused = false;
                    cx.notify();
                }),
            );
        if let Some(picture) = &view.picture {
            return container.child(self.image_panel(picture, cx)).into_any_element();
        }
        let note = match &view.content {
            Some(Ok(Preview::Image(_))) => tr("image.invalid").to_owned(),
            None => tr("project.loading").to_owned(),
            Some(Err(reason)) => format!("{}  {reason}", tr("project.read.error")),
            Some(Ok(Preview::Binary { bytes })) => format!("{}  {bytes} B", tr("project.binary")),
            Some(Ok(Preview::Link)) => tr("project.no.follow").to_owned(),
            Some(Ok(Preview::Other)) => tr("project.not.regular").to_owned(),
            Some(Ok(Preview::Text { file, truncated })) => {
                let count = file.line_count();
                let e = ui::editor();
                let gutter = ((count.to_string().len() + 2) as f32 * ui::editor_size() * 0.66).max(48.);
                let list = uniform_list(
                    "project-source",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let Some(tab) = this.project.front(right) else { return Vec::new() };
                        let Some(Ok(Preview::Text { file, .. })) = &tab.content else {
                            return Vec::new();
                        };
                        let language = this.file_language(tab.file.as_deref());
                        range
                            .filter(|&i| i < file.line_count())
                            .map(|i| {
                                let line = file.line(i);
                                let text = ui::source(line.chars().take(4096).collect::<String>(), &language);
                                ui::reader_text(div())
                                    .id(("project-line", i))
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .h(px(ui::reader_height()))
                                    .whitespace_nowrap()
                                    .text_color(rgb(e.fg))
                                    .when(i == tab.line && ui::highlight_line(), |el| el.bg(rgb(e.current)))
                                    .when(ui::show_numbers(), |el| {
                                        el.child(
                                            div()
                                                .w(px(gutter))
                                                .flex_none()
                                                .pr(px(12.))
                                                .text_right()
                                                .bg(rgb(e.gutter))
                                                .text_color(rgb(if i == tab.line { e.active_number } else { e.numbers }))
                                                .child((i + 1).to_string()),
                                        )
                                    })
                                    .child(div().flex_none().child(text))
                                    .when(line.chars().nth(4096).is_some(), |el| el.child("…"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.project.active.line = i;
                                        cx.notify();
                                    }))
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&view.lines)
                .with_width_from_item(Some(file.widest_line()))
                .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
                .h_full();
                let path = view.file.as_deref().unwrap_or(Path::new("")).to_string_lossy().into_owned();
                return container
                    .child(
                        div()
                            .h(px(m::CONTROL))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .text_color(rgb(p.muted))
                            .text_size(px(ui::small()))
                            .child(div().flex_1().truncate().child(path))
                            .when(*truncated, |el| el.child(tr("project.truncated")))
                            .child(
                                div()
                                    .id(("reader-settings", right as usize))
                                    .cursor_pointer()
                                    .text_color(rgb(ui::link()))
                                    .hover(|s| s.underline())
                                    .child(preferences::tr("reader"))
                                    .on_click(cx.listener(|this, _, _, cx| this.open_settings("reader", cx))),
                            )
                            .child(tr("project.read.only")),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .bg(rgb(e.bg))
                            .child(list)
                            .child(view.preview_wheel.list(&view.lines))
                            .child(Scrollbar::vertical(&view.lines).viewport_from_layout()),
                    )
                    .into_any_element();
            }
        };
        container.child(div().p_3().text_color(rgb(p.muted)).child(note)).into_any_element()
    }
}
