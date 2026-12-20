//! Project-specific build script synchronization.
use super::*;
use rebased_core::settings::BuildSync;

fn radio(selected: bool) -> Div {
    let p = ui::palette();
    div()
        .size(px(16.))
        .rounded_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgb(if selected { p.accent } else { ui::secondary() }))
        .when(selected, |d| {
            d.bg(rgb(p.accent)).child(div().size(px(6.)).rounded_full().bg(rgb(0xffffff)))
        })
}

impl Dialog {
    pub(super) fn build_page(&self, mut body: Div, root: &RootView, cx: &Context<RootView>) -> Div {
        let Some(project) = root.settings_project() else {
            return body.child(note("buildOpen"));
        };
        let policy = root.build_policy(&self.draft);
        for (key, any) in [("buildTitle", None), ("buildAny", Some(true)), ("buildExternal", Some(false))] {
            let disabled = any.is_some() && !policy.enabled;
            let path = project.clone();
            let mut option = row()
                .id(key)
                .h(px(ui::form_row()))
                .gap(px(8.))
                .when_some(any, |d, any| d.ml(px(24.)).child(radio(policy.any == any)))
                .when(any.is_none(), |d| d.child(ui::checkbox(policy.enabled)))
                .child(label(key));
            if disabled {
                option = option.opacity(0.5);
            } else {
                option = option
                    .cursor_pointer()
                    .tab_index(0)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            let map = &mut d.draft.preferences.build_sync;
                            let mut next = policy;
                            if let Some(any) = any {
                                next.any = any;
                            } else {
                                next.enabled = !policy.enabled;
                            }
                            if next == BuildSync::default() {
                                map.remove(&path);
                            } else {
                                map.insert(path.clone(), next);
                            }
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }));
            }
            body = body.child(option);
        }
        body = body
            .child(note("buildHint").ml(px(48.)).when(!policy.enabled, |d| d.opacity(0.5)))
            .child(heading("buildList").mt(px(14.)));
        let monitor = &root.build_monitor;
        if let Some(error) = &monitor.error {
            body = body.child(
                div()
                    .text_color(rgb(ui::palette().error))
                    .child(format!("{} · {error}", tr("buildError"))),
            );
        } else if let Some(scripts) = &monitor.snapshot {
            if scripts.files().next().is_none() {
                body = body.child(note("buildMissing"));
            } else {
                for file in scripts.files() {
                    body = body.child(row().h(px(ui::form_row())).gap(px(8.)).child(ui::file_type(file)).child(file));
                }
            }
        } else {
            body = body.child(note("buildWorking"));
        }
        body = body.child(note("buildNote"));
        let mut actions =
            row().gap_3().child(
                ui::button("sync-build-now", tr("buildNow"), false).on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.watch_build_files(true, cx);
                    cx.notify();
                })),
            );
        if let Some(changes) = &monitor.changed {
            actions = actions.child(if changes.is_empty() {
                note("buildManual")
            } else {
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(ui::small()))
                    .text_color(rgb(ui::secondary()))
                    .child(format!("{} · {}", tr("buildChanged"), changes.join(", ")))
            });
        }
        body.child(actions)
    }
}
