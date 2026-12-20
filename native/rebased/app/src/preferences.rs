//! Settings dialog with a draft, searchable tree, navigation history and live appearance.
mod build;
mod bundles;
mod fields;
mod languages;
mod locations;
pub(super) use languages::language_name;
mod plugins;
mod shortcuts;
use super::*;
use rebased_core::settings::{MainMenu, ReviewState};
use ui::metrics as m;

fn review_name(state: ReviewState) -> &'static str {
    tr(match state {
        ReviewState::All => "reviewAll",
        ReviewState::Open => "reviewOpen",
        ReviewState::Closed => "reviewClosed",
        ReviewState::Merged => "reviewMerged",
    })
}

fn selected_review(name: &str) -> ReviewState {
    ReviewState::ALL
        .into_iter()
        .find(|state| review_name(*state) == name)
        .unwrap_or_default()
}

fn menu_name(mode: MainMenu) -> &'static str {
    tr(match mode {
        MainMenu::Hamburger => "hamburger",
        MainMenu::Merged => "mergedMenu",
        MainMenu::Separate => "separateMenu",
    })
}
use gpui::{
    component::{
        input::{Input, InputEvent, InputState},
        menu::{DropdownMenu, PopupMenuItem as Item},
        scroll::Scrollbar,
    },
    AnyElement, Div, Entity, FontWeight, Subscription,
};

pub(super) fn tr(key: &'static str) -> &'static str {
    static TEXT: std::sync::OnceLock<std::collections::HashMap<&str, &str>> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        include_str!("../assets/preferences.properties")
            .lines()
            .filter_map(|s| s.split_once('='))
            .collect()
    })
    .get(key)
    .copied()
    .unwrap_or(key)
}
const TOP: &[&str] = &[
    "appearanceGroup",
    "keymap",
    "editor",
    "plugins",
    "vcs",
    "build",
    "languages",
    "tools",
    "backup",
    "advanced",
];
const GROUPS: &[(&str, &[&str])] = &[
    (
        "appearanceGroup",
        &[
            "appearance",
            "accessibility",
            "menus",
            "system",
            "fileColors",
            "scopes",
            "notifications",
            "quickLists",
            "required",
            "trusted",
            "paths",
            "presentation",
        ],
    ),
    (
        "editor",
        &[
            "general",
            "editing",
            "font",
            "scheme",
            "style",
            "inspections",
            "templates",
            "encodings",
            "live",
            "fileTypes",
            "inlay",
            "emmet",
            "intentions",
            "reader",
            "textmate",
        ],
    ),
    (
        "scheme",
        &[
            "schemeGeneral",
            "languageDefaults",
            "schemeFont",
            "consoleFont",
            "codeReview",
            "consoleColors",
            "debugger",
            "diff",
            "userTypes",
            "vcsColors",
            "html",
            "regex",
            "xml",
            "scope",
            "images",
        ],
    ),
    (
        "vcs",
        &[
            "changelists",
            "commit",
            "confirmation",
            "mappings",
            "statusColors",
            "issue",
            "log",
            "shelf",
            "git",
            "github",
            "gitlab",
        ],
    ),
    ("languages", &["templateLanguages"]),
    ("tools", &["terminal"]),
];
fn children(page: &str) -> &'static [&'static str] {
    GROUPS.iter().find(|(k, _)| *k == page).map_or(&[], |(_, v)| *v)
}
fn parent(page: &str) -> Option<&'static str> {
    GROUPS.iter().find_map(|(k, rows)| rows.contains(&page).then_some(*k))
}
fn project_page(key: &str) -> bool {
    matches!(
        key,
        "system"
            | "fileColors"
            | "scopes"
            | "required"
            | "paths"
            | "inspections"
            | "templates"
            | "encodings"
            | "inlay"
            | "reader"
            | "vcs"
            | "changelists"
            | "commit"
            | "confirmation"
            | "mappings"
            | "statusColors"
            | "log"
            | "issue"
            | "shelf"
            | "git"
            | "github"
            | "gitlab"
            | "build"
            | "languages"
            | "templateLanguages"
            | "tools"
    )
}
fn matches_query(key: &'static str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let tokens = match key {
        "textmate" => tr("searchBundles"),
        "templateLanguages" => tr("searchLanguages"),
        "build" => tr("searchBuild"),
        "plugins" => tr("searchPlugins"),
        "required" => tr("searchRequired"),
        "paths" => tr("searchPaths"),
        "trusted" => tr("searchTrusted"),
        "presentation" => tr("searchPresentation"),
        "quickLists" => tr("searchQuick"),
        "live" => tr("searchLive"),
        "emmet" => tr("searchEmmet"),
        "inlay" => tr("searchInlay"),
        "intentions" => tr("searchIntent"),
        "fileTypes" => tr("searchTypes"),
        "scopes" => tr("searchScopes"),
        "templates" => tr("searchTemplates"),
        "encodings" => tr("searchEncoding"),
        "issue" => tr("searchIssue"),
        "terminal" => tr("searchTerminal"),
        "confirmation" => tr("searchConfirm"),
        "notifications" => tr("searchNotices"),
        "shelf" => tr("searchShelf"),
        "github" => tr("searchGithub"),
        "gitlab" => tr("searchGitlab"),
        "appearance" => tr("searchTheme"),
        "general" => tr("searchEditor"),
        "font" => tr("searchFont"),
        "commit" => tr("searchCommit"),
        "advanced" => tr("searchProject"),
        "log" => tr("searchLog"),
        _ => "",
    };
    let haystack = format!("{} {} {}", parent(key).map_or("", tr), tr(key), tokens).to_lowercase();
    query.split_whitespace().all(|s| haystack.contains(s))
}
pub(super) struct Search {
    state: Entity<InputState>,
    _sub: Subscription,
}

pub(super) struct Dialog {
    pub draft: Settings,
    page: &'static str,
    opened: HashSet<&'static str>,
    back: Vec<&'static str>,
    forward: Vec<&'static str>,
    pinned: bool,
    query: String,
    search: Option<Search>,
    plugin_search: Option<Search>,
    plugin: integrations::Integration,
    language_browser: languages::Browser,
    bundles: bundles::State,
    directory: Option<locations::Editor>,
    pub(super) fields: BTreeMap<&'static str, Search>,
    pub(super) issue_delay: Option<Search>,
    fonts: Vec<String>,
    fixed_fonts: Option<Vec<String>>,
    tree: ScrollHandle,
    tree_wheel: wheel::Wheel,
    content_wheel: wheel::Wheel,
    content: ScrollHandle,
    inspection: usize,
    os_dark: bool,
    help: bool,
    sidebar: Option<f32>,
    resize: Option<(f32, f32)>,
    offset: (f32, f32),
    drag: Option<(f32, f32, f32, f32)>,
}
impl Dialog {
    pub fn new(settings: &Settings, page: &'static str) -> Self {
        let mut this = Self {
            draft: settings.clone(),
            page,
            opened: HashSet::new(),
            back: vec![],
            forward: vec![],
            pinned: false,
            query: String::new(),
            search: None,
            plugin_search: None,
            plugin: Default::default(),
            language_browser: Default::default(),
            bundles: Default::default(),
            directory: None,
            fields: BTreeMap::new(),
            issue_delay: None,
            fonts: Vec::new(),
            fixed_fonts: None,
            tree: ScrollHandle::new(),
            tree_wheel: wheel::Wheel::default(),
            content_wheel: wheel::Wheel::default(),
            content: ScrollHandle::new(),
            inspection: 0,
            os_dark: true,
            help: false,
            sidebar: None,
            resize: None,
            offset: (0., 0.),
            drag: None,
        };
        this.reveal(page);
        this
    }
    fn rows(&self) -> Vec<(&'static str, usize)> {
        fn append(d: &Dialog, out: &mut Vec<(&'static str, usize)>, key: &'static str, depth: usize) {
            let query = &d.query;
            let i = out.len();
            out.push((key, depth));
            if !query.is_empty() || d.opened.contains(key) {
                for &child in children(key) {
                    append(d, out, child, depth + 1);
                }
            }
            if out.len() == i + 1 && !matches_query(key, query) {
                out.pop();
            }
        }
        let mut out = vec![];
        for &key in TOP {
            append(self, &mut out, key, 0);
        }
        out
    }
    fn reveal(&mut self, page: &'static str) {
        self.page = page;
        let mut current = page;
        while let Some(group) = parent(current) {
            self.opened.insert(group);
            current = group;
        }
        if !self.query.is_empty() && !self.rows().iter().any(|(key, _)| *key == page) {
            self.query.clear();
            self.search = None;
        }
        self.content = ScrollHandle::new();
        if let Some(i) = self.rows().iter().position(|(k, _)| *k == page) {
            self.tree.scroll_to_item(i);
        }
    }
    fn visit(&mut self, page: &'static str) {
        if page != self.page {
            self.back.push(self.page);
            self.forward.clear();
            self.reveal(page);
        }
    }
    fn toggle(&mut self, page: &'static str) {
        if children(page).is_empty() {
            return;
        }
        if !self.opened.remove(page) {
            self.opened.insert(page);
        } else if !self.rows().iter().any(|(k, _)| *k == self.page) {
            self.visit(page);
        }
    }
    fn history(&mut self, back: bool) {
        let dest = if back { self.back.pop() } else { self.forward.pop() };
        if let Some(page) = dest {
            if back {
                self.forward.push(self.page);
            } else {
                self.back.push(self.page);
            }
            self.reveal(page);
        }
    }
    fn recent_pages(&self) -> Vec<&'static str> {
        let mut pages = vec![self.page];
        for &page in self.back.iter().rev().chain(self.forward.iter().rev()) {
            if !pages.contains(&page) {
                pages.push(page);
                if pages.len() == 10 {
                    break;
                }
            }
        }
        pages
    }

