use super::*;
use gpui::component::input::{InputEvent, Textarea, TextareaState};
use gpui::{Entity, Subscription};
use rebased_core::settings::{InspectionLevel, Preferences};
use rebased_core::write_ops::{amend_commit, amend_source, push_reviewed};
use std::sync::Arc;

pub(super) fn label(key: &'static str) -> &'static str {
    include_str!("../assets/commit.properties")
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
        .unwrap_or(key)
}

#[derive(Default)]
pub(super) struct RecentMessages {
    path: Option<PathBuf>,
    pub(super) entries: Arc<Vec<String>>,
}

impl RecentMessages {
    pub(super) fn load(settings: &Path, repo: &Path) -> Self {
        let path = settings.with_extension(format!("messages-{:016x}.json", path_key(repo)));
        let entries = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            entries: Arc::new(entries),
        }
    }

    fn record(&mut self, message: &str) -> std::io::Result<()> {
        if message.trim().is_empty() {
            return Ok(());
        }
        let entries = Arc::make_mut(&mut self.entries);
        entries.retain(|old| old != message);
        entries.insert(0, message.to_owned());
        entries.truncate(25);
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(entries)?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, bytes)?;
        std::fs::rename(temp, path)
    }
}

pub(super) struct Amendment {
    oid: String,
    original: String,
    draft: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Transfer {
    Push,
    Pull,
    Fetch,
}

pub(super) struct RemoteReview {
    operation: Transfer,
    repo: PathBuf,
    oid: String,
    branch: String,
    upstream: Option<(String, String)>,
    method: rebased_core::settings::UpdateMethod,
    tags: rebased_core::settings::FetchTags,
    targets: Vec<(String, Vec<String>)>,
    selected: usize,
}

fn targets(repo: &Path, operation: Transfer) -> Result<Vec<(String, Vec<String>)>, String> {
    let direction = if operation == Transfer::Push { "push" } else { "fetch" };
    let mut remotes = BTreeMap::new();
    for remote in list_remotes(repo)?.into_iter().filter(|remote| remote.direction == direction) {
        remotes.entry(remote.name).or_insert_with(Vec::new).push(remote.url);
    }
    Ok(remotes.into_iter().collect())
}

impl RemoteReview {
    fn new(panel: &GitPanel, oid: String, operation: Transfer) -> Result<Self, String> {
        let branch = if operation == Transfer::Fetch {
            String::new()
        } else {
            panel
                .branches
                .iter()
                .find(|branch| branch.current && branch.oid == oid)
                .map(|b| b.name.clone())
                .ok_or_else(|| label("push.detached").to_owned())?
        };
        let targets = targets(&panel.repo_path, operation)?;
        if targets.is_empty() {
            return Err(label("remote.none").into());
        }
        let upstream = if operation == Transfer::Pull {
            rebased_core::write_ops::upstream_branch(&panel.repo_path, &branch).map_err(|_| label("remote.upstream.failed").to_string())?
        } else {
            None
        };
        let selected = if let Some((remote, _)) = &upstream {
            targets
                .iter()
                .position(|(name, _)| name == remote)
                .ok_or_else(|| label("remote.upstream.failed").to_string())?
        } else {
            targets.iter().position(|(name, _)| name == "origin").unwrap_or(0)
        };
        Ok(Self {
            operation,
            repo: panel.repo_path.clone(),
            oid,
            branch,
            upstream,
            method: Default::default(),
            tags: Default::default(),
            targets,
            selected,
        })
    }

    fn source_branch(&self) -> &str {
        self.upstream
            .as_ref()
            .filter(|(name, _)| name == &self.targets[self.selected].0)
            .map_or(&self.branch, |(_, branch)| branch)
    }

    fn description(&self) -> String {
        let remote = &self.targets[self.selected].0;
        let short = self.oid.get(..8).unwrap_or(&self.oid);
        match self.operation {
            Transfer::Push => format!("{short} → {remote}/{}", self.branch),
            Transfer::Pull => format!(
                "{short} ← {remote}/{} · {}",
                self.source_branch(),
                preferences::git::method_name(self.method)
            ),
            Transfer::Fetch => format!(
                "{remote} · {} {}",
                preferences::tr("gitFetchTags"),
                preferences::git::tags_name(self.tags)
            ),
        }
    }

