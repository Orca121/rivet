use super::*;
use gpui::{
    component::menu::{PopupMenu, PopupMenuItem as Item},
    AnyElement,
};
use rebased_core::write_ops::{FileAction, FileReview};
use ui::message as tr;

enum Step {
    Reading,
    Ready(FileReview),
    Writing,
    Error(String),
}

pub(super) struct Prompt {
    action: FileAction,
    step: Step,
    keep: bool,
    include_ignored: bool,
    _read: gpui::Task<()>,
}

impl Prompt {
    fn enabled(&self) -> bool {
        matches!(&self.step,Step::Ready(review) if review.ignored().is_empty() || self.include_ignored)
    }

    fn toggle(&mut self) {
        if let Step::Ready(review) = &self.step {
            if self.action == FileAction::Remove {
                self.keep = !self.keep;
            } else if !review.ignored().is_empty() {
                self.include_ignored = !self.include_ignored;
            }
        }
    }
}

impl RootView {
    pub(super) fn git_file_menu(
        menu: PopupMenu,
        owner: &WeakEntity<Self>,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let Some(root) = owner.upgrade() else { return menu };
        let git = &root.read(cx).git;
        if paths.is_empty() || git.session.is_none() {
            return menu;
        }
        let mut untracked = 0;
        for path in &paths {
            if let Some(entry) = git.status_by_path.get(path).and_then(|&i| git.status.get(i)) {
                if entry.is_unmerged() || entry.code().contains(&'D') {
                    return menu;
                }
                if entry.index == '?' {
                    untracked += 1;
                }
            }
        }
        let all = untracked == paths.len();
        let active = !git.recovery.active() && !git.remote_running;
        let root = owner.clone();
        let paths = std::sync::Arc::new(paths);
        menu.separator().submenu(tr("git"), window, cx, move |menu, _, _| {
            let item = |label, action, available: bool| {
                let root = root.clone();
                let paths = paths.clone();
                Item::new(tr(label)).disabled(!active || !available).on_click(move |_, window, cx| {
                    let _ = root.update(cx, |this, cx| this.begin_file_action((*paths).clone(), action, window, cx));
                })
            };
            menu.item(item("files.add", FileAction::Add, true))
                .item(item("files.ignore", FileAction::Ignore, all))
                .item(item("files.exclude", FileAction::Exclude, all))
                .separator()
                .item(item("files.remove", FileAction::Remove, untracked == 0))
        })
    }

