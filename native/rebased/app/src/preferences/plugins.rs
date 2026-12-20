//! Installed integrations and per-project requirements.
use super::*;
use gpui::component::Disableable;
use integrations::{Integration, Requirement};
use rebased_core::settings::Preferences;

fn change(cx: &Context<RootView>, item: Integration, enabled: bool) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + use<> {
    let root = cx.weak_entity();
    move |_, window, cx| {
        let _ = root.update(cx, |this, cx| {
            if let Some(d) = &mut this.preferences {
                item.set_enabled(&mut d.draft.preferences, enabled);
                d.plugin = item;
            }
            window.focus(&this.focus_handle, cx);
            cx.notify();
        });
    }
}

fn matches(item: Integration, term: &str) -> bool {
    let text = format!("{} {} {}", tr(item.page()), item.id(), tr(item.description())).to_lowercase();
    term.split_whitespace().all(|token| text.contains(&token.to_lowercase()))
}

fn marker(item: Integration, size: f32) -> impl IntoElement {
    ui::tinted_icon(item.icon(), size, ui::palette().icon)
}

impl Dialog {
    pub(super) fn plugins_page(&self, body: Div, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let prefs = &self.draft.preferences;
        let query = self
            .plugin_search
            .as_ref()
            .map(|s| s.state.read(cx).value().to_string())
            .unwrap_or_default();
        let visible = Integration::ALL
            .into_iter()
            .filter(|item| matches(*item, &query))
            .collect::<Vec<_>>();
        let active = visible
            .iter()
            .copied()
            .find(|i| *i == self.plugin)
            .or_else(|| visible.first().copied());
        let mut list = column()
            .w(px(240.))
            .max_w(gpui::relative(0.45))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(rgb(p.outline))
            .when_some(self.plugin_search.as_ref(), |d, field| {
                d.child(
                    div().p(px(6.)).child(ui::field(
                        Input::new(&field.state)
                            .prefix(ui::icon("icons/search.svg"))
                            .cleanable(true)
                            .aria_label(tr("findPlugin")),
                        m::FIELD,
                    )),
                )
            })
            .child(line())
            .child(
                row()
                    .h(px(26.))
                    .px(px(10.))
                    .bg(rgb(p.button))
                    .gap_2()
                    .child(tr("pluginBundled"))
                    .child(div().text_color(rgb(p.muted)).child(visible.len().to_string())),
            )
            .child(line());
        for item in visible {
            let enabled = item.enabled(prefs);
            list = list.child(
                row()
                    .id(("plugin", item as usize))
                    .h(px(54.))
                    .gap(px(10.))
                    .px(px(11.))
                    .mx(px(4.))
                    .mt(px(3.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |el| el.bg(rgb(p.hover)))
                    .when(active == Some(item), |el| el.bg(rgb(p.selection)))
                    .child(marker(item, 22.))
                    .child(
                        column().flex_1().child(div().truncate().child(tr(item.page()))).child(
                            div()
                                .truncate()
                                .text_size(px(ui::small()))
                                .text_color(rgb(if active == Some(item) { p.fg } else { ui::secondary() }))
                                .child(tr(if enabled { "pluginEnabled" } else { "pluginDisabled" })),
                        ),
                    )
                    .when(item != Integration::Git, |d| {
                        d.child(
                            row()
                                .id(("plugin-check", item as usize))
                                .size(px(24.))
                                .justify_center()
                                .child(ui::checkbox(enabled))
                                .on_click(change(cx, item, !enabled)),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.plugin = item;
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    })),
            );
        }
        let mut details = column().flex_1().gap(px(14.)).p(px(17.));
        if let Some(item) = active {
            let enabled = item.enabled(prefs);
            details = details
                .child(
                    row().gap(px(12.)).child(marker(item, 32.)).child(
                        column()
                            .child(label(item.page()).font_weight(FontWeight::SEMIBOLD).text_size(px(ui::body() + 3.)))
                            .child(note("pluginBundled")),
                    ),
                )
                .child(
                    row()
                        .when(item == Integration::Git, |el| el.child(note("pluginCore")))
                        .when(item != Integration::Git, |el| {
                            el.child(
                                ui::button(
                                    "toggle-plugin",
                                    tr(if enabled { "pluginDisable" } else { "pluginEnable" }),
                                    !enabled,
                                )
                                .on_click(change(cx, item, !enabled)),
                            )
                        }),
                )
                .child(line())
                .child(div().child(tr(item.description())))
                .child(row().gap_2().child(note("pluginVersion")).child(env!("CARGO_PKG_VERSION")))
                .child(div().text_color(rgb(ui::secondary())).text_size(px(ui::small())).child(item.id()))
                .child(row().child(visit(item.page(), "settings", cx)));
        } else {
            details = details.child(note("pluginEmpty"));
        }
        body.child(
            row().h(px(29.)).justify_center().child(
                label("pluginInstalled")
                    .font_weight(FontWeight::SEMIBOLD)
                    .px(px(10.))
                    .pb(px(5.))
                    .border_b_2()
                    .border_color(rgb(p.accent)),
            ),
        )
        .child(
            div()
                .flex()
                .h(px(430.))
                .w_full()
                .flex_none()
                .border_1()
                .border_color(rgb(p.outline))
                .rounded(px(5.))
                .overflow_hidden()
                .child(list)
                .child(details),
        )
        .child(note("pluginNotice"))
        .child(row().child(visit("required", "required", cx)))
    }

    pub(super) fn requirements_page(&self, mut body: Div, root: &RootView, cx: &Context<RootView>) -> Div {
        if root.git.session.is_none() {
            return body
                .child(note("pluginProject"))
                .child(row().child(visit("plugins", "plugins", cx)));
        }
        let project = std::path::absolute(&root.git.repo_path).unwrap_or_else(|_| root.git.repo_path.clone());
        let prefs = &self.draft.preferences;
        let local = prefs.required_plugins.get(&project);
        let required = &root.git.requirements;
        let available = Integration::ALL
            .into_iter()
            .filter(|item| !local.is_some_and(|ids| ids.contains(item.id())) && !required.declared.contains_key(item.id()))
            .collect::<Vec<_>>();
        let target = cx.weak_entity();
        let repo = project.clone();
        let add = shell::trigger("require-plugin", tr("pluginAdd"))
            .child(ui::icon("icons/add.svg"))
            .child(tr("pluginAdd"))
            .disabled(available.is_empty())
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.min_w(px(176.));
                for &item in &available {
                    let root = target.clone();
                    let path = repo.clone();
                    menu = menu.item(Item::new(tr(item.page())).on_click(move |_, _, cx| {
                        let _ = root.update(cx, |this, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.draft
                                    .preferences
                                    .required_plugins
                                    .entry(path.clone())
                                    .or_default()
                                    .insert(item.id().into());
                                cx.notify();
                            }
                        });
                    }));
                }
                menu
            });
        body = body
            .child(row().gap_2().child(label("pluginLocal")).child(spacer()).child(add))
            .child(note("pluginLocalInfo"));
        let mut list = column()
            .min_h(px(120.))
            .border_1()
            .border_color(rgb(ui::palette().outline))
            .rounded(px(5.))
            .p(px(5.));
        if let Some(ids) = local {
            for (i, id) in ids.iter().enumerate() {
                let path = project.clone();
                let key = id.clone();
                list = list.child(requirement(id, None, prefs, cx).child(
                    ui::action(("remove-requirement", i), "icons/close.svg", tr("pluginRemove"), false).on_click(cx.listener(
                        move |this, _, window, cx| {
                            window.focus(&this.focus_handle, cx);
                            if let Some(d) = &mut this.preferences {
                                let req = &mut d.draft.preferences.required_plugins;
                                if let Some(ids) = req.get_mut(&path) {
                                    ids.remove(&key);
                                    if ids.is_empty() {
                                        req.remove(&path);
                                    }
                                }
                                cx.notify();
                            }
                        },
                    )),
                ));
            }
        } else {
            list = list.child(row().justify_center().h(px(100.)).child(note("pluginNone")));
        }
        body = body.child(list).child(heading("pluginFromFile").mt(px(15.)));
        if required.invalid {
            body = body.child(label("pluginInvalid").text_color(rgb(ui::palette().error)));
        }
        if required.declared.is_empty() && !required.invalid {
            body = body.child(note("pluginNone"));
        }
        for (id, req) in &required.declared {
            body = body.child(requirement(id, Some(req), prefs, cx));
        }
        body.child(note("pluginReadOnly"))
            .child(row().child(visit("plugins", "plugins", cx)))
    }
}

