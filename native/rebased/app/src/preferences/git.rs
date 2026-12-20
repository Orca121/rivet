//! Native Git executable, update and tag preferences.
use super::*;
use rebased_core::process::{inspect_git, GitIdentity};
use rebased_core::settings::{FetchTags, UpdateMethod};

#[derive(Default)]
pub(super) struct Validation {
    pending: Option<gpui::Task<()>>,
    result: Option<(String, Result<GitIdentity, String>)>,
}

impl Validation {
    pub(super) fn passed(&self, path: &str) -> bool {
        self.result
            .as_ref()
            .is_some_and(|(tested, result)| tested == path && result.is_ok())
    }
}

pub(crate) fn method_name(value: UpdateMethod) -> &'static str {
    tr(match value {
        UpdateMethod::BranchDefault => "gitDefault",
        UpdateMethod::Merge => "gitMerge",
        UpdateMethod::Rebase => "gitRebase",
    })
}

pub(crate) fn tags_name(value: FetchTags) -> &'static str {
    tr(match value {
        FetchTags::Auto => "gitAuto",
        FetchTags::Sync => "gitSync",
        FetchTags::Always => "gitAlways",
        FetchTags::Never => "gitNever",
    })
}

impl RootView {
    pub(super) fn check_git(&mut self, apply: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.preferences else { return };
        let path = dialog.draft.preferences.git_executable.clone();
        let snapshot = apply.map(|close| (close, dialog.draft.clone()));
        self.settings_note = None;
        dialog.git_test.result = None;
        dialog.git_test.pending = Some(cx.spawn_in(window, async move |root, cx| {
            let program = path.clone();
            let checked = cx.background_executor().spawn(async move { inspect_git(&program) }).await;
            let _ = root.update_in(cx, move |root, window, cx| {
                let Some(dialog) = &mut root.preferences else {
                    return;
                };
                dialog.git_test.pending = None;
                if dialog.draft.preferences.git_executable != path {
                    return;
                }
                let valid = checked.is_ok();
                dialog.git_test.result = Some((path, checked));
                if let Some((close, snapshot)) = snapshot {
                    if !valid {
                        root.settings_note = Some(tr("gitTestFailed").into());
                    } else if snapshot == dialog.draft {
                        root.apply_settings(close, window, cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn browse_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.preferences.as_ref().and_then(|d| d.fields.get("gitExecutable")) else {
            return;
        };
        let old = field.state.downgrade();
        let response = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("gitBrowse").into()),
        });
        cx.spawn_in(window, async move |root, cx| {
            let Ok(Ok(Some(paths))) = response.await else { return };
            let Some(path) = paths.first().and_then(|p| p.to_str()) else {
                return;
            };
            let _ = root.update_in(cx, |root, window, cx| {
                let Some(dialog) = &mut root.preferences else { return };
                let Some(field) = dialog.fields.get("gitExecutable") else { return };
                if field.state.downgrade() != old {
                    return;
                }
                dialog.draft.preferences.git_executable = path.into();
                dialog.git_test = Default::default();
                root.settings_note = None;
                field.state.update(cx, |field, cx| {
                    field.set_value(path.to_owned(), window, cx);
                    field.focus(window, cx);
                });
                cx.notify();
            });
        })
        .detach();
    }
}

impl Dialog {
    pub(super) fn git_page(&self, body: Div, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let prefs = &self.draft.preferences;
        let path = &prefs.git_executable;
        let status = &self.git_test;
        let mut selector = row()
            .gap(px(6.))
            .w_full()
            .child(label("gitExecutable"))
            .when_some(self.fields.get("gitExecutable"), |row, field| {
                row.child(div().flex_1().min_w_0().child(ui::field(
                    Input::new(&field.state).aria_label(tr("gitExecutable")).cleanable(true),
                    m::FIELD,
                )))
            })
            .child(
                ui::action("choose-git", "icons/folder.svg", tr("gitBrowse"), false)
                    .on_click(cx.listener(|r, _, win, cx| r.browse_git(win, cx))),
            );
        if status.pending.is_some() {
            selector = selector.child(ui::disabled_button(tr("gitTesting")));
        } else {
            selector = selector.child(
                ui::button("git-check", tr("gitTest"), false).on_click(cx.listener(|r, _, window, cx| r.check_git(None, window, cx))),
            );
        }
        let mut page = body.child(selector);
        if let Some((_, result)) = status.result.as_ref().filter(|(tested, _)| tested == path) {
            page = match result {
                Ok(identity) => page.child(
                    row()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_color(rgb(ui::success()))
                                .child(format!("{} {}", tr("gitVersion"), identity.version)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(ui::small()))
                                .text_color(rgb(p.muted))
                                .child(identity.program.clone()),
                        ),
                ),
                Err(_) => page.child(note("gitTestFailed").text_color(rgb(p.error))),
            };
        } else {
            page = page.child(note("gitHelp"));
        }
        let mut methods = row().gap(px(15.)).child(label("gitMethod"));
        for method in UpdateMethod::ALL {
            let selected = prefs.update_method == method;
            let dot = div()
                .size(px(14.))
                .rounded_full()
                .border_1()
                .flex()
                .items_center()
                .justify_center()
                .border_color(rgb(if selected { p.accent } else { p.outline }))
                .when(selected, |el| el.child(div().size(px(8.)).rounded_full().bg(rgb(p.accent))));
            methods = methods.child(
                row()
                    .id(method.name())
                    .tab_index(0)
                    .h(px(26.))
                    .gap(px(6.))
                    .cursor_pointer()
                    .child(dot)
                    .child(method_name(method))
                    .focus_visible(move |s| s.text_color(rgb(p.accent)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.draft.preferences.update_method = method;
                            cx.notify();
                        }
                    })),
            );
        }
        let choices = Choice::new(
            "gitFetchTags",
            tags_name(prefs.fetch_tags),
            196.,
            FetchTags::ALL.map(tags_name),
            |s, v| {
                if let Some(mode) = FetchTags::ALL.into_iter().find(|mode| tags_name(*mode) == v) {
                    s.preferences.fetch_tags = mode;
                }
            },
        );
        page.child(heading("gitCommit").mt(px(9.)))
            .child(
                row()
                    .gap(px(14.))
                    .child(visit("commit", "commit", cx))
                    .child(visit("inspections", "inspections", cx)),
            )
            .child(heading("gitUpdate").mt(px(10.)))
            .child(methods)
            .child(
                note(match prefs.update_method {
                    UpdateMethod::BranchDefault => "gitDefaultHint",
                    UpdateMethod::Merge => "gitMergeHint",
                    UpdateMethod::Rebase => "gitRebaseHint",
                })
                .whitespace_normal(),
            )
            .child(row().mt(px(6.)).gap(px(10.)).child(label("gitFetchTags")).child(choices.render(cx)))
            .child(
                note(match prefs.fetch_tags {
                    FetchTags::Auto => "gitAutoHint",
                    FetchTags::Sync => "gitSyncHint",
                    FetchTags::Always => "gitAlwaysHint",
                    FetchTags::Never => "gitNeverHint",
                })
                .whitespace_normal(),
            )
            .child(
                row()
                    .mt(px(8.))
                    .gap(px(14.))
                    .child(visit("log", "log", cx))
                    .child(visit("mappings", "mappings", cx)),
            )
    }
}
