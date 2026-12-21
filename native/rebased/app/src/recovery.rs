//! Continue and abort controls belong to the active work tree.
use super::*;
use rebased_core::write_ops::{AbortReview, OperationKind, PendingOperation};
use ui::message as tr;

#[derive(Default)]
pub(super) struct Recovery {
    pending: Option<PendingOperation>,
    abort: Option<AbortReview>,
    issue: Option<String>,
    busy: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Continue,
    ReviewAbort,
    Abort,
}

impl Recovery {
    pub(super) fn active(&self) -> bool {
        self.pending.is_some() || self.busy
    }

    pub(super) fn rebasing(&self) -> bool {
        self.pending.as_ref().is_some_and(|op| op.kind == OperationKind::Rebase)
    }

    pub(super) fn busy(&self) -> bool {
        self.busy || self.abort.is_some()
    }

    pub(super) fn can_continue(&self) -> bool {
        self.pending.is_some() && !self.busy()
    }

    pub(super) fn title(&self) -> String {
        let Some(operation) = &self.pending else {
            return tr("operation.busy").to_owned();
        };
        let mut title = tr(match operation.kind {
            OperationKind::Merge => "operation.merge",
            OperationKind::Rebase => "operation.rebase",
            OperationKind::CherryPick => "operation.pick",
            OperationKind::Revert => "operation.revert",
        })
        .to_owned();
        if let Some(branch) = &operation.branch {
            title.push_str(" · ");
            title.push_str(branch);
        }
        if let Some((at, total)) = operation.progress {
            title.push_str(&format!(" · {at}/{total}"));
        }
        title
    }
}

impl GitPanel {
    pub(super) fn sync_operation(&mut self, result: Result<Option<PendingOperation>, String>) -> bool {
        let state = match result {
            Ok(state) => state,
            Err(error) => {
                self.error = Some(format!("{} · {error}", tr("operation.readFailed")));
                self.recovery.abort = None;
                return true;
            }
        };
        if state == self.recovery.pending {
            return false;
        }
        if state.is_some() {
            self.remote_review = None;
            if self.amend.is_some() {
                self.toggle_amend();
            }
        }
        self.recovery.pending = state;
        self.recovery.abort = None;
        self.recovery.issue = None;
        true
    }

    pub(super) fn first_conflict(&self) -> Option<String> {
        self.status_selected
            .and_then(|i| self.status.get(i))
            .filter(|entry| entry.is_unmerged())
            .or_else(|| self.status.iter().find(|entry| entry.is_unmerged()))
            .map(|entry| entry.path.clone())
    }
}

impl RootView {
    pub(super) fn show_recovery(&mut self, cx: &mut Context<Self>) {
        if self.git.recovery.active() {
            self.set_surface(Surface::Status, cx);
            self.focus_commit = false;
            cx.notify();
        }
    }