fn requirement(id: &str, req: Option<&Requirement>, prefs: &Preferences, cx: &Context<RootView>) -> Div {
    let plugin = Integration::from_id(id);
    let title = plugin.map(|i| tr(i.page())).unwrap_or(id);
    let mut info = column().flex_1().child(div().truncate().child(title.to_owned()));
    if let Some(v) = req.filter(|req| req.min.is_some() || req.max.is_some()) {
        let bounds = format!(
            "{}  ·  {} – {}",
            tr("pluginBounds"),
            v.min.as_deref().unwrap_or("…"),
            v.max.as_deref().unwrap_or("…")
        );
        info = info.child(
            div()
                .truncate()
                .text_color(rgb(ui::secondary()))
                .text_size(px(ui::small()))
                .child(bounds),
        );
    }
    let mut line = row().min_h(px(38.)).px(px(7.)).gap_2().child(info);
    if let Some(item) = plugin {
        line = if item.enabled(prefs) {
            line.child(note("pluginEnabled"))
        } else {
            line.child(ui::button(format!("require-enable-{}", item.id()), tr("pluginEnable"), false).on_click(change(cx, item, true)))
        };
    } else {
        line = line.child(label("pluginUnknown").text_color(rgb(ui::palette().error)));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_plugin_search_accepts_ids_and_description_words() {
        assert!(matches(Integration::Github, "github pull"));
        assert!(matches(Integration::Git, "git4idea"));
        assert!(!matches(Integration::Terminal, "github"));
    }
}
