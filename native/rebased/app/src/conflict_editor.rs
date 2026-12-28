use super::*;
use gpui::component::input::{Editor, EditorState, GutterStyle, InputEvent, TextDecoration, TextDecorationCollection};
use gpui::{Entity, Subscription};
use rebased_core::write_ops::ConflictFile;
use ui::message as tr;

pub(super) struct ConflictEditor {
    file: ConflictFile,
    rebasing: bool,
    left: Entity<EditorState>,
    result: Entity<EditorState>,
    right: Entity<EditorState>,
    current: usize,
    count: usize,
    highlighted: Option<(u32, bool)>,
    marks: [TextDecorationCollection; 3],
    _changes: Subscription,
}

impl ConflictEditor {
    fn highlight(&mut self, reveal: bool, window: &mut Window, cx: &mut App) {
        let style = (ui::diff().conflict, ui::show_numbers());
        if !reveal && self.highlighted == Some(style) {
            return;
        }
        self.highlighted = Some(style);
        let result = self.result.read(cx).value();
        let mut ranges = None;
        self.count = 0;
        for block in ConflictFile::conflicts(&result) {
            if self.count <= self.current {
                ranges = Some(block);
            }
            self.count += 1;
        }
        self.current = self.current.min(self.count.saturating_sub(1));
        for (index, state) in [&self.left, &self.result, &self.right].into_iter().enumerate() {
            let decorations = state.update(cx, |editor, cx| {
                editor.set_line_number(style.1, window, cx);
                let range = ranges.as_ref().and_then(|ranges| {
                    if index == 1 {
                        return Some(ranges[index].clone());
                    }
                    let part = result[ranges[index].clone()].trim_end_matches(['\r', '\n']);
                    if part.is_empty() {
                        return None;
                    }
                    let side = editor.value();
                    let mut matches = side.match_indices(part).filter(|(offset, _)| {
                        let end = offset + part.len();
                        (*offset == 0 || side.as_bytes()[offset - 1] == b'\n')
                            && (end == side.len() || matches!(side.as_bytes()[end], b'\n' | b'\r'))
                    });
                    let (start, _) = matches.next()?;
                    matches.next().is_none().then_some(start..start + part.len())
                });
                if reveal {
                    if let Some(range) = &range {
                        editor.set_selected_range(range.start..range.start, cx);
                        let pitch = ui::editor_height();
                        let context = (f32::from(window.viewport_size().height) / (4. * pitch)) as u32;
                        let top = editor.cursor_position().line.saturating_sub(context);
                        editor.set_scroll_y_f64(-f64::from(top) * f64::from(pitch), cx);
                    }
                }
                let decoration = gpui::HighlightStyle {
                    background_color: Some(rgb(style.0).into()),
                    ..Default::default()
                };
                range.map(|range| TextDecoration::new(range, decoration)).into_iter().collect()
            });
            self.marks[index].set(decorations, cx);
        }
    }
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
        if self.surface != Surface::Merge {
            return;
        }
        if let Some(editor) = &mut self.conflict_editor {
            editor.highlight(false, window, cx);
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
        let mut field = |value: &str| cx.new(|cx| EditorState::new(window, cx).soft_wrap(false).default_value(value.to_owned()));
        let rebasing = self.git.recovery.rebasing();
        let left = field(&file.sides()[usize::from(rebasing)]);
        let right = field(&file.sides()[usize::from(!rebasing)]);
        let result = if rebasing {
            field(&file.rebase_preview())
        } else {
            field(file.original())
        };
        let changes = cx.subscribe(&result, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(editor) = &mut this.conflict_editor {
                    editor.highlighted = None;
                }
                cx.notify();
            }
        });
        let marks =
            [&left, &result, &right].map(|state| state.update(cx, |editor, cx| editor.create_decorations_collection(Vec::new(), cx)));
        let mut editor = ConflictEditor {
            marks,
            file,
            rebasing,
            left,
            result,
            right,
            current: 0,
            count: 0,
            highlighted: None,
            _changes: changes,
        };
        editor.highlight(true, window, cx);
        self.conflict_editor = Some(editor);
    }

    pub(super) fn cancel_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.conflict_editor = None;
        self.git.merge_path = None;
        self.set_surface(self.merge_return, cx);
        window.focus(&self.focus_handle, cx);
    }

    fn move_conflict(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.conflict_editor else { return };
        if editor.count < 2 {
            return;
        }
        editor.current = if forward {
            (editor.current + 1) % editor.count
        } else {
            editor.current.checked_sub(1).unwrap_or(editor.count - 1)
        };
        editor.highlight(true, window, cx);
        cx.notify();
    }

    fn resolve_current(&mut self, right: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.conflict_editor else { return };
        let value = match right {
            Some(side) => ConflictFile::choose(&editor.result.read(cx).value(), editor.current, side),
            None if editor.rebasing => Some(editor.file.rebase_preview()),
            None => Some(editor.file.original().to_owned()),
        };
        if let Some(value) = value {
            if right.is_none() {
                editor.current = 0;
            }
            editor.result.update(cx, |state, cx| state.set_value(value, window, cx));
            editor.highlight(true, window, cx);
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
            .bg(rgb(ui::panel()))
            .text_size(px(ui::body()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(38.))
                    .flex_none()
                    .px_3()
                    .gap_3()
                    .border_b_1()
                    .border_color(rgb(ui::border()))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("merge.title")))
                    .when_some(self.conflict_editor.as_ref(), |v, editor| {
                        v.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(ui::muted()))
                                .child(editor.file.path().to_owned()),
                        )
                        .when(editor.count > 1, |bar| {
                            bar.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        ui::action("merge.previous", "icons/chevronUp.svg", tr("merge.previous"), false)
                                            .on_click(cx.listener(|this, _, window, cx| this.move_conflict(false, window, cx))),
                                    )
                                    .child(
                                        div()
                                            .text_color(rgb(ui::muted()))
                                            .child(format!("{} / {}", editor.current + 1, editor.count)),
                                    )
                                    .child(
                                        ui::action("merge.next", "icons/chevronDown.svg", tr("merge.next"), false)
                                            .on_click(cx.listener(|this, _, window, cx| this.move_conflict(true, window, cx))),
                                    ),
                            )
                        })
                    }),
            );
        let Some(editor) = &self.conflict_editor else {
            return panel
                .child(self.git.merge_result_note.clone().unwrap_or_else(|| tr("merge.empty").into()))
                .child(cancel);
        };
        let unresolved = ConflictFile::has_markers(&editor.result.read(cx).value());
        let colors = ui::diff();
        let mut columns = div().flex().flex_1().min_h_0().gap_px().bg(rgb(ui::border()));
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
                    .bg(rgb(colors.bg))
                    .child(
                        div()
                            .h(px(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px_3()
                            .bg(rgb(ui::panel()))
                            .border_b_1()
                            .border_color(rgb(ui::border()))
                            .text_color(rgb(if readonly { ui::muted() } else { ui::accent() }))
                            .child(tr(title)),
                    )
                    .child(
                        div().flex_1().min_h_0().child(
                            ui::editor_text(Editor::new(state))
                                .appearance(false)
                                .bordered(false)
                                .gutter_style(
                                    GutterStyle::default()
                                        .with_gap(px(12.))
                                        .with_line_number_color(rgb(colors.numbers).into())
                                        .with_active_line_number_color(rgb(colors.active_number).into())
                                        .with_line_number_font_family(ui::editor_font())
                                        .with_line_number_font_size(px(ui::editor_size())),
                                )
                                .aria_label(tr(title))
                                .readonly(readonly)
                                .bg(rgb(colors.bg))
                                .text_color(rgb(colors.fg))
                                .h(gpui::relative(1.)),
                        ),
                    ),
            );
        }
        let mut actions = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(48.))
            .flex_none()
            .border_t_1()
            .border_color(rgb(ui::border()));
        for (key, side) in [("merge.left", Some(false)), ("merge.right", Some(true)), ("merge.restore", None)] {
            if !unresolved && side.is_some() {
                continue;
            }
            actions = actions.child(
                ui::button(key, tr(key), false).on_click(cx.listener(move |this, _, window, cx| this.resolve_current(side, window, cx))),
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
            .child(columns)
            .child(
                div()
                    .px_3()
                    .h(px(26.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .border_t_1()
                    .border_color(rgb(ui::border()))
                    .text_color(rgb(ui::muted()))
                    .child(status),
            )
            .child(actions)
    }
}
