use super::*;

#[derive(Clone, Copy)]
enum Toggle {
    Case,
    Words,
    Regex,
    Within,
}

impl Find {
    fn status(&self, cx: &App) -> (String, bool) {
        let query = self.input.read(cx).value();
        if query.is_empty() {
            return (String::new(), false);
        }
        if self.task.is_some() {
            return (tr("search.busy").into(), false);
        }
        if self.options.regex && query.chars().all(|c| c == '|') {
            return (tr("diff.find.vague").into(), false);
        }
        if self.invalid {
            return (tr("diff.find.invalid").into(), true);
        }
        let Some(i) = self.current else {
            return (tr("diff.find.empty").into(), true);
        };
        let count = self.matches.hits.len().to_string();
        if self.matches.truncated {
            return (format!("{count}+"), false);
        }
        (
            tr("diff.find.result").replace("{0}", &(i + 1).to_string()).replace("{1}", &count),
            false,
        )
    }

    fn toggle(&self, view: &Rc<Viewer>, which: Toggle, cx: &Context<RootView>) -> AnyElement {
        let (name, icon, active) = match which {
            Toggle::Case => ("case", "icons/matchCase.svg", self.options.case),
            Toggle::Words => ("diff.find.words", "icons/exactWords.svg", self.options.words),
            Toggle::Regex => ("regex", "icons/regex.svg", self.options.regex),
            Toggle::Within => ("diff.find.selection", "icons/inSelection.svg", self.options.within),
        };
        if matches!(which, Toggle::Within) && self.original.is_none_or(|s| s.anchor == s.head) {
            return toolbar::disabled_at(icon, 24.);
        }
        let view = view.clone();
        ui::action(name, icon, tr(name), active)
            .aria_label(tr(name))
            .size(px(24.))
            .on_click(cx.listener(move |_, _, window, cx| {
                let Some(data) = view.current() else { return };
                let mut state = view.find.borrow_mut();
                let Some(find) = state.as_mut() else { return };
                let value = match which {
                    Toggle::Case => &mut find.options.case,
                    Toggle::Words => &mut find.options.words,
                    Toggle::Regex => &mut find.options.regex,
                    Toggle::Within => &mut find.options.within,
                };
                *value = !*value;
                find.options.all = false;
                find.search(&view, &data, cx);
                find.input.update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
            }))
            .into_any_element()
    }
}

impl RootView {
    pub(in crate::commit_diff) fn diff_find_bar(&self, doc: &Document, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = &doc.view;
        let mut state = view.find.borrow_mut();
        let find = state.as_mut().filter(|f| f.visible)?;
        if !find.same_page(&doc.layout) {
            find.reset_scope(view, &doc.layout);
            find.search(view, &doc.layout, cx);
        } else if find.expanding {
            find.reveal(view, &doc.layout);
        }
        let source = doc.source;
        let paged = source == Source::Log && self.git.diff_page.is_some();
        let width = f32::from(view.bounds.get().size.width);
        let compact = width < 410.;
        let tiny = width < 220.;
        let button = if tiny { 20. } else { metrics::LOG_ROW };
        let keys = view.clone();
        let toggles = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .child(find.toggle(view, Toggle::Case, cx))
                .child(find.toggle(view, Toggle::Words, cx))
                .child(find.toggle(view, Toggle::Regex, cx))
        };
        let (status, error) = find.status(cx);
        let field = ui::field(
            Input::new(&find.input)
                .when(width >= 164., |input| input.prefix(ui::icon("icons/search.svg")))
                .when(!compact, |input| input.suffix(toggles()))
                .when(error, |input| input.text_color(rgb(ui::palette().find_error)))
                .cleanable(true),
            metrics::CONTROL,
        );
        let mut row = div()
            .id("diff-find")
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(if tiny { 1. } else { 3. }))
            .px(px(if tiny { 4. } else { 8. }))
            .py(px(4.))
            .bg(rgb(ui::panel()))
            .border_b_1()
            .border_color(rgb(ui::border()))
            .capture_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let mods = event.keystroke.modifiers;
                if !matches!(key, "up" | "down") || mods.shift || mods.alt || mods.secondary(cx) || ui::popup_open(window) {
                    return;
                }
                if keys
                    .find
                    .borrow()
                    .as_ref()
                    .is_some_and(|f| f.input.read(cx).focus_handle(cx).is_focused(window))
                {
                    keys.step_find(key == "down", window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, _| this.select_diff(source)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .w(px((width - 249.).clamp(172., 466.)))
                    .when(compact, |el| el.w_full())
                    .child(field),
            )
            .when(compact, |row| row.child(toggles()))
            .child(
                div()
                    .px(px(5.))
                    .min_w_0()
                    .max_w(px((width - 24.).max(40.)))
                    .truncate()
                    .text_color(rgb(if error { ui::palette().find_status } else { ui::muted() }))
                    .child(status),
            );
        if find.matches.truncated {
            let view = view.clone();
            row = row.child(
                ui::interactive("diff-find-all")
                    .text_color(rgb(ui::link()))
                    .aria_label(tr("diff.find.highlight"))
                    .child(tr("diff.find.highlight"))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let Some(data) = view.current() else { return };
                        if let Some(find) = view.find.borrow_mut().as_mut() {
                            find.options.all = true;
                            find.search(&view, &data, cx);
                            find.input.update(cx, |input, cx| input.focus(window, cx));
                            cx.notify();
                        }
                    })),
            );
        }
        let mut nav = div()
            .flex()
            .items_center()
            .flex_1()
            .min_w(px(if tiny { 87. } else { 114. }))
            .gap(px(if tiny { 1. } else { 3. }));
        for (forward, name, icon) in [
            (false, "diff.find.previous", "icons/up.svg"),
            (true, "diff.find.next", "icons/down.svg"),
        ] {
            if find.matches.hits.is_empty() {
                nav = nav.child(toolbar::disabled_at(icon, button));
                continue;
            }
            let view = view.clone();
            nav = nav.child(
                ui::action(name, icon, self.shortcut_tip(name, name), false)
                    .size(px(button))
                    .aria_label(tr(name))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        if let Some(data) = view.current() {
                            if let Some(find) = view.find.borrow_mut().as_mut() {
                                find.navigate(&view, &data, forward);
                                find.input.update(cx, |input, cx| input.focus(window, cx));
                                cx.notify();
                            }
                        }
                    })),
            );
        }
        let close = view.clone();
        if paged {
            row = row.child(div().min_w_0().truncate().text_color(rgb(ui::muted())).child(tr("diff.find.page")));
        }
        Some(
            row.child(
                nav.child(find.toggle(view, Toggle::Within, cx))
                    .child(div().flex_1().min_w_0())
                    .child(
                        ui::action("diff-find-close", "icons/close.svg", tr("close"), false)
                            .size(px(button))
                            .aria_label(tr("close"))
                            .on_click(cx.listener(move |_, _, window, cx| close.close_find(window, cx))),
                    ),
            )
            .into_any_element(),
        )
    }
}
