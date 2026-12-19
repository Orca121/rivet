use super::*;
use gpui::component::input::Input;
use gpui::{AnyElement, Div, FontWeight};

fn row() -> Div {
    div().flex().items_center().min_w_0()
}
fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}

fn badge(name: &str) -> Div {
    let color = [0x3a9870, 0x3871e1, 0xa548ae, 0x9361c9, 0xba6939][name.bytes().fold(0usize, |a, b| a.wrapping_add(b as usize)) % 5];
    row()
        .justify_center()
        .size(px(20.))
        .rounded(px(4.))
        .flex_none()
        .text_color(rgb(0xffffff))
        .text_size(px(ui::small()))
        .bg(rgb(color))
        .child(shell::project_initials(name))
}

impl RootView {
    fn welcome_title(&self, window: &Window) -> Div {
        let mut title = row()
            .w_full()
            .flex_none()
            .h(px(41.))
            .pb(px(1.))
            .border_b_1()
            .border_color(rgb(ui::border()))
            .pl(px(12.))
            .gap(px(12.))
            .child(ui::logo(16.))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .text_color(rgb(ui::secondary()))
                    .child(tr("welcome.title"))
                    .when(cfg!(windows), |d| d.window_control_area(gpui::WindowControlArea::Drag)),
            );
        #[cfg(windows)]
        {
            title = title.child(shell::caption_controls(window.is_maximized()));
        }
        #[cfg(not(windows))]
        let _ = window;
        title
    }

    fn welcome_rail(&self, cx: &Context<Self>) -> Div {
        let p = ui::palette();
        let mut rail = column()
            .flex_none()
            .w(px(225.))
            .max_w(gpui::relative(0.34))
            .h_full()
            .px(px(12.))
            .border_r_1()
            .border_color(rgb(p.border))
            .child(
                row().h(px(85.)).pl(px(4.)).gap(px(10.)).child(ui::logo(28.)).child(
                    column().relative().top(px(2.)).child("Rivet").child(
                        div()
                            .text_size(px(ui::small()))
                            .text_color(rgb(ui::secondary()))
                            .child(env!("CARGO_PKG_VERSION")),
                    ),
                ),
            );
        for (key, page) in [
            ("welcome.projects", None),
            ("welcome.customize", Some("appearance")),
            ("welcome.plugins", Some("plugins")),
        ] {
            rail = rail.child(
                ui::interactive(key)
                    .justify_start()
                    .h(px(33.))
                    .pl(px(22.))
                    .when(page.is_none(), |d| d.bg(rgb(p.selection)))
                    .child(div().truncate().child(tr(key)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(page) = page {
                            this.open_settings(page, cx);
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    })),
            );
        }
        rail.child(div().flex_1()).child(
            row()
                .h(px(56.))
                .gap(px(6.))
                .child(
                    ui::action("welcome-settings", "icons/settings.svg", tr("settings"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.open_settings("appearance", cx))),
                )
                .when(self.git.session.is_some(), |el| {
                    el.child(
                        ui::action("welcome-back", "icons/arrowLeft.svg", tr("welcome.back"), false).on_click(cx.listener(
                            |this, _, window, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.set_surface(Surface::Status, cx)
                            },
                        )),
                    )
                }),
        )
    }

    fn recent_project_row(&self, index: usize, selected: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let path = self.settings.recent[index].clone();
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let label = path.display().to_string();
        let p = ui::palette();
        row()
            .id(("recent-project", index))
            .group("recent-row")
            .w_full()
            .flex_none()
            .h(px(72.))
            .px(px(22.))
            .rounded(px(5.))
            .gap(px(12.))
            .cursor_pointer()
            .hover(move |d| d.bg(rgb(p.hover)))
            .when(selected, |d| d.bg(rgb(p.selection)))
            .child(div().h(px(56.)).pt(px(4.)).child(badge(&name)))
            .child(
                column()
                    .flex_1()
                    .h(px(60.))
                    .relative()
                    .top(px(2.))
                    .line_height(px(20.))
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(ui::secondary()))
                            .text_size(px(ui::small()))
                            .child(label),
                    )
                    .when_some(self.welcome.branches.get(&path), |d, b| {
                        d.child(
                            row()
                                .gap(px(4.))
                                .text_color(rgb(ui::secondary()))
                                .text_size(px(ui::small()))
                                .child(ui::tinted_icon("icons/branch.svg", 14., ui::secondary()))
                                .child(div().truncate().child(b.clone())),
                        )
                    }),
            )
            .child(
                ui::action(("forget-project", index), "icons/close.svg", tr("welcome.remove"), false)
                    .invisible()
                    .group_hover("recent-row", |s| s.visible())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.forget_recent(index, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.focus_handle, cx);
                this.request_project(path.clone(), cx);
            }))
    }

    pub(crate) fn welcome_panel(&self, window: &Window, cx: &Context<Self>) -> Div {
        let p = ui::palette();
        let narrow = window.viewport_size().width < px(780.);
        let mut actions = row().gap(px(6.)).flex_none();
        for (id, action, width) in [
            ("welcome-new", Action::New, 98.),
            ("welcome-open", Action::Open, 72.),
            ("welcome-clone", Action::Clone, 126.),
        ] {
            actions = actions.child(
                ui::button(id, action.label(), false)
                    .min_w(px(width))
                    .h(px(28.))
                    .px(px(10.))
                    .bg(rgb(p.bg))
                    .on_click(cx.listener(move |this, _, window, cx| this.show_start_form(action, window, cx))),
            );
        }
        let bar = div()
            .flex()
            .when(narrow, |d| d.flex_col().py(px(8.)))
            .when(!narrow, |d| d.h(px(69.)).pt(px(2.)).items_center())
            .min_w_0()
            .gap(px(10.))
            .flex_none()
            .pr(px(10.))
            .border_b_1()
            .border_color(rgb(p.inactive))
            .when_some(self.welcome.search.as_ref(), |d, (state, _)| {
                d.child(
                    div().min_w_0().when(!narrow, |d| d.flex_1()).child(ui::field(
                        Input::new(state)
                            .aria_label(tr("welcome.search"))
                            .prefix(div().relative().left(px(-3.)).child(ui::icon("icons/search.svg")))
                            .appearance(false)
                            .cleanable(true),
                        30.,
                    )),
                )
            })
            .child(actions);
        let matches = rows(&self.settings.recent, &self.welcome.query);
        let list = column()
            .id("recent-projects")
            .track_scroll(&self.welcome.scroll)
            .overflow_y_scroll()
            .flex_1()
            .pt(px(12.))
            .when(matches.is_empty(), |d| {
                d.child(
                    row()
                        .w_full()
                        .h(px(120.))
                        .justify_center()
                        .text_color(rgb(ui::secondary()))
                        .child(tr(if self.settings.recent.is_empty() {
                            "welcome.empty"
                        } else {
                            "welcome.no.match"
                        })),
                )
            })
            .children(
                matches
                    .into_iter()
                    .enumerate()
                    .map(|(i, idx)| self.recent_project_row(idx, self.welcome.selection == Some(i), cx)),
            );
        let info = ui::interactive("welcome-info")
            .size(px(16.))
            .rounded_full()
            .border_color(rgb(p.icon))
            .text_color(rgb(p.icon))
            .child("i")
            .on_click(cx.listener(|this, _, _, cx| {
                this.welcome.about = true;
                cx.notify();
            }));
        let content = column()
            .flex_1()
            .h_full()
            .pl(px(12.))
            .pr(px(11.))
            .child(bar)
            .when_some(self.welcome.error.as_ref(), |el, message| {
                el.child(div().py_2().text_color(rgb(p.error)).child(message.clone()))
            })
            .child(list)
            .child(row().h(px(56.)).flex_none().pr(px(16.)).justify_end().child(info));
        column()
            .size_full()
            .bg(rgb(p.bg))
            .child(self.welcome_title(window))
            .child(row().flex_1().min_h_0().w_full().child(self.welcome_rail(cx)).child(content))
    }

    pub(crate) fn welcome_overlay(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let w = &self.welcome;
        if !w.pending() {
            return None;
        }
        let p = ui::palette();
        let mut form = column()
            .w(px(552.))
            .max_w(gpui::relative(0.96))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(9.))
            .p(px(18.))
            .gap(px(14.))
            .shadow_lg();
        let mut buttons = row().gap_2().justify_end();
        let mut cancel = tr("cancel");
        if let Some((path, _)) = &w.opening {
            form = form
                .child(row().gap_2().child(ui::logo(20.)).child(tr("welcome.opening")))
                .child(div().truncate().child(path.display().to_string()));
        } else if let Some(t) = &w.trust {
            let path = t.path.display().to_string();
            let remember = t.remember;
            form = form
                .child(
                    row()
                        .gap_2()
                        .child(ui::logo(22.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("welcome.trust"))),
                )
                .child(div().child(path))
                .child(div().text_color(rgb(ui::secondary())).child(tr("welcome.trust.note")))
                .child(
                    row()
                        .gap_2()
                        .id("trust-remember")
                        .cursor_pointer()
                        .child(ui::checkbox(remember))
                        .child(tr("welcome.trust.always"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(trust) = &mut this.welcome.trust {
                                trust.remember = !trust.remember;
                            }
                            cx.notify();
                        })),
                )
                .when_some(t.error.as_ref(), |el, err| {
                    el.child(div().text_color(rgb(p.error)).child(err.clone()))
                });
            buttons = buttons.child(
                ui::button("trust-project", tr("welcome.trust.open"), true).on_click(cx.listener(|this, _, _, cx| this.accept_project(cx))),
            );
            cancel = tr("welcome.trust.cancel");
        } else if let Some(f) = &w.form {
            let directory = tr(if f.action == Action::Clone {
                "welcome.directory"
            } else {
                "welcome.folder"
            });
            let confirm = match f.action {
                Action::New => "welcome.create",
                Action::Open => "welcome.open",
                Action::Clone => "welcome.clone.now",
            };
            form = form.child(div().font_weight(FontWeight::SEMIBOLD).child(f.action.label()));
            if f.busy {
                form = form.child(tr(if f.action == Action::New {
                    "welcome.creating"
                } else {
                    "welcome.loading"
                }));
            } else {
                form = form
                    .when_some(f.url.as_ref(), |el, url| {
                        el.child(
                            row().child(div().w(px(90.)).child(tr("welcome.clone.url"))).child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(ui::field(Input::new(url).aria_label(tr("welcome.clone.url")), ui::metrics::FIELD)),
                            ),
                        )
                    })
                    .child(
                        row()
                            .child(div().w(px(90.)).child(directory))
                            .child(directory_input(&f.folder, directory, cx)),
                    )
                    .when(f.action == Action::Clone, |el| {
                        el.child(div().text_color(rgb(ui::secondary())).child(tr("welcome.clone.hint")))
                    })
                    .when_some(f.error.as_ref(), |el, err| {
                        el.child(div().text_color(rgb(p.error)).child(err.clone()))
                    });
                buttons = buttons.child(
                    ui::button("submit-project", tr(confirm), true)
                        .on_click(cx.listener(|this, _, window, cx| this.submit_start_form(window, cx))),
                );
            }
        } else {
            form = form
                .child(
                    row()
                        .gap_3()
                        .child(ui::logo(42.))
                        .child(column().child(tr("welcome.about")).child(env!("CARGO_PKG_VERSION"))),
                )
                .child(tr("welcome.about.body"));
            cancel = tr("welcome.close");
        }
        if !w.form.as_ref().is_some_and(|f| f.busy) {
            form = form.child(buttons.child(
                ui::button("cancel-open", cancel, false).on_click(cx.listener(|this, _, window, cx| this.close_welcome_dialog(window, cx))),
            ));
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000044))
                .child(form)
                .into_any_element(),
        )
    }
}
