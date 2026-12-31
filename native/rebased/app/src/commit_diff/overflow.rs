//! Keep complete groups of Diff commands visible when the editor narrows.
use super::*;

const GAP: f32 = 9.;
const BUTTON: f32 = metrics::LOG_ROW;
const MODES: f32 = 98.;
pub(super) const RULE: f32 = 7.;

pub(super) struct Fit {
    pub more: bool,
    pub navigation: bool,
    pub edit: bool,
    pub modes: bool,
    pub gear: bool,
    pub summary: f32,
}

impl Fit {
    pub(super) fn new(width: f32, edit: bool, tools: f32) -> Self {
        let inner = width - 24.;
        let nav = BUTTON * 2.;
        let pencil = if edit { RULE + BUTTON } else { 0. };
        let mut left = nav + pencil + tools;
        let more = width > 0. && left + 3. * GAP + MODES + BUTTON > inner;
        let gear = !more || inner >= BUTTON * 2. + GAP * 2.;
        let mut rest = inner - GAP;
        if gear {
            rest -= BUTTON + GAP;
        }
        let modes = !more || rest >= nav + BUTTON + MODES + GAP;
        if modes {
            rest -= MODES + GAP;
        }
        let navigation = !more || rest >= nav + BUTTON;
        let edit = edit && (!more || rest >= nav + pencil + BUTTON);
        if more {
            left = BUTTON;
            if navigation {
                left += nav;
            }
            if edit {
                left += pencil;
            }
        }
        Self {
            more,
            navigation,
            edit,
            modes,
            gear,
            summary: (rest - left).max(0.),
        }
    }
}

pub(super) fn label_width(label: &str, cx: &App) -> f32 {
    let system = cx.text_system();
    let font = system.resolve_font(&gpui::font(ui::font()));
    label
        .chars()
        .map(|c| f32::from(system.layout_width(font, px(ui::body()), c)))
        .sum::<f32>()
        .ceil()
        + 3.
}

pub(super) fn bar() -> gpui::Div {
    let p = ui::palette();
    div()
        .flex_none()
        .h(px(metrics::ACTION_BAR))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.panel))
        .px(px(5.))
        .flex()
        .items_center()
        .gap(px(GAP))
}

pub(super) fn trigger(view: &Rc<Viewer>, cx: &Context<RootView>) -> impl IntoElement + use<> {
    let hover = view.clone();
    let click = view.clone();
    ui::interactive("diff-more")
        .size(px(BUTTON))
        .aria_label(tr("more"))
        .child(ui::icon("icons/chevronRight.svg"))
        .on_mouse_move(cx.listener(move |_, event: &gpui::MouseMoveEvent, window, cx| {
            if event.pressed_button.is_none() && !ui::popup_open(window) && !hover.overflow.replace(true) {
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |_, _, _, cx| {
            click.overflow.set(true);
            cx.notify();
        }))
}

pub(super) fn popup(view: &Rc<Viewer>, content: gpui::Div, cx: &Context<RootView>) -> AnyElement {
    let body = view.bounds.get();
    let bottom = view.toolbar_bottom.get();
    let outside = view.clone();
    let moving = view.clone();
    let action = view.clone();
    let row = content
        .id("diff-actions")
        .occlude()
        .relative()
        .whitespace_nowrap()
        .shadow_md()
        .on_mouse_down_out(cx.listener(move |_, _, window, cx| {
            if !ui::popup_open(window) && outside.overflow.replace(false) {
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |_, _, window, cx| {
            if !ui::popup_open(window) {
                action.overflow.set(false);
                cx.notify();
            }
        }))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, _| {
                        if !phase.capture() || ui::popup_open(window) {
                            return;
                        }
                        let toolbar = Bounds::new(
                            point(body.left(), bottom - px(metrics::ACTION_BAR)),
                            size(body.size.width, px(metrics::ACTION_BAR)),
                        );
                        if !bounds.contains(&event.position) && !toolbar.contains(&event.position) && moving.overflow.replace(false) {
                            window.refresh();
                        }
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
    gpui::deferred(
        gpui::anchored()
            .position(point(body.left() + px(6.), bottom))
            .snap_to_window()
            .child(row),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_diff_toolbar_reserves_whole_groups_before_displaying_the_count() {
        let full = Fit::new(995., true, 144.);
        assert!(!full.more && full.navigation && full.edit && full.modes && full.gear);
        assert!(full.summary >= 150.);
        let short = Fit::new(349., true, 144.);
        assert!(short.more && short.navigation && short.edit && short.modes && short.gear);
        let narrow = Fit::new(185., true, 144.);
        assert!(narrow.more && narrow.navigation && narrow.gear && !narrow.modes);
        let tiny = Fit::new(100., true, 144.);
        assert!(tiny.more && tiny.gear && !tiny.modes && !tiny.navigation && !tiny.edit);
    }

    #[test]
    fn m0_diff_toolbar_avoids_clipped_commands_with_long_page_or_file_labels() {
        for edit in [true, false] {
            for tools in [33., 144., 328.] {
                for width in 60..800 {
                    let fit = Fit::new(width as f32, edit, tools);
                    let mut used = 24. + GAP;
                    if fit.navigation {
                        used += BUTTON * 2.;
                    }
                    if fit.edit {
                        used += BUTTON + RULE;
                    }
                    if fit.modes {
                        used += MODES + GAP;
                    }
                    if fit.gear {
                        used += BUTTON + GAP;
                    }
                    used += if fit.more { BUTTON } else { tools };
                    assert!(used + fit.summary <= width as f32);
                    assert!(!fit.edit || (edit && fit.navigation));
                    assert!(fit.more || (fit.modes && fit.gear && fit.navigation && fit.edit == edit));
                }
            }
        }
    }
}
