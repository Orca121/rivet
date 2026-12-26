use super::*;
use rebased_core::write_ops::RollbackReview;

fn eligible(entry: &StatusEntry) -> bool {
    !entry.is_unmerged() && !matches!(entry.index, '?' | '!') && matches!(entry.worktree, 'M' | 'D' | 'T')
}

impl GitPanel {
    pub(super) fn rollback_available(&self) -> bool {
        if self.recovery.active() || self.remote_running || self.changes.selection.is_empty() {
            return false;
        }
        self.changes.selection.iter().any(|pos| match self.change_node(pos) {
            Some(Node::File(i, ..)) => eligible(&self.status[i]),
            Some(Node::Group(id)) => self.changes.groups[id].indices.iter().any(|&i| eligible(&self.status[i])),
            Some(Node::Directory(id, ref path, ..)) => self.changes.groups[id].indices.iter().any(|&i| {
                let e = &self.status[i];
                eligible(e) && e.path.strip_prefix(path.as_str()).is_some_and(|s| s.starts_with('/'))
            }),
            None => false,
        })
    }

    pub(super) fn rollback_paths(&self) -> Option<Vec<String>> {
        if !self.rollback_available() {
            return None;
        }
        let paths = self
            .selected_changes()
            .into_iter()
            .map(|i| &self.status[i])
            .filter(|entry| eligible(entry))
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>();
        (!paths.is_empty()).then_some(paths)
    }
}

struct Line {
    hunk: usize,
    index: usize,
    number: usize,
    checked: bool,
}

struct Selection {
    review: RollbackReview,
    lines: Vec<Line>,
    cursor: usize,
    scroll: UniformListScrollHandle,
}

impl Selection {
    fn new(review: RollbackReview) -> Self {
        let mut lines = Vec::new();
        for (hunk, h) in review.hunks().iter().enumerate() {
            let (mut old, mut new) = (h.old_start, h.new_start);
            for (index, line) in h.lines.iter().enumerate() {
                let number = match line {
                    DiffLine::Added(_) => {
                        new += 1;
                        new - 1
                    }
                    DiffLine::Removed(_) => {
                        old += 1;
                        old - 1
                    }
                    DiffLine::Context(_) => {
                        old += 1;
                        new += 1;
                        continue;
                    }
                };
                lines.push(Line {
                    hunk,
                    index,
                    number,
                    checked: true,
                });
            }
        }
        Self {
            review,
            lines,
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
        }
    }
    fn count(&self) -> usize {
        self.lines.iter().filter(|l| l.checked).count()
    }
    fn selected(&self) -> Option<BTreeMap<usize, Vec<usize>>> {
        if self.count() == self.lines.len() {
            return None;
        }
        let mut map = BTreeMap::<usize, Vec<usize>>::new();
        for l in self.lines.iter().filter(|l| l.checked) {
            map.entry(l.hunk).or_default().push(l.index);
        }
        Some(map)
    }
    fn all(&mut self) {
        let checked = self.count() != self.lines.len();
        for l in &mut self.lines {
            l.checked = checked;
        }
    }
    fn toggle(&mut self, index: usize) {
        if let Some(l) = self.lines.get_mut(index) {
            l.checked = !l.checked;
            self.cursor = index;
        }
    }
}

enum Step {
    Checking,
    Ready(Selection),
    Writing,
    Failed(String),
}

pub(crate) struct RollbackPrompt {
    step: Step,
    _read: gpui::Task<()>,
}

impl RootView {
    fn rollback_blocked(&self) -> bool {
        self.project.tabs().filter_map(|t| t.editor.as_ref()).any(|e| e.has_pending_edits())
    }

