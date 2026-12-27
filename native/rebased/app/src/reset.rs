use super::*;
use gpui::AnyElement;
use rebased_core::write_ops::{ResetMode, ResetReview};
use ui::message as tr;

enum Step {
    Checking,
    Ready(ResetReview),
    Running,
    Failed(String),
}

pub(super) struct Prompt {
    target: CommitSummary,
    mode: ResetMode,
    discard: bool,
    step: Step,
    _read: gpui::Task<()>,
}

impl Prompt {
    fn can_confirm(&self) -> bool {
        matches!(self.step, Step::Ready(_)) && (self.mode != ResetMode::Hard || self.discard)
    }

    fn select(&mut self, mode: ResetMode) {
        if matches!(self.step, Step::Ready(_)) && self.mode != mode {
            self.mode = mode;
            self.discard = false;
        }
    }
}

impl RootView {
    pub(super) fn can_rewrite_from(&self, oid: &str) -> bool {
        self.git.session.is_some()
            && self.git.selected_commits.len() == 1
            && self.git.selected_commit_oid().as_deref() == Some(oid)
            && !self.git.remote_running
            && self.git.remote_review.is_none()
            && !self.git.recovery.active()
    }

    fn reset_blocker(&self, oid: &str) -> Option<&'static str> {
        if !self.can_rewrite_from(oid) {
            Some(tr("reset.changed"))
        } else if self.project.tabs().filter_map(|t| t.editor.as_ref()).any(|e| e.has_pending_edits()) {
            Some(tr("reset.dirty"))
        } else {
            None
        }
    }

    pub(super) fn begin_reset(&mut self, oid: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.reset_prompt.is_some() || !self.can_rewrite_from(oid) {
            return;
        }
        let Some(target) = self.git.commits.iter().find(|c| c.oid == oid).cloned() else {
            return;
        };
        let mode = self
            .settings
            .preferences
            .reset_modes
            .get(&self.git.settings_root)
            .copied()
            .unwrap_or_default();
        let repo = self.git.repo_path.clone();
        let hash = target.oid.clone();
        let blocked = self.reset_blocker(oid);
        let read = cx.spawn(async move |owner, cx| {
            let result = match blocked {
                Some(note) => Err(note.to_owned()),
                None => cx.background_executor().spawn(async move { ResetReview::read(&repo, &hash) }).await,
            };
            let _ = owner.update(cx, |this, cx| {
                if let Some(p) = &mut this.reset_prompt {
                    p.step = match result {
                        Ok(review) => Step::Ready(review),
                        Err(e) => Step::Failed(e),
                    };
                    cx.notify();
                }
            });
        });
        self.reset_prompt = Some(Prompt {
            target,
            mode,
            discard: false,
            step: Step::Checking,
            _read: read,
        });
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn close_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reset_prompt.as_ref().is_some_and(|p| matches!(p.step, Step::Running)) {
            return;
        }
        self.reset_prompt = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn confirm_reset(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.reset_prompt.as_ref().filter(|p| p.can_confirm()) else {
            return;
        };
        let blocked = self.reset_blocker(&p.target.oid);
        let Some(p) = &mut self.reset_prompt else { return };
        if let Some(note) = blocked {
            p.step = Step::Failed(note.into());
            cx.notify();
            return;
        }
        let mode = p.mode;
        let Step::Ready(review) = std::mem::replace(&mut p.step, Step::Running) else {
            return;
        };
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_executor().spawn(async move { review.confirm(mode) }).await;
            let _ = owner.update(cx, |this, cx| {
                this.refresh_log_action(cx);
                if let Err(error) = result {
                    if let Some(p) = &mut this.reset_prompt {
                        p.step = Step::Failed(error);
                    }
                    cx.notify();
                    return;
                }
                this.reset_prompt = None;
                if this.git.amend.is_some() {
                    this.git.toggle_amend();
                }
                if let Some(root) = this.settings_project() {
                    this.settings.preferences.reset_modes.insert(root, mode);
                    this.settings_note = this.settings.save(&this.settings_path).err();
                }
                this.git.last_write_note = Some(tr("reset.done").into());
                this.update_project_files(cx);
                if matches!(mode, ResetMode::Hard | ResetMode::Keep) {
                    this.reload_clean_editors(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn reset_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.reset_prompt else { return };
        let modes = ResetMode::ALL;
        let pos = modes.iter().position(|&mode| mode == p.mode).unwrap_or_default();
        match event.keystroke.key.as_str() {
            "escape" => self.close_reset(window, cx),
            "enter" => self.confirm_reset(cx),
            "up" | "left" => p.select(modes[(pos + modes.len() - 1) % modes.len()]),
            "down" | "right" => p.select(modes[(pos + 1) % modes.len()]),
            "space" if p.mode == ResetMode::Hard && matches!(p.step, Step::Ready(_)) => p.discard = !p.discard,
            key if event.keystroke.modifiers.alt => {
                if let Some(mode) = modes.into_iter().find(|m| m.name().starts_with(key)) {
                    p.select(mode);
                }
            }
            _ => {}
        }
        cx.notify();
        cx.stop_propagation();
    }

    pub(super) fn reset_dialog(&self, p: &Prompt, cx: &mut Context<Self>) -> AnyElement {
        let palette = ui::palette();
        let mut body = div().id("reset-body").min_h_0().overflow_y_scroll().flex().flex_col().gap_2();
        let target = &p.target;
        let bold = |text: String| div().font_weight(gpui::FontWeight::BOLD).child(text);
        match &p.step {
            Step::Checking => body = body.child(tr("reset.checking")),
            Step::Running => body = body.child(tr("reset.busy")),
            Step::Failed(note) => body = body.child(div().whitespace_normal().text_color(rgb(palette.error)).child(note.clone())),
            Step::Ready(review) => {
                let (staged, unstaged) = review.counts();
                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(bold(review.source()).max_w(px(180.)).truncate())
                            .child("→")
                            .child(bold(target.short_oid.clone()))
                            .child(div().min_w_0().truncate().child(format!(
                                "“{}” {} {}",
                                target.subject,
                                tr("reset.by"),
                                target.author_name
                            ))),
                    )
                    .child(div().whitespace_normal().child(tr("reset.hint")))
                    .child(div().text_color(rgb(palette.muted)).child(format!(
                        "{staged} {} · {unstaged} {}",
                        tr("reset.staged"),
                        tr("reset.unstaged")
                    )));
                for mode in ResetMode::ALL {
                    let (label, hint) = match mode {
                        ResetMode::Soft => ("reset.soft", "reset.softHint"),
                        ResetMode::Mixed => ("reset.mixed", "reset.mixedHint"),
                        ResetMode::Hard => ("reset.hard", "reset.hardHint"),
                        ResetMode::Keep => ("reset.keep", "reset.keepHint"),
                    };
                    body = body.child(
                        div()
                            .id(label)
                            .flex_none()
                            .cursor_pointer()
                            .py_1()
                            .rounded(px(4.))
                            .hover(|el| el.bg(rgb(ui::hover())))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(ui::radio(p.mode == mode))
                                    .child(tr(label)),
                            )
                            .child(div().ml(px(24.)).text_color(rgb(palette.muted)).whitespace_normal().child(tr(hint)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = &mut this.reset_prompt {
                                    p.select(mode);
                                    cx.notify();
                                }
                            })),
                    );
                }
                if p.mode == ResetMode::Hard {
                    body = body.child(
                        div()
                            .id("reset-discard")
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .child(ui::checkbox(p.discard))
                            .text_color(rgb(palette.error))
                            .child(tr("reset.discard"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(p) = &mut this.reset_prompt {
                                    p.discard = !p.discard;
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
        }
        let form = div()
            .w(px(560.))
            .max_w(gpui::relative(0.95))
            .max_h(gpui::relative(0.92))
            .flex()
            .flex_col()
            .p_4()
            .gap_3()
            .bg(rgb(palette.bg))
            .rounded(px(8.))
            .shadow_xl()
            .border_1()
            .border_color(rgb(palette.outline))
            .child(bold(tr("reset.title").into()))
            .child(body)
            .when(!matches!(p.step, Step::Running), |el| {
                el.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .when(p.can_confirm(), |row| {
                            row.child(
                                ui::button("confirm-reset", tr("reset.action"), true)
                                    .on_click(cx.listener(|this, _, _, cx| this.confirm_reset(cx))),
                            )
                        })
                        .when(!p.can_confirm() && !matches!(p.step, Step::Failed(_)), |row| {
                            row.child(ui::disabled_button(tr("reset.action")))
                        })
                        .child(
                            ui::button("cancel-reset", tr("cancel"), false)
                                .on_click(cx.listener(|this, _, window, cx| this.close_reset(window, cx))),
                        ),
                )
            });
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
}
