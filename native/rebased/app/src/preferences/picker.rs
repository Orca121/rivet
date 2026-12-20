//! Edit an RGB value without applying it to the settings draft until confirmation.
use super::*;
use gpui::{canvas, linear_color_stop, linear_gradient, rgba, Bounds, MouseMoveEvent, Pixels, Point};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, Default)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

impl Hsv {
    fn from_rgb(value: u32) -> Self {
        let [_, r, g, b] = value.to_be_bytes().map(|v| v as f32 / 255.);
        let high = r.max(g).max(b);
        let range = high - r.min(g).min(b);
        if range == 0. {
            return Self {
                v: high,
                ..Self::default()
            };
        }
        let hue = if high == r {
            (g - b) / range
        } else if high == g {
            2. + (b - r) / range
        } else {
            4. + (r - g) / range
        };
        Self {
            h: hue.rem_euclid(6.) / 6.,
            s: range / high,
            v: high,
        }
    }

    fn rgb(self) -> u32 {
        let channel = |n: f32| {
            let k = (n + 6. * self.h) % 6.;
            let value = self.v - self.v * self.s * k.min(4. - k).clamp(0., 1.);
            (value * 255.).round() as u8
        };
        u32::from_be_bytes([0, channel(5.), channel(3.), channel(1.)])
    }
}

fn parse(text: &str) -> Option<u32> {
    let text = text.trim();
    let code = text.strip_prefix('#').unwrap_or(text);
    if code.len() != 6 || !code.bytes().all(|v| v.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(code, 16).ok()
}

const SWATCHES: [u32; 12] = [
    0x1e1f22, 0x56585f, 0x90929a, 0xf2f2f2, 0xf75464, 0xe69550, 0xf2c55c, 0x6aab73, 0x2aacb8, 0x548af7, 0xa882ed, 0xe06cba,
];
const W: f32 = 332.;
const H: f32 = 164.;
const HUE_TOP: f32 = 181.;

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Plane,
    Hue,
}

pub(super) struct Picker {
    scheme: &'static str,
    key: &'static str,
    label: &'static str,
    start: u32,
    value: Hsv,
    field: Search,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<Drag>,
}

impl RootView {
    pub(super) fn choose_color(&mut self, key: &'static str, label: &'static str, start: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else { return };
        let scheme = colors::scheme_name(&d.draft, d.os_dark);
        let state = cx.new(|cx| InputState::new(window, cx).default_value(format!("{start:06X}")));
        state.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let sub = cx.subscribe(&state, |this, field, ev: &InputEvent, cx| {
            if !matches!(ev, InputEvent::Change) {
                return;
            }
            let Some(picker) = this.preferences.as_mut().and_then(|d| d.picker.as_mut()) else {
                return;
            };
            if let Some(value) = parse(&field.read(cx).value()) {
                if picker.value.rgb() != value {
                    let next = Hsv::from_rgb(value);
                    picker.value = if next.s == 0. { Hsv { h: picker.value.h, ..next } } else { next };
                }
            }
            cx.notify();
        });
        d.picker = Some(Picker {
            scheme,
            key,
            label,
            start,
            value: Hsv::from_rgb(start),
            field: Search { state, _sub: sub },
            bounds: Default::default(),
            drag: None,
        });
        cx.notify();
    }

    pub(super) fn finish_picker(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.preferences else { return };
        let Some(picker) = &d.picker else { return };
        if accept {
            let Some(color) = parse(&picker.field.state.read(cx).value()) else {
                return;
            };
            if color != picker.start && !d.draft.preferences.scheme_colors.set(picker.scheme, picker.key, color) {
                self.settings_note = Some(tr("tooManyColors").into());
                cx.notify();
                return;
            }
        }
        d.picker = None;
        d.attributes.focus_list(window, cx);
        cx.notify();
    }

    fn update_color(&mut self, window: &mut Window, cx: &mut Context<Self>, set: impl FnOnce(&mut Picker)) {
        let Some(picker) = self.preferences.as_mut().and_then(|d| d.picker.as_mut()) else {
            return;
        };
        set(picker);
        let text = format!("{:06X}", picker.value.rgb());
        picker.field.state.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        cx.notify();
    }
}

impl Picker {
    fn sample(&mut self, pos: Point<Pixels>) {
        let origin = self.bounds.get().origin;
        let x = (f32::from(pos.x - origin.x) / W).clamp(0., 1.);
        match self.drag {
            Some(Drag::Plane) => {
                self.value.s = x;
                self.value.v = 1. - (f32::from(pos.y - origin.y) / H).clamp(0., 1.);
            }
            Some(Drag::Hue) => self.value.h = x,
            None => {}
        }
    }

