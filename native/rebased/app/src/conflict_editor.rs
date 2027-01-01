mod gutter;
mod leave;
use super::*;
use gpui::component::input::{Editor, EditorState, GutterStyle, InputEvent, TextDecoration, TextDecorationCollection};
use gpui::{Entity, Subscription};
pub(super) use leave::Leave;
use rebased_core::write_ops::ConflictFile;
use std::ops::Range;
use ui::message as tr;

fn block_at(blocks: &[Range<usize>], cursor: usize) -> Option<usize> {
    let index = blocks.partition_point(|block| block.end <= cursor);
    blocks.get(index)?.contains(&cursor).then_some(index)
}

fn side_range(side: &str, part: &str) -> Option<Range<usize>> {
    let part = part.trim_end_matches(['\r', '\n']);
    if part.is_empty() {
        return None;
    }
    let mut matches = side.match_indices(part).filter(|(offset, _)| {
        let end = offset + part.len();
        (*offset == 0 || side.as_bytes()[offset - 1] == b'\n') && (end == side.len() || matches!(side.as_bytes()[end], b'\n' | b'\r'))
    });
    let (start, _) = matches.next()?;
    matches.next().is_none().then_some(start..start + part.len())
}

pub(super) struct ConflictEditor {
    file: ConflictFile,
    rebasing: bool,
    left: Entity<EditorState>,
    result: Entity<EditorState>,
    initial: gpui::SharedString,
    gutter: gutter::Gutter,
    right: Entity<EditorState>,
    current: usize,
    blocks: Vec<Range<usize>>,
    active: [Option<Range<usize>>; 3],
    confirmation: Option<leave::Confirmation>,
    highlighted: Option<(u32, bool)>,
    marks: [TextDecorationCollection; 3],
    _changes: Subscription,
    _cursor: Subscription,
}

impl ConflictEditor {
    fn cycle_pane(&self, window: &mut Window, cx: &mut App) {
        let target = if self.result.read(cx).focus_handle(cx).is_focused(window) {
            &self.right
        } else if self.right.read(cx).focus_handle(cx).is_focused(window) {
            &self.left
        } else {
            &self.result
        };
        target.update(cx, |field, cx| field.focus(window, cx));
    }

    fn can_accept(&self, right: bool, window: &Window, cx: &App) -> bool {
        for (index, state) in [&self.left, &self.result, &self.right].into_iter().enumerate() {
            let field = state.read(cx);
            if !field.focus_handle(cx).is_focused(window) {
                continue;
            }
            let Some(range) = &self.active[index] else { return false };
            let selection = field.selected_range();
            if selection.start < range.start || selection.end > range.end {
                return false;
            }
            if index == 1 {
                return range.contains(&field.cursor());
            }
            return right == (index == 2) && (range.start..=range.end).contains(&field.cursor());
        }
        false
    }

