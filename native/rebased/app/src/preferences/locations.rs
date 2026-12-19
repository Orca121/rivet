//! Project path variables and trusted folders edited in the Settings draft.
use super::*;
use rebased_core::locations::{canonical_folder, valid_folder, valid_variable};

pub(super) struct Editor {
    name: Option<Entity<InputState>>,
    folder: Entity<InputState>,
    original: Option<String>,
    error: Option<&'static str>,
}

impl RootView {
    fn edit_location(&mut self, original: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else { return };
        let variable = d.page == "paths";
        let key = original.as_deref().unwrap_or_default();
        let path = if variable {
            d.draft
                .preferences
                .locations
                .variables
                .get(key)
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        } else {
            key.to_owned()
        };
        let name = variable.then(|| cx.new(|cx| InputState::new(window, cx).default_value(key.to_string())));
        let folder = cx.new(|cx| InputState::new(window, cx).default_value(path));
        name.as_ref().unwrap_or(&folder).update(cx, |v, cx| v.focus(window, cx));
        d.directory = Some(Editor {
            name,
            folder,
            original,
            error: None,
        });
        cx.notify();
    }

    pub(super) fn finish_location(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else { return };
        let Some(editor) = d.directory.as_mut() else { return };
        if save {
            if let Err(error) = editor.record(&mut d.draft, cx) {
                editor.error = Some(error);
                cx.notify();
                return;
            }
        }
        d.directory = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }
}

impl Editor {
    fn record(&self, draft: &mut Settings, cx: &App) -> Result<(), &'static str> {
        let locations = &mut draft.preferences.locations;
        let value = self.folder.read(cx).value();
        let path = Path::new(value.trim());
        if !valid_folder(path) {
            return Err("pathInvalid");
        }
        if let Some(input) = &self.name {
            let name = input.read(cx).value();
            let name = name.trim();
            if !valid_variable(name) {
                return Err("pathInvalidName");
            }
            if self.original.as_deref() != Some(name) && locations.variables.contains_key(name) {
                return Err("pathUsed");
            }
            if let Some(old) = &self.original {
                locations.variables.remove(old);
            }
            locations.variables.insert(name.to_owned(), path.to_owned());
        } else {
            let path = canonical_folder(path).ok_or("pathMissing")?;
            let old = self.original.as_deref().map(Path::new);
            if old != Some(&path) && locations.trusted.contains(&path) {
                return Err("trustUsed");
            }
            if let Some(old) = old {
                locations.trusted.remove(old);
            }
            locations.trusted.insert(path);
        }
        Ok(())
    }

    pub(super) fn overlay(&self, cx: &Context<RootView>) -> Div {
        let title = match (self.name.is_some(), self.original.is_some()) {
            (true, false) => "pathNew",
            (true, true) => "pathEdit",
            (false, false) => "trustNew",
            (false, true) => "trustEdit",
        };
        let value = if self.name.is_some() { "pathValueLabel" } else { "pathLocation" };
        let p = ui::palette();
        let form = column()
            .w(px(490.))
            .max_w(gpui::relative(0.95))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(8.))
            .p(px(16.))
            .gap(px(12.))
            .shadow_lg()
            .child(label(title).font_weight(FontWeight::SEMIBOLD))
            .when_some(self.name.as_ref(), |form, field| {
                form.child(
                    row().child(label("pathLabel").w(px(75.))).child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(ui::field(Input::new(field).aria_label(tr("pathLabel")), m::FIELD)),
                    ),
                )
            })
            .child(
                row()
                    .child(label(value).w(px(75.)))
                    .child(super::super::directory_input(&self.folder, tr(value), cx)),
            )
            .when_some(self.error, |el, key| el.child(label(key).text_color(rgb(p.error))))
            .child(
                row()
                    .justify_end()
                    .gap_2()
                    .child(
                        ui::button("location-ok", tr("ok"), true).on_click(cx.listener(|this, _, w, cx| this.finish_location(true, w, cx))),
                    )
                    .child(
                        ui::button("location-cancel", tr("cancel"), false)
                            .on_click(cx.listener(|this, _, w, cx| this.finish_location(false, w, cx))),
                    ),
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
    }
}

impl Dialog {
    pub(super) fn locations_page(&self, body: Div, cx: &Context<RootView>) -> Div {
        let vars = self.page == "paths";
        let p = ui::palette();
        let (add, edit, remove, empty) = if vars {
            ("pathNew", "pathEdit", "pathRemove", "pathEmpty")
        } else {
            ("trustNew", "trustEdit", "trustRemove", "trustEmpty")
        };
        let loc = &self.draft.preferences.locations;
        let entries: Vec<_> = if vars {
            loc.variables.iter().map(|(k, v)| (k.clone(), v.display().to_string())).collect()
        } else {
            loc.trusted.iter().map(|v| (v.display().to_string(), String::new())).collect()
        };
        let mut list = column()
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(4.))
            .min_h(px(264.))
            .child(
                row().h(px(32.)).px(px(4.)).child(
                    ui::action("add-location", "icons/add.svg", tr(add), false)
                        .on_click(cx.listener(|this, _, w, cx| this.edit_location(None, w, cx))),
                ),
            )
            .child(line())
            .when(vars, |d| {
                d.child(
                    row()
                        .px(px(9.))
                        .bg(rgb(p.button))
                        .h(px(26.))
                        .child(label("pathName").w(px(162.)))
                        .child(label("pathValue")),
                )
                .child(line())
            })
            .when(entries.is_empty(), |el| {
                el.child(row().h(px(184.)).justify_center().child(note(empty)))
            });
        for (i, (key, val)) in entries.into_iter().enumerate() {
            let old = key.clone();
            list = list.child(
                row()
                    .h(px(28.))
                    .px(px(8.))
                    .hover(move |d| d.bg(rgb(p.inactive)))
                    .child(
                        div()
                            .truncate()
                            .when(vars, |el| el.w(px(162.)).flex_none())
                            .when(!vars, |el| el.flex_1())
                            .child(key.clone()),
                    )
                    .when(vars, |d| d.child(div().flex_1().truncate().child(val)))
                    .child(
                        ui::interactive(("edit-location", i))
                            .h(px(24.))
                            .px_2()
                            .text_color(rgb(ui::link()))
                            .child(tr("editLocation"))
                            .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tr(edit)).build(w, cx))
                            .on_click(cx.listener(move |this, _, w, cx| this.edit_location(Some(old.clone()), w, cx))),
                    )
                    .child(
                        ui::action(("remove-location", i), "icons/close.svg", tr(remove), false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(d) = &mut this.preferences {
                                    let loc = &mut d.draft.preferences.locations;
                                    if vars {
                                        loc.variables.remove(&key);
                                    } else {
                                        loc.trusted.remove(Path::new(&key));
                                    }
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            );
        }
        body.child(note(if vars { "pathGuide" } else { "trustGuide" }))
            .child(list)
            .when(vars, |el| {
                el.child(note("pathBuiltins")).child(row().child(visit("terminal", "terminal", cx)))
            })
    }
}
