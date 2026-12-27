use super::*;
use gpui::component::input::{InputEvent, Textarea, TextareaState};
use gpui::{component::scroll::Scrollbar, AnyElement};
use rebased_core::write_ops::{RebaseAction, RebaseReview, RebaseStep};
use ui::message as tr;

const ACTIONS: [(RebaseAction, &str); 5] = [
    (RebaseAction::Pick, "rebase.pick"),
    (RebaseAction::Reword, "rebase.reword"),
    (RebaseAction::Squash, "rebase.squash"),
    (RebaseAction::Fixup, "rebase.fixup"),
    (RebaseAction::Drop, "rebase.drop"),
];

struct Plan {
    review: RebaseReview,
    rows: Vec<(usize, RebaseAction)>,
    selected: usize,
    confirming: bool,
    problem: Option<String>,
}

impl Plan {
    fn message(&self, pos: usize) -> Option<&str> {
        let (index, action) = self.rows[pos];
        if action == RebaseAction::Reword {
            self.review.reworded(&self.review.commits()[index].oid)
        } else {
            None
        }
    }

    fn save_message(&mut self, message: &str) -> Result<(), String> {
        let (index, action) = &mut self.rows[self.selected];
        let oid = self.review.commits()[*index].oid.clone();
        self.review.reword(&oid, message)?;
        *action = RebaseAction::Reword;
        Ok(())
    }

    fn steps(&self) -> Vec<RebaseStep> {
        self.rows
            .iter()
            .map(|&(i, action)| RebaseStep {
                action,
                oid: self.review.commits()[i].oid.clone(),
            })
            .collect()
    }

    fn edit(&mut self, key: &str) {
        let last = self.rows.len() - 1;
        let index = self.selected;
        let action = &mut self.rows[index].1;
        match key {
            "up" => self.selected = index.saturating_sub(1),
            "down" => self.selected = (index + 1).min(last),
            "pageup" => self.selected = index.saturating_sub(12),
            "pagedown" => self.selected = (index + 12).min(last),
            "home" => self.selected = 0,
            "end" => self.selected = last,
            "[" | "]" => {
                self.selected = if key == "[" {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(last)
                };
                self.rows.swap(index, self.selected);
            }
            "p" => *action = RebaseAction::Pick,
            "s" => *action = RebaseAction::Squash,
            "f" => *action = RebaseAction::Fixup,
            "d" => {
                *action = if *action == RebaseAction::Drop {
                    RebaseAction::Pick
                } else {
                    RebaseAction::Drop
                }
            }
            _ => return,
        }
        self.problem = None;
    }
}

enum Step {
    Checking,
    Ready(Plan),
    Running,
    Failed(String),
}

enum Message {
    Loaded(String),
    Editing {
        field: gpui::Entity<TextareaState>,
        _changes: gpui::Subscription,
    },
}

pub(super) struct Prompt {
    step: Step,
    message: Option<Message>,
    scroll: UniformListScrollHandle,
    wheel: wheel::Wheel,
    read: gpui::Task<()>,
}