    fn confirm(self) -> String {
        let target = &self.targets[self.selected];
        if !targets(&self.repo, self.operation).is_ok_and(|remotes| remotes.contains(target)) {
            return label("push.changed").into();
        }
        if self.operation == Transfer::Fetch {
            return match rebased_core::write_ops::fetch_remote_with_tags(&self.repo, &target.0, self.tags) {
                Ok(info) => format!("{} {}", label("fetch.done"), info.remote),
                Err(_) => label("fetch.failed").into(),
            };
        }
        if self.operation == Transfer::Pull {
            let head_ok = RepositorySession::open(&self.repo)
                .and_then(|session| session.branches())
                .is_ok_and(|branches| branches.iter().any(|b| b.current && b.name == self.branch && b.oid == self.oid));
            if !head_ok {
                return label("remote.head.changed").into();
            }
            if !rebased_core::write_ops::upstream_branch(&self.repo, &self.branch).is_ok_and(|current| current == self.upstream) {
                return label("remote.upstream.changed").into();
            }
            return match rebased_core::write_ops::pull_branch_with_method(&self.repo, &target.0, self.source_branch(), self.method) {
                Ok(result) if result.status == MergeStatus::Conflicts => label("pull.conflicts").into(),
                Ok(_) => format!("{} {}/{}", label("pull.done"), target.0, self.source_branch()),
                Err(_) => label("pull.failed").into(),
            };
        }
        match push_reviewed(&self.repo, &target.0, &self.branch, &self.oid) {
            Ok(result) => format!("{} {}/{}", label("push.done"), result.remote, result.branch),
            Err(_) => label("push.failed").into(),
        }
    }
}

impl GitPanel {
    pub(super) fn toggle_amend(&mut self) {
        if let Some(amend) = self.amend.take() {
            if self.write_message == amend.original {
                self.write_message = amend.draft;
            }
            return;
        }
        match amend_source(&self.repo_path) {
            Ok((oid, original)) => {
                let draft = std::mem::replace(&mut self.write_message, original.clone());
                self.amend = Some(Amendment { oid, original, draft });
            }
            Err(error) => self.last_write_note = Some(error),
        }
    }

    pub(super) fn submit_index(&mut self, review_push: bool) -> bool {
        let Some(session) = self.session.clone() else { return false };
        if self.recovery.active() || self.remote_review.is_some() || self.remote_running {
            return false;
        }
        let pending = rebased_core::write_ops::PendingOperation::read(session.path());
        if !matches!(pending, Ok(None)) {
            self.sync_operation(pending);
            self.refresh_status();
            return false;
        }
        self.snapshot_local("pre-commit");
        let result = match &self.amend {
            Some(amend) => amend_commit(&self.repo_path, &self.write_message, &amend.oid),
            None => session.create_commit(&self.write_message).map_err(|error| error.to_string()),
        };
        let committed = result.is_ok();
        match result {
            Ok(result) => {
                let saved = self.recent_messages.record(&self.write_message);
                self.write_message.clear();
                self.amend = None;
                self.load_branches();
                self.last_write_note = Some(match saved {
                    Ok(()) => format!("commit {}", result.short_oid),
                    Err(error) => format!("commit {}. {} {error}", result.short_oid, label("history.failed")),
                });
                if review_push {
                    match RemoteReview::new(self, result.oid, Transfer::Push) {
                        Ok(review) => self.remote_review = Some(review),
                        Err(note) => self.last_write_note = Some(note),
                    }
                }
            }
            Err(error) => self.last_write_note = Some(format!("commit: {error}")),
        }
        self.refresh();
        committed
    }
}

pub(super) struct CommitDialog {
    previous: Option<FocusHandle>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) wheel: wheel::Wheel,
    pub(super) error: Option<(u64, String)>,
}

pub(super) struct MessageEditor {
    state: Entity<TextareaState>,
    _changes: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Inspection {
    Blank,
    Body,
    Subject,
}

impl Inspection {
    pub(super) const ALL: [Self; 3] = [Self::Blank, Self::Body, Self::Subject];

    pub(super) fn enabled(self, o: &Preferences) -> bool {
        match self {
            Self::Blank => o.check_blank,
            Self::Body => o.check_body,
            Self::Subject => o.check_subject,
        }
    }

    pub(super) fn level(self, o: &Preferences) -> InspectionLevel {
        match self {
            Self::Blank => o.blank_severity,
            Self::Body => o.body_severity,
            Self::Subject => o.subject_severity,
        }
    }

    pub(super) fn message(self) -> &'static str {
        preferences::tr(match self {
            Self::Blank => "inspectionBlank",
            Self::Body => "inspectionBody",
            Self::Subject => "inspectionSubject",
        })
    }
}

