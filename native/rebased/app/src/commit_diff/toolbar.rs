use super::*;
use gpui::component::{
    menu::{PopupMenu, PopupMenuItem as Item},
    popover::Popover,
};
use ui::DropdownMenu;

#[derive(Clone, Copy)]
enum Setting {
    Sync,
    Align,
    Expand,
    Numbers,
    Wrap,
    Whitespace,
    Guides,
    Context(u8),
    Ignore(DiffIgnore),
    Highlight(DiffHighlight),
    Unified(bool),
}

fn separator() -> impl IntoElement {
    div().flex_none().mx(px(3.)).h(px(18.)).w(px(1.)).bg(rgb(ui::border()))
}

fn disabled(icon: &'static str) -> AnyElement {
    disabled_at(icon, metrics::LOG_ROW)
}

pub(super) fn disabled_at(icon: &'static str, size: f32) -> AnyElement {
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .opacity(0.4)
        .child(ui::icon(icon))
        .into_any_element()
}

fn difference_count(n: usize, paged: bool) -> String {
    let key = match (n, paged) {
        (1, true) => "diff.count.page.one",
        (_, true) => "diff.count.page.many",
        (1, false) => "diff.count.one",
        (_, false) => "diff.count.many",
    };
    format!("{n} {}", tr(key))
}

impl RootView {
    fn set_diff_option(&mut self, source: Source, setting: Setting, cx: &mut Context<Self>) {
        self.change_view_options(
            "diff",
            move |settings| {
                let numbers = settings.preferences.line_numbers;
                let opts = source.options(settings);
                match setting {
                    Setting::Unified(value) => opts.unified = value,
                    Setting::Expand => opts.expand = !opts.expand,
                    Setting::Sync => opts.sync = !opts.sync,
                    Setting::Wrap => opts.wrap = !opts.wrap,
                    Setting::Guides => opts.guides = !opts.guides,
                    Setting::Whitespace => opts.whitespace = !opts.whitespace,
                    Setting::Numbers => opts.numbers = Some(!opts.numbers.unwrap_or(numbers)),
                    Setting::Context(n) => opts.context = n,
                    Setting::Ignore(mode) => opts.ignore = mode,
                    Setting::Highlight(mode) => opts.highlight = mode,
                    Setting::Align => settings.preferences.align_changes = !settings.preferences.align_changes,
                }
            },
            cx,
        );
    }

    fn diff_gear(&self, doc: &Document, cx: &Context<Self>) -> impl IntoElement + use<> {
        let source = doc.source;
        let view = doc.view.clone();
        let menu = view.menu.borrow().clone();
        let trigger = shell::trigger("diff.settings", tr("diff.settings"))
            .tooltip(self.shortcut_tip("diff.settings", "diff.settings"))
            .size(px(metrics::LOG_ROW))
            .px_0()
            .child(ui::icon("icons/settings.svg"));
        ui::MenuScope::new(
            Popover::new("diff-menu")
                .trigger(trigger)
                .anchor(gpui::Anchor::TopRight)
                .appearance(false)
                .open(menu.is_some())
                .overlay_closable(false)
                .on_open_change(cx.listener(move |this, open: &bool, window, cx| {
                    this.diff_options(source, &view, *open, window, cx);
                }))
                .when_some(menu, |popover, menu| popover.child(menu)),
        )
    }

