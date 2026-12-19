//! Project picker, project creation and the trust prompt.
mod view;

use super::*;
use gpui::component::input::{InputEvent, InputState};
use gpui::{Entity, EntityInputHandler, Subscription};
use rebased_core::locations::{canonical_folder, recent_branch};
use ui::message as tr;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    New,
    Clone,
}

impl Action {
    fn label(self) -> &'static str {
        tr(match self {
            Self::Open => "welcome.open",
            Self::New => "welcome.new",
            Self::Clone => "welcome.clone",
        })
    }
}

struct Form {
    action: Action,
    url: Option<Entity<InputState>>,
    folder: Entity<InputState>,
    _events: Vec<Subscription>,
    busy: bool,
    error: Option<String>,
}

struct Trust {
    path: PathBuf,
    remember: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct Welcome {
    pub(super) opening: Option<(PathBuf, gpui::Task<()>)>,
    search: Option<(Entity<InputState>, Subscription)>,
    recent: Vec<PathBuf>,
    branches: BTreeMap<PathBuf, String>,
    query: String,
    selection: Option<usize>,
    scroll: ScrollHandle,
    form: Option<Form>,
    trust: Option<Trust>,
    about: bool,
    pub(super) error: Option<String>,
}

fn rows(recent: &[PathBuf], query: &str) -> Vec<usize> {
    let words = query.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
    recent
        .iter()
        .enumerate()
        .filter_map(|(i, path)| {
            let text = path.to_string_lossy().to_lowercase();
            words.iter().all(|word| text.contains(word)).then_some(i)
        })
        .collect()
}

impl Welcome {
    pub(super) fn pending(&self) -> bool {
        self.opening.is_some() || self.trust.is_some() || self.form.is_some() || self.about
    }
    fn move_selection(&mut self, key: &str) {
        let matches = rows(&self.recent, &self.query);
        let last = matches.len().saturating_sub(1);
        let index = match (key, self.selection) {
            ("end", _) | ("up", None) => last,
            ("up", Some(i)) => i.saturating_sub(1),
            ("down", Some(i)) => (i + 1).min(last),
            _ => 0,
        };
        self.selection = matches.get(index).map(|_| index);
        self.scroll.scroll_to_item(index);
    }
}

fn suggested_folder(settings: &Path, url: &str) -> PathBuf {
    let base = settings.parent().unwrap_or(Path::new(".")).join("clones");
    let tail = url.split(['?', '#']).next().unwrap_or_default().trim_end_matches(['/', '\\']);
    let name = tail.rsplit(['/', ':', '\\']).next().unwrap_or_default().trim_end_matches(".git");
    let name = if matches!(name, "" | "." | "..") || name.chars().any(char::is_control) {
        "repository"
    } else {
        name
    };
    let mut dest = base.join(name);
    let mut count = 2;
    while dest.exists() {
        dest = base.join(format!("{name}-{count}"));
        count += 1;
    }
    dest
}

fn create_repository(path: &Path) -> Result<(), String> {
    if path.exists() && (!path.is_dir() || std::fs::read_dir(path).map_err(|e| e.to_string())?.next().is_some()) {
        return Err(tr("welcome.nonempty").into());
    }
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    init_repo(path, None, None)
}

impl RootView {
    pub(super) fn sync_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.surface != Surface::Welcome {
            return;
        }
        if self.welcome.search.is_none() {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(tr("welcome.search")));
            let event = cx.subscribe(&field, |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.welcome.query = field.read(cx).value().to_string();
                    this.welcome.selection = None;
                    this.welcome.scroll.scroll_to_item(0);
                    cx.notify();
                }
            });
            self.welcome.search = Some((field, event));
        }
        if self.welcome.recent != self.settings.recent {
            self.welcome.recent = self.settings.recent.clone();
            self.welcome.branches.clear();
            self.welcome.selection = None;
            let recent = self.welcome.recent.clone();
            cx.spawn(async move |owner, cx| {
                let (recent, branches) = cx
                    .background_executor()
                    .spawn(async move {
                        let labels = recent.iter().filter_map(|p| recent_branch(p).map(|b| (p.clone(), b))).collect();
                        (recent, labels)
                    })
                    .await;
                let _ = owner.update(cx, |this, cx| {
                    if this.welcome.recent == recent {
                        this.welcome.branches = branches;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn show_start_form(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let folder = cx.new(|cx| InputState::new(window, cx).placeholder(tr("welcome.path")));
        let url = (action == Action::Clone).then(|| cx.new(|cx| InputState::new(window, cx)));
        let mut events = vec![];
        for state in url.iter().chain([&folder]) {
            events.push(cx.subscribe(state, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(form) = &mut this.welcome.form {
                        form.error = None;
                    }
                    cx.notify();
                }
            }));
        }
        url.as_ref().unwrap_or(&folder).update(cx, |v, cx| v.focus(window, cx));
        self.welcome.error = None;
        self.welcome.form = Some(Form {
            action,
            url,
            folder,
            _events: events,
            busy: false,
            error: None,
        });
        cx.notify();
    }

    fn submit_start_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.welcome.form else { return };
        if form.busy {
            return;
        }
        let url = form.url.as_ref().map(|f| f.read(cx).value().trim().to_string()).unwrap_or_default();
        let raw = form.folder.read(cx).value();
        let action = form.action;
        if action == Action::Clone && url.is_empty() {
            form.error = Some(tr("welcome.missing").into());
            cx.notify();
            return;
        }
        let dest = if action == Action::Clone && raw.trim().is_empty() {
            Some(suggested_folder(&self.settings_path, &url))
        } else {
            let project = self.git.session.as_ref().map(|_| self.git.repo_path.as_path());
            self.settings.preferences.locations.expand(raw.trim(), project)
        };
        let Some(path) = dest.and_then(|p| std::path::absolute(p).ok()) else {
            form.error = Some(tr("welcome.unknown").into());
            cx.notify();
            return;
        };
        if action == Action::Open {
            if !rebased_core::settings::is_repository(&path) {
                form.error = Some(tr("welcome.invalid").into());
                cx.notify();
                return;
            }
            self.welcome.form = None;
            window.focus(&self.focus_handle, cx);
            self.request_project(path, cx);
            return;
        }
        form.busy = true;
        form.error = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let (path, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = if action == Action::New {
                        create_repository(&path)
                    } else {
                        clone_repository(&url, &path)
                    };
                    (path, result)
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.welcome.form = None;
                        if action == Action::Clone {
                            this.request_project(path, cx);
                        } else {
                            this.open_repository(path, cx);
                        }
                    }
                    Err(error) => {
                        if let Some(form) = &mut this.welcome.form {
                            form.error = Some(error);
                            form.busy = false;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn request_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.welcome.error = None;
        if self.git.session.is_some() && path == self.git.repo_path {
            self.set_surface(Surface::Status, cx);
        } else if !rebased_core::settings::is_repository(&path) {
            self.welcome.error = Some(format!("{} {}", tr("welcome.invalid"), path.display()));
            self.set_surface(Surface::Welcome, cx);
        } else if self.settings.preferences.locations.is_trusted(&path) {
            self.open_repository(path, cx);
        } else if let Some(path) = canonical_folder(&path) {
            self.welcome.trust = Some(Trust {
                path,
                remember: false,
                error: None,
            });
        } else {
            self.welcome.error = Some(tr("welcome.invalid").into());
            self.set_surface(Surface::Welcome, cx);
        }
        cx.notify();
    }

    fn accept_project(&mut self, cx: &mut Context<Self>) {
        let Some(trust) = &mut self.welcome.trust else { return };
        if canonical_folder(&trust.path).as_ref() != Some(&trust.path) || !rebased_core::settings::is_repository(&trust.path) {
            trust.error = Some(tr("welcome.invalid").into());
            cx.notify();
            return;
        }
        if trust.remember {
            let mut next = self.settings.clone();
            next.preferences.locations.trusted.insert(trust.path.clone());
            if let Err(error) = next.save(&self.settings_path) {
                trust.error = Some(error);
                cx.notify();
                return;
            }
            self.settings = next;
        }
        let path = trust.path.clone();
        self.welcome.trust = None;
        self.open_repository(path, cx);
    }

    fn forget_recent(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        if index >= next.recent.len() {
            return;
        }
        next.recent.remove(index);
        match next.save(&self.settings_path) {
            Ok(()) => {
                self.settings = next;
                self.welcome.error = None;
                self.welcome.selection = None;
            }
            Err(error) => self.welcome.error = Some(format!("{} {error}", tr("welcome.unsaved"))),
        }
        cx.notify();
    }

    fn close_welcome_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.welcome.form.as_ref().is_some_and(|f| f.busy) {
            return;
        }
        if self.welcome.opening.take().is_some() {
            for tab in self.project.all_tabs_mut() {
                tab.confirmed = false;
            }
        }
        self.welcome.form = None;
        self.welcome.trust = None;
        self.welcome.about = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn welcome_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.preferences.is_some() || self.project.leave.is_some() || (self.surface != Surface::Welcome && !self.welcome.pending()) {
            return false;
        }
        let k = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let picker = &self.welcome;
        let active = picker
            .form
            .iter()
            .flat_map(|f| f.url.iter().chain([&f.folder]))
            .chain(picker.search.iter().map(|(s, _)| s))
            .find(|s| s.read(cx).focus_handle(cx).is_focused(window));
        if active.is_some_and(|s| s.update(cx, |v, cx| v.marked_text_range(window, cx).is_some())) {
            return true;
        }
        if picker.pending() {
            match k {
                "escape" => self.close_welcome_dialog(window, cx),
                "enter" if picker.trust.is_some() => self.accept_project(cx),
                "enter" if picker.about => self.close_welcome_dialog(window, cx),
                "enter" => self.submit_start_form(window, cx),
                _ => return true,
            }
        } else {
            let Some((input, _)) = &picker.search else { return true };
            let input = input.clone();
            let matches = rows(&picker.recent, &picker.query);
            let selected = matches.get(picker.selection.unwrap_or(0)).copied();
            match k {
                "s" if mods.alt && mods.secondary(cx) => self.open_settings("appearance", cx),
                "f" if mods.secondary(cx) => input.update(cx, |v, cx| v.focus(window, cx)),
                "o" if mods.secondary(cx) || active.is_none() => self.show_start_form(Action::Open, window, cx),
                "n" if mods.secondary(cx) => self.show_start_form(Action::New, window, cx),
                "c" if active.is_none() && !mods.secondary(cx) => self.show_start_form(Action::Clone, window, cx),
                "up" | "down" => self.welcome.move_selection(k),
                "home" | "end" if active.is_none() => self.welcome.move_selection(k),
                "delete" if active.is_none() => {
                    if let Some(i) = selected.filter(|_| picker.selection.is_some()) {
                        self.forget_recent(i, cx);
                    }
                }
                "enter" => {
                    if let Some(path) = selected.and_then(|i| self.settings.recent.get(i)).cloned() {
                        window.focus(&self.focus_handle, cx);
                        self.request_project(path, cx);
                    }
                }
                "escape" if !picker.query.is_empty() => input.update(cx, |v, cx| v.set_value("", window, cx)),
                "escape" if active.is_some() => window.focus(&self.focus_handle, cx),
                "escape" if self.git.session.is_some() => self.set_surface(Surface::Status, cx),
                _ if active.is_none() && !mods.secondary(cx) && !mods.alt && k.chars().count() == 1 => {
                    let text = event.keystroke.key_char.as_deref().unwrap_or(k).to_owned();
                    input.update(cx, |v, cx| {
                        v.focus(window, cx);
                        v.set_value(text, window, cx);
                    });
                }
                _ => return true,
            }
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_welcome_filters_names_and_paths_before_keyboard_navigation() {
        let mut w = Welcome {
            recent: vec!["D:/work/Rivet".into(), "D:/work/新 API".into(), "D:/share/Api".into()],
            query: "WORK api".into(),
            ..Default::default()
        };
        assert_eq!(rows(&w.recent, &w.query), [1]);
        w.move_selection("down");
        assert_eq!(w.selection, Some(0));
        w.query = "none".into();
        w.move_selection("up");
        assert_eq!(w.selection, None);
    }

    #[test]
    fn m5_create_project_rejects_nonempty_folders_and_keeps_clone_names_local() {
        let root = std::env::temp_dir().join(format!("rivet-new-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let settings = root.join("settings");
        std::fs::write(&settings, "original").unwrap();
        assert!(create_repository(&root).is_err());
        assert_eq!(std::fs::read(&settings).unwrap(), b"original");
        assert_eq!(
            suggested_folder(&settings, "git@example.invalid:team/app.git"),
            root.join("clones/app")
        );
        assert_eq!(
            suggested_folder(&settings, "https://example.invalid/.."),
            root.join("clones/repository")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
