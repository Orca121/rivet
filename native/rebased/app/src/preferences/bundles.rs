//! Manage local language data through the Settings draft.
use super::*;
use crate::textmate::{self, Bundle, Failure, Loaded};
use rebased_core::{locations::canonical_folder, settings::MAX_BUNDLES};

#[derive(Default)]
pub(super) struct State {
    input: Option<Entity<InputState>>,
    error: Option<Failure>,
    reading: Option<gpui::Task<()>>,
    remove: Option<PathBuf>,
    preview: BTreeMap<PathBuf, Loaded>,
    selected: Option<PathBuf>,
}

impl State {
    pub fn active(&self) -> bool {
        self.input.is_some() || self.remove.is_some()
    }

    fn close(&mut self) {
        self.input = None;
        self.reading = None;
        self.remove = None;
        self.error = None;
    }

    pub fn overlay(&self, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let mut form = column()
            .w(px(510.))
            .max_w(gpui::relative(0.95))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(8.))
            .p(px(16.))
            .gap(px(12.))
            .shadow_lg();
        let key = if let Some(input) = &self.input {
            form = form
                .child(label("tmAdd").font_weight(FontWeight::SEMIBOLD))
                .child(
                    row()
                        .gap_2()
                        .child(label("pathLocation"))
                        .child(directory_input(input, tr("pathLocation"), cx)),
                )
                .child(note("tmFolderHint"));
            if let Some(error) = self.error {
                form = form.child(div().text_color(rgb(p.error)).child(error.message()));
            }
            "ok"
        } else {
            let folder = self.remove.as_deref().unwrap_or(Path::new(""));
            form = form
                .child(label("tmConfirm").font_weight(FontWeight::SEMIBOLD))
                .child(div().truncate().child(folder.display().to_string()))
                .child(note("tmRemoveInfo"));
            "tmRemove"
        };
        let mut actions = row().gap_2().justify_end();
        if self.reading.is_some() {
            actions = actions.child(note("tmLoading"));
        } else {
            actions = actions.child(
                ui::button("textmate-accept", tr(key), true)
                    .on_click(cx.listener(|this, _, window, cx| this.finish_bundle(true, window, cx))),
            );
        }
        actions = actions.child(
            ui::button("textmate-cancel", tr("cancel"), false)
                .on_click(cx.listener(|this, _, window, cx| this.finish_bundle(false, window, cx))),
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
            .child(form.child(actions))
    }
}

impl RootView {
    fn add_bundle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else {
            return;
        };
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |input, cx| input.focus(window, cx));
        d.bundles.input = Some(field);
        cx.notify();
    }

    pub(super) fn finish_bundle(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else {
            return;
        };
        if accept {
            if let Some(path) = d.bundles.remove.take() {
                d.draft.preferences.textmate_bundles.remove(&path);
                d.bundles.preview.remove(&path);
                d.bundles.selected = None;
            } else if let Some(input) = &d.bundles.input {
                if d.bundles.reading.is_some() {
                    return;
                }
                let root = PathBuf::from(input.read(cx).value().trim());
                if !rebased_core::locations::valid_folder(&root) {
                    d.bundles.error = Some(Failure::Folder);
                    cx.notify();
                    return;
                }
                d.bundles.error = None;
                d.bundles.reading = Some(cx.spawn_in(window, async move |owner, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            let folder = canonical_folder(&root).ok_or(Failure::Folder)?;
                            Bundle::read(&folder).map(|bundle| (folder, bundle))
                        })
                        .await;
                    let _ = owner.update_in(cx, |this, window, cx| {
                        let Some(d) = &mut this.preferences else { return };
                        d.bundles.reading = None;
                        match result {
                            Ok((folder, bundle)) => {
                                let paths = &mut d.draft.preferences.textmate_bundles;
                                if paths.len() >= MAX_BUNDLES && !paths.contains_key(&folder) {
                                    d.bundles.error = Some(Failure::Limit);
                                } else {
                                    paths.entry(folder.clone()).or_insert(true);
                                    d.bundles.preview.insert(folder.clone(), Ok(bundle));
                                    d.bundles.selected = Some(folder);
                                    d.bundles.close();
                                    window.focus(&this.focus_handle, cx);
                                }
                            }
                            Err(error) => d.bundles.error = Some(error),
                        }
                        cx.notify();
                    });
                }));
                cx.notify();
                return;
            }
        }
        d.bundles.close();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }
}