    pub(super) fn recover(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.git.recovery.busy || self.git.remote_running || self.git.remote_review.is_some() {
            return;
        }
        let Some(pending) = self.git.recovery.pending.clone() else { return };
        if !matches!(action, Action::Abort) && self.git.recovery.abort.is_some() {
            self.show_recovery(cx);
            return;
        }
        self.show_recovery(cx);
        if matches!(action, Action::Continue) {
            if let Some(path) = self.git.first_conflict() {
                self.open_conflict_path(path, cx);
                return;
            }
        }
        let review = self.git.recovery.abort.take();
        if matches!(action, Action::Abort) && review.is_none() {
            return;
        }
        if matches!(action, Action::Abort) {
            self.git.snapshot_local("pre-abort");
        }
        self.git.recovery.busy = true;
        self.git.recovery.issue = None;
        let path = self.git.repo_path.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match action {
                        Action::Continue => pending.resume().map(|_| None),
                        Action::ReviewAbort => pending.review_abort().map(Some),
                        Action::Abort => review.expect("abort requires review").confirm().map(|_| None),
                    }
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if this.git.repo_path != path || !this.git.recovery.busy {
                    return;
                }
                this.git.recovery.busy = false;
                if let Ok(Some(review)) = result {
                    this.git.recovery.abort = Some(review);
                    cx.notify();
                    return;
                }
                this.refresh_log_action(cx);
                this.update_project_files(cx);
                let status = match result {
                    Err(_) if this.git.first_conflict().is_some() && matches!(action, Action::Continue) => tr("operation.conflicts"),
                    Err(error) => {
                        let note = match action {
                            Action::Abort => tr("operation.abortFailed"),
                            Action::ReviewAbort => tr("operation.reviewFailed"),
                            Action::Continue => tr("operation.continueFailed"),
                        };
                        this.git.recovery.issue = Some(note.into());
                        this.git.last_write_note = Some(format!("{note} {error}"));
                        cx.notify();
                        return;
                    }
                    Ok(_) if matches!(action, Action::Abort) => tr("operation.aborted"),
                    Ok(_) if this.git.recovery.active() => tr("operation.paused"),
                    Ok(_) => tr("operation.done"),
                };
                this.git.last_write_note = Some(status.into());
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn recovery_controls(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = ui::palette();
        let recovery = &self.git.recovery;
        let mut bar = div()
            .flex_none()
            .flex()
            .flex_col()
            .min_w_0()
            .border_t_1()
            .border_color(rgb(p.outline))
            .px(px(13.))
            .py(px(10.))
            .gap(px(7.))
            .text_size(px(ui::body()))
            .child(div().truncate().font_weight(gpui::FontWeight::SEMIBOLD).child(recovery.title()));
        if recovery.busy || self.git.remote_running {
            return bar.child(ui::disabled_button(tr("operation.busy")));
        }
        let mut buttons = div().flex().gap(px(7.)).items_center();
        if recovery.abort.is_some() {
            bar = bar.child(
                div()
                    .whitespace_normal()
                    .text_color(rgb(ui::error()))
                    .child(tr("operation.abortWarning")),
            );
            buttons = buttons
                .child(
                    ui::button("confirm-abort", tr("operation.abort"), false)
                        .text_color(rgb(ui::error()))
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.recover(Action::Abort, cx)
                        })),
                )
                .child(
                    ui::button("cancel-abort", tr("merge.cancel"), true).on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.git.recovery.abort = None;
                        cx.notify();
                    })),
                );
        } else {
            let conflict = self.git.first_conflict().is_some();
            let note = if conflict {
                tr("operation.conflicts")
            } else {
                tr("operation.ready")
            };
            bar = bar.child(
                div()
                    .whitespace_normal()
                    .text_color(rgb(if recovery.issue.is_some() { p.error } else { p.muted }))
                    .child(recovery.issue.clone().unwrap_or_else(|| note.to_string())),
            );
            buttons = buttons
                .child(
                    ui::button(
                        "operation-next",
                        tr(if conflict { "operation.resolve" } else { "operation.continue" }),
                        true,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.recover(Action::Continue, cx)
                    })),
                )
                .child(
                    ui::button("review-abort", tr("operation.reviewAbort"), false).on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.recover(Action::ReviewAbort, cx)
                    })),
                );
        }
        bar.child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_recovery_replaces_amend_with_the_paused_operation_and_preserves_the_draft() {
        let repo = create_fixture().unwrap();
        fixture_git(&repo, &["config", "user.name", "Fixture"]).unwrap();
        fixture_git(&repo, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        fixture_git(&repo, &["config", "rerere.enabled", "false"]).unwrap();
        fixture_git(&repo, &["switch", "-c", "base"]).unwrap();
        fixture_commit(&repo, "Local notes").unwrap();
        fixture_git(&repo, &["switch", "-c", "topic", "HEAD^"]).unwrap();
        std::fs::write(repo.join("notes.txt"), "topic\n").unwrap();
        fixture_commit(&repo, "Topic notes").unwrap();
        let mut panel = GitPanel::empty();
        panel.session = Some(RepositorySession::open(&repo).unwrap());
        panel.repo_path = repo.clone();
        panel.write_message = "Unfinished draft".into();
        panel.toggle_amend();
        assert!(panel.amend.is_some());
        assert!(fixture_git(&repo, &["rebase", "base"]).is_err());
        panel.refresh_status();
        assert_eq!(panel.write_message, "Unfinished draft");
        assert!(panel.amend.is_none());
        assert!(panel.recovery.rebasing());
        assert!(panel.recovery.title().contains("topic · 1/1"));
        assert_eq!(panel.first_conflict().as_deref(), Some("notes.txt"));
        std::fs::write(repo.join("notes.txt"), "resolved\n").unwrap();
        fixture_git(&repo, &["add", "notes.txt"]).unwrap();
        panel.refresh_status();
        assert!(panel.first_conflict().is_none());
        panel.submit_index(false);
        assert_eq!(panel.write_message, "Unfinished draft");
        assert!(panel.recovery.can_continue());
        let operation = panel.recovery.pending.clone().unwrap();
        panel.recovery.abort = Some(operation.review_abort().unwrap());
        assert!(!panel.recovery.can_continue());
        operation.resume().unwrap();
        panel.refresh_status();
        assert!(!panel.recovery.active());
        assert!(panel.recovery.abort.is_none());
        assert_eq!(panel.write_message, "Unfinished draft");
        std::fs::remove_dir_all(&repo).unwrap();
    }
}
