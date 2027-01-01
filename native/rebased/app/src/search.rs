//! Search Everywhere keeps the current workspace and editor in place.
use super::*;
use gpui::component::{
    input::{self, Input, InputEvent, InputState},
    scroll::Scrollbar,
};
use gpui::{AnyElement, Entity, Subscription, Task};
use ui::message as tr;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    All,
    Files,
    Symbols,
    Actions,
    Text,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::All, "search.all"),
    (Tab::Files, "search.files"),
    (Tab::Symbols, "search.symbols"),
    (Tab::Actions, "search.actions"),
    (Tab::Text, "search.text"),
];

const ACTIONS: &[(&str, Surface)] = &[
    ("commit", Surface::Status),
    ("log", Surface::CommitLog),
    ("project", Surface::Project),
    ("settings", Surface::Settings),
    ("branches", Surface::Branches),
    ("tags", Surface::Tags),
    ("diff", Surface::WriteDiff),
    ("merge", Surface::Merge),
    ("stashes", Surface::Stash),
    ("shelf", Surface::Shelf),
    ("rebase", Surface::Rebase),
    ("local.history", Surface::LocalHistory),
    ("bookmarks", Surface::Bookmarks),
    ("blame", Surface::Blame),
    ("file.history", Surface::History),
    ("github", Surface::GitHub),
    ("gitlab", Surface::GitLab),
    ("credentials", Surface::Credentials),
];

#[derive(Clone)]
enum Target {
    File(String, Option<usize>),
    Action(Surface),
}

#[derive(Clone)]
struct Hit {
    label: String,
    hint: String,
    target: Target,
}

impl Hit {
    fn file(path: String) -> Self {
        let (parent, name) = path.rsplit_once('/').unwrap_or((".", &path));
        Self {
            label: name.into(),
            hint: parent.into(),
            target: Target::File(path, None),
        }
    }
    fn line(path: String, line: usize, text: String) -> Self {
        Self {
            label: text.trim().chars().take(300).collect(),
            hint: format!("{path}:{line}"),
            target: Target::File(path, Some(line.saturating_sub(1))),
        }
    }
}

struct Query {
    hosting: (bool, bool),
    masks: rebased_core::file_masks::FileMasks,
    repo: PathBuf,
    index: Option<PathBuf>,
    tab: Tab,
    term: String,
    case: bool,
}

impl Query {
    fn run(self) -> Result<Vec<Hit>, String> {
        let mut hits = Vec::new();
        let mut query = self.term.trim();
        let mut tab = self.tab;
        if tab == Tab::All && query.starts_with('/') {
            tab = Tab::Actions;
            query = query[1..].trim_start();
        }
        if !query.is_empty() && tab != Tab::Actions {
            if let Some(index) = &self.index {
                use rebased_core::text_index::{search_filtered, SearchScope};
                let scope = match tab {
                    Tab::Files => SearchScope::Files,
                    Tab::Symbols => SearchScope::Symbols,
                    Tab::Text => SearchScope::Text,
                    Tab::All | Tab::Actions => SearchScope::Names,
                };
                let matched = search_filtered(index, query, 200, self.case, scope, &self.masks)?;
                hits.extend(matched.files.into_iter().map(Hit::file));
                hits.extend(
                    matched
                        .symbols
                        .into_iter()
                        .map(|s| Hit::line(s.path, s.line, format!("{} {}", s.kind, s.name))),
                );
                hits.extend(matched.text.into_iter().map(|t| Hit::line(t.path, t.line, t.text)));
            } else if tab == Tab::Text {
                let lines = rebased_core::write_ops::search_text_filtered(&self.repo, query, 200, self.case, &self.masks)?;
                hits.extend(lines.into_iter().map(|t| Hit::line(t.path, t.line, t.text)));
            } else if matches!(tab, Tab::All | Tab::Files) {
                let files = rebased_core::text_index::search_tracked_filtered(&self.repo, query, 200, self.case, &self.masks)?;
                hits.extend(files.into_iter().map(Hit::file));
            }
        }
        if matches!(tab, Tab::All | Tab::Actions) {
            let tokens: Vec<_> = query.split_whitespace().map(|s| s.to_lowercase()).collect();
            for &(key, target) in ACTIONS {
                if (target == Surface::GitHub && !self.hosting.0) || (target == Surface::GitLab && !self.hosting.1) {
                    continue;
                }
                let label = tr(key);
                let aliases = match target {
                    Surface::Blame => "blame",
                    Surface::CommitLog => "commit log repositories multi-repository",
                    Surface::Status => "status",
                    _ => "",
                };
                let words = format!("{} {aliases}", label.to_lowercase());
                if tokens.iter().all(|t| words.contains(t)) {
                    hits.push(Hit {
                        label: label.into(),
                        hint: tr("search.actions").into(),
                        target: Target::Action(target),
                    });
                }
            }
        }
        Ok(hits)
    }
}

