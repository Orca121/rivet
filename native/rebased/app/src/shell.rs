//! Main toolbar, selectors, tool window stripes, and status bar.
use super::*;
use gpui::{
    component::{
        button::{Button, ButtonVariants},
        menu::{PopupMenu, PopupMenuItem as Item},
    },
    linear_color_stop, linear_gradient, Anchor, ElementId, IntoElement,
};
use ui::{message as tr, metrics as m, DropdownMenu};

fn recent_project(path: &Path) -> Item {
    let full = path.display().to_string();
    let label = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| full.clone());
    let detail = full.clone();
    Item::element(move |_, _| {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .max_w(px(340.))
            .py(px(4.))
            .font_family(ui::font())
            .child(div().truncate().text_size(px(ui::body())).child(label.clone()))
            .when(detail != label, |row| {
                row.child(
                    div()
                        .truncate()
                        .text_size(px(ui::small()))
                        .text_color(rgb(ui::muted()))
                        .child(detail.clone()),
                )
            })
    })
    .accessibility_label(full)
}

pub(super) fn project_initials(name: &str) -> String {
    let mut parts = name.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty());
    let first = parts.next().unwrap_or("R");
    let next = parts.next().and_then(|s| s.chars().next()).or_else(|| first.chars().nth(1));
    first.chars().take(1).chain(next).flat_map(char::to_uppercase).take(2).collect()
}

pub(super) fn trigger(id: impl Into<ElementId>, tip: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .compact()
        .tab_index(0)
        .h(px(m::CONTROL))
        .px(px(6.0))
        .rounded(px(m::RADIUS))
        .text_size(px(ui::body()))
        .tooltip(tip)
}

fn selector_label(text: String, max_width: f32) -> gpui::Div {
    div()
        .font_family(ui::font())
        .text_size(px(ui::body()))
        .line_height(px(ui::body() + 6.))
        .pt(px(1.))
        .max_w(px(max_width))
        .truncate()
        .child(text)
}

fn selector_content(icon: impl IntoElement, text: String, max_width: f32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .child(icon)
        .child(selector_label(text, max_width).ml(px(6.)))
        .child(div().ml(px(2.)).flex_none().child(ui::icon("icons/chevronDown.svg")))
}

fn target(root: &WeakEntity<RootView>, key: &'static str, page: Surface) -> Item {
    let root = root.clone();
    Item::new(tr(key)).on_click(move |_, window, cx| {
        let _ = root.update(cx, |this, cx| {
            window.focus(&this.focus_handle, cx);
            this.set_surface(page, cx);
        });
    })
}