    fn swatch(&self, i: usize, color: u32, w: f32, cx: &Context<RootView>) -> impl IntoElement + use<> {
        div()
            .id(("rgb-swatch", i))
            .w(px(w))
            .h(px(23.))
            .flex_none()
            .bg(rgb(color))
            .rounded(px(3.))
            .border_1()
            .border_color(rgb(ui::border()))
            .cursor_pointer()
            .hover(|s| s.border_color(rgb(ui::fg())))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.update_color(window, cx, |p| p.value = Hsv::from_rgb(color));
            }))
    }

    fn spectrum(&self, cx: &Context<RootView>) -> Div {
        let bounds = self.bounds.clone();
        let start = |drag| {
            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                this.update_color(window, cx, |p| {
                    p.drag = Some(drag);
                    p.sample(ev.position);
                });
                cx.stop_propagation();
            })
        };
        let full = |h| Hsv { h, s: 1., v: 1. }.rgb();
        let plane = div()
            .id("color-plane")
            .relative()
            .w(px(W))
            .h(px(H))
            .flex_none()
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgb(0xffffff), 0.),
                linear_color_stop(rgb(full(self.value.h)), 1.),
            ))
            .child(div().absolute().left_0().top_0().size_full().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x00000000), 0.),
                linear_color_stop(rgb(0), 1.),
            )))
            .child(
                div()
                    .absolute()
                    .size(px(12.))
                    .rounded_full()
                    .left(px(self.value.s * W - 6.))
                    .top(px((1. - self.value.v) * H - 6.))
                    .border_1()
                    .border_color(rgb(0x161619))
                    .child(div().size_full().rounded_full().border_2().border_color(rgb(0xffffff))),
            )
            .on_mouse_down(MouseButton::Left, start(Drag::Plane));
        let mut hue = row()
            .relative()
            .h(px(14.))
            .w(px(W))
            .id("color-hue")
            .on_mouse_down(MouseButton::Left, start(Drag::Hue));
        for i in 0..6 {
            hue = hue.child(div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(rgb(full(i as f32 / 6.)), 0.),
                linear_color_stop(rgb(full((i + 1) as f32 / 6.)), 1.),
            )));
        }
        hue = hue.child(
            div()
                .absolute()
                .top(px(-3.))
                .left(px(self.value.h * W - 3.))
                .w(px(6.))
                .h(px(20.))
                .rounded(px(3.))
                .border_2()
                .border_color(rgb(0xffffff))
                .shadow_sm(),
        );
        column()
            .relative()
            .w(px(W))
            .flex_none()
            .child(canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {}).absolute().size_full())
            .child(plane)
            .child(div().h(px(HUE_TOP - H)))
            .child(hue)
    }

    pub fn overlay(&self, cx: &Context<RootView>) -> impl IntoElement + use<> {
        let p = ui::palette();
        let valid = parse(&self.field.state.read(cx).value()).is_some();
        let [_, r, g, b] = self.value.rgb().to_be_bytes();
        let mut chips = row().w_full().justify_between();
        for (i, color) in SWATCHES.into_iter().enumerate() {
            chips = chips.child(self.swatch(i, color, 23., cx));
        }
        let accept = if valid {
            ui::button("color-accept", tr("ok"), true)
                .on_click(cx.listener(|this, _, window, cx| this.finish_picker(true, window, cx)))
                .into_any_element()
        } else {
            ui::disabled_button(tr("ok")).into_any_element()
        };
        let form = column()
            .w(px(W + 34.))
            .bg(rgb(p.bg))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.outline))
            .shadow_lg()
            .p(px(16.))
            .gap(px(14.))
            .child(
                row()
                    .child(label("chooseColor").font_weight(FontWeight::SEMIBOLD))
                    .child(spacer())
                    .child(note(self.label)),
            )
            .child(self.spectrum(cx))
            .child(chips)
            .child(
                row()
                    .gap(px(4.))
                    .child(self.swatch(12, self.start, 32., cx))
                    .child(self.swatch(13, self.value.rgb(), 32., cx))
                    .child(spacer())
                    .child(div().text_color(rgb(p.muted)).child("#"))
                    .child(
                        div()
                            .w(px(94.))
                            .child(ui::field(Input::new(&self.field.state).aria_label(tr("hexColor")), m::FIELD)),
                    )
                    .child(spacer())
                    .child(
                        div()
                            .font_family(ui::FONT_MONO)
                            .text_size(px(12.))
                            .child(format!("{r:3} {g:3} {b:3}")),
                    ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .when(!valid, |el| el.child(note("invalidColor").text_color(rgb(p.error))))
                    .child(spacer())
                    .child(accept)
                    .child(
                        ui::button("color-cancel", tr("cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.finish_picker(false, window, cx))),
                    ),
            );
        div()
            .absolute()
            .left_0()
            .top_0()
            .size_full()
            .occlude()
            .bg(rgba(0x00000044))
            .flex()
            .items_center()
            .justify_center()
            .child(form)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                let Some(picker) = this.preferences.as_mut().and_then(|d| d.picker.as_mut()) else {
                    return;
                };
                if ev.pressed_button != Some(MouseButton::Left) {
                    picker.drag = None;
                }
                if picker.drag.is_some() {
                    this.update_color(window, cx, |p| p.sample(ev.position));
                    cx.stop_propagation();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    if let Some(picker) = this.preferences.as_mut().and_then(|d| d.picker.as_mut()) {
                        picker.drag = None;
                    }
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_color_picker_accepts_only_six_rgb_digits_and_round_trips_the_spectrum() {
        assert_eq!(parse("#a90F04 "), Some(0xa90f04));
        assert_eq!(parse("000000"), Some(0));
        for invalid in ["", "+44444", "f234", "##abc123", "ＦＦＦ", "fffffg", "00112233", "FFFFFF\nabc"] {
            assert_eq!(parse(invalid), None);
        }
        for r in (0..=255u8).step_by(5) {
            for g in (0..=255u8).step_by(5) {
                for b in (0..=255u8).step_by(5) {
                    let color = u32::from_be_bytes([0, r, g, b]);
                    assert_eq!(Hsv::from_rgb(color).rgb(), color);
                }
            }
        }
        assert_eq!(Hsv { h: 1., s: 1., v: 1. }.rgb(), 0xff0000);
    }
}