impl RootView {
    fn rebase_blocker(&self) -> Option<&'static str> {
        if self.git.session.is_none() || self.git.remote_running || self.git.remote_review.is_some() || self.git.recovery.active() {
            Some(tr("rebase.unavailable"))
        } else if self.project.tabs().filter_map(|t| t.editor.as_ref()).any(|e| e.has_pending_edits()) {
            Some(tr("rebase.dirty"))
        } else {
            None
        }
    }

    pub(super) fn begin_rebase(&mut self, from: Option<String>, cx: &mut Context<Self>) {
        if self.rebase_prompt.is_some() {
            return;
        }
        let repo = self.git.repo_path.clone();
        let blocked = self.rebase_blocker();
        let read = cx.spawn(async move |owner, cx| {
            let result = match blocked {
                Some(note) => Err(note.to_owned()),
                None => {
                    cx.background_executor()
                        .spawn(async move { RebaseReview::read(&repo, from.as_deref()) })
                        .await
                }
            };
            let _ = owner.update(cx, |this, cx| {
                if let Some(prompt) = &mut this.rebase_prompt {
                    prompt.step = match result {
                        Ok(review) => Step::Ready(Plan {
                            rows: (0..review.commits().len()).map(|i| (i, RebaseAction::Pick)).collect(),
                            review,
                            selected: 0,
                            confirming: false,
                            problem: None,
                        }),
                        Err(error) => Step::Failed(error),
                    };
                    cx.notify();
                }
            });
        });
        self.rebase_prompt = Some(Prompt {
            step: Step::Checking,
            message: None,
            scroll: UniformListScrollHandle::new(),
            wheel: wheel::Wheel::default(),
            read,
        });
        cx.notify();
    }

    pub(super) fn sync_rebase_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.rebase_prompt else { return };
        if let Some(Message::Loaded(text)) = &mut p.message {
            let text = std::mem::take(text);
            let field = cx.new(|cx| TextareaState::new(window, cx).rows(9).default_value(text));
            field.update(cx, |state, cx| {
                state.focus(window, cx);
                state.select_all(window, cx);
            });
            let changes = cx.subscribe(&field, |this, field, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let Some(Prompt {
                    step: Step::Ready(plan), ..
                }) = &mut this.rebase_prompt
                else {
                    return;
                };
                if plan.problem.is_some() && !field.read(cx).value().trim().is_empty() {
                    plan.problem = None;
                    cx.notify();
                }
            });
            p.message = Some(Message::Editing { field, _changes: changes });
        } else if p.message.is_none() && !self.focus_handle.is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
    }

    fn rebase_command(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(p) = &mut self.rebase_prompt else { return };
        if matches!(p.step, Step::Running) {
            return;
        }
        if let Some(Message::Editing { field, .. }) = &p.message {
            let Step::Ready(plan) = &mut p.step else { return };
            if key == "save" {
                let value = field.read(cx).value().to_string();
                if let Err(error) = plan.save_message(&value) {
                    plan.problem = Some(if value.trim().is_empty() {
                        tr("rebase.empty").into()
                    } else {
                        error
                    });
                    cx.notify();
                    return;
                }
            } else if key != "escape" {
                return;
            }
            p.message = None;
            plan.problem = None;
            cx.notify();
            return;
        }
        if key == "escape" {
            self.rebase_prompt = None;
            cx.notify();
            return;
        }
        let Step::Ready(plan) = &mut p.step else { return };
        if plan.confirming {
            match key {
                "back" | "backspace" => plan.confirming = false,
                "confirm" => self.confirm_rebase(cx),
                "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                    plan.edit(key);
                    p.scroll.scroll_to_item(plan.selected, ScrollStrategy::Center);
                }
                _ => return,
            }
        } else if matches!(key, "earlier" | "r") {
            let editing = key == "r";
            let Step::Ready(mut plan) = std::mem::replace(&mut p.step, Step::Checking) else {
                return;
            };
            p.read = cx.spawn(async move |owner, cx| {
                let (plan, message) = cx
                    .background_executor()
                    .spawn(async move {
                        if editing {
                            let oid = &plan.review.commits()[plan.rows[plan.selected].0].oid;
                            let message = match plan.review.message(oid) {
                                Ok(text) => {
                                    plan.problem = None;
                                    Some(text)
                                }
                                Err(error) => {
                                    plan.problem = Some(error);
                                    None
                                }
                            };
                            return (plan, message);
                        }
                        match plan.review.prepend_earlier() {
                            Ok(n) => {
                                for (i, _) in &mut plan.rows {
                                    *i += n;
                                }
                                plan.rows.splice(0..0, (0..n).map(|i| (i, RebaseAction::Pick)));
                                plan.selected = 0;
                                plan.problem = None;
                            }
                            Err(error) => plan.problem = Some(error),
                        }
                        (plan, None)
                    })
                    .await;
                let _ = owner.update(cx, |this, cx| {
                    if let Some(p) = &mut this.rebase_prompt {
                        if !editing {
                            p.scroll.scroll_to_item_strict(plan.selected, ScrollStrategy::Top);
                        }
                        p.message = message.map(Message::Loaded);
                        p.step = Step::Ready(plan);
                        cx.notify();
                    }
                });
            });
        } else if matches!(key, "a" | "enter" | "review") {
            plan.problem = plan.review.validate(&plan.steps()).err();
            plan.confirming = plan.problem.is_none();
        } else {
            plan.edit(key);
            p.scroll.scroll_to_item(plan.selected, ScrollStrategy::Center);
        }
        cx.notify();
    }

    fn confirm_rebase(&mut self, cx: &mut Context<Self>) {
        let blocked = self.rebase_blocker();
        let Some(p) = &mut self.rebase_prompt else { return };
        if !matches!(&p.step, Step::Ready(plan) if plan.confirming) {
            return;
        }
        if let Some(note) = blocked {
            p.step = Step::Failed(note.into());
            return;
        }
        let Step::Ready(plan) = std::mem::replace(&mut p.step, Step::Running) else {
            return;
        };
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let steps = plan.steps();
                    plan.review.confirm(&steps)
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                this.refresh_log_action(cx);
                if result.is_ok() || this.git.recovery.active() {
                    this.rebase_prompt = None;
                    if this.git.amend.is_some() {
                        this.git.toggle_amend();
                    }
                    this.update_project_files(cx);
                    this.reload_clean_editors(cx);
                    this.show_recovery(cx);
                }
                match result {
                    Ok(outcome) => this.git.last_write_note = Some(format!("{}  {}", tr("rebase.done"), &outcome.head[..8])),
                    Err(_) if this.git.first_conflict().is_some() && this.git.recovery.active() => {
                        this.git.last_write_note = Some(tr("operation.conflicts").into());
                    }
                    Err(error) => {
                        if let Some(p) = &mut this.rebase_prompt {
                            p.step = Step::Failed(error.replace("\r\n", "\n").replace('\r', "\n"));
                        } else {
                            this.git.last_write_note = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn rebase_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if self.rebase_prompt.as_ref().is_some_and(|p| p.message.is_some()) {
            if key == "escape" {
                self.rebase_command("escape", cx);
            } else if key == "enter" && mods.secondary(cx) && !mods.alt && !mods.shift {
                self.rebase_command("save", cx);
            } else {
                return;
            }
        } else if key == "enter" && mods.secondary(cx) && !mods.alt && !mods.shift {
            self.rebase_command("confirm", cx);
        } else if !mods.alt && !mods.secondary(cx) {
            self.rebase_command(key, cx);
        }
        cx.stop_propagation();
    }

    fn rebase_list(&self, p: &Prompt, plan: &Plan, cx: &mut Context<Self>) -> AnyElement {
        let rows = uniform_list(
            "rebase-rows",
            plan.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let Some(Prompt {
                    step: Step::Ready(plan), ..
                }) = &this.rebase_prompt
                else {
                    return Vec::new();
                };
                range
                    .map(|pos| {
                        let (index, action) = plan.rows[pos];
                        let commit = &plan.review.commits()[index];
                        let key = ACTIONS.iter().find(|(a, _)| *a == action).map_or("rebase.pick", |a| a.1);
                        div()
                            .id(("rebase-row", pos))
                            .w_full()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .h(px(ui::log_row()))
                            .px_2()
                            .gap_2()
                            .when(pos == plan.selected, |row| row.bg(rgb(ui::selection())))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(76.))
                                    .text_color(rgb(match action {
                                        RebaseAction::Drop => ui::palette().error,
                                        RebaseAction::Pick => ui::fg(),
                                        _ => ui::link(),
                                    }))
                                    .child(tr(key)),
                            )
                            .child(
                                div()
                                    .w(px(80.))
                                    .flex_none()
                                    .truncate()
                                    .font_family(ui::FONT_MONO)
                                    .child(commit.short_oid.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(action == RebaseAction::Drop, |el| el.opacity(0.55))
                                    .child(
                                        plan.message(pos)
                                            .and_then(|v| v.trim().lines().next())
                                            .unwrap_or(&commit.subject)
                                            .to_owned(),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(135.))
                                    .max_w(gpui::relative(0.21))
                                    .truncate()
                                    .text_color(rgb(ui::secondary()))
                                    .child(commit.author_name.clone()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Prompt {
                                    step: Step::Ready(plan), ..
                                }) = &mut this.rebase_prompt
                                {
                                    plan.selected = pos;
                                    cx.notify();
                                }
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&p.scroll)
        .h_full();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::panel()))
            .child(rows)
            .child(p.wheel.list(&p.scroll))
            .child(Scrollbar::vertical(&p.scroll).viewport_from_layout())
            .into_any_element()
    }

    pub(super) fn rebase_dialog(&self, p: &Prompt, cx: &mut Context<Self>) -> AnyElement {
        let palette = ui::palette();
        let mut form = div()
            .flex()
            .flex_col()
            .w(px(820.))
            .max_w(gpui::relative(0.96))
            .max_h(gpui::relative(0.92))
            .p_4()
            .gap_3()
            .bg(rgb(palette.bg))
            .rounded(px(8.))
            .shadow_xl()
            .border_1()
            .border_color(rgb(palette.outline))
            .child(div().font_weight(gpui::FontWeight::BOLD).child(tr(if p.message.is_some() {
                "rebase.message"
            } else {
                "rebase.title"
            })));
        let mut footer = div().flex().flex_none().items_center().justify_end().gap_2();
        match &p.step {
            Step::Checking => form = form.child(tr("rebase.reading")),
            Step::Running => form = form.child(tr("rebase.running")),
            Step::Failed(note) => {
                form = form.child(
                    div()
                        .id("rebase-error")
                        .min_h_0()
                        .overflow_y_scroll()
                        .whitespace_normal()
                        .text_color(rgb(palette.error))
                        .child(note.clone()),
                )
            }
            Step::Ready(plan) if p.message.is_some() => {
                let commit = &plan.review.commits()[plan.rows[plan.selected].0];
                form = form.child(
                    div()
                        .truncate()
                        .text_color(rgb(ui::secondary()))
                        .child(format!("{}   {}", commit.short_oid, commit.subject)),
                );
                if let Some(Message::Editing { field, .. }) = &p.message {
                    form = form.child(
                        ui::editor_text(Textarea::new(field))
                            .aria_label(tr("rebase.message"))
                            .h(px(240.))
                            .bg(rgb(ui::panel())),
                    );
                }
                form = form.child(div().min_h(px(18.)).text_color(rgb(palette.error)).children(plan.problem.clone()));
                footer = footer.child(
                    ui::button("rebase-save-message", tr("rebase.save"), true)
                        .on_click(cx.listener(|this, _, _, cx| this.rebase_command("save", cx))),
                );
            }
            Step::Ready(plan) => {
                let branch = plan.review.branch();
                let base = plan.review.base().map_or(tr("rebase.root"), |id| &id[..8]);
                form = form.h(px(594.)).child(div().flex_none().truncate().child(format!(
                    "{branch}    ·    {}  {base}    ·    {} {}",
                    tr("rebase.base"),
                    plan.rows.len(),
                    tr("rebase.order")
                )));
                if plan.confirming {
                    let drops = plan.rows.iter().filter(|(_, a)| *a == RebaseAction::Drop).count();
                    let rewords = plan.rows.iter().filter(|(_, a)| *a == RebaseAction::Reword).count();
                    let folds = plan
                        .rows
                        .iter()
                        .filter(|(_, a)| matches!(a, RebaseAction::Fixup | RebaseAction::Squash))
                        .count();
                    form = form.child(div().whitespace_normal().font_weight(gpui::FontWeight::BOLD).child(format!(
                        "{} {branch}.    {drops} {}    ·    {folds} {}    ·    {rewords} {}",
                        tr("rebase.warning"),
                        tr("rebase.removed"),
                        tr("rebase.combined"),
                        tr("rebase.edited")
                    )));
                    footer = footer
                        .child(
                            ui::button("rebase-confirm", tr("rebase.confirm"), true)
                                .on_click(cx.listener(|this, _, _, cx| this.rebase_command("confirm", cx))),
                        )
                        .child(
                            ui::button("rebase-back", tr("rebase.back"), false)
                                .min_w(px(92.))
                                .on_click(cx.listener(|this, _, _, cx| this.rebase_command("back", cx))),
                        );
                } else {
                    let mut tools = div().flex().flex_wrap().items_center().gap_1();
                    for ((action, name), key) in ACTIONS.into_iter().zip(["p", "r", "s", "f", "d"]) {
                        tools = tools.child(
                            ui::button(name, tr(name), plan.rows[plan.selected].1 == action)
                                .on_click(cx.listener(move |this, _, _, cx| this.rebase_command(key, cx))),
                        );
                    }
                    for (key, name, icon) in [
                        ("[", "rebase.up", "icons/chevronUp.svg"),
                        ("]", "rebase.down", "icons/chevronDown.svg"),
                    ] {
                        tools = tools.child(
                            ui::action(name, icon, tr(name), false)
                                .on_click(cx.listener(move |this, _, _, cx| this.rebase_command(key, cx))),
                        );
                    }
                    if plan.review.base().is_some() {
                        tools = tools.child(div().flex_1()).child(
                            ui::button("rebase-earlier", tr("rebase.earlier"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.rebase_command("earlier", cx))),
                        );
                    }
                    form = form.child(tools);
                    footer = footer.child(
                        ui::button("review-rebase", tr("rebase.review"), true)
                            .on_click(cx.listener(|this, _, _, cx| this.rebase_command("review", cx))),
                    );
                }
                form = form.child(self.rebase_list(p, plan, cx));
                if let Some(message) = plan.message(plan.selected) {
                    form = form.child(
                        div()
                            .id("rebase-preview")
                            .max_h(px(98.))
                            .overflow_y_scroll()
                            .px_2()
                            .py_1()
                            .bg(rgb(ui::panel()))
                            .font_family(ui::FONT_MONO)
                            .whitespace_normal()
                            .child(message.to_owned()),
                    );
                }
                if let Some(problem) = &plan.problem {
                    form = form.child(div().text_color(rgb(palette.error)).child(problem.clone()));
                } else if !plan.confirming {
                    form = form
                        .child(div().text_color(rgb(ui::secondary())).whitespace_normal().child(tr("rebase.hint")))
                        .child(div().text_color(rgb(ui::secondary())).whitespace_normal().child(tr("rebase.range")));
                }
            }
        }
        if !matches!(p.step, Step::Running) {
            form = form.child(footer.child(ui::button("cancel-rebase", tr("cancel"), false).on_click(cx.listener(
                |this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.rebase_command("escape", cx);
                },
            ))));
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_rebase_reordering_keeps_actions_with_their_commits() {
        let repo = create_fixture().unwrap();
        fixture_git(&repo, &["restore", "--", "notes.txt"]).unwrap();
        let review = RebaseReview::read(&repo, None).unwrap();
        let mut plan = Plan {
            rows: (0..review.commits().len()).map(|i| (i, RebaseAction::Pick)).collect(),
            review,
            selected: 0,
            confirming: false,
            problem: None,
        };
        let first = plan.steps()[0].oid.clone();
        assert!(plan.save_message(" \n ").is_err());
        assert_eq!(plan.steps()[0].action, RebaseAction::Pick);
        plan.save_message("New title\n\n#42").unwrap();
        plan.edit("]");
        assert_eq!(plan.message(0), None);
        assert_eq!(plan.message(1), Some("New title\n\n#42"));
        plan.edit("p");
        assert_eq!(plan.message(1), None);
        assert_eq!(plan.review.message(&first).unwrap(), "New title\n\n#42");
        plan.edit("[");
        plan.edit("d");
        plan.edit("]");
        assert_eq!(plan.selected, 1);
        assert_eq!(
            plan.steps()[1],
            RebaseStep {
                action: RebaseAction::Drop,
                oid: first
            }
        );
        plan.edit("d");
        plan.edit("f");
        assert!(plan.review.validate(&plan.steps()).is_ok());
        plan.edit("[");
        assert!(plan.review.validate(&plan.steps()).is_err());
        plan.edit("p");
        plan.edit("end");
        plan.edit("]");
        assert_eq!(plan.selected, plan.rows.len() - 1);
        plan.edit("home");
        plan.edit("[");
        assert_eq!(plan.selected, 0);
        std::fs::remove_dir_all(repo).unwrap();
    }
}