fn pages(mut menu: PopupMenu, root: &WeakEntity<RootView>, entries: &[(&'static str, Surface)]) -> PopupMenu {
    for &(name, surface) in entries {
        menu = menu.item(target(root, name, surface));
    }
    menu
}

pub(super) const GIT_PAGES: &[(&str, Surface)] = &[
    ("commit", Surface::Status),
    ("log", Surface::CommitLog),
    ("branches", Surface::Branches),
    ("stashes", Surface::Stash),
    ("shelf", Surface::Shelf),
    ("tags", Surface::Tags),
    ("rebase", Surface::Rebase),
    ("merge", Surface::WriteMerge),
    ("credentials", Surface::Credentials),
];

pub(super) const TOOLS: &[(&str, Surface)] = &[
    ("project", Surface::Project),
    ("bookmarks", Surface::Bookmarks),
    ("search", Surface::Search),
    ("file.history", Surface::History),
    ("blame", Surface::Blame),
    ("local.history", Surface::LocalHistory),
    ("github", Surface::GitHub),
    ("gitlab", Surface::GitLab),
];

#[cfg(target_os = "windows")]
pub(super) fn caption_controls(zoomed: bool) -> impl IntoElement {
    use gpui::WindowControlArea;
    let p = ui::palette();
    let base = |id: &'static str, kind, close| {
        div()
            .id(id)
            .window_control_area(kind)
            .w(px(47.0))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .hover(move |s| s.bg(rgb(if close { 0xc42b1c } else { p.inactive })))
            .active(move |s| s.bg(rgb(if close { 0xb62719 } else { p.pressed })))
    };
    let square = || div().size(px(10.0)).border_1().border_color(rgb(p.fg)).rounded(px(1.5));
    div()
        .flex()
        .h_full()
        .flex_none()
        .child(base("win-min", WindowControlArea::Min, false).child(div().w(px(10.0)).h(px(1.0)).bg(rgb(p.fg))))
        .child(
            base("win-max", WindowControlArea::Max, false).child(
                div()
                    .size(px(12.0))
                    .relative()
                    .when(zoomed, |el| el.child(square().absolute().top_0().right_0()))
                    .child(square().absolute().bottom_0().left_0().when(zoomed, |el| el.bg(rgb(p.chrome)))),
            ),
        )
        .child(base("win-close", WindowControlArea::Close, true).child(ui::tinted_icon("icons/close.svg", m::ICON, p.fg)))
}

impl RootView {
    fn project_selector(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let project = self
            .git
            .repo_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Rivet".to_string());
        let badge = div()
            .size(px(m::ICON))
            .mx(px(2.))
            .flex_none()
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.))
            .text_color(rgb(0xffffff))
            .bg(rgb(0x3a9870))
            .child(project_initials(&project));
        let recent = self.settings.recent.clone();
        let root = cx.weak_entity();
        let selected = self.git.repo_path.clone();
        let (label, width) = if self.settings.preferences.full_path {
            (selected.display().to_string(), 360.)
        } else {
            (project, 180.)
        };
        trigger("project-selector", tr("project"))
            .child(selector_content(badge, label, width))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.min_w(px(245.0)).item(target(&root, "open", Surface::Welcome));
                if !recent.is_empty() {
                    menu = menu.separator().label(tr("recent"));
                }
                for path in recent.iter().take(15) {
                    let open = path.clone();
                    let owner = root.clone();
                    menu = menu.item(recent_project(path).checked(*path == selected).on_click(move |_, window, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            this.request_project(open.clone(), cx);
                            window.focus(&this.focus_handle, cx);
                        });
                    }));
                }
                menu
            })
    }

    fn branch_selector(&self, cx: &Context<Self>) -> gpui::AnyElement {
        if self.git.recovery.active() {
            return trigger("branch-recovery", tr("operation.open"))
                .child(ui::icon("icons/vcs.svg"))
                .child(selector_label(self.git.recovery.title(), 256.))
                .on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.show_recovery(cx);
                }))
                .into_any_element();
        }
        let current = self.git.branches.iter().find(|b| b.current).map(|b| b.name.clone());
        let root = cx.weak_entity();
        trigger("branch-selector", tr("branches"))
            .child(selector_content(
                ui::icon("icons/vcs.svg"),
                current.clone().unwrap_or_else(|| tr("branch.none").into()),
                212.,
            ))
            .dropdown_menu(move |menu, window, cx| {
                let add = root.clone();
                let mut menu = menu
                    .min_w(px(220.0))
                    .item(Item::new(tr("branch.new")).on_click(move |_, window, cx| {
                        let _ = add.update(cx, |this, cx| {
                            this.set_surface(Surface::Branches, cx);
                            this.input = Some(InputKind::BranchName);
                            this.input_text.clear();
                            window.focus(&this.focus_handle, cx);
                        });
                    }))
                    .item(target(&root, "branch.all", Surface::Branches));
                let names = root
                    .upgrade()
                    .map(|r| r.read(cx).git.branches.iter().take(24).map(|b| b.name.clone()).collect::<Vec<_>>())
                    .unwrap_or_default();
                if !names.is_empty() {
                    menu = menu.separator().label(tr("branch.local"));
                }
                for name in names {
                    let active = current.as_ref() == Some(&name);
                    let owner = root.clone();
                    menu = menu.submenu(name.clone(), window, cx, move |menu, _, _| {
                        let show = owner.clone();
                        let switch = owner.clone();
                        let browse_name = name.clone();
                        let checkout_name = name.clone();
                        menu.item(Item::new(tr("branch.show")).on_click(move |_, window, cx| {
                            let _ = show.update(cx, |this, cx| {
                                this.git.browse_log_branch(&browse_name);
                                this.set_surface(Surface::CommitLog, cx);
                                window.focus(&this.focus_handle, cx);
                            });
                        }))
                        .item(Item::new(tr("checkout")).disabled(active).on_click(move |_, window, cx| {
                            let _ = switch.update(cx, |this, cx| {
                                this.git.switch_to_branch(&checkout_name);
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            });
                        }))
                    });
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn shell_top_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette();
        let tint = if !self.settings.preferences.project_colors || p.bg == 0 {
            p.chrome
        } else if p.chrome >> 16 < 128 {
            0x344a3b
        } else {
            0xcce8de
        };
        use rebased_core::settings::MainMenu;
        let mode = self.menu_mode(window);
        let header = div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(m::TOOLBAR))
            .w_full()
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgb(tint), 0.),
                linear_color_stop(rgb(p.chrome), 0.5),
            ))
            .child(div().w(px(m::STRIPE)).flex().justify_center().child(ui::logo(16.0)))
            .when(mode != MainMenu::Separate, |row| row.child(self.menu_bar(mode, window, cx)))
            .child(div().w(px(9.0)))
            .child(self.project_selector(cx))
            .when(self.settings.preferences.show_toolbars, |row| {
                row.child(div().w(px(6.0)))
                    .child(
                        ui::action("update-project", "icons/update.svg", tr("pull"), false)
                            .size(px(40.))
                            .on_click(cx.listener(|this, _, _, cx| this.review_update(cx))),
                    )
                    .child(
                        ui::action("push-commits", "icons/push.svg", tr("push"), false)
                            .size(px(40.))
                            .on_click(cx.listener(|this, _, _, cx| this.review_push(cx))),
                    )
                    .child(div().w(px(8.0)))
                    .child(self.branch_selector(cx))
            })
            .child(div().flex_1().h_full().when(cfg!(target_os = "windows"), |el| {
                el.window_control_area(gpui::WindowControlArea::Drag)
            }))
            .child(
                ui::action("search-everywhere", "icons/search.svg", tr("search"), self.finder.visible())
                    .size(px(40.))
                    .on_click(cx.listener(|this, _, _, cx| this.set_surface(Surface::Search, cx))),
            )
            .child(
                ui::action("open-settings", "icons/settings.svg", tr("settings"), self.preferences.is_some())
                    .size(px(40.))
                    .on_click(cx.listener(|this, _, _, cx| this.set_surface(Surface::Settings, cx))),
            )
            .child(div().w(px(3.0)));
        #[cfg(target_os = "windows")]
        let header = header.child(caption_controls(window.is_maximized()));
        #[cfg(not(target_os = "windows"))]
        let _ = window;
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .when(mode == MainMenu::Separate, |bar| {
                bar.child(
                    div()
                        .flex()
                        .items_center()
                        .px_2()
                        .h(px(m::HEADER))
                        .bg(rgb(p.chrome))
                        .child(self.menu_bar(mode, window, cx))
                        .child(div().flex_1().h_full().when(cfg!(target_os = "windows"), |el| {
                            el.window_control_area(gpui::WindowControlArea::Drag)
                        })),
                )
            })
            .child(header)
    }

    pub(super) fn shell_stripe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = cx.weak_entity();
        let commit = self.panel_visible(WorkspacePanelKind::Commit, cx);
        let console = self.panel_visible(WorkspacePanelKind::Console, cx);
        let log = self.log_layout == LogLayout::ToolWindow && self.panel_visible(WorkspacePanelKind::Log, cx);
        let terminal = console && self.console_tab == 2;
        div()
            .flex()
            .flex_col()
            .items_center()
            .h_full()
            .w(px(m::STRIPE))
            .flex_none()
            .gap(px(m::GUTTER))
            .py(px(4.0))
            .bg(rgb(ui::chrome()))
            .child(
                ui::stripe_button("icons/commit@20x20.svg", tr("commit"), commit)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_commit(window, cx))),
            )
            .child(div().my(px(5.)).w(px(24.0)).h(px(1.0)).bg(rgb(ui::palette().outline)))
            .child(
                ui::stripe_button(
                    "icons/project@20x20.svg",
                    tr("project"),
                    self.panel_visible(WorkspacePanelKind::Project, cx),
                )
                .on_click(cx.listener(|this, _, window, cx| this.toggle_project(window, cx))),
            )
            .child(
                trigger("all-tools", tr("tools"))
                    .child(ui::icon("icons/moreHorizontal.svg"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(view) = root.upgrade() else { return menu };
                        let prefs = &view.read(cx).settings.preferences;
                        let tools = TOOLS
                            .iter()
                            .copied()
                            .filter(|(_, page)| integrations::enabled_for(*page, prefs))
                            .collect::<Vec<_>>();
                        pages(pages(menu, &root, &tools).separator(), &root, GIT_PAGES)
                    }),
            )
            .child(div().flex_1())
            .when(self.settings.preferences.terminal_enabled, |d| {
                d.child(
                    ui::stripe_button("icons/terminal@20x20.svg", tr("terminal"), terminal)
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_console(2, window, cx))),
                )
            })
            .child(
                ui::stripe_button("icons/vcs@20x20.svg", tr("git"), log || (console && !terminal))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_git(window, cx))),
            )
    }

    pub(super) fn shell_right_stripe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = cx.weak_entity();
        let notices = [
            self.git.error.as_ref(),
            self.startup_note.as_ref(),
            self.git.last_write_note.as_ref(),
            self.settings_note.as_ref(),
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>();
        let important = self.settings.preferences.notification_badge && (self.git.error.is_some() || self.startup_note.is_some());
        div()
            .flex()
            .flex_col()
            .items_center()
            .h_full()
            .w(px(m::STRIPE))
            .flex_none()
            .pt(px(4.0))
            .bg(rgb(ui::chrome()))
            .child(
                trigger("notifications", tr("notifications"))
                    .size(px(m::CONTROL))
                    .px_0()
                    .child(
                        div()
                            .relative()
                            .child(ui::tinted_icon("icons/notifications@20x20.svg", m::STRIPE_ICON, ui::palette().icon))
                            .when(important, |el| {
                                el.child(div().absolute().top_0().right_0().size(px(7.0)).rounded_full().bg(rgb(ui::error())))
                            }),
                    )
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let mut menu = menu.min_w(px(250.0)).label(tr("notifications"));
                        if notices.is_empty() {
                            return menu.item(Item::new(tr("notifications.empty")).disabled(true));
                        }
                        for notice in &notices {
                            menu = menu.item(Item::new(notice_summary(notice).chars().take(90).collect::<String>()).disabled(true));
                        }
                        let clear = root.clone();
                        menu.separator().item(Item::new(tr("dismiss")).on_click(move |_, _, cx| {
                            let _ = clear.update(cx, |this, cx| {
                                this.startup_note = None;
                                this.git.error = None;
                                this.git.last_write_note = None;
                                this.settings_note = None;
                                cx.notify();
                            });
                        }))
                    }),
            )
    }

    pub(super) fn shell_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = self
            .git
            .error
            .as_ref()
            .or(self
                .git
                .last_write_note
                .as_ref()
                .filter(|_| self.settings.preferences.notify_vcs_status))
            .or(self.startup_note.as_ref())
            .map(|note| notice_summary(note).to_owned());
        let path = if matches!(self.surface, Surface::Project | Surface::ProjectFile) {
            self.project_path()
                .map(|path| path.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| tr("project").into())
        } else if self.surface == Surface::Status {
            self.git.selected_status_path_name().unwrap_or_else(|| tr("commit").into())
        } else if self.surface.workspace() {
            self.detail_selected.clone().unwrap_or_else(|| tr("log").to_string())
        } else {
            self.git
                .repo_path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        div()
            .flex()
            .items_center()
            .h(px(m::STATUS))
            .w_full()
            .flex_none()
            .px_2()
            .gap_2()
            .bg(rgb(ui::chrome()))
            .text_size(px(ui::small()))
            .text_color(rgb(ui::muted()))
            .child(
                ui::interactive("status-path")
                    .h(px(ui::tree_row()))
                    .px(px(4.0))
                    .gap_1()
                    .child(
                        if matches!(self.surface, Surface::Project | Surface::ProjectFile | Surface::Status) {
                            ui::file_type(&path)
                        } else {
                            ui::icon("icons/vcs.svg").into_any_element()
                        },
                    )
                    .child(div().max_w(px(320.0)).truncate().child(path))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.surface == Surface::ProjectFile {
                            this.locate_project_file(window, cx);
                        } else {
                            this.set_surface(Surface::CommitLog, cx);
                        }
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .when(self.git.error.is_some(), |el| el.text_color(rgb(ui::error())))
                    .child(status.unwrap_or_default()),
            )
            .when(!self.git.status.is_empty(), |el| {
                el.child(
                    ui::interactive("changes")
                        .px_1()
                        .child(format!("{} {}", self.git.status.len(), tr("changes")))
                        .on_click(cx.listener(|this, _, _, cx| this.set_surface(Surface::Status, cx))),
                )
            })
            .when(
                self.project.active.editor.is_some() && self.panel_visible(self.project.file_panel(), cx),
                |bar| bar.child(self.editor_status(cx)),
            )
            .child(
                ui::action("status-refresh", "icons/refresh.svg", tr("refresh"), false).on_click(cx.listener(|this, _, _, cx| {
                    this.git.refresh();
                    this.git.load_branches();
                    this.refresh_project(cx);
                    cx.notify();
                })),
            )
    }

    pub(super) fn shortcut_action(&self, event: &KeyDownEvent, cx: &App) -> Option<&'static str> {
        let mods = event.keystroke.modifiers;
        let text = rebased_core::keymap::chord(mods.secondary(cx), mods.alt, mods.shift, &event.keystroke.key)?;
        self.settings.preferences.keymap.action(&text)
    }

    pub(super) fn shortcut_tip(&self, action: &'static str, title: &'static str) -> String {
        match self.settings.preferences.keymap.shortcut(action) {
            Some(key) if !key.is_empty() => format!("{}  {key}", tr(title)),
            _ => tr(title).into(),
        }
    }

    pub(super) fn can_close_editor(&self, cx: &App) -> bool {
        self.panel_visible(self.project.file_panel(), cx)
            || (self.diff_open && self.log_layout == LogLayout::EditorArea && self.panel_visible(WorkspacePanelKind::Diff, cx))
    }

    pub(super) fn close_active_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.diff_open
            && self.log_layout == LogLayout::EditorArea
            && self.panel_visible(WorkspacePanelKind::Diff, cx)
            && (self.surface == Surface::CommitDiff || !self.panel_visible(self.project.file_panel(), cx))
        {
            self.diff_open = false;
            self.workspace_selected(WorkspacePanelKind::Log, window, cx);
        } else if self.panel_visible(self.project.file_panel(), cx) {
            self.close_project_file(window, cx);
        }
    }

    pub(super) fn shell_shortcut(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let action = self.shortcut_action(event, cx);
        if let Some(id) = action {
            if self.diff_shortcut(id, window, cx) {
                self.present(id, "", cx);
                cx.stop_propagation();
                return true;
            }
        }
        if matches!(
            (mods.secondary(cx), mods.alt, mods.shift, key),
            (true, false, _, "tab") | (false, true, false, "left" | "right")
        ) && matches!(action, None | Some("merge.focus"))
            && !self.project.inactive.is_empty()
            && self.panel_visible(self.project.file_panel(), cx)
        {
            self.cycle_project_tab(key == "left" || mods.shift, window, cx);
            cx.stop_propagation();
            return true;
        }
        let Some(id) = action else { return false };
        match id {
            "project.save" if self.project.active.editor.is_some() => self.save_project_editor(window, cx),
            "menu.close" if self.can_close_editor(cx) => self.close_active_editor(window, cx),
            "nav.goto" if self.can_go_to_line(cx) => self.open_goto(window, cx),
            "nav.back" | "nav.forward" if self.surface.workspace() => self.navigate_editor(id == "nav.forward", window, cx),
            "project" => self.toggle_project(window, cx),
            "commit" => self.toggle_commit(window, cx),
            "log" => self.toggle_git(window, cx),
            "terminal" if self.settings.preferences.terminal_enabled => self.toggle_console(2, window, cx),
            "commit.editor" => self.open_commit_editor(window, cx),
            "push" => self.review_push(cx),
            "menu.update" => self.review_update(cx),
            _ => return false,
        }
        self.present(id, "", cx);
        cx.stop_propagation();
        true
    }
}