struct Field {
    state: Entity<InputState>,
    previous: Option<FocusHandle>,
    _events: Subscription,
}

#[derive(Default)]
pub(super) struct Finder {
    tab: Option<Tab>,
    field: Option<Field>,
    task: Option<Task<()>>,
    generation: usize,
    term: String,
    case: bool,
    hits: Vec<Hit>,
    error: Option<String>,
    selected: usize,
    scroll: UniformListScrollHandle,
    wheel: wheel::Wheel,
    shift: Option<Instant>,
    held: bool,
}

impl Finder {
    pub(super) fn visible(&self) -> bool {
        self.tab.is_some()
    }
    fn select(&mut self, row: usize) {
        self.selected = row.min(self.hits.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.selected, ScrollStrategy::Center);
    }
}

impl RootView {
    pub(super) fn open_search(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.git.session.is_none() || self.preferences.is_some() || self.project.leave.is_some() || self.new_entry.is_some() {
            return;
        }
        if !self.finder.visible() && self.git.text_index_ready {
            self.start_indexing(true, cx);
        }
        self.finder.tab = Some(tab);
        self.refresh_search(cx);
    }

    pub(super) fn sync_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finder.visible() || self.finder.field.is_some() {
            return;
        }
        let previous = window.focused(cx);
        let term = self.finder.term.clone();
        let field = cx.new(|cx| InputState::new(window, cx).default_value(term));
        let events = cx.subscribe_in(&field, window, |this, state, event: &InputEvent, window, cx| {
            if !this.finder.visible() {
                return;
            }
            match event {
                InputEvent::Change => {
                    this.finder.term = state.read(cx).value().to_string();
                    this.refresh_search(cx);
                }
                InputEvent::PressEnter { shift, .. } => this.choose_search(*shift, window, cx),
                _ => {}
            }
        });
        field.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        self.finder.field = Some(Field {
            state: field,
            previous,
            _events: events,
        });
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.finder.field.take().and_then(|field| field.previous);
        self.finder.tab = None;
        self.finder.generation += 1;
        self.finder.task = None;
        self.finder.hits.clear();
        if self.surface != Surface::ProjectFile || !self.focus_project_editor(window, cx) {
            window.focus(previous.as_ref().unwrap_or(&self.focus_handle), cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_search(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.finder;
        let Some(tab) = f.tab else { return };
        f.generation += 1;
        let generation = f.generation;
        let request = Query {
            hosting: (self.settings.preferences.github_enabled, self.settings.preferences.gitlab_enabled),
            masks: self.settings.preferences.file_masks(),
            repo: self.git.repo_path.clone(),
            index: self.git.text_index.clone().filter(|_| self.git.text_index_ready),
            tab,
            term: f.term.clone(),
            case: f.case,
        };
        f.hits.clear();
        f.error = None;
        f.selected = 0;
        f.task = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            let results = cx.background_executor().spawn(async move { request.run() }).await;
            let _ = owner.update(cx, |root, cx| {
                let f = &mut root.finder;
                if !f.visible() || f.generation != generation {
                    return;
                }
                match results {
                    Ok(hits) => f.hits = hits,
                    Err(reason) => f.error = Some(reason),
                }
                f.task = None;
                f.select(0);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn choose_search(&mut self, split: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.finder.hits.get(self.finder.selected).cloned() else {
            return;
        };
        self.close_search(window, cx);
        match hit.target {
            Target::Action(surface) => self.set_surface(surface, cx),
            Target::File(path, line) => {
                self.open_tab_at(path.into(), false, split, window, cx);
                self.project.active.jump = line.map(|row| project_editor::Jump::line(row as u32));
            }
        }
    }

    fn search_allowed(&self) -> bool {
        self.git.session.is_some()
            && self.surface != Surface::Welcome
            && !self.welcome.pending()
            && self.preferences.is_none()
            && self.new_entry.is_none()
            && self.goto.is_none()
            && self.project.leave.is_none()
            && self.menu.is_none()
            && self.input.is_none()
            && self.surface != Surface::Merge
    }

    pub(super) fn search_modifiers(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mods = window.modifiers();
        let pressed = mods.shift && !self.finder.held;
        self.finder.held = mods.shift;
        if mods.alt || mods.control || mods.platform || !self.search_allowed() || self.finder.visible() {
            self.finder.shift = None;
        } else if pressed {
            if self.finder.shift.take().is_some_and(|last| last.elapsed().as_millis() < 400) {
                self.open_search(Tab::All, cx);
            } else {
                self.finder.shift = Some(Instant::now());
            }
        }
    }

    pub(super) fn search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if k != "shift" {
            self.finder.shift = None;
        }
        if !self.finder.visible() {
            if !self.search_allowed() {
                return false;
            }
            let Some(action) = self.shortcut_action(event, cx) else {
                return false;
            };
            let tab = match action {
                "menu.find.action" => Tab::Actions,
                "search.files" => Tab::Files,
                _ => return false,
            };
            self.open_search(tab, cx);
            self.present(action, "", cx);
        } else {
            self.navigate_search(k, mods.shift, window, cx);
            return true;
        }
        window.prevent_default();
        cx.stop_propagation();
        true
    }

    fn navigate_search(&mut self, k: &str, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let f = &mut self.finder;
        match k {
            "escape" => self.close_search(window, cx),
            "enter" if reverse => self.choose_search(true, window, cx),
            "up" => f.select(f.selected.saturating_sub(1)),
            "down" => f.select(f.selected + 1),
            "pageup" => f.select(f.selected.saturating_sub(12)),
            "pagedown" => f.select(f.selected + 12),
            "tab" => {
                let i = TABS.iter().position(|(tab, _)| Some(*tab) == f.tab).unwrap_or_default();
                let delta = if reverse { TABS.len() - 1 } else { 1 };
                self.open_search(TABS[(i + delta) % TABS.len()].0, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn search_row(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.finder;
        let Some(hit) = f.hits.get(row) else {
            return div().into_any_element();
        };
        let icon = match &hit.target {
            Target::File(path, _) => ui::file_type(path),
            Target::Action(_) => ui::icon("icons/settings.svg").into_any_element(),
        };
        let label = highlight(&hit.label, f.term.trim().trim_start_matches('/'), f.case);
        let generation = f.generation;
        div()
            .id(("everywhere-result", row))
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .h(px(ui::tree_row()))
            .w_full()
            .rounded(px(4.))
            .overflow_hidden()
            .when(row == f.selected, |el| el.bg(rgb(ui::selection())))
            .when(row != f.selected, |el| el.hover(|s| s.bg(rgb(ui::hover()))))
            .child(icon)
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(label))
            .child(
                div()
                    .max_w(gpui::relative(0.48))
                    .truncate()
                    .text_color(rgb(ui::muted()))
                    .child(hit.hint.clone()),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if generation != this.finder.generation {
                    return;
                }
                this.finder.selected = row;
                if event.click_count() == 2 {
                    this.choose_search(window.modifiers().alt, window, cx);
                } else {
                    if let Some(field) = &this.finder.field {
                        field.state.update(cx, |s, cx| s.focus(window, cx));
                    }
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    pub(super) fn search_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.finder;
        let Some(field) = &f.field else { return div().into_any_element() };
        let mut tabs = div()
            .flex()
            .flex_none()
            .h(px(41.))
            .items_center()
            .px(px(8.))
            .gap(px(3.))
            .overflow_hidden();
        for (tab, key) in TABS {
            let active = f.tab == Some(tab);
            tabs = tabs.child(
                div()
                    .id(key)
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(27.))
                    .px(px(11.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .cursor_pointer()
                    .when(active, |el| el.bg(rgb(ui::selection())).border_color(rgb(ui::link())))
                    .when(!active, |el| el.hover(|s| s.bg(rgb(ui::hover()))))
                    .child(tr(key))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_search(tab, cx))),
            );
        }
        tabs = tabs
            .child(div().flex_1())
            .when(f.tab != Some(Tab::Actions), |el| {
                el.child(
                    div()
                        .id("search-case")
                        .flex()
                        .gap(px(6.))
                        .items_center()
                        .cursor_pointer()
                        .child(ui::checkbox(f.case))
                        .child(tr("search.case"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.finder.case = !this.finder.case;
                            this.refresh_search(cx);
                        })),
                )
            })
            .child(
                ui::action("search-build", "icons/refresh.svg", tr("search.index"), self.indexing.is_some()).on_click(cx.listener(
                    |this, _, window, cx| {
                        if this.settings.enable_indexing {
                            if let Some(field) = &this.finder.field {
                                field.state.update(cx, |s, cx| s.focus(window, cx));
                            }
                            this.start_indexing(false, cx);
                            cx.notify();
                        } else {
                            this.close_search(window, cx);
                            this.open_settings("system", cx);
                        }
                    },
                )),
            );
        let results = uniform_list(
            "everywhere-hits",
            f.hits.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.map(|row| this.search_row(row, cx)).collect::<Vec<_>>()),
        )
        .track_scroll(&f.scroll)
        .size_full();
        let status = if let Some(error) = &f.error {
            error.clone()
        } else if f.task.is_some() {
            tr("search.busy").into()
        } else if f.tab == Some(Tab::Symbols) && !self.git.text_index_ready {
            if !self.settings.enable_indexing {
                tr("search.index.off").into()
            } else if self.indexing.is_some() {
                tr("search.indexing").into()
            } else {
                self.git
                    .text_index_note
                    .clone()
                    .unwrap_or_else(|| tr("search.index.required").into())
            }
        } else if !f.term.is_empty() {
            tr("search.empty").into()
        } else {
            String::new()
        };
        let selected = f.hits.get(f.selected);
        let (path, action) = match selected.map(|hit| &hit.target) {
            Some(Target::File(path, _)) => (
                self.git
                    .repo_path
                    .join(path)
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/"),
                tr("search.right"),
            ),
            Some(Target::Action(_)) => (tr("search.actions").into(), tr("search.run")),
            None => (String::new(), ""),
        };
        let input = Input::new(&field.state)
            .aria_label(tr("search"))
            .h(px(32.))
            .text_size(px(ui::body()))
            .prefix(ui::icon("icons/search.svg"))
            .bg(rgb(ui::chrome()))
            .when(f.tab == Some(Tab::All), |el| {
                el.suffix(div().text_color(rgb(ui::secondary())).child(tr("search.command")))
            });
        let form = div()
            .w(px(700.))
            .h(px(600.))
            .max_w(gpui::relative(0.95))
            .max_h(gpui::relative(0.88))
            .rounded(px(8.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::chrome()))
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_action(cx.listener(|this, _: &input::IndentInline, window, cx| this.navigate_search("tab", false, window, cx)))
            .capture_action(cx.listener(|this, _: &input::OutdentInline, window, cx| this.navigate_search("tab", true, window, cx)))
            .capture_action(cx.listener(|this, _: &input::MoveUp, window, cx| this.navigate_search("up", false, window, cx)))
            .capture_action(cx.listener(|this, _: &input::MoveDown, window, cx| this.navigate_search("down", false, window, cx)))
            .capture_action(cx.listener(|this, _: &input::MovePageUp, window, cx| this.navigate_search("pageup", false, window, cx)))
            .capture_action(cx.listener(|this, _: &input::MovePageDown, window, cx| this.navigate_search("pagedown", false, window, cx)))
            .capture_action(cx.listener(|this, _: &input::Escape, window, cx| this.navigate_search("escape", false, window, cx)))
            .child(tabs)
            .child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(ui::border()))
                    .p(px(8.))
                    .child(input),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx(px(8.))
                    .overflow_hidden()
                    .when(f.hits.is_empty(), |el| {
                        el.child(div().text_color(rgb(ui::muted())).px(px(8.)).child(status))
                    })
                    .when(!f.hits.is_empty(), |el| {
                        el.child(results)
                            .child(f.wheel.list(&f.scroll))
                            .child(Scrollbar::vertical(&f.scroll).viewport_from_layout())
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .px(px(12.))
                    .h(px(32.))
                    .child(
                        div()
                            .text_size(px(ui::small()))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(ui::secondary()))
                            .child(path),
                    )
                    .child(
                        div()
                            .id("search-open")
                            .cursor_pointer()
                            .text_color(rgb(ui::link()))
                            .child(action)
                            .on_click(cx.listener(|this, _, window, cx| this.choose_search(true, window, cx))),
                    ),
            );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .pt(px(84.))
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_search(window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(form)
            .into_any_element()
    }
}

fn highlight(label: &str, term: &str, case: bool) -> AnyElement {
    let line = div().flex().items_center().whitespace_nowrap();
    let Some(i) = match_start(label, term, case) else {
        return line.child(label.to_owned()).into_any_element();
    };
    let (foreground, background) = ui::match_colors();
    line.child(label[..i].to_owned())
        .child(
            div()
                .rounded(px(2.))
                .bg(rgb(background))
                .text_color(rgb(foreground))
                .child(label[i..i + term.len()].to_owned()),
        )
        .child(label[i + term.len()..].to_owned())
        .into_any_element()
}

fn match_start(label: &str, term: &str, case: bool) -> Option<usize> {
    if term.is_empty() {
        return None;
    }
    if case || !term.is_ascii() {
        label.find(term)
    } else {
        label.to_ascii_lowercase().find(&term.to_ascii_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(root: &Path, tab: Tab, term: &str, case: bool, index: Option<PathBuf>) -> Vec<Hit> {
        Query {
            hosting: (true, true),
            masks: Default::default(),
            repo: root.into(),
            tab,
            term: term.to_string(),
            case,
            index,
        }
        .run()
        .unwrap()
    }

    #[test]
    fn m5_disabled_hosting_actions_do_not_appear_in_search() {
        let hits = Query {
            masks: Default::default(),
            hosting: (false, true),
            repo: "absent".into(),
            tab: Tab::Actions,
            term: "git".into(),
            case: false,
            index: None,
        }
        .run()
        .unwrap();
        assert!(hits.iter().any(|hit| matches!(hit.target, Target::Action(Surface::GitLab))));
        assert!(!hits.iter().any(|hit| matches!(hit.target, Target::Action(Surface::GitHub))));
    }

    #[test]
    fn m5_slash_commands_do_not_read_the_repository_or_index() {
        let root = Path::new("absent");
        let actions = query(root, Tab::All, "/commit log", false, Some(root.join("missing")));
        assert_eq!(actions.len(), 1);
        assert!(matches!(actions[0].target, Target::Action(Surface::CommitLog)));
        let repositories = query(root, Tab::All, "/repositories", false, None);
        assert_eq!(repositories.len(), 1);
        assert!(matches!(repositories[0].target, Target::Action(Surface::CommitLog)));
        let matches = query(root, Tab::Actions, "settings", false, None);
        assert!(matches!(matches[0].target, Target::Action(Surface::Settings)));
        assert_eq!(match_start("项目/src/Main.rs", "main", false), Some("项目/src/".len()));
        assert_eq!(match_start("项目/src/Main.rs", "main", true), None);
    }

    #[test]
    fn m5_indexed_and_unindexed_search_open_the_same_file_and_line() {
        let repo = create_fixture().unwrap();
        let file = "目录/Main.rs";
        std::fs::create_dir(repo.join("目录")).unwrap();
        std::fs::write(repo.join(file), "// module\npub fn sample_target() {}\n").unwrap();
        fixture_git(&repo, &["add", "--", file]).unwrap();
        let index = repo.join(".git/test-index.txt");
        build_text_index(&repo, &index, None).unwrap();
        for source in [None, Some(index.clone())] {
            for (tab, term) in [
                (Tab::Files, "Main.rs"),
                (Tab::Text, "sample_target"),
                (Tab::Symbols, "sample_target"),
            ] {
                for masks in [
                    rebased_core::file_masks::FileMasks::new("目录", ""),
                    rebased_core::file_masks::FileMasks::new("*.rs", ""),
                    rebased_core::file_masks::FileMasks::new("", "docs/*"),
                ] {
                    let filtered = Query {
                        hosting: (true, true),
                        masks,
                        repo: repo.clone(),
                        tab,
                        term: term.into(),
                        case: false,
                        index: source.clone(),
                    };
                    assert!(filtered.run().unwrap().is_empty());
                }
            }
            let paths = query(&repo, Tab::Files, "目录 main", false, source.clone());
            assert!(matches!(&paths[0].target,Target::File(path,None) if path==file));
            assert!(query(&repo, Tab::Files, "目录 main", true, source.clone()).is_empty());
            let rows = query(&repo, Tab::Text, "SAMPLE_TARGET", false, source.clone());
            assert!(matches!(&rows[0].target,Target::File(path,Some(1)) if path==file));
            assert!(query(&repo, Tab::Text, "SAMPLE_TARGET", true, source).is_empty());
        }
        let symbols = query(&repo, Tab::Symbols, "sample_target", false, Some(index));
        assert!(matches!(&symbols[0].target,Target::File(path,Some(1)) if path==file));
        std::fs::remove_dir_all(repo).unwrap();
    }
}
