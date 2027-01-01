//! Main menu placement, keyboard traversal and workspace actions.
use super::*;
use gpui::component::{input, popover::Popover};
use gpui::{AnyElement, FontWeight};
use rebased_core::settings::MainMenu;
use ui::message as tr;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    All,
    Quick,
    File,
    Edit,
    View,
    Navigate,
    Git,
    Tools,
}

const GROUPS: [(Group, &str, &str); 6] = [
    (Group::File, "menu.file", "f"),
    (Group::Edit, "menu.edit", "e"),
    (Group::View, "menu.view", "v"),
    (Group::Navigate, "menu.navigate", "n"),
    (Group::Git, "git", "g"),
    (Group::Tools, "menu.tools", "t"),
];

#[derive(Clone, Copy)]
pub(super) struct OpenMenu {
    group: Group,
    index: usize,
}

#[derive(Clone, Copy)]
enum MenuCommand {
    Group(Group),
    EditQuick,
    Commit,
    Fetch,
    Recover(recovery::Action),
    Update,
    Push,
    Visit(Surface),
    Save,
    Close,
    Reload,
    Exit,
    Edit(&'static str),
    Terminal,
    StatusBar,
    Navigate(bool),
    GoToLine,
    Toolbars,
    LogPlacement,
}

struct Entry {
    key: &'static str,
    shortcut: &'static str,
    command: MenuCommand,
    enabled: bool,
    divider: bool,
    checked: Option<bool>,
}

impl Entry {
    fn new(key: &'static str, shortcut: &'static str, command: MenuCommand) -> Self {
        Self {
            key,
            shortcut,
            command,
            enabled: true,
            divider: false,
            checked: None,
        }
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn divider(mut self) -> Self {
        self.divider = true;
        self
    }

    fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    fn icon(&self) -> Option<&'static str> {
        Some(match self.key {
            "settings" => "icons/settings.svg",
            "search" | "menu.find" | "diff.find" => "icons/search.svg",
            "git" | "log" => "icons/vcs.svg",
            "project" => "icons/project.svg",
            "commit" | "commit.editor" => "icons/commit.svg",
            "branches" => "icons/branch.svg",
            "tags" => "icons/tag.svg",
            "menu.file" | "open" => "icons/file.svg",
            "terminal" => "icons/terminal.svg",
            "bookmarks" => "icons/bookmarks.svg",
            "local.history" | "file.history" => "icons/history.svg",
            "menu.reload" => "icons/refresh.svg",
            "nav.back" => "icons/arrowLeft.svg",
            "nav.forward" => "icons/arrowRight.svg",
            _ => return None,
        })
    }
}

pub(super) fn quick_keys() -> impl Iterator<Item = &'static str> {
    shell::TOOLS.iter().chain(shell::GIT_PAGES).map(|(key, _)| *key).chain([
        "terminal",
        "settings",
        "project.save",
        "menu.close",
        "menu.reload",
        "menu.fetch",
        "menu.update",
        "push",
        "commit.editor",
    ])
}

fn next_enabled(entries: &[Entry], start: usize, backwards: bool) -> Option<usize> {
    let len = entries.len();
    (1..=len)
        .map(|i| if backwards { (start + len - i) % len } else { (start + i) % len })
        .find(|&index| entries[index].enabled)
}

