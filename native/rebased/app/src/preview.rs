//! Isolated component preview. Opening it does not load a repository or user settings.
use gpui::{
    component::{
        input::{Input, InputState},
        menu::{ContextMenuExt, PopupMenuItem},
        Root,
    },
    div,
    prelude::*,
    px, rgb, size, Bounds, Context, Entity, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions,
};

use crate::{
    skin,
    ui::{self, message as tr, metrics as m},
};

pub fn open() {
    gpui::application().with_assets(ui::Assets).run(|cx| {
        gpui::init(cx);
        ui::load_fonts(cx);
        let dark = std::env::var("REBASED_THEME").as_deref() != Ok("light");
        skin::install(cx, dark);
        let bounds = Bounds::centered(None, size(px(790.0), px(520.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("preview.input")));
                let view = cx.new(|cx| Preview {
                    dark,
                    input,
                    checked: true,
                    done: false,
                    focus: cx.focus_handle(),
                });
                window.focus(&view.read(cx).focus.clone(), cx);
                window.set_window_title(tr("preview"));
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

struct Preview {
    dark: bool,
    checked: bool,
    done: bool,
    focus: FocusHandle,
    input: Entity<InputState>,
}

impl Preview {
    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.dark = !self.dark;
        skin::install(cx, self.dark);
        cx.notify();
    }

    fn toggle_check(&mut self, cx: &mut Context<Self>) {
        self.checked = !self.checked;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "tab" {
            if event.keystroke.modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            cx.stop_propagation();
        }
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = ui::palette();
        let checked = self.checked;
        let root = cx.weak_entity();
        let check = ui::interactive("amend")
            .h(px(m::CONTROL))
            .px_1()
            .gap_2()
            .child(ui::checkbox(checked))
            .child(tr("preview.check"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_check(cx)));
        let row = |name, color| {
            div()
                .flex()
                .items_center()
                .h(px(m::LOG_ROW))
                .px_2()
                .gap_2()
                .rounded(px(m::RADIUS))
                .bg(rgb(color))
                .child(ui::icon("icons/branch.svg"))
                .child(tr(name))
        };
        let title = div()
            .flex()
            .items_center()
            .h(px(m::TOOLBAR))
            .px_3()
            .gap_2()
            .child(ui::logo(m::STRIPE_ICON))
            .child(tr("preview"))
            .child(div().flex_1())
            .child(
                ui::button("theme", tr(if self.dark { "preview.light" } else { "preview.dark" }), false)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
            );
        let stripe = div()
            .w(px(m::STRIPE))
            .flex()
            .flex_col()
            .gap(px(m::GUTTER))
            .items_center()
            .child(
                ui::stripe_button("icons/commit@20x20.svg", tr("commit"), checked)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_check(cx))),
            )
            .child(
                ui::stripe_button("icons/project@20x20.svg", tr("theme"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
            );
        let controls = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .p_4()
            .gap_3()
            .rounded(px(m::ISLAND))
            .bg(rgb(p.panel))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("preview.controls")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(m::ACTION_BAR))
                    .child(
                        div()
                            .w(px(238.0))
                            .child(Input::new(&self.input).prefix(ui::icon("icons/search.svg")).cleanable(true)),
                    )
                    .child(check)
                    .child(
                        ui::action("refresh", "icons/refresh.svg", tr("refresh"), false).on_click(cx.listener(|this, _, window, cx| {
                            this.input.update(cx, |state, cx| state.set_value("", window, cx));
                            this.done = false;
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        ui::button("commit", tr("preview.action"), true).on_click(cx.listener(|this, _, _, cx| {
                            this.done = true;
                            cx.notify();
                        })),
                    )
                    .child(ui::button("cancel", tr("cancel"), false).on_click(cx.listener(|this, _, _, cx| {
                        this.done = false;
                        cx.notify();
                    })))
                    .child(ui::disabled_button(tr("preview.disabled")))
                    .child(ui::disabled_button(tr("preview.pressed")).bg(rgb(p.pressed)).text_color(rgb(p.fg)))
                    .when(self.done, |el| el.child(div().text_color(rgb(p.success)).child(tr("preview.done")))),
            )
            .child(ui::separator(true))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("preview.states")))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .bg(rgb(p.log))
                    .rounded(px(m::RADIUS))
                    .child(row("preview.normal", p.log))
                    .child(row("preview.hover", p.hover))
                    .child(row("preview.focus", p.selection))
                    .child(row("preview.inactive", p.inactive))
                    .context_menu(move |menu, _, _| {
                        let target = root.clone();
                        menu.item(PopupMenuItem::new(tr("preview.check")).checked(checked).on_click(move |_, _, cx| {
                            let _ = target.update(cx, |this, cx| this.toggle_check(cx));
                        }))
                    }),
            )
            .child(div().text_color(rgb(p.muted)).child(tr("preview.menu")));
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(p.chrome))
            .font_family(ui::FONT_UI)
            .text_size(px(m::BODY))
            .text_color(rgb(p.fg))
            .child(title)
            .child(div().flex().flex_1().pr(px(m::GUTTER)).child(stripe).child(controls))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(m::STATUS))
                    .pl(px(m::STRIPE))
                    .text_size(px(m::SMALL))
                    .text_color(rgb(p.muted))
                    .child(tr("preview.tip")),
            )
    }
}