    fn diff_options(&mut self, source: Source, view: &Rc<Viewer>, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !open {
            view.menu.borrow_mut().take();
            cx.notify();
            return;
        }
        let Some(data) = view.current() else { return };
        let root = cx.weak_entity();
        let opts = data.format.options;
        let align = data.format.align;
        let numbers = opts.numbers.unwrap_or_else(ui::show_numbers);
        let context = self.focus_handle.clone();
        let viewer = Rc::downgrade(view);
        let menu = PopupMenu::build(window, cx, move |mut menu, window, cx| {
            menu = menu.action_context(context.clone());
            for (key, checked, setting) in [
                ("diff.align", align, Setting::Align),
                ("diff.sync", opts.sync, Setting::Sync),
                ("diff.wrap", opts.wrap, Setting::Wrap),
                ("diff.numbers", numbers, Setting::Numbers),
                ("diff.whitespace", opts.whitespace, Setting::Whitespace),
                ("diff.guides", opts.guides, Setting::Guides),
            ] {
                if opts.unified && matches!(setting, Setting::Align | Setting::Sync) {
                    continue;
                }
                let target = root.clone();
                menu = menu.item(Item::new(tr(key)).checked(checked).on_click(move |_, _, cx| {
                    let _ = target.update(cx, |this, cx| this.set_diff_option(source, setting, cx));
                }));
            }
            let target = root.clone();
            let menu = menu.submenu(tr("diff.context"), window, cx, move |mut list, _, _| {
                for count in [0, 1, 2, 3, 4, 5, 10, 20] {
                    let target = target.clone();
                    list = list.item(
                        Item::new(count.to_string())
                            .checked(count == opts.context)
                            .on_click(move |_, _, cx| {
                                let _ = target.update(cx, |this, cx| this.set_diff_option(source, Setting::Context(count), cx));
                            }),
                    );
                }
                list
            });
            let target = root.clone();
            let menu = menu.submenu(tr("diff.ignore"), window, cx, move |mut list, _, _| {
                for (mode, key) in [
                    (DiffIgnore::None, "diff.policy.none"),
                    (DiffIgnore::Trim, "diff.ignore.trim"),
                    (DiffIgnore::Whitespaces, "diff.ignore.whitespaces"),
                    (DiffIgnore::EmptyLines, "diff.ignore.empty"),
                ] {
                    let target = target.clone();
                    list = list.item(Item::new(tr(key)).checked(opts.ignore == mode).on_click(move |_, _, cx| {
                        let _ = target.update(cx, |this, cx| this.set_diff_option(source, Setting::Ignore(mode), cx));
                    }));
                }
                list
            });
            let target = root.clone();
            let viewer = viewer.clone();
            let menu = menu.submenu(tr("diff.highlight"), window, cx, move |mut list, _, _| {
                for (mode, key) in [
                    (DiffHighlight::Lines, "diff.highlight.lines"),
                    (DiffHighlight::Words, "diff.highlight.words"),
                    (DiffHighlight::Split, "diff.highlight.split"),
                    (DiffHighlight::Characters, "diff.highlight.characters"),
                    (DiffHighlight::Off, "diff.policy.none"),
                ] {
                    let target = target.clone();
                    let viewer = viewer.clone();
                    list = list.item(Item::new(tr(key)).checked(opts.highlight == mode).on_click(move |_, _, cx| {
                        let _ = target.update(cx, |this, cx| {
                            if let Some(viewer) = viewer.upgrade() {
                                viewer.highlights_off.set(mode == DiffHighlight::Off);
                                if mode == DiffHighlight::Off {
                                    cx.notify();
                                } else {
                                    this.set_diff_option(source, Setting::Highlight(mode), cx);
                                }
                            }
                        });
                    }));
                }
                list
            });
            let target = root.clone();
            menu.separator().item(Item::new(tr("diff.colors")).on_click(move |_, _, cx| {
                let _ = target.update(cx, |this, cx| this.open_settings("diff", cx));
            }))
        });
        let owner = cx.weak_entity();
        let weak = Rc::downgrade(view);
        window
            .subscribe(&menu, cx, move |menu, _: &gpui::DismissEvent, window, cx| {
                let Some(view) = weak.upgrade() else { return };
                if view.menu.borrow().as_ref() != Some(&menu) {
                    return;
                }
                view.menu.borrow_mut().take();
                let focus = menu.focus_handle(cx);
                let _ = owner.update(cx, |this, cx| {
                    let target = this.focus_handle.clone();
                    window.on_next_frame(move |window, cx| {
                        if window.focused(cx).is_none() || focus.contains_focused(window, cx) {
                            window.focus(&target, cx);
                        }
                    });
                    cx.notify();
                });
            })
            .detach();
        let focus = menu.focus_handle(cx);
        window.on_next_frame(move |window, cx| focus.focus(window, cx));
        *view.menu.borrow_mut() = Some(menu);
        cx.notify();
    }