pub(super) fn inspection(message: &str, o: &Preferences) -> Option<Inspection> {
    if !Inspection::ALL.into_iter().any(|rule| rule.enabled(o)) {
        return None;
    }
    let mut lines = message.lines();
    let subject = lines.next().unwrap_or_default();
    let mut body = lines.peekable();
    [Inspection::Subject, Inspection::Blank, Inspection::Body]
        .into_iter()
        .filter(|rule| rule.enabled(o))
        .filter(|rule| match rule {
            Inspection::Subject => subject.chars().nth(o.subject_limit as usize).is_some(),
            Inspection::Blank => body.peek().is_some_and(|line| !line.trim().is_empty()),
            Inspection::Body => body.any(|line| line.chars().nth(o.body_limit as usize).is_some()),
        })
        .min_by_key(|rule| std::cmp::Reverse(rule.level(o)))
}
impl RootView {
    pub(super) fn submit_commit(&mut self, push: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.is_some() || self.settings.preferences.commit_dialog && self.commit_dialog.is_none() {
            return;
        }
        if let Some(problem) = self.git.commit_problem() {
            if let Some(dialog) = &mut self.commit_dialog {
                dialog.error = Some((self.git.status_revision, problem.into()));
            } else {
                self.git.last_write_note = Some(problem.into());
            }
            cx.notify();
            return;
        }
        let keep = (!self.settings.preferences.clear_initial && self.git.amend.is_none()).then(|| self.git.write_message.clone());
        let committed = self.git.submit_index(push);
        if let Some(text) = keep.filter(|_| self.git.write_message.is_empty()) {
            self.git.write_message = text;
        }
        if committed {
            self.close_commit_dialog(window, cx);
            if self.git.remote_review.is_some() {
                self.workspace_selected(WorkspacePanelKind::Commit, window, cx);
            }
        } else if let Some(dialog) = &mut self.commit_dialog {
            dialog.error = self.git.last_write_note.clone().map(|error| (self.git.status_revision, error));
        }
        cx.notify();
    }