    pub(super) fn begin_rollback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rollback_prompt.is_some() {
            return;
        }
        let Some(paths) = self.git.rollback_paths() else {
            self.git.last_write_note = Some(tr("rollback.empty").into());
            cx.notify();
            return;
        };
        let repo = self.git.repo_path.clone();
        let blocked = self.rollback_blocked();
        let read = cx.spawn(async move |owner, cx| {
            let result = if blocked {
                Err(tr("rollback.dirty").to_owned())
            } else {
                cx.background_executor()
                    .spawn(async move { RollbackReview::read(&repo, paths) })
                    .await
            };
            let _ = owner.update(cx, |this, cx| {
                if let Some(p) = &mut this.rollback_prompt {
                    p.step = match result {
                        Ok(review) => Step::Ready(Selection::new(review)),
                        Err(error) => Step::Failed(error),
                    };
                    cx.notify();
                }
            });
        });
        self.rollback_prompt = Some(RollbackPrompt {
            step: Step::Checking,
            _read: read,
        });
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cancel_rollback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rollback_prompt.as_ref().is_some_and(|p| matches!(p.step, Step::Writing)) {
            return;
        }
        self.rollback_prompt = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn confirm_rollback(&mut self, cx: &mut Context<Self>) {
        let dirty = self.rollback_blocked();
        let Some(p) = &mut self.rollback_prompt else { return };
        let Step::Ready(selection) = &p.step else { return };
        if !selection.lines.is_empty() && selection.count() == 0 {
            return;
        }
        if dirty || self.git.recovery.active() || self.git.remote_running {
            p.step = Step::Failed(tr(if dirty { "rollback.dirty" } else { "operation.blocked" }).into());
            cx.notify();
            return;
        }
        let Step::Ready(selection) = std::mem::replace(&mut p.step, Step::Writing) else {
            return;
        };
        let lines = selection.selected();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_executor().spawn(async move { selection.review.confirm(lines) }).await;
            let _ = owner.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.rollback_prompt = None;
                        this.git.last_write_note = Some(tr("rollback.done").into());
                        this.update_project_files(cx);
                        this.reload_clean_editors(cx);
                    }
                    Err(error) => {
                        if let Some(p) = &mut this.rollback_prompt {
                            p.step = Step::Failed(error);
                        }
                    }
                }
                this.refresh_file_status(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn rollback_selection(&mut self) -> Option<&mut Selection> {
        match &mut self.rollback_prompt.as_mut()?.step {
            Step::Ready(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn rollback_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => self.cancel_rollback(window, cx),
            "enter" if event.keystroke.modifiers.control => self.confirm_rollback(cx),
            _ => {
                if let Some(s) = self.rollback_selection().filter(|s| !s.lines.is_empty()) {
                    match key {
                        "space" => s.toggle(s.cursor),
                        "a" if event.keystroke.modifiers.secondary(cx) => s.all(),
                        "up" | "down" => {
                            s.cursor = if key == "up" {
                                s.cursor.saturating_sub(1)
                            } else {
                                (s.cursor + 1).min(s.lines.len() - 1)
                            };
                            s.scroll.scroll_to_item(s.cursor, ScrollStrategy::Top);
                        }
                        _ => {}
                    }
                    cx.notify();
                }
            }
        }
        cx.stop_propagation();
    }

    fn rollback_row(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let Some(RollbackPrompt { step: Step::Ready(s), .. }) = &self.rollback_prompt else {
            return div().into_any_element();
        };
        let Some(line) = s.lines.get(index) else {
            return div().into_any_element();
        };
        let diff = &s.review.hunks()[line.hunk].lines[line.index];
        let p = ui::palette();
        div()
            .id(("rollback-line", index))
            .flex()
            .items_center()
            .h(px(ui::editor_height().max(24.)))
            .gap_2()
            .pl_2()
            .cursor_pointer()
            .border_l_2()
            .border_color(rgb(if s.cursor == index { p.accent } else { p.panel }))
            .when(s.cursor == index, |row| row.bg(rgb(ui::hover())))
            .child(ui::checkbox(line.checked))
            .child(
                ui::editor_text(div())
                    .w(px(55.))
                    .text_right()
                    .text_color(rgb(p.muted))
                    .child(line.number.to_string()),
            )
            .child(write_diff_row(diff, false, false).flex_1().min_w_0().truncate())
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(s) = this.rollback_selection() {
                    s.toggle(index);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    pub(crate) fn rollback_dialog(&self, prompt: &RollbackPrompt, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette();
        let mut form = div()
            .w(px(670.))
            .max_w(gpui::relative(0.95))
            .max_h(gpui::relative(0.92))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(p.bg))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.outline))
            .shadow_xl()
            .child(div().font_weight(gpui::FontWeight::BOLD).child(tr("rollback.title")));
        let mut enabled = false;
        match &prompt.step {
            Step::Checking => form = form.child(tr("rollback.read")),
            Step::Writing => form = form.child(tr("rollback.busy")),
            Step::Failed(e) => form = form.child(div().text_color(rgb(p.error)).whitespace_normal().child(e.clone())),
            Step::Ready(s) => {
                let whole = s.lines.is_empty();
                let count = s.count();
                enabled = whole || count > 0;
                form = form
                    .child(
                        div()
                            .whitespace_normal()
                            .child(tr(if whole { "rollback.files" } else { "rollback.hint" })),
                    )
                    .child(
                        div()
                            .id("rollback-summary")
                            .max_h(px(if whole { 290. } else { 72. }))
                            .overflow_y_scroll()
                            .whitespace_normal()
                            .child(s.review.summary().replace('\t', "    ")),
                    );
                if whole {
                    form = form.child(div().text_color(rgb(p.muted)).child(tr("rollback.whole")));
                } else {
                    let list = uniform_list(
                        "rollback-list",
                        s.lines.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range.map(|i| this.rollback_row(i, cx)).collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&s.scroll)
                    .h_full();
                    form = form
                        .child(
                            div()
                                .id("rollback-all")
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .gap_2()
                                .child(ui::check_state(count == s.lines.len(), count > 0 && count < s.lines.len()))
                                .child(tr("rollback.all"))
                                .child(div().text_color(rgb(p.muted)).child(format!(
                                    "{count} / {} {}",
                                    s.lines.len(),
                                    tr("rollback.count")
                                )))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(s) = this.rollback_selection() {
                                        s.all();
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            div()
                                .relative()
                                .h(px(288.))
                                .min_h_0()
                                .overflow_hidden()
                                .rounded(px(4.))
                                .bg(rgb(p.panel))
                                .border_1()
                                .border_color(rgb(p.border))
                                .child(list)
                                .child(Scrollbar::vertical(&s.scroll).viewport_from_layout()),
                        )
                        .child(div().text_color(rgb(p.muted)).child(tr("rollback.keys")));
                }
            }
        }
        form = form.when(!matches!(prompt.step, Step::Writing), |form| {
            form.child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(enabled, |bar| {
                        bar.child(
                            ui::button("confirm-rollback", tr("rollback.confirm"), true)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_rollback(cx))),
                        )
                    })
                    .when(!enabled && !matches!(prompt.step, Step::Failed(_)), |bar| {
                        bar.child(ui::disabled_button(tr("rollback.confirm")))
                    })
                    .child(
                        ui::button("cancel-rollback", tr("cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel_rollback(window, cx))),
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
