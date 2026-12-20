//! Quick List editing and Presentation Assistant options.
use super::*;

const SIZES: [&str; 3] = ["presentSmall", "presentMedium", "presentLarge"];
const POSITIONS: [&str; 6] = ["presentTL", "presentTC", "presentTR", "presentBL", "presentBC", "presentBR"];

impl Dialog {
    pub(super) fn presentation_page(&self, body: Div, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let option = |key, choice: Choice| {
            row()
                .gap(px(8.))
                .child(label(key).w(px(100.)))
                .child(choice.disabled(!o.presentation).render(cx))
        };
        body.child(check("presentOn", o.presentation, |s, v| s.preferences.presentation = v, cx))
            .child(option(
                "presentSize",
                Choice::new(
                    "presentSize",
                    tr(SIZES[o.presentation_size as usize]),
                    160.,
                    SIZES.map(tr),
                    |s, v| {
                        if let Some(i) = SIZES.iter().position(|key| tr(key) == v) {
                            s.preferences.presentation_size = i as u8;
                        }
                    },
                ),
            ))
            .child(
                option(
                    "presentDuration",
                    Choice::new("presentDuration", o.presentation_seconds, 76., 1..=10, |s, v| {
                        if let Ok(seconds) = v.parse() {
                            s.preferences.presentation_seconds = seconds;
                        }
                    }),
                )
                .child(label("presentSeconds")),
            )
            .child(option(
                "presentPosition",
                Choice::new(
                    "presentPosition",
                    tr(POSITIONS[o.presentation_position as usize]),
                    160.,
                    POSITIONS.map(tr),
                    |s, v| {
                        if let Some(i) = POSITIONS.iter().position(|key| tr(key) == v) {
                            s.preferences.presentation_position = i as u8;
                        }
                    },
                ),
            ))
            .child(heading("presentMaps").mt(px(14.)))
            .child(
                row()
                    .gap(px(8.))
                    .child(label("presentMain").w(px(100.)))
                    .child(visit("keymap", "keyboard", cx)),
            )
            .child(heading("presentPreview").mt(px(14.)))
            .child(row().py(px(12.)).justify_center().child(presentation::badge(
                "project",
                o.keymap.shortcut("project").unwrap_or_default(),
                o.presentation_size,
            )))
    }

    pub(super) fn quick_page(&self, body: Div, cx: &Context<RootView>) -> Div {
        let keys = &self.draft.preferences.quick_actions;
        let p = ui::palette();
        let mut list = column()
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(4.))
            .bg(rgb(p.bg))
            .p(px(4.));
        for (i, id) in keys.iter().enumerate() {
            let name = shell_menu::quick_keys().find(|k| *k == id).map(ui::message).unwrap_or(id);
            let mut line = row()
                .h(px(28.))
                .rounded(px(3.))
                .px(px(5.))
                .hover(move |d| d.bg(rgb(p.inactive)))
                .child(div().w(px(26.)).text_color(rgb(p.muted)).child((i + 1).to_string()))
                .child(div().flex_1().truncate().child(name.to_string()));
            for (key, icon, allowed) in [
                ("quickUp", "icons/chevronUp.svg", i > 0),
                ("quickDown", "icons/chevronDown.svg", i + 1 < keys.len()),
                ("quickRemove", "icons/close.svg", true),
            ] {
                let button = ui::action((key, i), icon, tr(key), false);
                line = line.child(if allowed {
                    button.on_click(cx.listener(move |this, _, _, cx| {
                        let Some(d) = &mut this.preferences else { return };
                        let actions = &mut d.draft.preferences.quick_actions;
                        match key {
                            "quickUp" => actions.swap(i, i - 1),
                            "quickDown" => actions.swap(i, i + 1),
                            _ => {
                                actions.remove(i);
                            }
                        }
                        cx.notify();
                    }))
                } else {
                    button.opacity(0.3)
                });
            }
            list = list.child(line);
        }
        if keys.is_empty() {
            list = list.child(note("quickEmpty").p_2());
        }
        let root = cx.weak_entity();
        let available = shell_menu::quick_keys()
            .filter(|key| !keys.iter().any(|id| id == key))
            .collect::<Vec<_>>();
        let add = shell::trigger("quick-add", tr("quickAdd"))
            .child(ui::icon("icons/add.svg"))
            .child(tr("quickAdd"))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.min_w(px(200.)).scrollable(true).max_h(px(300.));
                for &key in &available {
                    let owner = root.clone();
                    menu = menu.item(Item::new(ui::message(key)).on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            let Some(d) = &mut this.preferences else { return };
                            let actions = &mut d.draft.preferences.quick_actions;
                            if actions.len() < 12 && !actions.iter().any(|k| k == key) {
                                actions.push(key.to_owned());
                                cx.notify();
                            }
                        });
                    }));
                }
                menu
            });
        body.child(self.field("quickName"))
            .child(row().gap(px(8.)).child(note("quickOpen")).when_some(
                self.draft.preferences.keymap.shortcut("quick.list").filter(|v| !v.is_empty()),
                |el, text| el.child(div().text_color(rgb(p.muted)).child(format!("({text})"))),
            ))
            .child(
                row()
                    .gap(px(8.))
                    .child(label("quickActions"))
                    .child(spacer())
                    .when(keys.len() < 12, |d| d.child(add))
                    .when(keys.len() >= 12, |d| d.child(note("quickLimit"))),
            )
            .child(list)
            .child(row().child(visit("keymap", "keymap", cx)))
    }
}