    pub(super) fn open_commit_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.git.recovery.active() || self.git.remote_running || self.git.remote_review.is_some() {
            self.workspace_selected(WorkspacePanelKind::Commit, window, cx);
            return;
        }
        if self.settings.preferences.commit_dialog {
            self.commit_dialog = Some(CommitDialog {
                previous: window.focused(cx),
                scroll: UniformListScrollHandle::new(),
                wheel: wheel::Wheel::default(),
                error: None,
            });
        } else {
            self.set_surface(Surface::Status, cx);
        }
        self.focus_commit = true;
        cx.notify();
    }

    pub(super) fn close_commit_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.commit_dialog.take() else { return };
        self.focus_commit = false;
        window.focus(dialog.previous.as_ref().unwrap_or(&self.focus_handle), cx);
        cx.notify();
    }

    pub(super) fn commit_dialog_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ui::popup_open(window) {
            return;
        }
        let editor = self
            .commit_editor
            .as_ref()
            .is_some_and(|e| e.state.read(cx).focus_handle(cx).is_focused(window));
        let mods = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" => self.close_commit_dialog(window, cx),
            "tab" if !mods.alt && !mods.secondary(cx) => {
                if editor {
                    window.focus(&self.focus_handle, cx);
                } else {
                    self.focus_commit = true;
                }
                cx.notify();
            }
            "enter" if mods.secondary(cx) && !mods.shift && !mods.alt => self.submit_commit(false, window, cx),
            _ if self.shortcut_action(event, cx) == Some("commit.amend") => self.toggle_commit_amend(cx),
            _ if editor || !self.changes_key(event, window, cx) => return,
            _ => {}
        }
        cx.stop_propagation();
    }

    pub(super) fn toggle_commit_amend(&mut self, cx: &mut Context<Self>) {
        if self.git.recovery.active() {
            self.show_recovery(cx);
            return;
        }
        self.git.toggle_amend();
        if let Some(dialog) = &mut self.commit_dialog {
            dialog.error = None;
        }
        self.focus_commit = true;
        cx.notify();
    }

    pub(super) fn sync_commit_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.preferences.commit_dialog || self.git.recovery.active() {
            self.close_commit_dialog(window, cx);
        }
        if self.git.recovery.active() {
            self.focus_commit = false;
            return;
        }
        if self.commit_dialog.is_none() && (!self.surface.workspace() || self.settings.preferences.commit_dialog) {
            self.focus_commit = false;
            return;
        }
        if self
            .commit_editor
            .as_ref()
            .is_none_or(|editor| editor.state.read(cx).value().as_ref() != self.git.write_message.as_str())
        {
            let draft = self.git.write_message.clone();
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(4)
                    .placeholder(label("message"))
                    .default_value(draft)
            });
            let changes = cx.subscribe_in(&state, window, |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Focus => cx.notify(),
                InputEvent::Change => {
                    this.git.write_message = state.read(cx).value().to_string();
                    if let Some(dialog) = &mut this.commit_dialog {
                        if dialog.error.take().is_some() {
                            cx.notify();
                        }
                    }
                    let o = &this.settings.preferences;
                    if Inspection::ALL.into_iter().any(|rule| rule.enabled(o)) {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter {
                    secondary: true,
                    shift: false,
                } => {
                    this.git.write_message = state.read(cx).value().to_string();
                    this.focus_commit = this.commit_dialog.is_none();
                    this.submit_commit(false, window, cx);
                }
                _ => {}
            });
            self.commit_editor = Some(MessageEditor { state, _changes: changes });
        }
        if std::mem::take(&mut self.focus_commit) {
            if let Some(editor) = &self.commit_editor {
                editor.state.update(cx, |state, cx| state.focus(window, cx));
            }
        }
    }

    pub(super) fn commit_message_field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut field = div()
            .id("workspace-commit-message")
            .mx(px(13.))
            .mb(px(10.))
            .flex_none()
            .min_w_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.commit_dialog.is_none() {
                        this.surface = Surface::Status;
                        this.log_focused = false;
                    }
                    cx.stop_propagation();
                }),
            );
        if let Some(editor) = &self.commit_editor {
            field = field.child(
                ui::editor_text(Textarea::new(&editor.state))
                    .aria_label(label("message"))
                    .h(px(self.pane_sizes.message))
                    .bg(rgb(ui::panel())),
            );
        }
        field
    }

    pub(super) fn commit_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = event.keystroke.key.as_str();
        let focused = self
            .commit_editor
            .as_ref()
            .is_some_and(|editor| editor.state.read(cx).focus_handle(cx).is_focused(window));
        if self.shortcut_action(event, cx) == Some("commit.amend")
            && (focused
                || self.surface == Surface::Status
                    && self.focus_handle.is_focused(window)
                    && self.panel_visible(WorkspacePanelKind::Commit, cx)
                    && !self.log_focused
                    && self.input.is_none())
        {
            if self.settings.preferences.commit_dialog {
                self.open_commit_editor(window, cx);
                if self.commit_dialog.is_none() {
                    cx.stop_propagation();
                    return true;
                }
            }
            self.toggle_commit_amend(cx);
        } else if !focused {
            return false;
        } else if key == "escape" {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else if self.shortcut_action(event, cx) == Some("commit") || key == "tab" {
            return false;
        } else {
            return true;
        }
        cx.stop_propagation();
        true
    }

    pub(super) fn review_push(&mut self, cx: &mut Context<Self>) {
        self.review_remote(Transfer::Push, cx);
    }
    pub(super) fn review_fetch(&mut self, cx: &mut Context<Self>) {
        self.review_remote(Transfer::Fetch, cx);
    }
    pub(super) fn review_update(&mut self, cx: &mut Context<Self>) {
        self.review_remote(Transfer::Pull, cx);
    }
    fn review_remote(&mut self, operation: Transfer, cx: &mut Context<Self>) {
        if self.git.recovery.active() {
            self.show_recovery(cx);
            return;
        }
        if self.git.remote_running || self.git.session.is_none() {
            return;
        }
        self.git.load_branches();
        self.set_surface(Surface::Status, cx);
        let oid = self
            .git
            .branches
            .iter()
            .find(|b| b.current)
            .map(|b| b.oid.clone())
            .unwrap_or_default();
        self.git.remote_review = None;
        match RemoteReview::new(&self.git, oid, operation) {
            Ok(mut review) => {
                review.method = self.settings.preferences.update_method;
                review.tags = self.settings.preferences.fetch_tags;
                self.git.remote_review = Some(review);
            }
            Err(note) => self.git.last_write_note = Some(note),
        }
        cx.notify();
    }

    pub(super) fn remote_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = div().flex().flex_col().px_2().pb_2().gap_1().text_xs();
        if let Some(review) = &self.git.remote_review {
            let target = review.description();
            let command = match review.operation {
                Transfer::Pull => "pull.action",
                Transfer::Fetch => "fetch.action",
                Transfer::Push => "push.action",
            };
            if review.operation == Transfer::Fetch && review.tags == rebased_core::settings::FetchTags::Sync {
                bar = bar.child(
                    div()
                        .text_color(rgb(ui::error()))
                        .whitespace_normal()
                        .child(preferences::tr("gitSyncHint")),
                );
            }
            bar = bar
                .child(ui::button("push-target", target, false).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(review) = &mut this.git.remote_review {
                        review.selected = (review.selected + 1) % review.targets.len();
                        cx.notify();
                    }
                })))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            ui::button("push-confirm", label(command), true).on_click(cx.listener(|this, _, window, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.confirm_remote(cx)
                            })),
                        )
                        .child(
                            ui::button("push-cancel", label("push.cancel"), false).on_click(cx.listener(|this, _, window, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.git.remote_review = None;
                                cx.notify();
                            })),
                        ),
                );
        } else if self.git.remote_running {
            bar = bar.child(label("remote.working"));
        } else if let Some(note) = &self.git.last_write_note {
            bar = bar.child(div().truncate().child(note.lines().next().unwrap_or_default().to_string()));
        }
        bar
    }

    fn confirm_remote(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.git.remote_review.take() else { return };
        let path = review.repo.clone();
        let operation = review.operation;
        self.git.remote_running = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let note = cx.background_executor().spawn(async move { review.confirm() }).await;
            let _ = this.update(cx, |this, cx| {
                if this.git.repo_path == path {
                    this.git.remote_running = false;
                    if operation != Transfer::Push {
                        this.refresh_log_action(cx);
                    }
                    if operation == Transfer::Pull {
                        this.update_project_files(cx);
                    }
                    this.git.last_write_note = Some(note);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> GitPanel {
        let dir = create_fixture().unwrap();
        fixture_git(&dir, &["config", "user.name", "Fixture"]).unwrap();
        fixture_git(&dir, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        let mut panel = GitPanel::empty();
        panel.session = Some(RepositorySession::open(&dir).unwrap());
        panel.repo_path = dir;
        panel
    }

    #[test]
    fn m3_recent_messages_keep_full_text_and_isolate_repositories() {
        let repo = create_fixture().unwrap();
        let config = repo.join(".git/test-settings.txt");
        let mut history = RecentMessages::load(&config, &repo);
        for i in 0..27 {
            history.record(&format!("Subject {i}")).unwrap();
        }
        history.record("Subject 7").unwrap();
        history.record("  ").unwrap();
        let body = "标题\n\nFull body with details\nSecond line";
        history.record(body).unwrap();
        let loaded = RecentMessages::load(&config, &repo);
        assert_eq!(loaded.entries.len(), 25);
        assert_eq!(loaded.entries[0], body);
        assert_eq!(loaded.entries[1], "Subject 7");
        assert_eq!(loaded.entries[2], "Subject 26");
        assert_eq!(loaded.entries.iter().filter(|s| *s == "Subject 7").count(), 1);
        assert!(RecentMessages::load(&config, &repo.join("another")).entries.is_empty());
        std::fs::remove_dir_all(repo).unwrap();
    }

    #[test]
    fn m5_commit_inspections_respect_individual_flags_and_unicode() {
        let mut o = rebased_core::settings::Preferences::default();
        assert_eq!(inspection("hello\nbody", &o), None);
        o.check_blank = true;
        assert_eq!(inspection("hello\nbody", &o), Some(Inspection::Blank));
        o.check_subject = true;
        o.subject_limit = 2;
        assert_eq!(inspection("中文\n\nbody", &o), None);
        assert_eq!(inspection("中文!\n\nbody", &o), Some(Inspection::Subject));
        o.check_body = true;
        o.body_limit = 3;
        assert_eq!(inspection("ok\n\nbody", &o), Some(Inspection::Body));
    }

    #[test]
    fn m5_commit_inspections_rank_enabled_problems_and_keep_subject_first_on_ties() {
        let mut o = Preferences {
            check_blank: true,
            check_subject: true,
            check_body: true,
            subject_limit: 2,
            body_limit: 3,
            ..Default::default()
        };
        let message = "中文!\r\nbody";
        assert_eq!(inspection(message, &o), Some(Inspection::Subject));
        o.subject_severity = InspectionLevel::WeakWarning;
        assert_eq!(inspection(message, &o), Some(Inspection::Blank));
        o.body_severity = InspectionLevel::Error;
        assert_eq!(inspection(message, &o), Some(Inspection::Body));
        o.check_body = false;
        assert_eq!(inspection(message, &o), Some(Inspection::Blank));
        assert_eq!(inspection("ok\r\n\r\nabc", &o), None);
    }
    #[test]
    fn m3_cancel_amend_restores_draft_and_failed_commit_never_prepares_push() {
        let mut panel = fixture();
        panel.write_message = "draft".into();
        panel.toggle_amend();
        assert_eq!(panel.write_message, "Add a third line");
        assert!(panel.commit_problem().is_none());
        panel.toggle_amend();
        assert_eq!(panel.write_message, "draft");
        assert!(!panel.submit_index(true));
        assert!(panel.recent_messages.entries.is_empty());
        assert_eq!(panel.write_message, "draft");
        assert!(panel.remote_review.is_none());
        assert_eq!(panel.session.as_ref().unwrap().commit_count().unwrap(), 3);
        std::fs::remove_dir_all(panel.repo_path).unwrap();
    }

    #[test]
    fn m5_remote_review_selects_tracked_destination_and_rejects_late_changes() {
        let mut panel = fixture();
        let dir = panel.repo_path.clone();
        fixture_git(&dir, &["remote", "add", "origin", "./unused.git"]).unwrap();
        fixture_git(&dir, &["remote", "add", "team", "./other.git"]).unwrap();
        panel.load_branches();
        let head = panel.branches.iter().find(|b| b.current).unwrap();
        let merge = format!("branch.{}.merge", head.name);
        fixture_git(&dir, &["config", &format!("branch.{}.remote", head.name), "team"]).unwrap();
        fixture_git(&dir, &["config", &merge, "refs/heads/release"]).unwrap();
        let mut review = RemoteReview::new(&panel, head.oid.clone(), Transfer::Pull).unwrap();
        assert_eq!(review.targets[review.selected].0, "team");
        assert_eq!(review.source_branch(), "release");
        assert!(review.description().contains("team/release"));
        review.selected = 0;
        assert_eq!(review.source_branch(), head.name);
        review.selected = 1;
        fixture_git(&dir, &["config", &merge, "refs/heads/main"]).unwrap();
        assert_eq!(review.confirm(), label("remote.upstream.changed"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m5_fetch_review_has_no_head_requirement_and_checks_the_url_again() {
        let panel = fixture();
        let dir = panel.repo_path.clone();
        fixture_git(&dir, &["remote", "add", "origin", "./absent.git"]).unwrap();
        let review = RemoteReview::new(&panel, String::new(), Transfer::Fetch).unwrap();
        assert!(review.description().contains("origin"));
        fixture_git(&dir, &["remote", "set-url", "origin", "./changed.git"]).unwrap();
        assert_eq!(review.confirm(), label("push.changed"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m3_pull_review_rejects_a_head_change_before_contacting_the_remote() {
        let mut panel = fixture();
        let dir = panel.repo_path.clone();
        fixture_git(&dir, &["remote", "add", "origin", "./absent.git"]).unwrap();
        panel.load_branches();
        let oid = panel.branches.iter().find(|b| b.current).unwrap().oid.clone();
        let review = RemoteReview::new(&panel, oid, Transfer::Pull).unwrap();
        fixture_git(&dir, &["switch", "-c", "other"]).unwrap();
        assert_eq!(review.confirm(), label("remote.head.changed"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m3_commit_and_push_waits_for_review_and_rechecks_destination() {
        let mut panel = fixture();
        let dir = panel.repo_path.clone();
        let remote = dir.join("origin.git");
        fixture_git(&dir, &["init", "--bare", remote.to_str().unwrap()]).unwrap();
        fixture_git(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
        fixture_git(&dir, &["add", "notes.txt"]).unwrap();
        let settings = dir.join(".git/test-settings.txt");
        panel.recent_messages = RecentMessages::load(&settings, &dir);
        panel.write_message = "fourth line\n\nDetails".into();
        assert!(panel.submit_index(true));
        let saved = RecentMessages::load(&settings, &dir);
        assert_eq!(saved.entries.as_slice(), ["fourth line\n\nDetails"]);
        assert!(panel.write_message.is_empty(), "{:?}", panel.last_write_note);
        let review = panel.remote_review.take().unwrap();
        let destination = RepositorySession::open(&remote).unwrap();
        assert!(destination.branches().unwrap().is_empty());
        fixture_git(&dir, &["remote", "set-url", "origin", "changed.git"]).unwrap();
        assert_eq!(review.confirm(), label("push.changed"));
        assert!(destination.branches().unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
