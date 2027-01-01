//! Keyboard shortcuts for native workspace actions.
use super::*;
use rebased_core::keymap::{self as keys, Keymap};

const GROUPS: &[(&str, &[&str])] = &[
    ("keyGeneral", &["settings", "quick.list", "menu.find.action", "search.files"]),
    ("keyWindows", &["project", "commit", "log", "terminal"]),
    ("keyEditor", &["project.save", "menu.close", "menu.reload"]),
    ("keyNavigate", &["nav.back", "nav.forward", "nav.goto"]),
    (
        "diff",
        &[
            "diff.find",
            "diff.find.next",
            "diff.find.previous",
            "diff.next",
            "diff.previous",
            "diff.file.previous",
            "diff.file.next",
            "diff.settings",
            "diff.edit",
            "diff.toggle",
            "merge.left",
            "merge.right",
            "merge.focus",
        ],
    ),
    (
        "vcs",
        &["changes.diff", "commit.editor", "commit.amend", "push", "menu.update", "log.filter"],
    ),
];

fn title(id: &'static str) -> &'static str {
    match id {
        "settings" => tr("showSettings"),
        "project" => tr("showProject"),
        "commit" => tr("showCommit"),
        "log" => tr("showGit"),
        "terminal" => tr("showTerminal"),
        "search.files" => tr("keyFiles"),
        "menu.reload" => tr("keyReload"),
        _ => ui::message(id),
    }
}

fn filter_matches(map: &Keymap, query: &str, id: &'static str, group: &'static str) -> bool {
    if query.is_empty() {
        return true;
    }
    let text = format!("{} {} {} {}", tr(group), title(id), map.shortcut(id).unwrap_or_default(), id)
        .to_lowercase()
        .replace('+', " ");
    query.split(|c: char| c == '+' || c.is_whitespace()).all(|part| text.contains(part))
}

#[derive(Default)]
pub(super) struct State {
    filter: Option<Search>,
    query: String,
    focus: Option<gpui::FocusHandle>,
    selected: Option<&'static str>,
    collapsed: HashSet<&'static str>,
    scroll: ScrollHandle,
    wheel: wheel::Wheel,
    capture: Option<Capture>,
}

struct Capture {
    id: &'static str,
    chord: Option<String>,
    invalid: bool,
}

#[derive(Clone, Copy)]
struct Row {
    group: &'static str,
    action: Option<&'static str>,
}

impl State {
    fn rows(&self, map: &Keymap) -> Vec<Row> {
        let mut rows = Vec::new();
        for &(group, ids) in GROUPS {
            let shown = ids
                .iter()
                .copied()
                .filter(|id| filter_matches(map, &self.query, id, group))
                .collect::<Vec<_>>();
            if shown.is_empty() {
                continue;
            }
            rows.push(Row { group, action: None });
            if !self.collapsed.contains(group) || !self.query.is_empty() {
                rows.extend(shown.into_iter().map(|id| Row { group, action: Some(id) }));
            }
        }
        rows
    }

    fn focused(&self, window: &Window) -> bool {
        self.focus.as_ref().is_some_and(|f| f.is_focused(window))
    }

    pub(super) fn active(&self) -> bool {
        self.capture.is_some()
    }

    pub(super) fn typing(&self, window: &Window, cx: &App) -> bool {
        self.filter
            .as_ref()
            .is_some_and(|s| s.state.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(super) fn sync(&mut self, window: &mut Window, cx: &mut Context<RootView>) {
        if self.filter.is_some() {
            return;
        }
        self.focus = Some(cx.focus_handle());
        self.selected = Some("settings");
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(tr("keyFilter")));
        let sub = cx.subscribe(&state, |this, field, ev: &InputEvent, cx| {
            if let Some(d) = &mut this.preferences {
                if matches!(ev, InputEvent::Change) {
                    let k = &mut d.shortcuts;
                    k.query = field.read(cx).value().trim().to_lowercase();
                    k.selected = k.rows(&d.draft.preferences.keymap).iter().find_map(|r| r.action);
                    k.scroll.scroll_to_item(0);
                }
                cx.notify();
            }
        });
        self.filter = Some(Search { state, _sub: sub });
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<RootView>) {
        if let Some(f) = &self.focus {
            window.focus(f, cx);
        }
    }
}

impl Dialog {
    fn edit_shortcut(&mut self, id: &'static str, reset: bool, window: &mut Window, cx: &mut Context<RootView>) {
        let Some(binding) = keys::lookup(id) else { return };
        self.shortcuts.selected = Some(id);
        self.shortcuts.focus(window, cx);
        let map = &mut self.draft.preferences.keymap;
        if !reset || !map.assign(id, binding.shortcut, false) {
            self.shortcuts.capture = Some(Capture {
                id,
                chord: reset.then(|| binding.shortcut.to_owned()),
                invalid: false,
            });
        }
        cx.notify();
    }

    fn remove_shortcut(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<RootView>) {
        self.draft.preferences.keymap.assign(id, "", false);
        self.shortcuts.focus(window, cx);
        cx.notify();
    }

    fn finish_shortcut(&mut self, accept: bool, replace: bool, window: &mut Window, cx: &mut Context<RootView>) {
        let Some(capture) = &self.shortcuts.capture else { return };
        if accept {
            let Some(chord) = capture.chord.as_deref() else { return };
            if !self.draft.preferences.keymap.assign(capture.id, chord, replace) {
                return;
            }
        }
        self.shortcuts.capture = None;
        self.shortcuts.focus(window, cx);
        cx.notify();
    }
}

impl RootView {
    pub(crate) fn keymap_capture(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = &mut self.preferences else { return false };
        if d.page != "keymap" {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if let Some(capture) = &mut d.shortcuts.capture {
            match key {
                "escape" => d.finish_shortcut(false, false, window, cx),
                "enter" => d.finish_shortcut(true, m.secondary(cx) && !m.alt && !m.shift, window, cx),
                "control" | "alt" | "shift" | "platform" | "cmd" | "super" | "win" => {}
                _ => {
                    capture.chord = keys::chord(m.secondary(cx), m.alt, m.shift, key).filter(|s| keys::allowed(capture.id, s));
                    capture.invalid = capture.chord.is_none();
                }
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        let in_filter = d.shortcuts.typing(window, cx);
        if in_filter && key == "escape" && !d.shortcuts.query.is_empty() {
            if let Some(s) = &d.shortcuts.filter {
                s.state.update(cx, |input, cx| input.set_value("", window, cx));
            }
            d.shortcuts.query.clear();
            d.shortcuts.selected = d.shortcuts.rows(&d.draft.preferences.keymap).iter().find_map(|row| row.action);
            d.shortcuts.scroll.scroll_to_item(0);
        } else if in_filter && !matches!(key, "up" | "down" | "enter" | "escape" | "tab") && !(key == "f" && m.secondary(cx)) {
            return false;
        } else if d.shortcuts.focused(window) || in_filter {
            let rows = d.shortcuts.rows(&d.draft.preferences.keymap);
            let actions = rows
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.action.map(|id| (i, id)))
                .collect::<Vec<_>>();
            let position = actions.iter().position(|(_, id)| Some(*id) == d.shortcuts.selected).unwrap_or(0);
            match key {
                "up" | "down" | "home" | "end" if !actions.is_empty() => {
                    let last = actions.len() - 1;
                    let next = match key {
                        "home" => 0,
                        "end" => last,
                        "up" => position.saturating_sub(1),
                        _ if in_filter => position,
                        _ => (position + 1).min(last),
                    };
                    let (row, id) = actions[next];
                    d.shortcuts.selected = Some(id);
                    d.shortcuts.scroll.scroll_to_item(row);
                    d.shortcuts.focus(window, cx);
                }
                "enter" | "delete" | "backspace" if !actions.is_empty() => {
                    let id = actions[position].1;
                    if key == "enter" {
                        d.edit_shortcut(id, false, window, cx);
                    } else {
                        d.remove_shortcut(id, window, cx);
                    }
                }
                _ => return false,
            }
        } else {
            return false;
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }
}

fn keycap(label: &str) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(rgb(ui::button_bg()))
        .border_1()
        .border_color(rgb(ui::palette().outline))
        .text_color(rgb(ui::fg()))
        .text_size(px(ui::small()))
        .child(label.to_owned())
}

impl Dialog {
    pub(super) fn shortcut_prompt(&self, cx: &Context<RootView>) -> Div {
        let Some(edit) = &self.shortcuts.capture else { return div() };
        let p = ui::palette();
        let map = &self.draft.preferences.keymap;
        let conflict = edit.chord.as_deref().and_then(|text| map.conflict(edit.id, text));
        let mut form = column()
            .w(px(446.))
            .max_w(gpui::relative(0.98))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(8.))
            .shadow_lg()
            .gap(px(12.))
            .p(px(16.))
            .child(label("keyDialog").font_weight(FontWeight::SEMIBOLD))
            .child(row().gap(px(8.)).child(label("keyAction")).child(title(edit.id)))
            .child(
                row()
                    .h(px(36.))
                    .w_full()
                    .px(px(10.))
                    .rounded(px(4.))
                    .bg(rgb(p.panel))
                    .border_1()
                    .border_color(rgb(p.accent))
                    .map(|el| {
                        if let Some(v) = &edit.chord {
                            el.child(keycap(v))
                        } else {
                            el.child(note("keyPress"))
                        }
                    }),
            );
        if let Some(other) = conflict {
            form = form
                .child(
                    row()
                        .gap_1()
                        .child(label("keyConflict"))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title(other))),
                )
                .child(note("keyReassignHint").whitespace_normal());
        } else if edit.invalid {
            form = form.child(note("keyInvalid").text_color(rgb(p.error)).whitespace_normal());
        } else {
            form = form.child(note("keyHint").whitespace_normal());
        }
        let save = if edit.chord.is_some() {
            ui::button("key-accept", tr(if conflict.is_some() { "keyReassign" } else { "ok" }), true)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(d) = &mut this.preferences {
                        d.finish_shortcut(true, conflict.is_some(), window, cx);
                    }
                }))
                .into_any_element()
        } else {
            ui::disabled_button(tr("ok")).into_any_element()
        };
        let actions = row()
            .justify_end()
            .gap(px(8.))
            .child(save)
            .child(
                ui::button("key-cancel", tr("cancel"), false).on_click(cx.listener(|this, _, window, cx| {
                    if let Some(d) = &mut this.preferences {
                        d.finish_shortcut(false, false, window, cx);
                    }
                })),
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

    pub(super) fn keymap_page(&self, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let state = &self.shortcuts;
        let map = &self.draft.preferences.keymap;
        let rows = state.rows(map);
        let chosen = state.selected.filter(|id| rows.iter().any(|r| r.action == Some(*id)));
        let header = row()
            .gap(px(9.))
            .h(px(28.))
            .child(label("keyProfile"))
            .child(
                row()
                    .w(px(176.))
                    .h(px(28.))
                    .px(px(9.))
                    .rounded(px(4.))
                    .bg(rgb(p.button))
                    .border_1()
                    .border_color(rgb(p.outline))
                    .child(tr(if map.modified() { "keyCustom" } else { "keyDefault" })),
            )
            .when(map.modified(), |el| {
                el.child(
                    row()
                        .id("key-reset-all")
                        .cursor_pointer()
                        .text_color(rgb(ui::link()))
                        .child(tr("restore"))
                        .hover(|s| s.underline())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.draft.preferences.keymap = Default::default();
                                d.shortcuts.focus(window, cx);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(spacer())
            .child(visit("quickLists", "quickLists", cx));
        let filter = row().gap(px(8.)).when_some(state.filter.as_ref(), |el, field| {
            el.child(div().flex_1().min_w_0().child(ui::field(
                Input::new(&field.state).aria_label(tr("keyFilter")).cleanable(true),
                m::FIELD,
            )))
        });
        let mut list = column()
            .id("keymap-tree")
            .size_full()
            .track_scroll(&state.scroll)
            .overflow_y_scroll()
            .when_some(state.focus.as_ref(), |el, f| el.track_focus(f).tab_index(0));
        if rows.is_empty() {
            list = list.child(note("keyNoActions").p(px(14.)));
        }
        for (i, r) in rows.into_iter().enumerate() {
            let group = r.group;
            if let Some(id) = r.action {
                let selected = chosen == Some(id);
                let text = map.shortcut(id).unwrap_or_default();
                let edited = keys::lookup(id).is_some_and(|b| b.shortcut != text);
                list = list.child(
                    row()
                        .id(("keymap-action", i))
                        .h(px(ui::settings_row().max(26.)))
                        .px(px(17.))
                        .pl(px(37.))
                        .gap(px(9.))
                        .when(selected, |el| el.bg(rgb(p.selection)))
                        .when(!selected, |el| el.hover(|s| s.bg(rgb(p.hover))))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .when(edited && !selected, |el| el.text_color(rgb(ui::link())))
                                .child(title(id)),
                        )
                        .when(!text.is_empty(), |el| el.child(keycap(text)))
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.shortcuts.selected = Some(id);
                                d.shortcuts.focus(window, cx);
                                if ev.click_count() == 2 {
                                    d.edit_shortcut(id, false, window, cx);
                                }
                            }
                            cx.notify();
                        })),
                );
            } else {
                let open = !state.collapsed.contains(group) || !state.query.is_empty();
                list = list.child(
                    row()
                        .id(("keymap-group", i))
                        .h(px(ui::settings_row()))
                        .pl(px(6.))
                        .gap(px(3.))
                        .child(ui::icon(if open { "icons/chevronDown.svg" } else { "icons/chevronRight.svg" }))
                        .child(label(group).font_weight(FontWeight::SEMIBOLD))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(d) = &mut this.preferences {
                                let k = &mut d.shortcuts;
                                if k.query.is_empty() {
                                    if !k.collapsed.remove(group) {
                                        k.collapsed.insert(group);
                                    }
                                    let rows = k.rows(&d.draft.preferences.keymap);
                                    if !rows.iter().any(|r| r.action.is_some() && r.action == k.selected) {
                                        k.selected = rows.iter().find_map(|r| r.action);
                                    }
                                }
                                k.focus(window, cx);
                            }
                            cx.notify();
                        })),
                );
            }
        }
        let mut buttons = row().h(px(28.)).gap(px(8.));
        if let Some(id) = chosen {
            let assigned = map.shortcut(id).is_some_and(|v| !v.is_empty());
            let modified = keys::lookup(id).is_some_and(|b| map.shortcut(id) != Some(b.shortcut));
            buttons = buttons
                .child(
                    ui::button("key-change", tr("keyChange"), false).on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.edit_shortcut(id, false, window, cx);
                        }
                    })),
                )
                .when(assigned, |el| {
                    el.child(
                        ui::button("key-remove", tr("keyRemove"), false).on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.remove_shortcut(id, window, cx);
                            }
                        })),
                    )
                })
                .when(modified, |el| {
                    el.child(
                        ui::button("key-reset", tr("reset"), false).on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.edit_shortcut(id, true, window, cx);
                            }
                        })),
                    )
                });
        }
        column()
            .px(px(16.))
            .pt(px(12.))
            .pb_2()
            .gap(px(10.))
            .flex_none()
            .child(header)
            .child(filter)
            .child(
                div()
                    .relative()
                    .h(px(382.))
                    .border_1()
                    .border_color(rgb(p.outline))
                    .flex_none()
                    .child(list)
                    .child(state.wheel.layer(&state.scroll))
                    .child(Scrollbar::vertical(&state.scroll)),
            )
            .child(buttons)
            .child(note("keyHelp"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_keymap_filter_matches_action_names_and_current_shortcuts() {
        let mut map = Keymap::default();
        let mut k = State::default();
        let rows = k.rows(&map);
        let actions = rows.iter().filter_map(|r| r.action).collect::<HashSet<_>>();
        assert_eq!(actions.len(), keys::BINDINGS.len());
        for b in keys::BINDINGS {
            assert!(actions.contains(b.id));
            assert_ne!(title(b.id), b.id);
        }
        k.collapsed.insert("keyWindows");
        assert!(!k.rows(&map).iter().any(|r| r.action == Some("project")));
        k.query = "alt+1".into();
        assert!(k.rows(&map).iter().any(|r| r.action == Some("project")));
        assert!(map.assign("project", "F11", false));
        assert!(!k.rows(&map).iter().any(|r| r.action == Some("project")));
        k.query = "f11".into();
        assert_eq!(k.rows(&map).iter().filter_map(|r| r.action).collect::<Vec<_>>(), ["project"]);
        k.query = "settings".into();
        assert!(k.rows(&map).iter().any(|r| r.action == Some("settings")));
    }
}