    fn filter(&mut self, value: String) {
        self.query = value.trim().to_lowercase();
        let rows = self.rows();
        if !self.query.is_empty() {
            if let Some(&(page, _)) = rows
                .iter()
                .filter(|(key, _)| matches_query(key, &self.query))
                .min_by_key(|(key, _)| {
                    let label = tr(key).to_lowercase();
                    if label == self.query {
                        0
                    } else if label.starts_with(&self.query) {
                        1
                    } else if label.contains(&self.query) {
                        2
                    } else {
                        3
                    }
                })
            {
                self.visit(page);
            }
        }
        self.tree.scroll_to_item(0);
    }
    fn width(&self) -> f32 {
        self.sidebar
            .unwrap_or(if self.opened.contains("editor") || self.opened.contains("appearanceGroup") {
                244.
            } else {
                m::SETTINGS_NAV
            })
    }
}

impl RootView {
    pub(super) fn settings_project(&self) -> Option<PathBuf> {
        self.git.session.as_ref()?;
        let root = &self.git.settings_root;
        rebased_core::locations::valid_folder(root).then(|| root.clone())
    }

    pub(super) fn open_settings(&mut self, page: &'static str, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.preferences {
            p.visit(page);
        } else {
            self.preferences = Some(Dialog::new(&self.settings, page));
        }
        cx.notify();
    }
    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preferences = None;
        self.settings_note = None;
        if self.surface != Surface::ProjectFile || !self.focus_project_editor(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }
    fn apply_settings(&mut self, close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.preferences else { return };
        if dialog.directory.is_some() || dialog.bundles.active() || dialog.language_browser.override_pending() {
            return;
        }
        if let Some(delay) = &dialog.issue_delay {
            if parse_delay(&delay.state.read(cx).value()).is_none() {
                self.settings_note = Some(tr("invalidDelay").into());
                cx.notify();
                return;
            }
        }
        let options = &dialog.draft.preferences;
        if options.live_enabled
            && (options.live_key.is_empty() || options.live_key.chars().any(char::is_whitespace) || options.live_body.is_empty())
        {
            self.settings_note = Some(tr("liveInvalid").into());
            cx.notify();
            return;
        }
        if let Some(key) = dialog.invalid_field() {
            self.settings_note = Some(format!("{} {}", tr(key), tr("invalidField")));
            cx.notify();
            return;
        }
        let mut draft = dialog.draft.clone();
        draft.recent.clone_from(&self.settings.recent);
        if self.settings != draft {
            if let Err(error) = draft.save(&self.settings_path) {
                self.settings_note = Some(format!("{} · {error}", tr("saveError")));
                cx.notify();
                return;
            }
            self.accept_settings(draft, cx);
            self.settings_note = None;
        }
        if close {
            self.close_settings(window, cx);
        } else {
            cx.notify();
        }
    }
    pub(super) fn accept_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        if !settings.preferences.presentation {
            self.presentation = None;
        }
        if self.settings.enable_indexing != settings.enable_indexing {
            self.cancel_indexing();
            self.git.set_indexing(settings.enable_indexing);
        }
        if !settings.preferences.log_merge_parents && self.git.diff_parent != 0 {
            self.compare_parent(0, cx);
        }
        if self.settings.log_in_editor != settings.log_in_editor {
            self.log_ui = None;
            self.log_layout = if settings.log_in_editor {
                LogLayout::EditorArea
            } else {
                LogLayout::ToolWindow
            };
        }
        if self.settings.preferences.group_changes != settings.preferences.group_changes
            || self.settings.preferences.show_unversioned != settings.preferences.show_unversioned
        {
            self.git.update_changes(|panel| {
                panel.changes.directories = settings.preferences.group_changes;
                panel.changes.show_unversioned = settings.preferences.show_unversioned;
                panel.rebuild_change_tree();
            });
        }
        let old = &self.settings.preferences;
        let new = &settings.preferences;
        if (old.github_state, old.github_limit, old.github_diff) != (new.github_state, new.github_limit, new.github_diff) {
            self.git.github_state = new.github_state.name().into();
            self.git.github_limit = new.github_limit;
            self.git.github_show_diff = new.github_diff;
            if new.github_enabled && self.surface == Surface::GitHub {
                self.git.load_github();
            }
        }
        if (old.gitlab_state, old.gitlab_limit) != (new.gitlab_state, new.gitlab_limit) {
            self.git.gitlab_state = new.gitlab_state;
            self.git.gitlab_limit = new.gitlab_limit;
            if new.gitlab_enabled && self.surface == Surface::GitLab {
                self.git.load_gitlab();
            }
        }
        if let Some(terminal) = &self.terminal {
            terminal.update(cx, |terminal, cx| terminal.apply_preferences(&settings.preferences, cx));
        }
        let refresh = self.settings.preferences.show_hidden != settings.preferences.show_hidden
            || self.settings.preferences.ignored_names != settings.preferences.ignored_names;
        let reload_bundles = old.textmate_enabled != new.textmate_enabled || old.textmate_bundles != new.textmate_bundles;
        let changed_policy = self.build_policy(&self.settings) != self.build_policy(&settings);
        self.settings = settings;
        if reload_bundles {
            self.load_textmate(cx);
        }
        if changed_policy {
            self.watch_build_files(false, cx);
        }
        if !integrations::enabled_for(self.surface, &self.settings.preferences) {
            self.set_surface(Surface::Status, cx);
        }
        if !self.settings.preferences.terminal_enabled && self.console_tab == 2 {
            self.console_tab = 1;
        }
        if refresh {
            self.refresh_project(cx);
        }
        cx.notify();
    }
    pub(super) fn toggle_log_placement(&mut self, cx: &mut Context<Self>) {
        self.change_log_options(|s| s.log_in_editor = !s.log_in_editor, cx);
    }

    pub(super) fn change_log_options(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.change_view_options("log", change, cx);
    }

    pub(super) fn change_view_options(&mut self, page: &'static str, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        change(&mut next);
        match next.save(&self.settings_path) {
            Ok(()) => self.accept_settings(next, cx),
            Err(reason) => {
                self.settings_note = Some(reason);
                self.open_settings(page, cx);
            }
        }
    }
    pub(super) fn sync_preferences(&mut self, os_dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.load_language_tree(cx);
        let Some(d) = self.preferences.as_mut() else { return };
        d.os_dark = os_dark;
        d.sync_fields(window, cx);
        if d.page == "plugins" && d.plugin_search.is_none() {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(tr("findPlugin")));
            let sub = cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify());
            d.plugin_search = Some(Search { state, _sub: sub });
        }
        if d.fonts.is_empty() {
            d.fonts = cx.text_system().all_font_names();
            d.fonts.extend([ui::FONT_UI.to_string(), ui::FONT_MONO.to_string()]);
            d.fonts
                .retain(|name| !name.starts_with('@') && !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control));
            d.fonts.sort_by_cached_key(|name| name.to_lowercase());
            d.fonts.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        }
        if d.fixed_fonts.is_none() && d.draft.preferences.monospaced && matches!(d.page, "font" | "schemeFont" | "consoleFont") {
            let system = cx.text_system();
            d.fixed_fonts = Some(
                d.fonts
                    .iter()
                    .filter(|name| {
                        let id = system.resolve_font(&gpui::font((*name).clone()));
                        let width = |ch| system.layout_width(id, px(16.), ch);
                        let narrow = width('i');
                        narrow > px(0.) && ['W', '0', ' '].into_iter().all(|ch| (f32::from(width(ch) - narrow)).abs() < 0.05)
                    })
                    .cloned()
                    .collect(),
            );
        }
        if d.page == "log" && d.issue_delay.is_none() {
            let value = d.draft.preferences.log_issue_delay.to_string();
            let state = cx.new(|cx| InputState::new(window, cx).default_value(value));
            let sub = cx.subscribe(&state, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(d) = &mut this.preferences {
                        if let Some(ms) = parse_delay(&input.read(cx).value()) {
                            d.draft.preferences.log_issue_delay = ms;
                            if this.settings_note.as_deref() == Some(tr("invalidDelay")) {
                                this.settings_note = None;
                            }
                        } else {
                            this.settings_note = Some(tr("invalidDelay").into());
                        }
                    }
                    cx.notify();
                }
            });
            d.issue_delay = Some(Search { state, _sub: sub });
        }
        if d.search.is_none() {
            let state = cx.new(|cx| InputState::new(window, cx));
            let sub = cx.subscribe(&state, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(d) = &mut this.preferences {
                        d.filter(input.read(cx).value().to_string());
                    }
                    cx.notify();
                }
            });
            window.focus(&self.focus_handle, cx);
            d.search = Some(Search { state, _sub: sub });
        }
    }
    pub(super) fn settings_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else { return };
        if window.context_stack().iter().any(|context| context.contains("PopupMenu")) {
            return;
        }
        let key = event.keystroke.key.as_str();
        if d.bundles.active() {
            match key {
                "escape" => self.finish_bundle(false, window, cx),
                "enter" => self.finish_bundle(true, window, cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if d.language_browser.override_pending() {
            if key == "escape" || key == "enter" {
                d.language_browser.finish(&mut d.draft, (key == "enter").then_some(false));
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if d.directory.is_some() {
            match key {
                "escape" => self.finish_location(false, window, cx),
                "enter" => self.finish_location(true, window, cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        let m = event.keystroke.modifiers;
        let state = d.search.as_ref().map(|s| s.state.clone());
        if key == "escape" && d.page == "plugins" {
            if let Some(search) = &d.plugin_search {
                let input = search.state.read(cx);
                if input.focus_handle(cx).is_focused(window) && !input.value().is_empty() {
                    search.state.update(cx, |v, cx| v.set_value("", window, cx));
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
            }
        }
        if d.fields
            .values()
            .chain(d.plugin_search.iter())
            .any(|field| field.state.read(cx).focus_handle(cx).is_focused(window))
            && !matches!(key, "tab" | "escape" | "enter")
            && !(key == "f" && m.secondary(cx))
            && !m.alt
        {
            return;
        }
        let in_search = state.as_ref().is_some_and(|s| s.read(cx).focus_handle(cx).is_focused(window));
        if let Some(input) = d
            .issue_delay
            .as_ref()
            .map(|s| s.state.clone())
            .filter(|s| s.read(cx).focus_handle(cx).is_focused(window))
        {
            match key {
                "up" | "down" => {
                    let step = if key == "up" { 250 } else { -250 };
                    let value = (i32::from(d.draft.preferences.log_issue_delay) + step).clamp(0, 2500);
                    input.update(cx, |v, cx| v.set_value(value.to_string(), window, cx));
                    d.draft.preferences.log_issue_delay = value as u16;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "left" | "right" | "home" | "end" if !m.alt => return,
                _ => {}
            }
        }
        let mnemonic = m.alt && !m.secondary(cx) && !m.shift && d.draft.preferences.control_mnemonics;
        match key {
            "a" if mnemonic => self.apply_settings(false, window, cx),
            "o" if mnemonic => self.apply_settings(true, window, cx),
            "c" if mnemonic => self.close_settings(window, cx),
            "escape" if !d.query.is_empty() => {
                if let Some(state) = state {
                    state.update(cx, |input, cx| input.set_value("", window, cx));
                }
                d.filter(String::new());
            }
            "escape" => self.close_settings(window, cx),
            "enter" => self.apply_settings(true, window, cx),
            "left" | "right" if m.alt => d.history(key == "left"),
            "f" if m.secondary(cx) || mnemonic => {
                if let Some(state) = state {
                    state.update(cx, |v, cx| v.focus(window, cx));
                }
            }
            "tab" => {
                if in_search {
                    window.focus(&self.focus_handle, cx);
                } else if let Some(state) = state {
                    state.update(cx, |v, cx| v.focus(window, cx));
                }
            }
            "up" | "down" | "home" | "end" if !in_search || matches!(key, "up" | "down") => {
                let rows = d.rows();
                if !rows.is_empty() {
                    let current = rows.iter().position(|(k, _)| *k == d.page).unwrap_or(0);
                    let next = match key {
                        "up" => current.saturating_sub(1),
                        "down" => (current + 1).min(rows.len() - 1),
                        "home" => 0,
                        _ => rows.len() - 1,
                    };
                    d.visit(rows[next].0);
                    window.focus(&self.focus_handle, cx);
                }
            }
            "left" if !in_search => {
                if d.opened.contains(d.page) {
                    d.toggle(d.page);
                } else if let Some(parent) = parent(d.page) {
                    d.visit(parent);
                }
            }
            "right" if !in_search => {
                if d.opened.contains(d.page) {
                    if let Some(&child) = children(d.page).first() {
                        d.visit(child);
                    }
                } else {
                    d.toggle(d.page);
                }
            }
            _ if !in_search
                && !m.alt
                && !m.control
                && !m.platform
                && event.keystroke.key_char.as_deref().unwrap_or(key).chars().count() == 1 =>
            {
                if let Some(state) = state {
                    let text = event.keystroke.key_char.as_deref().unwrap_or(key);
                    let value = format!("{}{text}", d.query);
                    state.update(cx, |v, cx| {
                        v.focus(window, cx);
                        v.set_value(value, window, cx);
                    });
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

fn parse_delay(value: &str) -> Option<u16> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|&n| n <= 2500)
}

fn row() -> Div {
    div().flex().flex_none().items_center().min_w_0().whitespace_nowrap()
}
fn column() -> Div {
    div().flex().flex_col().min_w_0()
}
fn spacer() -> Div {
    div().flex_1().min_w_0()
}
fn line() -> Div {
    div().h(px(1.)).w_full().flex_none().bg(rgb(ui::border()))
}
fn label(key: &'static str) -> Div {
    div().flex_none().child(tr(key))
}
fn note(key: &'static str) -> Div {
    div()
        .text_size(px(ui::small()))
        .text_color(rgb(ui::secondary()))
        .line_height(px(15.))
        .child(tr(key))
}
fn heading(key: &'static str) -> Div {
    row()
        .h(px(22.))
        .gap(px(6.))
        .child(tr(key))
        .child(div().flex_1().h(px(1.)).bg(rgb(ui::palette().inactive)))
}
fn project_mark() -> Div {
    div()
        .w(px(9.))
        .h(px(8.))
        .flex_none()
        .rounded(px(2.))
        .border_1()
        .border_color(rgb(ui::secondary()))
        .pt(px(1.))
        .child(div().h(px(1.)).bg(rgb(ui::secondary())))
}
fn visit(key: &'static str, caption: &'static str, cx: &Context<RootView>) -> impl IntoElement + use<> {
    row()
        .id(SharedString::from(format!("settings-link-{}", caption)))
        .cursor_pointer()
        .h(px(21.))
        .text_color(rgb(ui::link()))
        .hover(|s| s.underline())
        .child(tr(caption))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(d) = &mut this.preferences {
                d.visit(key);
            }
            window.focus(&this.focus_handle, cx);
            cx.notify();
        }))
}
fn check(key: &'static str, checked: bool, set: fn(&mut Settings, bool), cx: &Context<RootView>) -> AnyElement {
    row()
        .id(SharedString::from(format!("setting-{}", key)))
        .gap(px(8.))
        .h(px(ui::form_row()))
        .cursor_pointer()
        .tab_index(0)
        .child(ui::checkbox(checked))
        .child(label(key))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(d) = &mut this.preferences {
                set(&mut d.draft, !checked);
            }
            window.focus(&this.focus_handle, cx);
            cx.notify();
        }))
        .into_any_element()
}
type SetChoice = fn(&mut Settings, &str);
struct Choice {
    key: &'static str,
    value: String,
    items: Vec<String>,
    width: f32,
    disabled: bool,
    default: bool,
    set: SetChoice,
}
impl Choice {
    fn new(key: &'static str, value: impl ToString, width: f32, items: impl IntoIterator<Item = impl ToString>, set: SetChoice) -> Self {
        Self {
            key,
            value: value.to_string(),
            items: items.into_iter().map(|i| i.to_string()).collect(),
            width,
            disabled: false,
            default: false,
            set,
        }
    }
    fn disabled(mut self, b: bool) -> Self {
        self.disabled = b;
        self
    }
    fn render(self, cx: &Context<RootView>) -> AnyElement {
        let p = ui::palette();
        let value = self.value;
        let mut button = row()
            .text_size(px(ui::body()))
            .id(SharedString::from(format!("settings-choice-{}", self.key)))
            .gap(px(6.))
            .w(px(self.width))
            .h(px(28.))
            .px(px(8.))
            .rounded(px(4.))
            .bg(rgb(if self.disabled {
                p.bg
            } else if p.bg == 0x191a1c {
                0x26282c
            } else {
                p.button
            }))
            .border_1()
            .border_color(rgb(p.outline))
            .child(div().truncate().child(value.clone()))
            .when(self.default, |el| {
                el.child(div().truncate().text_color(rgb(ui::secondary())).child(tr("themeDefault")))
            })
            .child(spacer())
            .child(ui::tinted_icon("icons/chevronDown.svg", 12., p.icon));
        if self.disabled {
            return button.opacity(0.48).into_any_element();
        }
        button = button
            .cursor_pointer()
            .tab_index(0)
            .hover(move |s| s.border_color(rgb(p.icon)))
            .focus_visible(move |s| s.border_color(rgb(p.accent)));
        let root = cx.weak_entity();
        shell::trigger(SharedString::from(format!("picker-{}", self.key)), tr(self.key))
            .px_0()
            .w(px(self.width))
            .h(px(28.))
            .child(button)
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu
                    .min_w(px(self.width))
                    .when(self.items.len() > 12, |menu| menu.scrollable(true).max_h(px(300.)));
                for name in &self.items {
                    let owner = root.clone();
                    let label = name.clone();
                    let selected = if self.default { name == tr("themeDefault") } else { *name == value };
                    let set = self.set;
                    menu = menu.item(Item::new(label.clone()).checked(selected).on_click(move |_, window, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(d) = &mut this.preferences {
                                set(&mut d.draft, &label);
                            }
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        });
                    }));
                }
                menu
            })
            .into_any_element()
    }
}
impl Dialog {
    fn navigation(&self, cx: &Context<RootView>) -> AnyElement {
        let p = ui::palette();
        let mut nav = column()
            .w(px(self.width() - 1.))
            .max_w(gpui::relative(0.44))
            .flex_none()
            .h_full()
            .overflow_hidden();
        if let Some(search) = &self.search {
            let owner = cx.weak_entity();
            let pages = self.recent_pages();
            let input = search.state.clone();
            let history = shell::trigger("settings-recent", tr("recentPages"))
                .px_0()
                .h(px(20.))
                .child(
                    row()
                        .child(ui::icon("icons/search.svg"))
                        .child(ui::tinted_icon("icons/chevronDown.svg", 9., p.icon)),
                )
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu.min_w(px(198.));
                    for (i, &page) in pages.iter().enumerate() {
                        let root = owner.clone();
                        let field = input.clone();
                        menu = menu.item(Item::new(tr(page)).checked(i == 0).on_click(move |_, window, cx| {
                            let _ = root.update(cx, |this, cx| {
                                if let Some(d) = &mut this.preferences {
                                    field.update(cx, |s, cx| s.set_value("", window, cx));
                                    d.filter(String::new());
                                    d.visit(page);
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }
                            });
                        }));
                    }
                    menu
                });
            nav = nav.child(
                div()
                    .mx(px(8.))
                    .mt(px(10.))
                    .mb(px(9.))
                    .h(px(m::FIELD.max(ui::body() + 10.)))
                    .flex_none()
                    .child(ui::field(
                        Input::new(&search.state).prefix(history).cleanable(true).aria_label(tr("search")),
                        m::FIELD,
                    )),
            );
        }
        let mut tree = column()
            .id("settings-tree")
            .size_full()
            .track_scroll(&self.tree)
            .overflow_y_scroll();
        let rows = self.rows();
        if rows.is_empty() {
            tree = tree.child(div().px_3().child(note("empty")));
        }
        for (key, level) in rows {
            let selected = key == self.page;
            let group = !children(key).is_empty();
            let indicator = group || matches!(key, "general" | "system" | "style" | "languages");
            let open = self.opened.contains(key) || !self.query.is_empty();
            let arrow = row()
                .id(SharedString::from(format!("settings-expander-{}", key)))
                .w(px(24.))
                .justify_center()
                .h_full()
                .when(indicator, |el| {
                    el.cursor_pointer()
                        .child(ui::tinted_icon(
                            if open { "icons/chevronDown.svg" } else { "icons/chevronRight.svg" },
                            13.,
                            p.icon,
                        ))
                        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            if event.click_count() < 2 {
                                if let Some(d) = &mut this.preferences {
                                    if group {
                                        d.toggle(key);
                                    } else {
                                        d.visit(key);
                                    }
                                }
                            }
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }))
                });
            tree = tree.child(
                row()
                    .id(SharedString::from(format!("settings-page-{}", key)))
                    .h(px(ui::settings_row()))
                    .pl(px(10. + level as f32 * 16.))
                    .pr(px(9.))
                    .when(selected, |el| el.bg(rgb(p.selection)))
                    .when(!selected, |el| el.hover(move |s| s.bg(rgb(p.hover))))
                    .child(arrow)
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .when(level == 0, |el| el.font_weight(FontWeight::BOLD))
                            .child(tr(key)),
                    )
                    .when(project_page(key), |el| el.child(project_mark()))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.visit(key);
                            if group && (event.click_count() == 2 || !d.opened.contains(key)) {
                                d.toggle(key);
                            }
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    })),
            );
        }
        nav.child(
            div()
                .relative()
                .min_h_0()
                .flex_1()
                .child(tree)
                .child(self.tree_wheel.layer(&self.tree))
                .child(Scrollbar::vertical(&self.tree).viewport_from_layout()),
        )
        .into_any_element()
    }

    fn breadcrumb(&self, cx: &Context<RootView>) -> AnyElement {
        let mut title = row().h(px(36.)).pl(px(16.)).pr(px(9.)).gap(px(5.)).overflow_hidden();
        let mut keys = vec![self.page];
        while let Some(name) = parent(keys.last().unwrap()) {
            keys.push(name);
        }
        for &key in keys.iter().rev() {
            title = title
                .child(
                    div()
                        .id(SharedString::from(format!("crumb-{}", key)))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(tr(key))
                        .when(key != self.page, |el| {
                            el.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| this.open_settings(key, cx)))
                        }),
                )
                .when(key != self.page, |el| {
                    el.child(ui::tinted_icon("icons/chevronRight.svg", 12., ui::fg()))
                });
        }
        title = title
            .when(project_page(self.page), |el| el.child(project_mark().ml(px(14.))))
            .child(spacer());
        for (key, path, enabled) in [
            ("back", "icons/arrowLeft.svg", !self.back.is_empty()),
            ("forward", "icons/arrowRight.svg", !self.forward.is_empty()),
            ("pin", "icons/pin.svg", true),
        ] {
            title = title.child(
                ui::action(key, path, tr(key), key == "pin" && self.pinned)
                    .size(px(22.))
                    .when(!enabled, |el| el.opacity(0.38))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(d) = &mut this.preferences {
                            if key == "pin" {
                                d.pinned = !d.pinned;
                            } else {
                                d.history(key == "back");
                            }
                        }
                        cx.notify();
                    })),
            );
        }
        title.into_any_element()
    }
    fn scheme_dropdown(&self, cx: &Context<RootView>) -> AnyElement {
        let mut choice = Choice::new(
            "schemeLabel",
            colors::scheme_name(&self.draft, self.os_dark),
            194.,
            std::iter::once(tr("themeDefault")).chain(colors::schemes()),
            |s, name| {
                s.preferences.color_scheme = if name == tr("themeDefault") { String::new() } else { name.into() };
            },
        );
        choice.default = self.draft.preferences.color_scheme.is_empty();
        choice.render(cx)
    }
    fn scheme_menu(&self, cx: &Context<RootView>) -> AnyElement {
        let owner = cx.weak_entity();
        shell::trigger("scheme-menu", tr("gear"))
            .px_0()
            .size(px(24.))
            .child(ui::icon("icons/settings.svg"))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                for page in ["revert", "scheme", "font", "diff"] {
                    let root = owner.clone();
                    menu = menu.item(Item::new(tr(page)).on_click(move |_, _, cx| {
                        let _ = root.update(cx, |this, cx| {
                            if let Some(d) = &mut this.preferences {
                                if page == "revert" {
                                    d.draft.preferences.color_scheme.clear();
                                } else {
                                    d.visit(page);
                                }
                            }
                            cx.notify();
                        });
                    }));
                }
                menu
            })
            .into_any_element()
    }

    fn appearance(&self, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let sync = self.draft.theme == ThemeMode::System;
        let theme = colors::theme(&self.draft, self.os_dark)["name"].as_str().unwrap();
        let ui_font = if o.ui_font.is_empty() { ui::FONT_UI } else { &o.ui_font };
        let font_row = row()
            .gap(px(7.))
            .h(px(28.))
            .child(check("custom", o.custom_font, |s, v| s.preferences.custom_font = v, cx))
            .child(
                Choice::new("custom", ui_font, 266., &self.fonts, |s, v| s.preferences.ui_font = v.into())
                    .disabled(!o.custom_font)
                    .render(cx),
            )
            .child(label("size").ml(px(9.)).when(!o.custom_font, |el| el.opacity(0.43)))
            .child(
                Choice::new("size", o.ui_size, 86., 10..=24, |s, v| {
                    s.preferences.ui_size = v.parse().unwrap_or(12)
                })
                .disabled(!o.custom_font)
                .render(cx),
            );
        let left = column()
            .w(px(313.))
            .flex_none()
            .child(check("compact", o.compact, |s, v| s.preferences.compact = v, cx))
            .child(note("compactInfo").ml(px(24.)).mt(px(4.)).mb(px(10.)))
            .child(check("path", o.full_path, |s, v| s.preferences.full_path = v, cx))
            .child(div().h(px(6.)))
            .child(check("project", o.project_colors, |s, v| s.preferences.project_colors = v, cx))
            .child(
                note("projectInfo")
                    .whitespace_normal()
                    .ml(px(24.))
                    .mt(px(4.))
                    .w(px(225.))
                    .mb(px(10.)),
            )
            .child(check("keep", o.keep_popups, |s, v| s.preferences.keep_popups = v, cx));
        let right = column()
            .gap(px(6.))
            .child(check("alt", o.alt_drag, |s, v| s.preferences.alt_drag = v, cx))
            .child(check("smooth", o.smooth_scrolling, |s, v| s.preferences.smooth_scrolling = v, cx))
            .child(check(
                "mnemonics",
                o.control_mnemonics,
                |s, v| s.preferences.control_mnemonics = v,
                cx,
            ))
            .child(check(
                "menuMnemonics",
                o.menu_mnemonics,
                |s, v| s.preferences.menu_mnemonics = v,
                cx,
            ))
            .child(check("menuIcons", o.menu_icons, |s, v| s.preferences.menu_icons = v, cx));
        let tree = row()
            .items_start()
            .ml(px(24.))
            .mt(px(10.))
            .child(
                column()
                    .w(px(313.))
                    .gap(px(6.))
                    .child(check("guides", o.tree_guides, |s, v| s.preferences.tree_guides = v, cx))
                    .child(check("single", o.single_click, |s, v| s.preferences.single_click = v, cx)),
            )
            .child(
                column()
                    .gap(px(6.))
                    .child(check("hidden", o.show_hidden, |s, v| s.preferences.show_hidden = v, cx))
                    .child(check(
                        "fileStatusColors",
                        o.show_file_colors,
                        |s, v| s.preferences.show_file_colors = v,
                        cx,
                    )),
            );
        column()
            .pt(px(10.))
            .px(px(16.))
            .pb_4()
            .flex_none()
            .child(
                row()
                    .gap(px(7.))
                    .h(px(28.))
                    .child(label("theme"))
                    .child(
                        Choice::new(
                            "theme",
                            theme,
                            180.,
                            colors::themes().iter().map(|t| t["name"].as_str().unwrap()),
                            colors::select,
                        )
                        .render(cx),
                    )
                    .child(div().w(px(2.)))
                    .child(
                        row()
                            .id("sync-os")
                            .cursor_pointer()
                            .gap(px(8.))
                            .child(ui::checkbox(sync))
                            .child(label("os"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &mut this.preferences {
                                    if sync {
                                        colors::select(&mut d.draft, theme);
                                    } else {
                                        d.draft.theme = ThemeMode::System;
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        ui::action("os-options", "icons/settings.svg", tr("os"), false)
                            .when(!sync, |el| el.opacity(0.42))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if sync {
                                    this.open_settings("system", cx);
                                }
                            })),
                    ),
            )
            .child(
                row()
                    .mt(px(9.))
                    .h(px(28.))
                    .ml(px(24.))
                    .gap(px(12.))
                    .child(label("editorScheme"))
                    .child(self.scheme_dropdown(cx))
                    .child(self.scheme_menu(cx)),
            )
            .child(div().ml(px(24.)).mt(px(13.)).child(check(
                "separate",
                o.separate_background,
                |s, v| s.preferences.separate_background = v,
                cx,
            )))
            .child(note("separateInfo").ml(px(48.)).mt(px(3.)).mb(px(22.)))
            .child(font_row)
            .child(heading("ui").mt(px(30.)))
            .child(row().items_start().ml(px(24.)).mt(px(10.)).child(left).child(right))
            .child(
                row().mt(px(18.)).ml(px(24.)).gap(px(6.)).child(label("mainMenu")).child(
                    Choice::new(
                        "mainMenu",
                        menu_name(o.main_menu),
                        218.,
                        MainMenu::ALL.map(menu_name),
                        |s, value| {
                            if let Some(mode) = MainMenu::ALL.into_iter().find(|&m| menu_name(m) == value) {
                                s.preferences.main_menu = mode;
                            }
                        },
                    )
                    .render(cx),
                ),
            )
            .child(
                row()
                    .mt(px(20.))
                    .ml(px(24.))
                    .child(ui::disabled_button(tr("background")).h(px(28.))),
            )
            .child(heading("trees").mt(px(30.)))
            .child(tree)
            .child(heading("menus").mt(px(24.)))
            .child(
                div()
                    .ml(px(24.))
                    .child(check("statusBar", o.show_status_bar, |s, v| s.preferences.show_status_bar = v, cx)),
            )
    }

    fn preview(&self) -> Div {
        let e = ui::editor();
        let opts = &self.draft.preferences;
        let mut preview = column()
            .w_full()
            .py_2()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(e.bg))
            .text_color(rgb(e.fg))
            .font_family(ui::editor_font())
            .font_features(ui::editor_features())
            .text_size(px(ui::editor_size()))
            .overflow_hidden();
        let sample = vec![
            tr("sampleComment").to_owned(),
            "pub fn commit() {".into(),
            format!("\tlet message = \"{}\";", tr("sampleMessage")),
            "\tlet files = 42;".into(),
            "}".into(),
        ];
        for (i, text) in sample.into_iter().enumerate() {
            preview = preview.child(
                row()
                    .h(px(ui::editor_height()))
                    .when(i == 2 && opts.highlight_line, |el| el.bg(rgb(e.current)))
                    .when(opts.line_numbers, |el| {
                        el.child(
                            div()
                                .w(px(42.))
                                .text_right()
                                .pr(px(10.))
                                .bg(rgb(e.gutter))
                                .text_color(rgb(if i == 2 { e.active_number } else { e.numbers }))
                                .child((i + 1).to_string()),
                        )
                    })
                    .child(colors::source(
                        text,
                        e,
                        opts,
                        &colors::Syntax::native(rebased_core::language::Language::Rust),
                    )),
            );
        }
        preview
    }
    fn font_page(&self, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let fonts = if o.monospaced {
            self.fixed_fonts.as_ref().unwrap_or(&self.fonts)
        } else {
            &self.fonts
        };
        let settings = column()
            .w(px(354.))
            .flex_none()
            .px(px(10.))
            .pt(px(11.))
            .gap(px(12.))
            .child(
                row().gap(px(6.)).child(label("fontLabel")).child(
                    Choice::new("fontLabel", &o.editor_font, 296., fonts, |s, v| {
                        s.preferences.editor_font = v.into()
                    })
                    .render(cx),
                ),
            )
            .child(
                row()
                    .gap(px(7.))
                    .child(label("size"))
                    .child(
                        Choice::new(
                            "editor-size",
                            format!("{}.0", o.editor_size),
                            80.,
                            (8..=36).map(|v| format!("{v}.0")),
                            |s, v| s.preferences.editor_size = v.trim_end_matches(".0").parse().unwrap_or(13),
                        )
                        .render(cx),
                    )
                    .child(label("spacing").ml(px(9.)))
                    .child(
                        Choice::new(
                            "spacing",
                            format!("{:.1}", o.line_spacing as f32 / 10.),
                            74.,
                            (8..=24).map(|v| format!("{:.1}", v as f32 / 10.)),
                            |s, v| s.preferences.line_spacing = (v.parse::<f32>().unwrap_or(1.2) * 10.).round() as u8,
                        )
                        .render(cx),
                    ),
            )
            .child(check("monospaced", o.monospaced, |s, v| s.preferences.monospaced = v, cx))
            .child(check("ligatures", o.ligatures, |s, v| s.preferences.ligatures = v, cx))
            .child(row().gap_1().child(note("readerHint")).child(visit("reader", "reader", cx)))
            .child(heading("typography").mt(px(40.)))
            .child(
                row().gap_2().child(label("tabs")).child(
                    Choice::new("tabs", o.tab_size, 62., 1..=8, |s, v| {
                        s.preferences.tab_size = v.parse().unwrap_or(4)
                    })
                    .render(cx),
                ),
            )
            .child(row().child(
                ui::button("restore-font", tr("restore"), false).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(d) = &mut this.preferences {
                        let o = &mut d.draft.preferences;
                        o.editor_font = ui::FONT_MONO.into();
                        o.editor_size = 13;
                        o.line_spacing = 12;
                        o.tab_size = 4;
                        o.ligatures = false;
                        o.monospaced = false;
                        o.hard_tabs = false;
                    }
                    cx.notify();
                })),
            ));
        let e = ui::editor();
        let mut preview = column()
            .flex_1()
            .min_w_0()
            .bg(rgb(e.bg))
            .text_color(rgb(e.fg))
            .font_family(ui::editor_font())
            .font_features(ui::editor_features())
            .text_size(px(ui::editor_size()))
            .border_l_1()
            .border_color(rgb(ui::border()))
            .overflow_hidden()
            .pb_2();
        for (i, text) in tr("fontSample").split('|').enumerate() {
            preview = preview.child(
                row()
                    .pl(px(12.))
                    .h(px(ui::editor_height()))
                    .when(i == 0, |el| el.bg(rgb(e.current)))
                    .when((16..=20).contains(&i), |el| el.font_weight(FontWeight::BOLD))
                    .child(text),
            );
        }
        row()
            .items_start()
            .border_t_1()
            .border_color(rgb(ui::border()))
            .child(settings)
            .child(preview)
    }
    fn scheme(&self, cx: &Context<RootView>) -> Div {
        let mut page = column()
            .px(px(16.))
            .pt(px(13.))
            .pb_4()
            .flex_none()
            .child(
                row()
                    .h(px(28.))
                    .gap(px(12.))
                    .child(label("schemeLabel"))
                    .child(self.scheme_dropdown(cx))
                    .child(self.scheme_menu(cx))
                    .child(visit("appearance", "changeTheme", cx)),
            )
            .child(line().mt(px(4.)).mb(px(12.)));
        if self.page == "scheme" {
            page = page.child(label("configure")).child(div().h(px(10.)));
            for &key in children("scheme") {
                page = page.child(row().ml(px(25.)).child(visit(key, key, cx)));
            }
            return page;
        }
        let e = ui::editor();
        let values = match self.page {
            "diff" | "codeReview" => vec![
                ("added", e.added),
                ("removed", e.removed),
                ("changed", e.changed),
                ("conflict", e.conflict),
            ],
            "schemeGeneral" | "consoleColors" => vec![
                ("foreground", e.fg),
                ("backgroundColor", e.bg),
                ("gutter", e.gutter),
                ("currentLine", e.current),
                ("selected", e.selection),
                ("caret", e.caret),
            ],
            _ => vec![
                ("default", e.fg),
                ("keyword", e.keyword),
                ("function", e.function),
                ("comment", e.comment),
                ("string", e.string),
                ("number", e.number),
            ],
        };
        for (key, color) in values {
            page = page.child(
                row()
                    .h(px(27.))
                    .gap_2()
                    .child(label(key).w(px(165.)))
                    .child(
                        div()
                            .w(px(47.))
                            .h(px(18.))
                            .bg(rgb(color))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(rgb(ui::border())),
                    )
                    .child(div().font_family(ui::FONT_MONO).child(format!("#{color:06X}"))),
            );
        }
        page.child(heading("preview").mt_4().mb_2()).child(self.preview())
    }

    fn commit(&self, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let p = ui::palette();
        let mut list = column()
            .w(px(316.))
            .h(px(120.))
            .border_1()
            .border_color(rgb(p.border))
            .pl(px(12.))
            .pr(px(3.));
        let mut active = false;
        for (i, (key, checked)) in [
            ("checkBlank", o.check_blank),
            ("checkBody", o.check_body),
            ("checkSubject", o.check_subject),
        ]
        .into_iter()
        .enumerate()
        {
            if i == self.inspection {
                active = checked;
            }
            list = list.child(
                row()
                    .h(px(24.))
                    .gap(px(25.))
                    .child(
                        row()
                            .id(("inspection", i))
                            .flex_1()
                            .h_full()
                            .rounded(px(4.))
                            .pl(px(10.))
                            .child(label(key))
                            .when(i == self.inspection, |el| el.bg(rgb(p.inactive)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &mut this.preferences {
                                    d.inspection = i;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(("inspection-box", i))
                            .cursor_pointer()
                            .child(ui::checkbox(checked))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &mut this.preferences {
                                    d.inspection = i;
                                    let o = &mut d.draft.preferences;
                                    match i {
                                        0 => o.check_blank = !checked,
                                        1 => o.check_body = !checked,
                                        _ => o.check_subject = !checked,
                                    }
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        let mut details = column().pt(px(5.)).gap(px(8.)).when(!active, |el| el.opacity(0.45)).child(
            row().gap_2().child(label("severity")).child(
                row()
                    .w(px(101.))
                    .h(px(22.))
                    .border_1()
                    .border_color(rgb(p.outline))
                    .rounded(px(4.))
                    .px_2()
                    .gap_1()
                    .child(div().text_color(rgb(0xe3ae45)).child("⚠"))
                    .child(tr("warning"))
                    .child(ui::icon("icons/chevronDown.svg")),
            ),
        );
        if self.inspection != 0 {
            let (limit, set): (u8, SetChoice) = if self.inspection == 1 {
                (o.body_limit, |s, v| s.preferences.body_limit = v.parse().unwrap_or(72))
            } else {
                (o.subject_limit, |s, v| s.preferences.subject_limit = v.parse().unwrap_or(72))
            };
            details = details.child(
                row().gap_2().child(label("limit")).child(
                    Choice::new("limit", limit, 67., [40, 50, 60, 70, 72, 80, 88, 100, 120, 140], set)
                        .disabled(!active)
                        .render(cx),
                ),
            );
        }
        column()
            .px(px(16.))
            .pt(px(9.))
            .child(check("clear", o.clear_initial, |s, v| s.preferences.clear_initial = v, cx))
            .child(label("inspect").mt(px(28.)).mb(px(6.)))
            .child(row().items_start().gap(px(8.)).child(list).child(details))
    }
    fn preview_location(&self, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let mut group = row().ml(px(24.)).h(px(ui::form_row())).gap(px(16.)).child(label("previewLocation"));
        for (right, key) in [(false, "previewBottom"), (true, "previewRight")] {
            let selected = right == o.log_preview_right;
            let button = row()
                .id(key)
                .gap(px(8.))
                .child(
                    div()
                        .size(px(16.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if o.log_preview { ui::secondary() } else { ui::palette().disabled }))
                        .when(!o.log_preview, |el| el.bg(rgb(ui::palette().inactive)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |el| {
                            el.when(o.log_preview, |el| el.bg(rgb(ui::accent()))).child(
                                div()
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(rgb(if o.log_preview { 0xffffff } else { ui::palette().disabled })),
                            )
                        }),
                )
                .child(label(key));
            group = group.child(button.when(o.log_preview, |el| {
                el.cursor_pointer().tab_index(0).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(d) = &mut this.preferences {
                        d.draft.preferences.log_preview_right = right;
                    }
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }))
            }));
        }
        group.when(!o.log_preview, |el| el.text_color(rgb(ui::palette().disabled)))
    }

    fn log(&self, cx: &Context<RootView>) -> Div {
        let s = &self.draft;
        let o = &s.preferences;
        column()
            .pl(px(16.))
            .pr(px(30.))
            .pt(px(9.))
            .pb(px(16.))
            .gap(px(m::SETTINGS_GAP))
            .child(heading("location"))
            .child(
                row()
                    .ml(px(24.))
                    .gap(px(16.))
                    .child(check("showLog", s.log_in_editor, |s, v| s.log_in_editor = v, cx))
                    .child(
                        label("rivetSetting")
                            .px(px(6.))
                            .rounded_full()
                            .text_size(px(10.))
                            .line_height(px(16.))
                            .bg(rgb(ui::palette().outline)),
                    ),
            )
            .child(heading("options").mt(px(21.)))
            .child(
                column()
                    .ml(px(24.))
                    .gap(px(m::SETTINGS_GAP))
                    .child(check("firstRef", o.log_first_ref, |s, v| s.preferences.log_first_ref = v, cx))
                    .child(check("tagNames", o.log_tag_names, |s, v| s.preferences.log_tag_names = v, cx))
                    .child(check(
                        "commitTime",
                        o.log_committer_time,
                        |s, v| s.preferences.log_committer_time = v,
                        cx,
                    ))
                    .child(check("refsLeft", o.log_refs_left, |s, v| s.preferences.log_refs_left = v, cx))
                    .child(check(
                        "mergeParents",
                        o.log_merge_parents,
                        |s, v| s.preferences.log_merge_parents = v,
                        cx,
                    ))
                    .child(
                        row()
                            .gap(px(16.))
                            .h(px(m::FIELD + m::SETTINGS_GAP))
                            .child(check("issueHover", o.log_issue_hover, |s, v| s.preferences.log_issue_hover = v, cx))
                            .when_some(self.issue_delay.as_ref(), |row, field| {
                                row.child(
                                    div()
                                        .w(px(66.))
                                        .child(ui::field(Input::new(&field.state).aria_label(tr("delayLabel")), m::FIELD)),
                                )
                            })
                            .child(label("ms")),
                    )
                    .child(check("logPreview", o.log_preview, |s, v| s.preferences.log_preview = v, cx))
                    .child(self.preview_location(cx))
                    .child(heading("columns").mt(px(22.)))
                    .child(
                        column()
                            .ml(px(24.))
                            .gap(px(m::SETTINGS_GAP))
                            .child(check("author", o.log_author, |s, v| s.preferences.log_author = v, cx))
                            .child(check("hash", o.log_hash, |s, v| s.preferences.log_hash = v, cx))
                            .child(check("date", o.log_date, |s, v| s.preferences.log_date = v, cx))
                            .child(check("signature", o.log_signature, |s, v| s.preferences.log_signature = v, cx)),
                    ),
            )
            .child(heading("index").mt(px(21.)))
            .child(
                div()
                    .ml(px(24.))
                    .child(check("indexing", s.enable_indexing, |s, v| s.enable_indexing = v, cx)),
            )
            .child(heading("logPanes").mt(px(21.)))
            .child(
                column()
                    .ml(px(24.))
                    .gap(px(6.))
                    .child(check("branches", o.log_branches, |s, v| s.preferences.log_branches = v, cx))
                    .child(check(
                        "toolBranches",
                        o.log_tool_branches,
                        |s, v| s.preferences.log_tool_branches = v,
                        cx,
                    ))
                    .child(check("refs", o.log_refs, |s, v| s.preferences.log_refs = v, cx))
                    .child(check("details", o.log_details, |s, v| s.preferences.log_details = v, cx)),
            )
    }
    fn review_page(&self, root: &RootView, mut body: Div, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let github = self.page == "github";
        let (remote, state, limit) = if github {
            (root.git.github_repo.as_deref(), o.github_state, o.github_limit)
        } else {
            (root.git.gitlab_project.as_deref(), o.gitlab_state, o.gitlab_limit)
        };
        let set_state: SetChoice = if github {
            |s, v| s.preferences.github_state = selected_review(v)
        } else {
            |s, v| s.preferences.gitlab_state = selected_review(v)
        };
        let set_limit: SetChoice = if github {
            |s, v| s.preferences.github_limit = v.parse().unwrap_or(50)
        } else {
            |s, v| s.preferences.gitlab_limit = v.parse().unwrap_or(50)
        };
        body = body
            .child(heading("reviewRepo"))
            .child(div().truncate().child(remote.unwrap_or(tr("reviewNoRemote")).to_owned()))
            .child(note(if github { "githubAuth" } else { "gitlabAuth" }))
            .child(heading(if github { "reviewPull" } else { "reviewMerge" }).mt(px(10.)))
            .child(
                row().child(label("reviewState").w(px(166.))).child(
                    Choice::new(
                        "reviewState",
                        review_name(state),
                        144.,
                        ReviewState::ALL.map(review_name),
                        set_state,
                    )
                    .render(cx),
                ),
            )
            .child(
                row()
                    .child(label("reviewLimit").w(px(166.)))
                    .child(Choice::new("reviewLimit", limit, 90., [10, 20, 50, 100], set_limit).render(cx)),
            );
        if github {
            body = body.child(check("reviewDiff", o.github_diff, |s, v| s.preferences.github_diff = v, cx));
        }
        body
    }

    fn page(&self, root: &RootView, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let mut body = column().px(px(16.)).pt(px(10.)).gap(px(7.)).pb_4();
        match self.page {
            "appearance" => self.appearance(cx),
            "live" => body
                .child(check("liveEnabled", o.live_enabled, |s, v| s.preferences.live_enabled = v, cx))
                .child(self.field("liveKey"))
                .child(self.field("liveBody"))
                .child(note("liveHelp"))
                .child(self.field("liveFiles"))
                .child(note("maskSyntax"))
                .child(row().child(visit("inlay", "inlay", cx))),
            "emmet" => body
                .child(check("emmetEnabled", o.emmet_enabled, |s, v| s.preferences.emmet_enabled = v, cx))
                .child(self.field("emmetFiles"))
                .child(note("emmetScope"))
                .child(check(
                    "emmetClose",
                    o.emmet_self_close,
                    |s, v| s.preferences.emmet_self_close = v,
                    cx,
                ))
                .child(note("emmetHint"))
                .child(row().child(visit("inlay", "inlay", cx))),
            "inlay" => body
                .child(check(
                    "inlayTemplates",
                    o.inlay_templates,
                    |s, v| s.preferences.inlay_templates = v,
                    cx,
                ))
                .child(check("inlayTypes", o.inlay_types, |s, v| s.preferences.inlay_types = v, cx))
                .child(note("inlayNote"))
                .child(row().child(visit("live", "live", cx)))
                .child(row().child(visit("emmet", "emmet", cx))),
            "intentions" => body
                .child(heading("intentTitle"))
                .child(check("intentCase", o.intent_case, |s, v| s.preferences.intent_case = v, cx))
                .child(check("intentQuote", o.intent_quote, |s, v| s.preferences.intent_quote = v, cx))
                .child(check(
                    "intentComment",
                    o.intent_comment,
                    |s, v| s.preferences.intent_comment = v,
                    cx,
                ))
                .child(check(
                    "intentDuplicate",
                    o.intent_duplicate,
                    |s, v| s.preferences.intent_duplicate = v,
                    cx,
                ))
                .child(note("intentHint")),
            "fileTypes" => body
                .child(heading("fileTypeRules"))
                .child(self.field("ignoredNames"))
                .child(note("ignoredHint"))
                .child(note("maskSyntax"))
                .child(note("ignoredNote"))
                .child(row().child(visit("scopes", "scopes", cx))),
            "scopes" => body
                .child(heading("scopeHeading"))
                .child(self.field("searchScope"))
                .child(note("scopeHint"))
                .child(note("maskSyntax"))
                .child(row().child(visit("fileTypes", "fileTypes", cx))),
            "encodings" => body
                .child(heading("encodingHeading"))
                .child(row().gap_2().child(label("encodingName")).child(label("encodingFormat")))
                .child(check("encodingBom", o.new_utf8_bom, |s, v| s.preferences.new_utf8_bom = v, cx))
                .child(note("encodingNote"))
                .child(row().child(visit("templates", "templates", cx))),
            "templates" => {
                let mut preview = o.clone();
                preview.template_enabled = true;
                let name = o
                    .template_files
                    .split(';')
                    .map(str::trim)
                    .find(|s| !s.is_empty())
                    .unwrap_or("*.md")
                    .replace('*', "README")
                    .replace('?', "1");
                let bytes = rebased_core::project::initial_bytes(&name, &preview);
                body.child(check(
                    "templateEnable",
                    o.template_enabled,
                    |s, v| s.preferences.template_enabled = v,
                    cx,
                ))
                .child(self.field("templateFiles"))
                .child(self.field("templateBody"))
                .child(note("templateHelp"))
                .child(check("templateCRLF", o.template_crlf, |s, v| s.preferences.template_crlf = v, cx))
                .child(heading("preview").mt(px(10.)))
                .child(div().truncate().text_color(rgb(ui::secondary())).child(name))
                .child(
                    div()
                        .max_h(px(210.))
                        .overflow_hidden()
                        .p_2()
                        .rounded(px(4.))
                        .bg(rgb(ui::panel()))
                        .font_family(ui::FONT_MONO)
                        .child(String::from_utf8_lossy(&bytes).into_owned()),
                )
                .child(row().child(visit("encodings", "encodings", cx)))
            }
            "issue" => body
                .child(heading("issueTypes"))
                .child(check("issueHash", o.issue_hash, |s, v| s.preferences.issue_hash = v, cx))
                .child(check("issueMr", o.issue_mr, |s, v| s.preferences.issue_mr = v, cx))
                .child(check("issueKeys", o.issue_keys, |s, v| s.preferences.issue_keys = v, cx))
                .child(check("issueOpen", o.issue_open, |s, v| s.preferences.issue_open = v, cx))
                .child(note("issueNote"))
                .child(row().child(visit("log", "log", cx))),
            "github" | "gitlab" => self.review_page(root, body, cx),
            "textmate" => self.textmate_page(body, root, cx),
            "languages" | "templateLanguages" => self.languages_page(body, root, cx),
            "build" => self.build_page(body, root, cx),
            "plugins" => self.plugins_page(body, cx),
            "required" => self.requirements_page(body, root, cx),
            "paths" | "trusted" => self.locations_page(body, cx),
            "terminal" => {
                #[cfg(windows)]
                {
                    body = body.child(heading("terminalShell")).child(check(
                        "terminalPowerShell",
                        o.terminal_powershell,
                        |s, v| s.preferences.terminal_powershell = v,
                        cx,
                    ));
                }
                body.child(heading("terminalSession"))
                    .child(
                        row().gap_2().child(label("terminalScrollback")).child(
                            Choice::new(
                                "terminalScrollback",
                                o.terminal_scrollback,
                                110.,
                                [100, 500, 1000, 2000, 5000, 10000],
                                |s, v| s.preferences.terminal_scrollback = v.parse().unwrap_or(2000),
                            )
                            .render(cx),
                        ),
                    )
                    .child(note("terminalRestart"))
                    .child(check(
                        "terminalOnInput",
                        o.terminal_scroll_on_input,
                        |s, v| s.preferences.terminal_scroll_on_input = v,
                        cx,
                    ))
                    .child(check(
                        "terminalBlock",
                        o.terminal_block_cursor,
                        |s, v| s.preferences.terminal_block_cursor = v,
                        cx,
                    ))
                    .child(self.field("terminalDirectory"))
                    .child(note("terminalDirectoryHint"))
                    .child(row().child(visit("paths", "paths", cx)))
            }
            "notifications" => body
                .child(check(
                    "notificationBadge",
                    o.notification_badge,
                    |s, v| s.preferences.notification_badge = v,
                    cx,
                ))
                .child(check(
                    "notifyVcsStatus",
                    o.notify_vcs_status,
                    |s, v| s.preferences.notify_vcs_status = v,
                    cx,
                ))
                .child(note("notificationNote")),
            "confirmation" => body
                .child(heading("confirmRemoval"))
                .child(check(
                    "confirmStashDrop",
                    o.confirm_stash_drop,
                    |s, v| s.preferences.confirm_stash_drop = v,
                    cx,
                ))
                .child(check(
                    "confirmShelfDelete",
                    o.confirm_shelf_delete,
                    |s, v| s.preferences.confirm_shelf_delete = v,
                    cx,
                )),
            "shelf" => body
                .child(heading("shelfDirectory"))
                .child(div().truncate().child(root.git.shelf_dir.display().to_string()))
                .child(heading("shelfBehavior").mt(px(10.)))
                .child(check(
                    "shelfKeep",
                    o.shelf_keep_changes,
                    |s, v| s.preferences.shelf_keep_changes = v,
                    cx,
                ))
                .child(check("shelfStage", o.shelf_stage, |s, v| s.preferences.shelf_stage = v, cx))
                .child(note("shelfNote"))
                .child(row().child(visit("confirmation", "confirmation", cx))),
            "commit" | "inspections" => self.commit(cx),
            "log" => self.log(cx),
            "font" | "schemeFont" | "consoleFont" => self.font_page(cx),
            "scheme" => self.scheme(cx),
            "general" | "editing" | "reader" | "style" => body
                .child(check("lineNumbers", o.line_numbers, |s, v| s.preferences.line_numbers = v, cx))
                .child(check("softWrap", o.soft_wrap, |s, v| s.preferences.soft_wrap = v, cx))
                .child(check("indentGuides", o.indent_guides, |s, v| s.preferences.indent_guides = v, cx))
                .child(check("hardTabs", o.hard_tabs, |s, v| s.preferences.hard_tabs = v, cx))
                .child(check(
                    "lineHighlight",
                    o.highlight_line,
                    |s, v| s.preferences.highlight_line = v,
                    cx,
                ))
                .child(check("whitespace", o.whitespace, |s, v| s.preferences.whitespace = v, cx))
                .child(check("syntax", o.highlight_syntax, |s, v| s.preferences.highlight_syntax = v, cx))
                .child(
                    row().gap_2().child(label("tabs")).child(
                        Choice::new("tabs", o.tab_size, 64., 1..=8, |s, v| {
                            s.preferences.tab_size = v.parse().unwrap_or(4)
                        })
                        .render(cx),
                    ),
                )
                .child(heading("preview").mt(px(12.)))
                .child(self.preview()),
            "changelists" => body
                .child(check(
                    "unversioned",
                    o.show_unversioned,
                    |s, v| s.preferences.show_unversioned = v,
                    cx,
                ))
                .child(check("directories", o.group_changes, |s, v| s.preferences.group_changes = v, cx)),
            "statusColors" | "fileColors" | "vcsColors" => {
                body = body.child(check(
                    "fileStatusColors",
                    o.show_file_colors,
                    |s, v| s.preferences.show_file_colors = v,
                    cx,
                ));
                for (key, code) in [("changed", 'M'), ("added", 'A'), ("removed", 'D'), ("untracked", '?')] {
                    let status = StatusEntry {
                        index: code,
                        worktree: ' ',
                        path: String::new(),
                        original_path: None,
                    };
                    let color = ui::status_color(&status);
                    body = body.child(
                        row()
                            .gap_3()
                            .child(label(key).w(px(156.)).text_color(rgb(color)))
                            .child(div().w(px(40.)).h(px(16.)).bg(rgb(color)))
                            .child(format!("#{color:06X}")),
                    );
                }
                body
            }
            "system" => body
                .child(check(
                    "store",
                    self.draft.store_project_settings,
                    |s, v| s.store_project_settings = v,
                    cx,
                ))
                .child(check("indexing", self.draft.enable_indexing, |s, v| s.enable_indexing = v, cx))
                .child(row().child(visit("backup", "import", cx))),
            "backup" => body
                .child(heading("import"))
                .child(row().child(
                    ui::button("import-settings", root.settings_import_label(), false).on_click(cx.listener(|this, _, _, cx| {
                        if this.preferences.as_ref().is_some_and(|d| d.draft != this.settings) {
                            this.settings_note = Some(tr("modified").into());
                            cx.notify();
                        } else {
                            this.import_settings(cx);
                        }
                    })),
                ))
                .child(note("location"))
                .child(root.settings_path.display().to_string()),
            "menus" => body
                .child(check("statusBar", o.show_status_bar, |s, v| s.preferences.show_status_bar = v, cx))
                .child(check("toolbars", o.show_toolbars, |s, v| s.preferences.show_toolbars = v, cx)),
            "advanced" => body
                .child(heading("trees"))
                .child(check("hidden", o.show_hidden, |s, v| s.preferences.show_hidden = v, cx))
                .child(check("guides", o.tree_guides, |s, v| s.preferences.tree_guides = v, cx))
                .child(check("single", o.single_click, |s, v| s.preferences.single_click = v, cx)),
            "mappings" | "git" => body
                .child(heading("repo"))
                .child(root.git.repo_path.display().to_string())
                .child(row().child(visit("log", "log", cx)))
                .child(row().child(visit("changelists", "changelists", cx))),
            "accessibility" => body
                .child(row().child(visit("appearance", "appearance", cx)))
                .child(row().child(visit("font", "font", cx))),
            "presentation" => self.presentation_page(body, cx),
            "quickLists" => self.quick_page(body, cx),
            "keymap" => {
                body = body.child(heading("keyboard"));
                for (key, shortcut) in [
                    ("showSettings", "Ctrl+Alt+S"),
                    ("quickLists", "Ctrl+Shift+Q"),
                    ("showProject", "Alt+1"),
                    ("showCommit", "Alt+0"),
                    ("showGit", "Alt+9"),
                    ("showDiff", "Ctrl+D"),
                ] {
                    body = body.child(row().h(px(24.)).child(label(key).w(px(214.))).child(shortcut));
                }
                body
            }
            page if parent(page) == Some("scheme") => self.scheme(cx),
            page if !children(page).is_empty() => {
                for &child in children(page) {
                    body = body.child(row().child(visit(child, child, cx)));
                }
                body
            }
            _ => body.child(note("unavailable")),
        }
    }
}

impl RootView {
    pub(super) fn settings_overlay(&self, d: &Dialog, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let project = self
            .git
            .repo_path
            .file_name()
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Rivet".into());
        let title = row()
            .h(px(40.))
            .pl(px(12.))
            .pr(px(4.))
            .gap(px(12.))
            .child(ui::logo(16.))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .child(format!("{} – {project}", tr("settings")))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, _| {
                            if let Some(d) = &mut this.preferences {
                                d.drag = Some((ev.position.x.into(), ev.position.y.into(), d.offset.0, d.offset.1));
                            }
                        }),
                    ),
            )
            .child(
                ui::action("settings-close", "icons/close.svg", tr("close"), false)
                    .on_click(cx.listener(|this, _, window, cx| this.close_settings(window, cx))),
            );
        let splitter = div().relative().flex_none().h_full().w(px(1.)).bg(rgb(p.border)).child(
            div()
                .absolute()
                .left(px(-2.))
                .w(px(5.))
                .h_full()
                .cursor(gpui::CursorStyle::ResizeLeftRight)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.resize = Some((ev.position.x.into(), d.width()));
                        }
                        cx.stop_propagation();
                    }),
                ),
        );
        let content = column()
            .flex_1()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .child(d.breadcrumb(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("settings-content")
                            .size_full()
                            .track_scroll(&d.content)
                            .overflow_scroll()
                            .child(d.page(self, cx)),
                    )
                    .child(d.content_wheel.layer(&d.content))
                    .child(Scrollbar::vertical(&d.content).viewport_from_layout()),
            );
        let dirty = self.settings != d.draft;
        let mut bottom = row()
            .w_full()
            .flex_none()
            .h(px(52.))
            .px(px(15.))
            .gap(px(12.))
            .border_t_1()
            .border_color(rgb(p.border))
            .child(
                ui::interactive("settings-help")
                    .size(px(23.))
                    .rounded_full()
                    .border_color(rgb(p.outline))
                    .text_size(px(16.))
                    .child("?")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.help = !d.help;
                        }
                        cx.notify();
                    })),
            );
        if let Some(note) = &self.settings_note {
            bottom = bottom.child(div().flex_1().truncate().text_color(rgb(p.error)).child(note.clone()));
        } else if d.help {
            bottom = bottom.child(div().flex_1().child(note("notice")));
        } else {
            bottom = bottom.child(spacer());
        }
        for key in ["ok", "cancel", "apply"] {
            if key == "apply" && !dirty {
                bottom = bottom.child(
                    row()
                        .w(px(72.))
                        .h(px(m::FIELD))
                        .border_1()
                        .border_color(rgb(p.outline))
                        .rounded(px(m::FIELD_RADIUS))
                        .justify_center()
                        .text_color(rgb(p.disabled))
                        .child(label(key)),
                );
            } else {
                bottom = bottom.child(
                    ui::button(key, tr(key), key == "ok")
                        .w(px(72.))
                        .h(px(m::FIELD))
                        .rounded(px(m::FIELD_RADIUS))
                        .when(key == "ok", |el| el.font_weight(FontWeight::BOLD))
                        .when(key != "ok", |el| el.bg(rgb(p.bg)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if key == "cancel" {
                                this.close_settings(window, cx);
                            } else {
                                this.apply_settings(key == "ok", window, cx);
                            }
                        })),
                );
            }
        }
        let dialog = column()
            .relative()
            .left(px(d.offset.0))
            .top(px(d.offset.1))
            .w(px(m::SETTINGS_WIDTH))
            .h(px(m::SETTINGS_HEIGHT))
            .max_w(gpui::relative(0.98))
            .max_h(gpui::relative(0.98))
            .rounded(px(8.))
            .bg(rgb(p.bg))
            .shadow_xl()
            .text_color(rgb(p.fg))
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .overflow_hidden()
            .child(title)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(d.navigation(cx))
                    .child(splitter)
                    .child(content),
            )
            .child(bottom);
        div()
            .id("rivet-settings-modal")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(gpui::rgba(0x00000033))
            .pb(px(2. * m::SETTINGS_LIFT))
            .flex()
            .justify_center()
            .items_center()
            .child(dialog)
            .when_some(d.directory.as_ref(), |el, editor| el.child(editor.overlay(cx)))
            .when(d.language_browser.override_pending(), |el| el.child(d.language_browser.confirm(cx)))
            .when(d.bundles.active(), |el| el.child(d.bundles.overlay(cx)))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| {
                if let Some(d) = &mut this.preferences {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        d.resize = None;
                        d.drag = None;
                        return;
                    }
                    let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                    if let Some((start, w)) = d.resize {
                        d.sidebar = Some((w + x - start).clamp(156., 380.));
                        cx.notify();
                    }
                    if let Some((sx, sy, ox, oy)) = d.drag {
                        let size = window.viewport_size();
                        let max_x = (f32::from(size.width) - m::SETTINGS_WIDTH).max(0.) / 2.;
                        let max_y = (f32::from(size.height) - m::SETTINGS_HEIGHT - m::SETTINGS_LIFT * 2.).max(0.) / 2.;
                        d.offset = ((ox + x - sx).clamp(-max_x, max_x), (oy + y - sy).clamp(-max_y, max_y));
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some(d) = &mut this.preferences {
                        d.resize = None;
                        d.drag = None;
                    }
                }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_recent_settings_pages_include_back_and_forward_once() {
        let mut dialog = Dialog::new(&Settings::default(), "appearance");
        for page in ["log", "commit", "log", "appearance", "terminal"] {
            dialog.visit(page);
        }
        dialog.history(true);
        assert_eq!(dialog.recent_pages(), ["appearance", "log", "commit", "terminal"]);
        assert_eq!(dialog.page, "appearance");
    }

    #[test]
    fn m5_settings_search_prefers_an_exact_page_to_a_longer_title() {
        let mut dialog = Dialog::new(&Settings::default(), "appearance");
        for (term, page) in [
            ("File Types", "fileTypes"),
            ("Commit", "commit"),
            ("issue navigation", "issue"),
            ("scopes", "scopes"),
            ("File and Code", "templates"),
            ("file encodings", "encodings"),
        ] {
            dialog.filter(term.into());
            assert_eq!(dialog.page, page, "{term}");
        }
    }

    #[test]
    fn m5_issue_delay_requires_an_integer_in_the_original_range() {
        assert_eq!(parse_delay("0"), Some(0));
        assert_eq!(parse_delay("2500"), Some(2500));
        for value in ["", "2501", "2.0", "-1", "+1", " 12"] {
            assert_eq!(parse_delay(value), None);
        }
    }

    #[test]
    fn m5_links_outside_search_results_reveal_their_target_in_the_tree() {
        let mut d = Dialog::new(&Settings::default(), "appearance");
        d.filter("plugins".into());
        d.visit("required");
        assert_eq!(d.query, "plugins");
        d.filter("required plugins".into());
        d.visit("plugins");
        assert!(d.query.is_empty());
        assert!(d.rows().iter().any(|&(page, _)| page == "plugins"));
        d.history(true);
        assert_eq!(d.page, "required");
    }

    #[test]
    fn m5_settings_filter_reveals_nested_pages_and_preserves_history() {
        let original = Settings::default();
        let mut d = Dialog::new(&original, "appearance");
        assert_eq!(d.rows()[1], ("appearance", 1));
        d.filter("color scheme".into());
        assert_eq!(d.page, "scheme");
        d.filter("limit subject".into());
        assert_eq!(d.page, "commit");
        d.filter(String::new());
        d.history(true);
        assert_eq!(d.page, "scheme");
        d.history(false);
        assert_eq!(d.page, "commit");
        d.draft.preferences.compact = true;
        assert!(!original.preferences.compact);
        d.filter("missing-setting-x".into());
        assert!(d.rows().is_empty());
    }
    #[test]
    fn m5_every_category_and_page_has_a_localized_title() {
        for key in TOP.iter().copied().chain(GROUPS.iter().flat_map(|(_, v)| v.iter().copied())) {
            assert_ne!(tr(key), key);
        }
        let mut keys = HashSet::new();
        for line in include_str!("../assets/preferences.properties").lines().filter(|l| !l.is_empty()) {
            assert!(keys.insert(line.split_once('=').unwrap().0));
        }
    }
}
