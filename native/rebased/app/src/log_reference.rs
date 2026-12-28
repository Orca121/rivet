use super::*;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{AnyElement, Entity, Subscription};
use rebased_core::write_ops::{CreateRef, RefReview};
use rebased_core::{LogReference, ReferenceKind};
use ui::message as tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Branch,
    Tag,
}

impl Kind {
    pub fn menu(self) -> &'static str {
        tr(match self {
            Self::Branch => "branch.new",
            Self::Tag => "log.tag.new",
        })
    }
}

fn suggestion(refs: &[LogReference], oid: &str) -> String {
    let mut names = refs.iter().filter(|r| r.oid == oid).filter_map(|r| match r.kind {
        ReferenceKind::Tag => None,
        ReferenceKind::Local => Some(r.name.as_str()),
        ReferenceKind::Remote => r.name.split_once('/').map(|(_, name)| name),
    });
    let Some(first) = names.next() else { return String::new() };
    if names.all(|name| name == first) {
        first.into()
    } else {
        String::new()
    }
}

pub(super) struct Prompt {
    repo: PathBuf,
    oid: String,
    kind: Kind,
    field: Entity<InputState>,
    focus: bool,
    checkout: bool,
    bare: bool,
    review: Option<RefReview>,
    error: Option<String>,
    running: bool,
    _read: gpui::Task<()>,
    _input: Subscription,
}

impl GitPanel {
    fn reference_matches(&self, repo: &Path, oid: &str) -> bool {
        self.selected_commits.len() == 1
            && self.selected.and_then(|i| self.log_session(i)).is_some_and(|s| s.path() == repo)
            && self.detail.as_ref().is_some_and(|d| d.summary.oid == oid)
            && !self.remote_running
            && self.remote_review.is_none()
            && !self.recovery.active()
            && self.multi.as_ref().is_none_or(|h| !h.busy() && !h.seeking())
    }

    fn reference_list(&self) -> &[LogReference] {
        self.selected_root().map_or(self.log_refs.as_slice(), |r| r.refs.as_slice())
    }
}

impl RootView {
    pub(super) fn can_create_ref(&self, repo: &Path, oid: &str) -> bool {
        self.reference_prompt.is_none() && self.git.reference_matches(repo, oid)
    }