    fn highlight(&mut self, reveal: bool, window: &mut Window, cx: &mut App) {
        let style = (ui::diff().conflict, ui::show_numbers());
        if !reveal && self.highlighted == Some(style) {
            return;
        }
        self.highlighted = Some(style);
        let field = self.result.read(cx);
        let result = field.value();
        let cursor = field.cursor();
        let mut ranges = None;
        self.blocks.clear();
        for (index, block) in ConflictFile::conflicts(&result).enumerate() {
            if !reveal && block[1].contains(&cursor) {
                self.current = index;
            }
            self.blocks.push(block[1].clone());
            if index <= self.current {
                ranges = Some(block);
            }
        }
        self.current = self.current.min(self.blocks.len().saturating_sub(1));
        for (index, state) in [&self.left, &self.result, &self.right].into_iter().enumerate() {
            let range = ranges.as_ref().and_then(|ranges| {
                if index == 1 {
                    return Some(ranges[index].clone());
                }
                side_range(&state.read(cx).value(), &result[ranges[index].clone()])
            });
            let scroll = reveal || (index != 1 && self.active[index] != range);
            self.active[index] = range.clone();
            let decorations = state.update(cx, |editor, cx| {
                editor.set_line_number(style.1, window, cx);
                if scroll {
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
    pub(super) fn focus_merge_result(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(editor) = &self.conflict_editor else { return false };
        editor.result.update(cx, |field, cx| field.focus(window, cx));
        true
    }

    pub(super) fn merge_shortcut(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.surface != Surface::Merge
            || self.preferences.is_some()
            || self.menu.is_some()
            || self.project.leave.is_some()
            || ui::popup_open(window)
        {
            return false;
        }
        let Some(editor) = &self.conflict_editor else { return false };
        let Some(id) = self.shortcut_action(event, cx) else { return false };
        match id {
            "diff.next" | "diff.previous" => self.move_conflict(id == "diff.next", window, cx),
            "merge.focus" => editor.cycle_pane(window, cx),
            "merge.left" | "merge.right" => {
                let right = id == "merge.right";
                if !event.is_held && editor.can_accept(right, window, cx) {
                    self.resolve_current(Some(right), window, cx);
                }
            }
            _ => return false,
        }
        window.prevent_default();
        cx.stop_propagation();
        true
    }

    pub(super) fn merge_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        if mods.alt || mods.control || mods.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.cancel_conflict(window, cx),
            "tab" if mods.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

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
            if let Some(prompt) = &editor.confirmation {
                prompt.focus(window, cx);
                return;
            }
            editor.highlight(false, window, cx);
            editor
                .gutter
                .sync(&editor.initial, &editor.result, self.settings.preferences.merge_gutter, cx);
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
        let initial = result.read(cx).value();
        let changes = cx.subscribe(&result, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(editor) = &mut this.conflict_editor {
                    editor.highlighted = None;
                    editor.gutter.invalidate();
                }
                cx.notify();
            }
        });
        let marks =
            [&left, &result, &right].map(|state| state.update(cx, |editor, cx| editor.create_decorations_collection(Vec::new(), cx)));
        let cursor = cx.observe(&result, |this, field, cx| {
            let Some(editor) = &mut this.conflict_editor else { return };
            let Some(index) = block_at(&editor.blocks, field.read(cx).cursor()) else {
                return;
            };
            if editor.current != index {
                editor.current = index;
                editor.highlighted = None;
                cx.notify();
            }
        });
        let mut editor = ConflictEditor {
            marks,
            file,
            rebasing,
            initial,
            gutter: gutter::Gutter::default(),
            left,
            result,
            right,
            current: 0,
            blocks: Vec::new(),
            active: Default::default(),
            confirmation: None,
            highlighted: None,
            _changes: changes,
            _cursor: cursor,
        };
        editor.highlight(true, window, cx);
        editor
            .gutter
            .sync(&editor.initial, &editor.result, self.settings.preferences.merge_gutter, cx);
        let result = editor.result.entity_id();
        self.conflict_editor = Some(editor);
        cx.on_next_frame(window, move |this, window, cx| {
            if this.focus_handle.is_focused(window)
                && this.preferences.is_none()
                && this.menu.is_none()
                && this
                    .conflict_editor
                    .as_ref()
                    .is_some_and(|e| e.result.entity_id() == result && e.confirmation.is_none())
            {
                this.focus_merge_result(window, cx);
            }
        });
    }

    fn cancel_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.git.merge_path = None;
        self.set_surface(self.merge_return, cx);
        window.focus(&self.focus_handle, cx);
    }

    fn move_conflict(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.conflict_editor else { return };
        let count = editor.blocks.len();
        if count < 2 {
            return;
        }
        editor.current = if forward {
            (editor.current + 1) % count
        } else {
            editor.current.checked_sub(1).unwrap_or(count - 1)
        };
        editor.highlight(true, window, cx);
        cx.notify();
    }

    fn resolve_current(&mut self, right: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.conflict_editor else { return };
        let value = match right {
            Some(side) => ConflictFile::choose(&editor.result.read(cx).value(), editor.current, side),
            None => Some(editor.initial.to_string()),
        };
        if let Some(value) = value {
            if right.is_none() {
                editor.current = 0;
            }
            editor.result.update(cx, |state, cx| {
                state.replace_all(value, window, cx);
                state.focus(window, cx);
            });
            editor.highlight(true, window, cx);
            editor.gutter.invalidate();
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
                self.conflict_editor = None;
                self.cancel_conflict(window, cx);
            }
            Err(error) => {
                self.git.merge_result_note = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn conflict_panel(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                        .when(editor.blocks.len() > 1, |bar| {
                            bar.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        ui::action(
                                            "merge.previous",
                                            "icons/chevronUp.svg",
                                            self.shortcut_tip("diff.previous", "merge.previous"),
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| this.move_conflict(false, window, cx))),
                                    )
                                    .child(div().text_color(rgb(ui::muted())).child(format!(
                                        "{} / {}",
                                        editor.current + 1,
                                        editor.blocks.len()
                                    )))
                                    .child(
                                        ui::action(
                                            "merge.next",
                                            "icons/chevronDown.svg",
                                            self.shortcut_tip("diff.next", "merge.next"),
                                            false,
                                        )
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
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            let tip = self.shortcut_tip("merge.focus", "merge.focus");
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
                            .border_color(rgb(if focused { ui::accent() } else { ui::border() }))
                            .text_color(rgb(if focused { ui::accent() } else { ui::muted() }))
                            .id(title)
                            .tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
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
            let tip = self.shortcut_tip(key, key);
            actions = actions.child(
                ui::button(key, tr(key), false)
                    .when(side.is_some(), |button| {
                        button.tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if side.is_some() || !this.protect_merge(Leave::Restore, cx) {
                            this.resolve_current(side, window, cx);
                        }
                    })),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_merge_cursor_only_targets_a_containing_block() {
        let blocks = [3..12, 12..27, 41..52];
        for (cursor, index) in [(2, None), (3, Some(0)), (12, Some(1)), (27, None), (51, Some(2)), (52, None)] {
            assert_eq!(block_at(&blocks, cursor), index);
        }
        assert_eq!(block_at(&[], 0), None);
    }

    #[test]
    fn m0_merge_sides_require_unambiguous_complete_lines() {
        let side = "foobar\r\nbar\r\n末尾";
        assert_eq!(side_range(side, "bar\r\n"), Some(8..11));
        assert_eq!(side_range(side, "末尾"), Some(13..19));
        assert_eq!(side_range(side, "foo"), None);
        assert_eq!(side_range(side, ""), None);
        assert_eq!(side_range("x\nx\n", "x\n"), None);
    }
}
