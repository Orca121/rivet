use super::*;
use gpui::component::input::{InputEvent, Textarea, TextareaState};
use gpui::{Entity, Subscription};
use rebased_core::write_ops::ConflictFile;
use ui::message as tr;

pub(super) struct ConflictEditor {
    file: ConflictFile,
    rebasing: bool,
    left: Entity<TextareaState>,
    result: Entity<TextareaState>,
    right: Entity<TextareaState>,
    _changes: Subscription,
}

impl RootView {
    pub(super) fn open_conflict_path(&mut self, path: String, cx: &mut Context<Self>) {
        self.set_surface(Surface::Merge, cx);
        if self.git.conflicted.contains(&path) {
            self.git.merge_path = Some(path);
        } else {
            self.git.merge_path = None;
            self.git.refresh();
        }
    }

    pub(super) fn sync_conflict_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.surface != Surface::Merge || self.conflict_editor.is_some() {
            return;
        }
        let Some(path) = self.git.merge_path.take() else { return };
        window.focus(&self.focus_handle, cx);
        let file = match ConflictFile::open(&self.git.repo_path, &path) {
            Ok(file) => file,
            Err(error) => {
                self.git.merge_result_note = Some(format!("{path}  {error}"));
                return;
            }
        };
        let mut field = |value: &str| cx.new(|cx| TextareaState::new(window, cx).default_value(value.to_owned()));
        let rebasing = self.git.recovery.rebasing();
        let left = field(&file.sides()[usize::from(rebasing)]);
        let right = field(&file.sides()[usize::from(!rebasing)]);
        let result = if rebasing {
            field(&file.rebase_preview())
        } else {
            field(file.original())
        };
        let changes = cx.subscribe(&result, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.conflict_editor = Some(ConflictEditor {
            file,
            rebasing,
            left,
            result,
            right,
            _changes: changes,
        });
    }

    pub(super) fn cancel_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conflict_editor = None;
        self.git.merge_path = None;
        self.set_surface(self.merge_return, cx);
        window.focus(&self.focus_handle, cx);
    }

    fn resolve_next(&mut self, right: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.conflict_editor else { return };
        let value = match right {
            Some(side) => ConflictFile::choose_next(&editor.result.read(cx).value(), side),
            None if editor.rebasing => Some(editor.file.rebase_preview()),
            None => Some(editor.file.original().to_owned()),
        };
        if let Some(value) = value {
            editor.result.update(cx, |state, cx| state.set_value(value, window, cx));
            window.focus(&self.focus_handle, cx);
            self.git.merge_result_note = None;
        } else {
            self.git.merge_result_note = Some(tr("merge.invalid").into());
        }
        cx.notify();
    }

    fn apply_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.conflict_editor else { return };
        let result = editor.result.read(cx).value();
        if ConflictFile::has_markers(&result) {
            return;
        }
        self.git.snapshot_local("pre-resolution");
        match editor.file.apply(&result) {
            Ok(()) => {
                self.git.merge_result_note = Some(format!("{}  {}", tr("merge.staged"), editor.file.path()));
                self.git.last_write_note.clone_from(&self.git.merge_result_note);
                self.git.refresh();
                self.update_project_files(cx);
                self.cancel_conflict(window, cx);
            }
            Err(error) => {
                self.git.merge_result_note = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn conflict_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let cancel = ui::button("cancel-resolution", tr("merge.cancel"), false)
            .on_click(cx.listener(|this, _, window, cx| this.cancel_conflict(window, cx)));
        let panel = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .p_2()
            .gap_2()
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("merge.title")));
        let Some(editor) = &self.conflict_editor else {
            return panel
                .child(self.git.merge_result_note.clone().unwrap_or_else(|| tr("merge.empty").into()))
                .child(cancel);
        };
        let unresolved = ConflictFile::has_markers(&editor.result.read(cx).value());
        let colors = ui::diff();
        let mut columns = div().flex().flex_1().min_h_0().gap_1();
        let (left, right) = if editor.rebasing {
            ("operation.replayed", "operation.onto")
        } else {
            ("merge.local", "merge.incoming")
        };
        for (title, state, readonly) in [
            (left, &editor.left, true),
            ("merge.result", &editor.result, false),
            (right, &editor.right, true),
        ] {
            columns = columns.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap_1()
                    .child(
                        div()
                            .px_2()
                            .text_color(rgb(if readonly { ui::muted() } else { ui::accent() }))
                            .child(tr(title)),
                    )
                    .child(
                        div().flex_1().min_h_0().child(
                            ui::editor_text(Textarea::new(state))
                                .aria_label(tr(title))
                                .readonly(readonly)
                                .bg(rgb(colors.bg))
                                .text_color(rgb(colors.fg))
                                .h(gpui::relative(1.)),
                        ),
                    ),
            );
        }
        let mut actions = div().flex().items_center().gap_2();
        for (key, side) in [("merge.left", Some(false)), ("merge.right", Some(true)), ("merge.restore", None)] {
            if !unresolved && side.is_some() {
                continue;
            }
            actions = actions.child(
                ui::button(key, tr(key), false).on_click(cx.listener(move |this, _, window, cx| this.resolve_next(side, window, cx))),
            );
        }
        actions = actions.child(div().flex_1()).child(cancel);
        if unresolved {
            actions = actions.child(ui::disabled_button(tr("merge.apply")));
        } else {
            actions = actions.child(
                ui::button("apply-resolution", tr("merge.apply"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.apply_conflict(window, cx))),
            );
        }
        let status = self
            .git
            .merge_result_note
            .clone()
            .unwrap_or_else(|| tr(if unresolved { "merge.conflict" } else { "merge.ready" }).into());
        panel
            .child(div().truncate().child(editor.file.path().to_owned()))
            .child(columns)
            .child(
                div()
                    .text_color(rgb(ui::muted()))
                    .when(unresolved, |v| v.px_2().bg(rgb(ui::diff().conflict)).text_color(rgb(ui::diff().fg)))
                    .child(status),
            )
            .child(actions)
    }
}