impl Dialog {
    pub(super) fn textmate_page(&self, mut body: Div, root: &RootView, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let prefs = &self.draft.preferences;
        body = body.child(div().child(tr("tmDescription"))).child(check(
            "tmEnable",
            prefs.textmate_enabled,
            |s, v| s.preferences.textmate_enabled = v,
            cx,
        ));
        let mut list = column()
            .w_full()
            .flex_none()
            .min_h(px(290.))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.outline))
            .child(
                row()
                    .px(px(5.))
                    .h(px(32.))
                    .child(
                        ui::action("textmate-add", "icons/add.svg", tr("tmAdd"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.add_bundle(window, cx))),
                    )
                    .child(spacer())
                    .when(root.textmate.task.is_some(), |d| d.child(note("tmLoading"))),
            )
            .child(line());
        for (index, (path, enabled)) in prefs.textmate_bundles.iter().enumerate() {
            let selected = self.bundles.selected.as_ref() == Some(path);
            let status = self.bundles.preview.get(path).or_else(|| root.textmate.entries.get(path));
            let title = status
                .and_then(|item| item.as_ref().ok())
                .map(|bundle| bundle.name.clone())
                .unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned());
            let path_target = path.clone();
            let toggled = path.clone();
            let remove = path.clone();
            let mut info = column().flex_1().child(div().truncate().child(title)).child(
                div()
                    .truncate()
                    .text_size(px(ui::small()))
                    .text_color(rgb(if selected { p.fg } else { ui::secondary() }))
                    .child(path.display().to_string()),
            );
            if let Some(Err(error)) = status {
                info = info.child(div().text_size(px(ui::small())).text_color(rgb(p.error)).child(error.message()));
            }
            list = list.child(
                row()
                    .id(("textmate-entry", index))
                    .mx(px(4.))
                    .mt(px(3.))
                    .px(px(5.))
                    .gap_2()
                    .min_h(px(46.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(p.hover)))
                    .when(selected, |d| d.bg(rgb(p.selection)))
                    .child(
                        row()
                            .id(("textmate-check", index))
                            .w(px(20.))
                            .h(px(24.))
                            .justify_center()
                            .child(ui::checkbox(*enabled))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &mut this.preferences {
                                    if let Some(flag) = d.draft.preferences.textmate_bundles.get_mut(&toggled) {
                                        *flag = !*flag;
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(info)
                    .child(
                        ui::action(("textmate-remove", index), "icons/close.svg", tr("tmRemove"), false).on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(d) = &mut this.preferences {
                                    d.bundles.remove = Some(remove.clone());
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }
                            },
                        )),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.bundles.selected = Some(path_target.clone());
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    })),
            );
        }
        list = list
            .child(row().mt(px(4.)).h(px(26.)).bg(rgb(p.button)).px(px(10.)).child(label("tmBuiltin")))
            .child(line());
        for (index, profile) in textmate::builtins().iter().enumerate() {
            let enabled = !prefs.textmate_disabled.contains(&profile.id);
            list = list.child(
                row()
                    .id(("bundled-syntax", index))
                    .h(px(ui::form_row() + 3.))
                    .mx(px(4.))
                    .mt(px(2.))
                    .px(px(7.))
                    .gap_2()
                    .rounded(px(4.))
                    .hover(move |s| s.bg(rgb(p.hover)))
                    .cursor_pointer()
                    .child(ui::checkbox(enabled))
                    .child(profile.name.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            let disabled = &mut d.draft.preferences.textmate_disabled;
                            if enabled {
                                disabled.insert(profile.id.clone());
                            } else {
                                disabled.remove(&profile.id);
                            }
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    })),
            );
        }
        body = body.child(list);
        if let Some(selected) = self.bundles.selected.as_ref() {
            if let Some(Ok(bundle)) = self.bundles.preview.get(selected).or_else(|| root.textmate.entries.get(selected)) {
                let (profiles, rules, snippets) = bundle.counts();
                body = body.child(div().text_size(px(ui::small())).text_color(rgb(ui::secondary())).child(format!(
                    "{profiles} {} · {rules} {} · {snippets} {} · {} {}",
                    tr(if profiles == 1 { "tmLanguage" } else { "tmLanguages" }),
                    tr(if rules == 1 { "tmRule" } else { "tmRules" }),
                    tr(if snippets == 1 { "tmSnippet" } else { "tmSnippets" }),
                    bundle.skipped,
                    tr("tmSkipped")
                )));
            }
        }
        body.child(note("tmExplain")).child(
            row()
                .gap_3()
                .child(visit("templateLanguages", "templateLanguages", cx))
                .child(visit("plugins", "plugins", cx)),
        )
    }
}