    pub(super) fn begin_reference(&mut self, kind: Kind, repo: &Path, oid: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_create_ref(repo, oid) {
            return;
        }
        let Some(session) = self.git.selected.and_then(|i| self.git.log_session(i)) else {
            return;
        };
        let bare = session.facts().bare;
        let initial = if kind == Kind::Branch {
            suggestion(self.git.reference_list(), oid)
        } else {
            String::new()
        };
        let field = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        let input = cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.confirm_reference(window, cx),
            InputEvent::Change => {
                if let Some(p) = &mut this.reference_prompt {
                    if p.review.is_some() {
                        p.error = None;
                    }
                }
                cx.notify();
            }
            _ => {}
        });
        let hash = oid.to_owned();
        let read = cx.spawn(async move |owner, cx| {
            let review = cx
                .background_executor()
                .spawn(async move { RefReview::read(session.path(), &hash) })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if let Some(p) = &mut this.reference_prompt {
                    match review {
                        Ok(review) => p.review = Some(review),
                        Err(error) => p.error = Some(error),
                    }
                    cx.notify();
                }
            });
        });
        self.reference_prompt = Some(Prompt {
            repo: repo.into(),
            oid: oid.into(),
            kind,
            field,
            focus: true,
            bare,
            checkout: kind == Kind::Branch && !bare,
            running: false,
            error: None,
            review: None,
            _read: read,
            _input: input,
        });
        cx.notify();
    }

    pub(super) fn sync_reference_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.reference_prompt {
            if std::mem::take(&mut p.focus) {
                p.field.update(cx, |field, cx| {
                    field.focus(window, cx);
                    field.select_all(window, cx);
                });
            }
        }
    }

    pub(super) fn reference_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.close_reference(window, cx);
            cx.stop_propagation();
        } else if event.keystroke.modifiers.alt && event.keystroke.key == "c" {
            self.toggle_reference_checkout(cx);
            cx.stop_propagation();
        }
    }

    fn toggle_reference_checkout(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.reference_prompt {
            if p.kind == Kind::Branch && !p.bare && !p.running {
                p.checkout = !p.checkout;
                if p.review.is_some() {
                    p.error = None;
                }
                cx.notify();
            }
        }
    }

    fn close_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reference_prompt.as_ref().is_some_and(|p| p.running) {
            return;
        }
        self.reference_prompt = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn reference_error(&self, p: &Prompt, name: &str) -> Option<&'static str> {
        if !self.git.reference_matches(&p.repo, &p.oid) {
            return Some(tr("log.ref.changed"));
        }
        if p.checkout
            && p.repo == self.git.repo_path
            && self.project.tabs().filter_map(|t| t.editor.as_ref()).any(|e| e.has_pending_edits())
        {
            return Some(tr("log.ref.dirty"));
        }
        let kind = if p.kind == Kind::Branch {
            ReferenceKind::Local
        } else {
            ReferenceKind::Tag
        };
        self.git
            .reference_list()
            .iter()
            .any(|r| r.kind == kind && r.name == name)
            .then(|| tr("log.ref.exists"))
    }

    fn confirm_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.reference_prompt.as_ref().filter(|p| !p.running) else {
            return;
        };
        let Some(review) = p.review.clone() else { return };
        let name = p.field.read(cx).value().trim().to_owned();
        if name.is_empty() || self.reference_error(p, &name).is_some() {
            return;
        }
        let checkout = p.checkout;
        let action = if p.kind == Kind::Tag {
            CreateRef::Tag
        } else {
            CreateRef::Branch { checkout }
        };
        let repo = p.repo.clone();
        let p = self.reference_prompt.as_mut().unwrap();
        p.running = true;
        p.error = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
        cx.spawn_in(window, async move |owner, cx| {
            let label = name.clone();
            let result = cx.background_executor().spawn(async move { review.confirm(action, &name) }).await;
            let _ = owner.update_in(cx, |this, window, cx| {
                let Some(p) = &mut this.reference_prompt else { return };
                p.running = false;
                if let Err(error) = result {
                    p.error = Some(error);
                    p.focus = true;
                    cx.notify();
                    return;
                }
                this.close_reference(window, cx);
                if repo == this.git.repo_path {
                    if checkout && this.git.amend.is_some() {
                        this.git.toggle_amend();
                    }
                    if action == CreateRef::Tag {
                        this.git.load_tags();
                    }
                    if checkout {
                        this.update_project_files(cx);
                        this.reload_clean_editors(cx);
                    }
                }
                this.refresh_log_action(cx);
                this.git.last_write_note = Some(
                    tr("log.ref.done")
                        .replace("{name}", &label)
                        .replace("{root}", &repo.display().to_string()),
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn reference_dialog(&self, p: &Prompt, cx: &mut Context<Self>) -> AnyElement {
        let palette = ui::palette();
        let branch = p.kind == Kind::Branch;
        let label = tr(if branch { "log.ref.branch.name" } else { "log.ref.tag.name" });
        let submit = tr(if branch { "log.ref.create" } else { "log.ref.ok" });
        let title = tr(if branch { "log.ref.branch" } else { "log.ref.tag" }).replace("{hash}", &p.oid[..8.min(p.oid.len())]);
        let value = p.field.read(cx).value().to_string();
        let error = p.error.as_deref().or_else(|| self.reference_error(p, value.trim()));
        let ready = !p.running && !value.trim().is_empty() && p.review.is_some() && error.is_none();
        let path = p.repo.display().to_string();
        let name = self
            .git
            .selected_root_name()
            .map(str::to_owned)
            .unwrap_or_else(|| p.repo.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let mut form = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .w(px(490.))
            .max_w(gpui::relative(0.95))
            .bg(rgb(palette.bg))
            .rounded(px(8.))
            .shadow_xl()
            .border_1()
            .border_color(rgb(palette.outline))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().font_weight(gpui::FontWeight::BOLD).child(title))
                    .when(!p.running, |el| {
                        el.child(
                            ui::action("dismiss-ref", "icons/close.svg", tr("cancel"), false)
                                .on_click(cx.listener(|this, _, window, cx| this.close_reference(window, cx))),
                        )
                    }),
            )
            .child(
                div()
                    .id("ref-root")
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(tr("log.ref.root"))
                    .when(self.git.multi.is_some(), |el| {
                        el.child(
                            div()
                                .w(px(5.))
                                .h(px(16.))
                                .rounded(px(2.))
                                .bg(rgb(multi::root_color(&self.settings.recent, &p.repo))),
                        )
                    })
                    .child(div().max_w(gpui::relative(0.45)).truncate().child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(palette.muted))
                            .child(path.clone()),
                    )
                    .tooltip(move |window, cx| ui::row_tooltip(path.clone(), window, cx)),
            )
            .child(
                div().flex().items_center().gap_2().child(label).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(ui::field(Input::new(&p.field).aria_label(label), ui::metrics::FIELD)),
                ),
            );
        if branch && !p.bare {
            form = form.child(
                div()
                    .id("ref-checkout")
                    .flex()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .child(ui::checkbox(p.checkout))
                    .child(tr("log.ref.checkout"))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_reference_checkout(cx))),
            );
        }
        if let Some(msg) = error {
            form = form.child(
                div()
                    .id("ref-error")
                    .max_h(px(96.))
                    .overflow_y_scroll()
                    .text_color(rgb(palette.error))
                    .child(msg.to_owned()),
            );
        }
        let buttons = div()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .when(p.running || (p.review.is_none() && error.is_none()), |row| {
                row.child(div().flex_1().text_color(rgb(palette.muted)).child(tr(if p.running {
                    "log.ref.running"
                } else {
                    "log.ref.checking"
                })))
            })
            .when(ready, |row| {
                row.child(
                    ui::button("create-ref", submit, true).on_click(cx.listener(|this, _, window, cx| this.confirm_reference(window, cx))),
                )
            })
            .when(!ready, |row| row.child(ui::disabled_button(submit)))
            .when(!p.running, |row| {
                row.child(
                    ui::button("cancel-ref", tr("cancel"), false)
                        .on_click(cx.listener(|this, _, window, cx| this.close_reference(window, cx))),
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
            .child(form.child(buttons))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_log_branch_name_requires_a_single_suggestion() {
        let reference = |kind, name: &str| LogReference {
            kind,
            name: name.into(),
            refname: name.into(),
            oid: "target".into(),
        };
        let mut refs = vec![
            reference(ReferenceKind::Tag, "v1"),
            reference(ReferenceKind::Remote, "origin/feature/ui"),
        ];
        assert_eq!(suggestion(&refs, "target"), "feature/ui");
        refs.push(reference(ReferenceKind::Local, "feature/ui"));
        assert_eq!(suggestion(&refs, "target"), "feature/ui");
        refs.push(reference(ReferenceKind::Local, "main"));
        assert_eq!(suggestion(&refs, "target"), "");
        assert_eq!(suggestion(&refs, "missing"), "");
    }
}