    fn diff_file_names<'a>(&'a self, source: Source, current: Option<&str>) -> impl Iterator<Item = &'a str> + Clone + use<'a> {
        let (history, changes) = match source {
            Source::Log => (self.git.detail.as_ref().map_or(&[][..], |d| d.changed_paths.as_slice()), &[][..]),
            Source::Change(_) => (&[][..], current.map(|path| self.diff_files(path)).unwrap_or_default()),
        };
        history
            .iter()
            .map(String::as_str)
            .chain(changes.iter().map(|&i| self.git.status[i].path.as_str()))
    }

    fn file_switcher(&self, doc: &Document, cx: &mut Context<Self>) -> (AnyElement, f32) {
        let source = doc.source;
        let current = doc.path.as_deref().and_then(project::git_path);
        let names = self.diff_file_names(source, current.as_deref());
        let len = names.clone().count();
        if len == 0 {
            return (div().into_any_element(), 0.);
        }
        let position = names.clone().position(|name| Some(name) == current.as_deref());
        let label = match position {
            _ if len == 1 => format!("1 {}", tr("file")),
            Some(i) => format!("{}/{len} {}", i + 1, tr("files")),
            None => format!("{len} {}", tr("files")),
        };
        let width = overflow::RULE + 2. * metrics::LOG_ROW + overflow::label_width(&label, cx);
        let back = position
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| names.clone().nth(i))
            .map(str::to_owned);
        let next = names.clone().nth(position.map_or(0, |i| i + 1)).map(str::to_owned);
        let nav = |path: Option<String>, forward: bool| {
            let (key, icon) = if forward {
                ("diff.file.next", "icons/arrowRight.svg")
            } else {
                ("diff.file.previous", "icons/arrowLeft.svg")
            };
            let Some(path) = path else { return disabled(icon) };
            ui::action(key, icon, self.shortcut_tip(key, key), false)
                .on_click(cx.listener(move |this, _, window, cx| this.select_diff_file(source, &path, window, cx)))
                .into_any_element()
        };
        let owner = cx.weak_entity();
        let middle = if len == 1 {
            div().text_color(rgb(ui::muted())).child(label).into_any_element()
        } else {
            shell::trigger("diff.files", tr("diff.files"))
                .px_0()
                .h(px(metrics::LOG_ROW))
                .text_color(rgb(ui::palette().accent))
                .child(label)
                .dropdown_menu(move |mut menu, _, cx| {
                    let Some(root) = owner.upgrade() else { return menu };
                    for (i, name) in root.read(cx).diff_file_names(source, current.as_deref()).enumerate() {
                        let path = name.to_owned();
                        let target = owner.clone();
                        menu = menu.item(Item::new(path.clone()).checked(position == Some(i)).on_click(move |_, window, cx| {
                            let _ = target.update(cx, |this, cx| this.select_diff_file(source, &path, window, cx));
                        }));
                    }
                    menu
                })
                .into_any_element()
        };
        let files = div()
            .flex()
            .flex_none()
            .items_center()
            .child(separator())
            .child(nav(back, false))
            .child(middle)
            .child(nav(next, true))
            .into_any_element();
        (files, width)
    }

    pub(crate) fn diff_shortcut(&mut self, action: &'static str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.active_diff().cloned() else { return false };
        let source = if self.surface == Surface::CommitDiff {
            Source::Log
        } else {
            Source::Change(self.project.active.right)
        };
        match action {
            "diff.next" | "diff.previous" => self.move_difference(action == "diff.next", cx),
            "merge.focus" => view.focus_opposite(),
            "diff.toggle" => {
                let tab = &self.project.active;
                if source == Source::Log || tab.diff_revision != self.git.status_revision {
                    return false;
                }
                let Some(file) = tab.diff.clone() else { return false };
                if let Some(row) = view
                    .current()
                    .and_then(|data| data.current(view.cursor.get()).map(|i| data.changes[i].source.start))
                    .filter(|&row| file.included(row).is_some())
                {
                    self.set_diff_inclusion(view, file, Inclusion::Change(row), cx);
                }
            }
            "diff.settings" => {
                view.overflow.set(false);
                let open = view.menu.borrow().is_none();
                self.diff_options(source, &view, open, window, cx);
            }
            "diff.file.previous" | "diff.file.next" => {
                let file = self.current_diff_path(source);
                let current = file.as_deref().and_then(project::git_path);
                let selected = {
                    let mut names = self.diff_file_names(source, current.as_deref());
                    let index = names.clone().position(|p| Some(p) == current.as_deref());
                    let next = if action == "diff.file.next" {
                        Some(index.map_or(0, |i| i + 1))
                    } else {
                        index.and_then(|i| i.checked_sub(1))
                    };
                    next.and_then(|i| names.nth(i)).map(str::to_owned)
                };
                if let Some(path) = selected {
                    self.select_diff_file(source, &path, window, cx);
                }
            }
            "diff.edit" => {
                let local = source != Source::Log || self.git.selected_root().is_none_or(|r| r.repo == self.git.repo_path);
                if let Some(path) = self
                    .current_diff_path(source)
                    .filter(|path| local && view.is_editable(&self.git, path))
                {
                    let line = view.current().and_then(|model| {
                        let coordinates = &model.page.coordinates;
                        coordinates
                            .iter()
                            .skip(view.cursor.get())
                            .find_map(|c| c.1)
                            .or_else(|| coordinates.iter().rev().find_map(|c| c.1))
                    });
                    self.open_project_file(path, window, cx);
                    self.project.active.jump = line.map(|n| n.saturating_sub(1));
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn select_diff_file(&mut self, source: Source, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.activate_diff(source, window, cx);
        match source {
            Source::Log => {
                self.detail_selected = Some(path.to_owned());
                self.git.load_file_diff(path);
            }
            Source::Change(_) => {
                if let Some(&i) = self.git.status_by_path.get(path) {
                    self.open_neighbor_diff(i, window, cx);
                }
            }
        }
        cx.notify();
    }

    fn diff_modes(&self, doc: &Document, cx: &Context<Self>) -> impl IntoElement + use<> {
        let current = doc.layout.format.options.unified;
        let source = doc.source;
        let p = ui::palette();
        let mut modes = div()
            .flex()
            .flex_none()
            .h(px(metrics::FIELD))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.outline));
        for (mode, key, icon) in [
            (false, "diff.split", "icons/sideBySide.svg"),
            (true, "diff.unified", "icons/unified.svg"),
        ] {
            let button = ui::action(key, icon, tr(key), false)
                .w(px(48.))
                .h_full()
                .rounded(px(3.))
                .when(current == mode, |el| el.bg(rgb(p.pressed)).border_color(rgb(p.icon)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if current != mode {
                        this.set_diff_option(source, Setting::Unified(mode), cx);
                    }
                }));
            modes = modes.child(button);
        }
        modes
    }

    fn diff_primary(&self, doc: &Document, navigation: bool, edit_path: Option<&Path>, cx: &Context<Self>) -> gpui::Div {
        let source = doc.source;
        let mut left = div().flex().flex_none().items_center();
        if navigation {
            for (forward, key, icon) in [(false, "diff.previous", "icons/up.svg"), (true, "diff.next", "icons/down.svg")] {
                let view = doc.view.clone();
                let nav = if view.step(forward).is_some() {
                    ui::action(key, icon, self.shortcut_tip(key, key), false)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            view.navigate(forward);
                            cx.notify();
                        }))
                        .into_any_element()
                } else {
                    disabled(icon)
                };
                left = left.child(nav);
            }
        }
        if let Some(path) = edit_path {
            let edit = if doc.view.is_editable(&self.git, path) {
                ui::action("diff.edit", "icons/edit.svg", self.shortcut_tip("diff.edit", "diff.edit"), false)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.activate_diff(source, window, cx);
                        this.diff_shortcut("diff.edit", window, cx);
                    }))
                    .into_any_element()
            } else {
                disabled("icons/edit.svg")
            };
            left = left.child(separator()).child(edit);
        }
        left
    }

    pub(super) fn diff_toolbar(&self, doc: &Document, cx: &mut Context<Self>) -> AnyElement {
        let source = doc.source;
        let opts = doc.layout.format.options;
        let edit = doc
            .path
            .as_deref()
            .filter(|_| source != Source::Log || self.git.selected_root().is_none_or(|r| r.repo == self.git.repo_path));
        let paging = self.git.diff_page.as_ref().filter(|_| source == Source::Log);
        let (files, files_width) = self.file_switcher(doc, cx);
        let page_text = paging.map(|page| {
            format!(
                "{}–{} / {}",
                page.first_row + 1,
                page.first_row + doc.layout.page.len(),
                page.total_rows
            )
        });
        let page_width = page_text
            .as_ref()
            .map_or(0., |text| overflow::RULE + 2. * metrics::LOG_ROW + overflow::label_width(text, cx));
        let fit = overflow::Fit::new(
            f32::from(doc.view.bounds.get().size.width),
            edit.is_some(),
            files_width + page_width + overflow::RULE + metrics::LOG_ROW,
        );
        let mut left = self.diff_primary(doc, true, edit, cx).child(files);
        if let Some((page, text)) = paging.zip(page_text) {
            left = left.child(separator()).child(text);
            for (forward, key, icon, enabled) in [
                (false, "diff.page.previous", "icons/arrowLeft.svg", page.first_row != 0),
                (
                    true,
                    "diff.page.next",
                    "icons/arrowRight.svg",
                    page.first_row + doc.layout.page.len() < page.total_rows,
                ),
            ] {
                let item = if enabled {
                    ui::action(key, icon, tr(key), false)
                        .on_click(cx.listener(move |this, _, _, cx| this.turn_diff_page(forward, cx)))
                        .into_any_element()
                } else {
                    disabled(icon)
                };
                left = left.child(item);
            }
        }
        let (label, icon) = if opts.expand {
            ("diff.collapse", "icons/collapseAll.svg")
        } else {
            ("diff.expand", "icons/expandAll.svg")
        };
        left = left.child(separator()).child(
            ui::action(label, icon, tr(label), false)
                .on_click(cx.listener(move |this, _, _, cx| this.set_diff_option(source, Setting::Expand, cx))),
        );
        let total = doc.layout.changes.len();
        let shown = doc.layout.regions.len();
        let mut count = if opts.highlight == DiffHighlight::Off {
            tr("diff.highlight.off").to_owned()
        } else {
            let mut summary = difference_count(shown, paging.is_some());
            if opts.ignore != DiffIgnore::None {
                let skipped = doc.layout.changes.iter().filter(|c| !c.visible).count();
                if skipped > 0 {
                    summary.push_str(&format!(", {skipped} {}", tr("diff.ignored")));
                }
            }
            summary
        };
        if let Some(n) = doc.worktree.as_ref().and_then(|file| file.included_count()).filter(|&n| n < total) {
            if opts.highlight == DiffHighlight::Off || shown != total {
                count.push_str(&format!(", {n}/{total} {}", tr("diff.included")));
            } else {
                count.push_str(&format!(", {n} {}", tr("diff.included")));
            }
        }
        let popup = fit.more && (doc.view.overflow.get() || !fit.gear && doc.view.menu.borrow().is_some());
        if !fit.more {
            doc.view.overflow.set(false);
        }
        let mut expanded = None;
        let commands = if fit.more {
            if popup {
                let row = overflow::bar()
                    .child(left)
                    .when(!fit.modes, |row| row.child(self.diff_modes(doc, cx)))
                    .when(!fit.gear, |row| row.child(self.diff_gear(doc, cx)));
                expanded = Some(overflow::popup(&doc.view, row, cx));
            }
            self.diff_primary(doc, fit.navigation, edit.filter(|_| fit.edit), cx)
                .child(overflow::trigger(&doc.view, cx))
        } else {
            left
        };
        let compact = difference_count(shown, paging.is_some());
        let summary = if fit.summary >= overflow::label_width(&count, cx) {
            Some(count.clone())
        } else if opts.highlight != DiffHighlight::Off && fit.summary >= overflow::label_width(&compact, cx) {
            Some(compact)
        } else {
            None
        };
        overflow::bar()
            .mx(px(6.))
            .mt(px(3.))
            .overflow_hidden()
            .child(commands)
            .child(
                div()
                    .id("diff-count")
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .text_right()
                    .tooltip(move |window, cx| ui::row_tooltip(count.clone(), window, cx))
                    .children(summary),
            )
            .when(fit.modes, |bar| bar.child(self.diff_modes(doc, cx)))
            .when(fit.gear, |bar| bar.child(self.diff_gear(doc, cx)))
            .children(expanded)
            .into_any_element()
    }
}