impl RootView {
    pub(super) fn quick_overlay(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.filter(|m| m.group == Group::Quick)?;
        let mut layer = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .occlude();
        for button in [MouseButton::Left, MouseButton::Right] {
            layer = layer.on_mouse_down(
                button,
                cx.listener(|this, _, window, cx| {
                    this.menu = None;
                    if this.surface == Surface::ProjectFile {
                        this.focus_project_editor(window, cx);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        }
        Some(
            layer
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.menu_popup(menu, cx)),
                )
                .into_any_element(),
        )
    }

    pub(super) fn menu_mode(&self, window: &Window) -> MainMenu {
        let mode = self
            .style
            .as_ref()
            .map_or(self.settings.preferences.main_menu, |s| s.options.main_menu);
        if mode == MainMenu::Merged && window.viewport_size().width < px(990.) {
            MainMenu::Hamburger
        } else {
            mode
        }
    }

    fn menu_entries(&self, group: Group, cx: &App) -> Vec<Entry> {
        use MenuCommand as C;
        let item = Entry::new;
        let file_open = self.panel_visible(self.project.file_panel(), cx);
        let editable = file_open && self.project.active.editor.is_some();
        let prefs = &self.settings.preferences;
        let visit = |&(key, page): &(&'static str, Surface)| {
            let shortcut = match page {
                Surface::Search => "Double Shift",
                _ => "",
            };
            item(key, shortcut, C::Visit(page))
        };
        let mut entries = Vec::new();
        match group {
            Group::Quick => {
                let mut available = [Group::Tools, Group::Git, Group::File]
                    .into_iter()
                    .flat_map(|group| self.menu_entries(group, cx))
                    .chain([visit(&("commit", Surface::Status))])
                    .filter(|item| quick_keys().any(|key| key == item.key))
                    .collect::<Vec<_>>();
                for key in &prefs.quick_actions {
                    if let Some(index) = available.iter().position(|e| e.key == key) {
                        let mut entry = available.swap_remove(index);
                        entry.divider = false;
                        entries.push(entry);
                    }
                }
                entries.push(item("quick.edit", "", C::EditQuick).divider());
            }
            Group::File | Group::All => {
                entries.push(item("open", "", C::Visit(Surface::Welcome)));
                entries.push(item("project.save", "", C::Save).enabled(self.editor_dirty()));
                if group == Group::File {
                    entries.push(item("menu.reload", "", C::Reload).enabled(editable));
                    entries.push(item("menu.close", "", C::Close).enabled(self.can_close_editor(cx)));
                } else {
                    for (group, key, _) in GROUPS {
                        let mut entry = item(key, "", C::Group(group));
                        entry.divider = group == Group::File;
                        entries.push(entry);
                    }
                    entries.push(visit(&("search", Surface::Search)).divider());
                }
                entries.push(item("settings", "", C::Visit(Surface::Settings)).divider());
                entries.push(item("exit", "Alt+F4", C::Exit).divider());
            }
            Group::Edit => {
                let diff = self.active_diff().is_some();
                for (key, shortcut) in [
                    ("menu.undo", "Ctrl+Z"),
                    ("menu.redo", "Ctrl+Shift+Z"),
                    ("menu.cut", "Ctrl+X"),
                    ("menu.copy", "Ctrl+C"),
                    ("menu.paste", "Ctrl+V"),
                    ("menu.select", "Ctrl+A"),
                    if diff { ("diff.find", "") } else { ("menu.find", "Ctrl+F") },
                ] {
                    let enabled = if diff {
                        matches!(key, "diff.find" | "menu.copy" | "menu.select")
                    } else {
                        editable || self.conflict_editor.is_some()
                    };
                    let mut entry = item(key, shortcut, C::Edit(key)).enabled(enabled);
                    entry.divider = matches!(key, "menu.cut" | "menu.find" | "diff.find");
                    entries.push(entry);
                }
                entries.push(visit(&("search", Surface::Search)));
            }
            Group::View => {
                entries.push(visit(&("project", Surface::Project)));
                entries.push(visit(&("commit", Surface::Status)));
                entries.push(visit(&("log", Surface::CommitLog)));
                if prefs.terminal_enabled {
                    entries.push(item("terminal", "", C::Terminal).enabled(self.git.session.is_some()));
                }
                entries.push(item("menu.toolbar", "", C::Toolbars).checked(prefs.show_toolbars).divider());
                entries.push(item("menu.status", "", C::StatusBar).checked(prefs.show_status_bar));
                entries.push(item("log.editor", "", C::LogPlacement).checked(self.log_layout == LogLayout::EditorArea));
            }
            Group::Navigate => {
                for (key, forward) in [("nav.back", false), ("nav.forward", true)] {
                    entries
                        .push(item(key, "", C::Navigate(forward)).enabled(self.surface.workspace() && self.navigation.available(forward)));
                }
                entries.push(visit(&("search", Surface::Search)).divider());
                entries.push(item("nav.goto", "", C::GoToLine).enabled(self.can_go_to_line(cx)));
            }
            Group::Git => {
                let available = self.git.session.is_some() && !self.git.remote_running && !self.git.recovery.active();
                if self.git.recovery.active() {
                    let enabled = self.git.recovery.can_continue() && !self.git.remote_running;
                    let key = if self.git.first_conflict().is_some() {
                        "operation.resolve"
                    } else {
                        "operation.continue"
                    };
                    entries.push(item(key, "", C::Recover(recovery::Action::Continue)).enabled(enabled));
                    entries.push(item("operation.reviewAbort", "", C::Recover(recovery::Action::ReviewAbort)).enabled(enabled));
                }
                entries.push(item("menu.update", "", C::Update).enabled(available));
                entries.push(item("push", "", C::Push).enabled(available));
                entries.push(item("menu.fetch", "", C::Fetch).enabled(available));
                entries.extend(
                    shell::GIT_PAGES
                        .iter()
                        .map(|page| match page.1 {
                            Surface::Status => item("commit.editor", "", C::Commit).enabled(available),
                            _ => visit(page),
                        })
                        .enumerate()
                        .map(|(i, entry)| if i == 0 { entry.divider() } else { entry }),
                );
            }
            Group::Tools => {
                entries.push(item("quick.list", "", C::Group(Group::Quick)));
                entries.extend(
                    shell::TOOLS
                        .iter()
                        .filter(|(_, page)| integrations::enabled_for(*page, prefs))
                        .map(visit),
                );
                if prefs.terminal_enabled {
                    entries.push(item("terminal", "", C::Terminal).enabled(self.git.session.is_some()));
                }
            }
        }
        entries
    }

    fn show_menu(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.menu_entries(group, cx).iter().position(|entry| entry.enabled).unwrap_or(0);
        self.menu = Some(OpenMenu { group, index });
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn execute_entry(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        if !entry.enabled {
            return;
        }
        if entry.checked.is_none() || !self.settings.preferences.keep_popups {
            self.menu = None;
        }
        window.focus(&self.focus_handle, cx);
        if !matches!(entry.command, MenuCommand::Group(_) | MenuCommand::EditQuick | MenuCommand::Exit) {
            self.present(entry.key, entry.shortcut, cx);
        }
        match entry.command {
            MenuCommand::EditQuick => self.open_settings("quickLists", cx),
            MenuCommand::Group(group) => self.show_menu(group, window, cx),
            MenuCommand::Visit(Surface::Project) => self.workspace_selected(WorkspacePanelKind::Project, window, cx),
            MenuCommand::Visit(Surface::Status) => self.workspace_selected(WorkspacePanelKind::Commit, window, cx),
            MenuCommand::Visit(Surface::CommitLog) => self.workspace_selected(WorkspacePanelKind::Log, window, cx),
            MenuCommand::Visit(surface) => self.set_surface(surface, cx),
            MenuCommand::Recover(action) => self.recover(action, cx),
            MenuCommand::Fetch => self.review_fetch(cx),
            MenuCommand::Commit => self.open_commit_editor(window, cx),
            MenuCommand::Update => self.review_update(cx),
            MenuCommand::Push => self.review_push(cx),
            MenuCommand::Save => self.save_project_editor(window, cx),
            MenuCommand::Close => self.close_active_editor(window, cx),
            MenuCommand::Navigate(forward) => self.navigate_editor(forward, window, cx),
            MenuCommand::GoToLine => self.open_goto(window, cx),
            MenuCommand::Reload => self.reload_project_editor(cx),
            MenuCommand::Exit => {
                if !self.protect_editor(project_editor::Leave::Exit, cx) {
                    window.remove_window();
                }
            }
            MenuCommand::Edit(key) => {
                if self.diff_edit(key, window, cx) {
                    return;
                }
                if self.focus_merge_result(window, cx) || self.focus_project_editor(window, cx) {
                    let action: Box<dyn gpui::Action> = match key {
                        "menu.undo" => Box::new(input::Undo),
                        "menu.redo" => Box::new(input::Redo),
                        "menu.copy" => Box::new(input::Copy),
                        "menu.cut" => Box::new(input::Cut),
                        "menu.paste" => Box::new(input::Paste),
                        "menu.find" => Box::new(input::Search),
                        _ => Box::new(input::SelectAll),
                    };
                    window.dispatch_action(action, cx);
                }
            }
            MenuCommand::Terminal => self.toggle_console(2, window, cx),
            MenuCommand::Toolbars | MenuCommand::StatusBar => {
                let mut settings = self.settings.clone();
                let flag = if matches!(entry.command, MenuCommand::Toolbars) {
                    &mut settings.preferences.show_toolbars
                } else {
                    &mut settings.preferences.show_status_bar
                };
                *flag = !*flag;
                match settings.save(&self.settings_path) {
                    Ok(()) => self.accept_settings(settings, cx),
                    Err(e) => self.git.error = Some(format!("{} · {e}", preferences::tr("saveError"))),
                }
            }
            MenuCommand::LogPlacement => {
                self.toggle_log_placement(cx);
                self.set_surface(Surface::CommitLog, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.is_some() || self.new_entry.is_some() || self.project.leave.is_some() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let action = self.shortcut_action(event, cx);
        if self.menu.is_none() && !ui::popup_open(window) {
            if action == Some("settings") && self.surface != Surface::Welcome {
                self.open_settings("appearance", cx);
                self.present("settings", "", cx);
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            if self.input.is_none() && !matches!(self.surface, Surface::Merge | Surface::Welcome) {
                if action == Some("quick.list") {
                    self.show_menu(Group::Quick, window, cx);
                    cx.stop_propagation();
                    window.prevent_default();
                    return;
                }
                if matches!(
                    action,
                    Some("project" | "commit" | "log" | "terminal" | "nav.back" | "nav.forward" | "nav.goto" | "menu.close")
                ) && self.shell_shortcut(event, window, cx)
                {
                    window.prevent_default();
                    return;
                }
            }
        }
        if action.is_none() && mods.alt && !mods.secondary(cx) && !mods.shift && self.settings.preferences.menu_mnemonics {
            if let Some(&(group, _, _)) = GROUPS.iter().find(|(_, _, mnemonic)| *mnemonic == key) {
                self.show_menu(group, window, cx);
                cx.stop_propagation();
                window.prevent_default();
                return;
            }
        }
        let Some(menu) = self.menu else { return };
        let entries = self.menu_entries(menu.group, cx);
        match key {
            "escape" => {
                self.menu = None;
                if self.surface == Surface::Merge {
                    self.focus_merge_result(window, cx);
                } else if self.surface == Surface::ProjectFile {
                    self.focus_project_editor(window, cx);
                }
            }
            "enter" | "space" => {
                if let Some(entry) = entries.get(menu.index) {
                    self.execute_entry(entry, window, cx);
                }
            }
            "down" | "up" | "home" | "end" => {
                let start = match key {
                    "home" => entries.len() - 1,
                    "end" => 0,
                    _ => menu.index,
                };
                if let Some(index) = next_enabled(&entries, start, matches!(key, "up" | "end")) {
                    self.menu = Some(OpenMenu { index, ..menu });
                }
            }
            "left" | "right" if menu.group == Group::Quick => {}
            "left" | "right" => {
                if key == "left" && self.menu_mode(window) == MainMenu::Hamburger {
                    self.show_menu(Group::All, window, cx);
                } else if menu.group == Group::All {
                    if let Some(
                        entry @ Entry {
                            command: MenuCommand::Group(_),
                            ..
                        },
                    ) = entries.get(menu.index)
                    {
                        self.execute_entry(entry, window, cx);
                    }
                } else {
                    let index = GROUPS.iter().position(|(g, _, _)| *g == menu.group).unwrap_or(0);
                    let offset = if key == "right" { 1 } else { GROUPS.len() - 1 };
                    self.show_menu(GROUPS[(index + offset) % GROUPS.len()].0, window, cx);
                }
            }
            _ if self.settings.preferences.menu_mnemonics && key.chars().count() == 1 => {
                if let Some(entry) = entries.iter().find(|e| e.enabled && tr(e.key).to_lowercase().starts_with(key)) {
                    self.execute_entry(entry, window, cx);
                }
            }
            _ => {}
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn menu_popup(&self, menu: OpenMenu, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let entries = self.menu_entries(menu.group, cx);
        let icons = self.settings.preferences.menu_icons;
        let mut column = div()
            .flex()
            .flex_col()
            .w(px(258.))
            .py(px(5.))
            .px(px(4.))
            .border_1()
            .border_color(rgb(p.outline))
            .bg(rgb(p.button))
            .rounded(px(7.))
            .shadow_lg()
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .text_color(rgb(p.fg));
        if menu.group == Group::Quick {
            let name = self.settings.preferences.quick_name.trim();
            let title = if name.is_empty() { tr("quick.list") } else { name };
            column = column.occlude().child(
                div()
                    .text_center()
                    .truncate()
                    .pb_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_string()),
            );
        }
        for (index, entry) in entries.into_iter().enumerate() {
            if entry.divider {
                column = column.child(div().my(px(4.)).mx(px(5.)).h(px(1.)).bg(rgb(p.outline)));
            }
            let shortcut = self
                .settings
                .preferences
                .keymap
                .shortcut(entry.key)
                .unwrap_or(entry.shortcut)
                .to_owned();
            let selected = menu.index == index && entry.enabled;
            let row = div()
                .id(("menu-entry", index))
                .w_full()
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(px(4.))
                .gap_2()
                .px(px(6.))
                .when(selected, |e| e.bg(rgb(p.selection)))
                .when(!entry.enabled, |e| e.opacity(0.42))
                .when(entry.enabled, |e| e.cursor_pointer())
                .child(
                    div()
                        .w(px(16.))
                        .flex_none()
                        .when(entry.checked == Some(true), |e| e.font_weight(FontWeight::BOLD).child("✓"))
                        .when_some(entry.icon().filter(|_| icons), |e, icon| e.child(ui::icon(icon))),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .child(tr(if entry.key == "nav.goto" { "goto.menu" } else { entry.key })),
                )
                .when(matches!(entry.command, MenuCommand::Group(_)), |e| {
                    e.child(ui::icon("icons/chevronRight.svg"))
                })
                .when(!shortcut.is_empty(), |e| e.child(div().text_color(rgb(p.muted)).child(shortcut)))
                .when(entry.enabled, |row| {
                    row.on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                        if *inside && this.menu.is_some_and(|m| m.index != index) {
                            this.menu = Some(OpenMenu { index, ..menu });
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.execute_entry(&entry, window, cx)))
                });
            column = column.child(row);
        }
        column.into_any_element()
    }

    pub(super) fn menu_bar(&self, mode: MainMenu, window: &Window, cx: &Context<Self>) -> AnyElement {
        let hamburger = mode == MainMenu::Hamburger;
        let menus = if hamburger { &[(Group::All, "menu", "")][..] } else { &GROUPS[..] };
        let mut bar = div().flex().items_center().flex_none();
        for &(group, key, _) in menus {
            let open = self.menu.filter(|m| m.group != Group::Quick && (hamburger || m.group == group));
            let label = tr(key);
            let mut trigger = shell::trigger(key, label);
            if hamburger {
                trigger = trigger
                    .w(px(38.))
                    .px_0()
                    .child(ui::tinted_icon("icons/menu.svg", 21., ui::palette().icon));
            } else {
                let underline = window.modifiers().alt && self.settings.preferences.menu_mnemonics;
                let (initial, rest) = label.split_at(label.chars().next().map_or(0, char::len_utf8));
                trigger = trigger.child(
                    div()
                        .flex()
                        .font_family(ui::font())
                        .text_size(px(ui::body()))
                        .child(div().when(underline, |e| e.underline()).child(initial))
                        .child(rest),
                );
            }
            let popover = Popover::new(key)
                .trigger(trigger)
                .open(open.is_some())
                .appearance(false)
                .offset(px(1.))
                .on_open_change(cx.listener(move |this, value: &bool, window, cx| {
                    if *value {
                        this.show_menu(group, window, cx);
                    } else if this
                        .menu
                        .is_some_and(|m| m.group != Group::Quick && (hamburger || m.group == group))
                    {
                        this.menu = None;
                        cx.notify();
                    }
                }))
                .when_some(open, |popup, m| popup.child(self.menu_popup(m, cx)));
            bar = bar.child(popover);
        }
        bar.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_quick_actions_are_unique_localized_commands() {
        let keys = quick_keys().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(keys.len(), quick_keys().count());
        assert!(keys.iter().all(|key| tr(key) != *key));
        assert!(!keys.contains("exit") && !keys.contains("quick.list"));
        assert!(Settings::default()
            .preferences
            .quick_actions
            .iter()
            .all(|key| keys.contains(key.as_str())));
    }

    #[test]
    fn m5_main_menu_keyboard_skips_disabled_actions_in_both_directions() {
        let entries = [
            Entry::new("open", "", MenuCommand::Close),
            Entry::new("project.save", "", MenuCommand::Save).enabled(false),
            Entry::new("exit", "", MenuCommand::Exit),
        ];
        assert_eq!(next_enabled(&entries, 0, false), Some(2));
        assert_eq!(next_enabled(&entries, 0, true), Some(2));
        assert_eq!(next_enabled(&entries, 2, false), Some(0));
        assert_eq!(next_enabled(&[], 0, true), None);
    }
}