fn notice_summary(text: &str) -> &str {
    text.lines()
        .next()
        .unwrap_or_default()
        .rsplit('\r')
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_git_progress_does_not_overprint_the_status_bar_or_notifications() {
        assert_eq!(
            notice_summary("Rebasing (1/2)\rRebasing (2/2)\rerror: conflict\nmore"),
            "error: conflict"
        );
        assert_eq!(notice_summary("Progress\r"), "Progress");
        assert_eq!(notice_summary("First\r\nSecond"), "First");
        assert_eq!(notice_summary(""), "");
    }

    #[test]
    fn m0_toolbar_labels_follow_the_ui_font_inside_compact_buttons() {
        let mut settings = rebased_core::Settings::default();
        settings.preferences.custom_font = true;
        settings.preferences.ui_font = "Segoe UI".into();
        settings.preferences.ui_size = 16;
        settings.preferences.editor_size = 22;
        ui::set_style(colors::Style::resolve(&settings, false));
        let mut label = selector_label("dev".into(), 212.);
        ui::set_style(colors::Style::resolve(&rebased_core::Settings::default(), true));
        let text = label.text_style();
        assert_eq!(text.font_family.as_deref(), Some("Segoe UI"));
        assert_eq!(text.font_size, Some(px(16.).into()));
        assert_eq!(m::TOOLBAR, 40.);
    }

    #[test]
    fn m1_project_badge_uses_initials_and_handles_non_latin_names() {
        assert_eq!(project_initials("p4-repo"), "PR");
        assert_eq!(project_initials("rivet"), "RI");
        assert_eq!(project_initials("项目"), "项目");
        assert_eq!(project_initials("-"), "R");
    }
}
