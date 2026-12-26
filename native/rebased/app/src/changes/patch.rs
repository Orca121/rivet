use super::*;
use gpui::component::{
    input::{Input, InputState},
    menu::PopupMenu,
};
use rebased_core::write_ops::PatchReview;

enum Step {
    Edit,
    Checking,
    Preview(PatchReview),
    Writing,
}

pub(crate) struct PatchPrompt {
    paths: Option<Vec<String>>,
    field: gpui::Entity<InputState>,
    step: Step,
    focus: bool,
    error: Option<String>,
}

impl GitPanel {
    pub(super) fn patch_paths(&self) -> Option<Vec<String>> {
        let mut paths = Vec::new();
        for index in self.selected_changes() {
            let entry = &self.status[index];
            if entry.is_unmerged() || self.changes.lists.group(entry) == UNTRACKED {
                return None;
            }
            if entry.code().contains(&'R') {
                paths.extend(entry.original_path.clone());
            }
            paths.push(entry.path.clone());
        }
        (!paths.is_empty()).then_some(paths)
    }
}

impl RootView {
    pub(super) fn patch_menu(menu: PopupMenu, owner: &WeakEntity<Self>, cx: &Context<PopupMenu>) -> PopupMenu {
        let Some(root) = owner.upgrade() else { return menu };
        let paths = root.read(cx).git.patch_paths();
        let create = owner.clone();
        let apply = owner.clone();
        menu.separator()
            .item(
                Item::new(tr("patch.createMenu"))
                    .disabled(paths.is_none())
                    .on_click(move |_, window, cx| {
                        if let Some(paths) = &paths {
                            let _ = create.update(cx, |this, cx| this.begin_patch(Some(paths.clone()), window, cx));
                        }
                    }),
            )
            .item(Item::new(tr("patch.applyMenu")).on_click(move |_, window, cx| {
                let _ = apply.update(cx, |this, cx| this.begin_patch(None, window, cx));
            }))
    }