    fn file_blocker(&self, paths: &[String], action: FileAction) -> Option<&'static str> {
        if self.git.remote_running || self.git.recovery.active() {
            return Some(tr("files.blocked"));
        }
        if self.project.tabs().any(|tab| {
            let Some(path) = tab.file.as_deref().and_then(project::git_path) else {
                return false;
            };
            tab.editor.as_ref().is_some_and(|e| e.has_pending_edits())
                && (paths.contains(&path) || action == FileAction::Ignore && Path::new(&path).ends_with(".gitignore"))
        }) {
            return Some(tr("files.dirty"));
        }
        None
    }

    fn begin_file_action(&mut self, paths: Vec<String>, action: FileAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_prompt.is_some() {
            return;
        }
        let repo = self.git.repo_path.clone();
        let blocked = self.file_blocker(&paths, action);
        let read = cx.spawn(async move |owner, cx| {
            let result = if let Some(error) = blocked {
                Err(error.to_owned())
            } else {
                cx.background_executor()
                    .spawn(async move { FileReview::read(&repo, paths, action) })
                    .await
            };
            let _ = owner.update(cx, |this, cx| {
                if let Some(p) = &mut this.file_prompt {
                    p.step = match result {
                        Ok(review) => Step::Ready(review),
                        Err(error) => Step::Error(error),
                    };
                    cx.notify();
                }
            });
        });
        self.file_prompt = Some(Prompt {
            action,
            step: Step::Reading,
            keep: true,
            include_ignored: false,
            _read: read,
        });
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cancel_file_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_prompt.as_ref().is_some_and(|p| matches!(p.step, Step::Writing)) {
            return;
        }
        self.file_prompt = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn confirm_file_action(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.file_prompt.as_ref().filter(|p| p.enabled()) else {
            return;
        };
        let Step::Ready(review) = &p.step else { return };
        let blocked = self.file_blocker(review.paths(), p.action);
        let Some(p) = &mut self.file_prompt else { return };
        if let Some(note) = blocked {
            p.step = Step::Error(note.into());
            cx.notify();
            return;
        }
        let Step::Ready(review) = std::mem::replace(&mut p.step, Step::Writing) else {
            return;
        };
        let (action, keep, force) = (p.action, p.keep, p.include_ignored);
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_executor().spawn(async move { review.confirm(!keep, force) }).await;
            let _ = owner.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.file_prompt = None;
                        let note = match action {
                            FileAction::Add => "files.added",
                            FileAction::Remove if keep => "files.kept",
                            FileAction::Remove => "files.deleted",
                            _ => "files.ignored",
                        };
                        this.git.last_write_note = Some(tr(note).into());
                        this.update_project_files(cx);
                        if action == FileAction::Ignore || !keep {
                            this.reload_clean_editors(cx);
                        }
                    }
                    Err(error) => {
                        if let Some(p) = &mut this.file_prompt {
                            p.step = Step::Error(error);
                        }
                    }
                }
                this.refresh_file_status(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn file_action_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel_file_action(window, cx),
            "enter" if event.keystroke.modifiers.control => self.confirm_file_action(cx),
            "space" => {
                if let Some(p) = &mut self.file_prompt {
                    p.toggle();
                    cx.notify();
                }
            }
            _ => {}
        }
        cx.stop_propagation();
    }

    pub(super) fn file_action_dialog(&self, p: &Prompt, cx: &mut Context<Self>) -> AnyElement {
        let palette = ui::palette();
        let (title, hint, button) = match p.action {
            FileAction::Add => ("files.addTitle", "files.addHint", "files.add"),
            FileAction::Ignore => ("files.ignore", "files.ignoreHint", "files.apply"),
            FileAction::Exclude => ("files.exclude", "files.excludeHint", "files.apply"),
            FileAction::Remove if p.keep => ("files.removeTitle", "files.keepHint", "files.untrack"),
            FileAction::Remove => ("files.removeTitle", "files.deleteHint", "files.delete"),
        };
        let mut form = div()
            .w(px(500.))
            .max_w(gpui::relative(0.95))
            .max_h(gpui::relative(0.92))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(palette.bg))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(palette.outline))
            .shadow_xl()
            .child(div().font_weight(gpui::FontWeight::BOLD).child(tr(title)));
        match &p.step {
            Step::Reading => form = form.child(tr("files.check")),
            Step::Writing => form = form.child(tr("files.busy")),
            Step::Error(e) => {
                form = form.child(
                    div()
                        .id("file-error")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .text_color(rgb(palette.error))
                        .whitespace_normal()
                        .child(e.clone()),
                )
            }
            Step::Ready(review) => {
                form = form.child(
                    div()
                        .whitespace_normal()
                        .when(!p.keep, |d| d.text_color(rgb(palette.error)))
                        .child(tr(hint)),
                );
                let lines = if let Some((path, rules)) = review.rules() {
                    form = form.child(div().text_color(rgb(palette.muted)).child(path.display().to_string()));
                    rules
                } else {
                    review.paths()
                };
                form = form.child(
                    div()
                        .id("file-review")
                        .max_h(px(210.))
                        .overflow_y_scroll()
                        .bg(rgb(palette.panel))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .rounded(px(4.))
                        .p_2()
                        .whitespace_normal()
                        .child(lines.join("\n")),
                );
                if p.action == FileAction::Remove || !review.ignored().is_empty() {
                    let (checked, label) = if p.action == FileAction::Remove {
                        (p.keep, "files.keep")
                    } else {
                        (p.include_ignored, "files.force")
                    };
                    form = form.child(
                        div()
                            .id("file-option")
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .child(ui::checkbox(checked))
                            .child(tr(label))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(prompt) = &mut this.file_prompt {
                                    prompt.toggle();
                                    cx.notify();
                                }
                            })),
                    );
                    if !review.ignored().is_empty() {
                        form = form.child(
                            div()
                                .id("ignored-files")
                                .max_h(px(108.))
                                .overflow_y_scroll()
                                .whitespace_normal()
                                .text_color(rgb(palette.error))
                                .child(review.ignored().join("\n")),
                        );
                    }
                }
            }
        }
        form = form.when(!matches!(p.step, Step::Writing), |form| {
            form.child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(p.enabled(), |bar| {
                        bar.child(
                            ui::button("file-confirm", tr(button), true)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_file_action(cx))),
                        )
                    })
                    .when(!p.enabled() && !matches!(p.step, Step::Error(_)), |bar| {
                        bar.child(ui::disabled_button(tr(button)))
                    })
                    .child(
                        ui::button("file-cancel", tr("cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel_file_action(window, cx))),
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