    fn begin_patch(&mut self, paths: Option<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) {
        let name = if paths.is_some() { "changes.patch" } else { "" };
        self.patch_prompt = Some(PatchPrompt {
            paths,
            field: cx.new(|cx| InputState::new(window, cx).default_value(name)),
            step: Step::Edit,
            focus: true,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn sync_patch_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.patch_prompt {
            if std::mem::take(&mut p.focus) {
                p.field.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            }
        }
    }

    fn browse_patch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.patch_prompt else { return };
        let field = p.field.downgrade();
        let save = p
            .paths
            .is_some()
            .then(|| cx.prompt_for_new_path(&self.git.repo_path, Some("changes.patch")));
        let open = p.paths.is_none().then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(tr("patch.browse").into()),
            })
        });
        cx.spawn_in(window, async move |_, cx| {
            let path = if let Some(save) = save {
                save.await.ok().and_then(Result::ok).flatten()
            } else if let Some(open) = open {
                open.await.ok().and_then(Result::ok).flatten().and_then(|mut paths| paths.pop())
            } else {
                None
            };
            if let Some(path) = path.and_then(|path| path.into_os_string().into_string().ok()) {
                let _ = field.update_in(cx, |input, window, cx| {
                    input.set_value(path, window, cx);
                    input.focus(window, cx);
                });
            }
        })
        .detach();
    }

    fn close_patch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.patch_prompt.as_ref().map(|p| &p.step), Some(Step::Writing)) {
            return;
        }
        self.patch_prompt = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn advance_patch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.patch_prompt else { return };
        if matches!(p.step, Step::Checking | Step::Writing) {
            return;
        }
        let create = p.paths.is_some();
        if !create && self.project.tabs().filter_map(|t| t.editor.as_ref()).any(|e| e.has_pending_edits()) {
            p.error = Some(tr("patch.dirty").to_owned());
            cx.notify();
            return;
        }
        let repo = self.git.repo_path.clone();
        let file = repo.join(p.field.read(cx).value().as_ref());
        let id = p.field.entity_id();
        let step = std::mem::replace(&mut p.step, Step::Checking);
        let paths = if matches!(step, Step::Preview(_)) {
            p.step = Step::Writing;
            None
        } else {
            p.paths.clone()
        };
        p.error = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
        cx.spawn_in(window, async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match step {
                        Step::Preview(review) => review.confirm().map(|_| None),
                        _ => match paths {
                            Some(paths) => PatchReview::create(&repo, &file, paths),
                            None => PatchReview::open(&repo, &file),
                        }
                        .map(Some),
                    }
                })
                .await;
            let _ = owner.update_in(cx, |this, window, cx| {
                let Some(p) = this.patch_prompt.as_mut().filter(|p| p.field.entity_id() == id) else {
                    return;
                };
                p.step = Step::Edit;
                match result {
                    Ok(Some(review)) => p.step = Step::Preview(review),
                    Ok(None) => {
                        this.close_patch(window, cx);
                        this.git.last_write_note = Some(tr(if create { "patch.created" } else { "patch.applied" }).into());
                        this.refresh_file_status(cx);
                        this.update_project_files(cx);
                        if !create {
                            let files = this
                                .project
                                .tabs()
                                .filter(|tab| tab.editor.as_ref().is_some_and(|e| !e.has_pending_edits()))
                                .filter_map(|tab| tab.file.clone())
                                .collect::<Vec<_>>();
                            for file in files {
                                this.read_project_file(file, cx);
                            }
                        }
                    }
                    Err(error) => {
                        p.error = Some(error);
                        p.focus = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn patch_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.patch_prompt else { return };
        match event.keystroke.key.as_str() {
            "escape" => self.close_patch(window, cx),
            "enter" if matches!(p.step, Step::Edit) || event.keystroke.modifiers.control => self.advance_patch(window, cx),
            _ if matches!(p.step, Step::Edit) => return,
            _ => {}
        }
        cx.stop_propagation();
    }

    pub(crate) fn patch_dialog(&self, prompt: &PatchPrompt, cx: &mut Context<Self>) -> AnyElement {
        let palette = ui::palette();
        let create = prompt.paths.is_some();
        let title = tr(if create { "patch.create" } else { "patch.apply" });
        let editing = matches!(prompt.step, Step::Edit);
        let preview = matches!(prompt.step, Step::Preview(_));
        let writing = matches!(prompt.step, Step::Writing);
        let mut form = div()
            .w(px(if preview { 720. } else { 520. }))
            .max_w(gpui::relative(0.95))
            .max_h(gpui::relative(0.93))
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(palette.outline))
            .bg(rgb(palette.bg))
            .shadow_xl()
            .p_4()
            .child(div().font_weight(gpui::FontWeight::BOLD).child(title))
            .child(
                div()
                    .whitespace_normal()
                    .child(tr(if create { "patch.createHint" } else { "patch.applyHint" })),
            );
        if editing {
            form = form
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(tr("patch.file"))
                        .child(div().flex_1().min_w_0().child(ui::field(
                            Input::new(&prompt.field).aria_label(tr("patch.file")),
                            ui::metrics::FIELD,
                        )))
                        .child(
                            ui::action("choose-patch", "icons/folder.svg", tr("patch.browse"), false)
                                .on_click(cx.listener(|this, _, window, cx| this.browse_patch(window, cx))),
                        ),
                )
                .child(div().text_color(rgb(palette.muted)).child(tr("patch.pathHint")));
        } else if let Step::Preview(review) = &prompt.step {
            let (content, truncated) = review.preview(12 * 1024);
            form = form
                .child(div().whitespace_normal().child(prompt.field.read(cx).value().to_string()))
                .child(div().text_color(rgb(palette.muted)).child(tr("patch.summary")))
                .child(
                    div()
                        .id("patch-stats")
                        .max_h(px(110.))
                        .overflow_y_scroll()
                        .child(review.summary().replace('\t', "    ")),
                )
                .child(
                    ui::editor_text(div())
                        .id("patch-content")
                        .h(px(290.))
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(rgb(ui::diff().bg))
                        .text_color(rgb(ui::diff().fg))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .rounded(px(4.))
                        .p_2()
                        .whitespace_normal()
                        .child(content),
                )
                .when(truncated, |el| {
                    el.child(div().text_color(rgb(palette.muted)).child(tr("patch.truncated")))
                });
        } else {
            form = form.child(tr(if writing { "patch.writing" } else { "patch.busy" }));
        }
        form = form
            .when_some(prompt.error.as_ref(), |el, error| {
                el.child(
                    div()
                        .id("patch-error")
                        .max_h(px(120.))
                        .overflow_y_scroll()
                        .whitespace_normal()
                        .text_color(rgb(palette.error))
                        .child(error.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .when(preview, |el| {
                        el.child(div().flex_1().text_color(rgb(palette.muted)).child(tr("patch.confirm")))
                            .child(
                                ui::button("patch-back", tr("patch.back"), false).on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(p) = &mut this.patch_prompt {
                                        p.step = Step::Edit;
                                        p.focus = true;
                                        p.error = None;
                                        cx.notify();
                                    }
                                })),
                            )
                    })
                    .when(editing || preview, |el| {
                        el.child(
                            ui::button("patch-next", if editing { tr("patch.preview") } else { title }, true)
                                .on_click(cx.listener(|this, _, window, cx| this.advance_patch(window, cx))),
                        )
                    })
                    .when(!writing, |el| {
                        el.child(
                            ui::button("patch-cancel", tr("cancel"), false)
                                .on_click(cx.listener(|this, _, window, cx| this.close_patch(window, cx))),
                        )
                    }),
            );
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
