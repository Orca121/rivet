//! Bounded, read-only raster previews in the project editor.
use super::*;
use gpui::{fill, Entity, MouseMoveEvent, Pixels, Point, RenderImage, ScrollEvent, SvgRenderer};
use rebased_core::project::{Raster, RasterFormat};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

const MAX_ZOOM: f32 = 32.0;
const DECODED_BUDGET: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Chess,
    Grid,
    In,
    Out,
    Actual,
    Fit,
}

const TOOLS: &[(Action, &str, &str)] = &[
    (Action::Chess, "image.chess", "icons/chessboard.svg"),
    (Action::Grid, "image.grid", "icons/grid.svg"),
    (Action::In, "image.in", "icons/zoomIn.svg"),
    (Action::Out, "image.out", "icons/zoomOut.svg"),
    (Action::Actual, "image.actual", "icons/actualZoom.svg"),
    (Action::Fit, "image.fit", "icons/fitContent.svg"),
];

pub(super) struct Decoded {
    data: Arc<RenderImage>,
    width: u32,
    height: u32,
    kind: &'static str,
    bytes: usize,
}

impl Decoded {
    pub(super) fn read(image: &mut Raster, renderer: SvgRenderer) -> Option<Self> {
        let (format, kind) = match image.format {
            RasterFormat::Png => (gpui::ImageFormat::Png, "PNG"),
            RasterFormat::Jpeg => (gpui::ImageFormat::Jpeg, "JPEG"),
            RasterFormat::Bmp => (gpui::ImageFormat::Bmp, "BMP"),
        };
        let bytes = image.encoded.len();
        let source = gpui::Image::from_bytes(format, std::mem::take(&mut image.encoded));
        let data = source.to_image_data(renderer).ok()?;
        let actual = data.size(0);
        let (width, height) = (u32::from(actual.width), u32::from(actual.height));
        if (width, height) != (image.width, image.height) && (width, height) != (image.height, image.width) {
            return None;
        }
        Some(Self {
            data,
            width,
            height,
            kind,
            bytes,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct View {
    width: f32,
    height: f32,
    viewport: Bounds<Pixels>,
    zoom: Option<f32>,
    pan: Point<f32>,
    drag: Option<Point<Pixels>>,
}

impl View {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width: width as f32,
            height: height as f32,
            viewport: Bounds::default(),
            zoom: None,
            pan: point(0., 0.),
            drag: None,
        }
    }

    fn scale(&self) -> f32 {
        if let Some(value) = self.zoom {
            return value;
        }
        if self.width < 128. && self.height < 128. {
            return (64. / self.width + 64. / self.height).ceil().min(MAX_ZOOM);
        }
        let w = f32::from(self.viewport.size.width) - 4.;
        let h = f32::from(self.viewport.size.height) - 4.;
        if w <= 0. || h <= 0. {
            return 1.;
        }
        (w / self.width).min(h / self.height).min(1.)
    }

    fn clamp(&mut self) {
        let zoom = self.scale();
        let x = ((self.width * zoom - f32::from(self.viewport.size.width)) / 2.).max(0.);
        let y = ((self.height * zoom - f32::from(self.viewport.size.height)) / 2.).max(0.);
        self.pan.x = self.pan.x.clamp(-x, x);
        self.pan.y = self.pan.y.clamp(-y, y);
    }

    fn shift(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.pan.x += x;
            self.pan.y += y;
            self.clamp();
        }
    }

    fn adjust(&mut self, action: Action, anchor: Option<Point<Pixels>>) {
        let old = self.scale();
        let min = (1. / self.width).max((1.0_f32 / 1.5).powi(8));
        self.zoom = match action {
            Action::Actual => Some(1.),
            Action::Fit => None,
            Action::In => Some(if old >= 1. { (old * 2.).min(MAX_ZOOM) } else { (old * 1.5).min(1.) }),
            Action::Out => Some(if old > 1. {
                (old / 2.).max(1.)
            } else {
                (old / 1.5).max(min).min(old)
            }),
            _ => return,
        };
        self.drag = None;
        if matches!(action, Action::Actual | Action::Fit) {
            self.pan = point(0., 0.);
        } else {
            let center = self.viewport.center();
            let anchor = anchor.unwrap_or(center) - center;
            let ratio = self.scale() / old;
            self.pan.x = self.pan.x * ratio + f32::from(anchor.x) * (1. - ratio);
            self.pan.y = self.pan.y * ratio + f32::from(anchor.y) * (1. - ratio);
        }
        self.clamp();
    }

    fn bounds(&self) -> Bounds<Pixels> {
        let zoom = self.scale();
        let width = self.width * zoom;
        let height = self.height * zoom;
        let center = self.viewport.center();
        Bounds::new(
            point(center.x + px(self.pan.x - width / 2.), center.y + px(self.pan.y - height / 2.)),
            size(px(width), px(height)),
        )
    }
}

#[derive(Clone)]
struct Motion(Rc<Cell<View>>);

impl Motion {
    fn update(&self, f: impl FnOnce(&mut View)) {
        let mut view = self.0.get();
        f(&mut view);
        self.0.set(view);
    }
}

pub(super) struct Picture {
    source: Entity<Decoded>,
    motion: Motion,
}

impl Picture {
    pub(super) fn snapshot(&self) -> View {
        let mut view = self.motion.0.get();
        view.drag = None;
        view
    }

    pub(super) fn new(decoded: Decoded, previous: Option<View>, cx: &mut Context<RootView>) -> Self {
        let view = previous
            .filter(|v| v.width == decoded.width as f32 && v.height == decoded.height as f32)
            .unwrap_or_else(|| View::new(decoded.width, decoded.height));
        let motion = Motion(Rc::new(Cell::new(view)));
        let source = cx.new(|cx: &mut Context<Decoded>| {
            cx.on_release(|value, app| app.drop_image(value.data.clone(), None)).detach();
            decoded
        });
        Self { source, motion }
    }
}

impl ProjectView {
    pub(super) fn trim_images(&mut self, cx: &App) {
        let cost = |pic: &Picture| {
            let source = pic.source.read(cx);
            source.width as usize * source.height as usize * 4
        };
        let mut used: usize = self.tabs().filter_map(|tab| tab.picture.as_ref()).map(cost).sum();
        if used <= DECODED_BUDGET {
            return;
        }
        let other = self.front_index(!self.active.right);
        for (i, tab) in self.inactive.iter_mut().enumerate() {
            let index = i + usize::from(i >= self.tab_index);
            if Some(index) == other {
                continue;
            }
            if let Some(pic) = tab.picture.take() {
                used = used.saturating_sub(cost(&pic));
                tab.parked_image = Some(pic.snapshot());
                tab.content = None;
                if used <= DECODED_BUDGET {
                    break;
                }
            }
        }
    }
}

fn cell_range(origin: Pixels, start: Pixels, length: Pixels, step: f32) -> std::ops::Range<i32> {
    let first = (f32::from(start - origin) / step).floor() as i32;
    let end = (f32::from(start + length - origin) / step).ceil() as i32;
    first.max(0)..end.max(0)
}

fn chess(bounds: Bounds<Pixels>, visible: Bounds<Pixels>, c: ui::ImageColors, window: &mut Window) {
    let area = f32::from(visible.size.width) * f32::from(visible.size.height);
    let cell = (area / 65536.).sqrt().ceil().max(5.);
    let step = px(cell);
    window.paint_quad(fill(visible, rgb(c.white)));
    let cols = cell_range(bounds.origin.x, visible.origin.x, visible.size.width, cell);
    for y in cell_range(bounds.origin.y, visible.origin.y, visible.size.height, cell) {
        for x in cols.clone().skip(((cols.start + y) & 1) as usize).step_by(2) {
            let start = point(bounds.origin.x + step * x as f32, bounds.origin.y + step * y as f32);
            let tile = Bounds::new(start, size(step, step)).intersect(&visible);
            window.paint_quad(fill(tile, rgb(c.black)));
        }
    }
}

fn grid(bounds: Bounds<Pixels>, visible: Bounds<Pixels>, step: f32, color: u32, window: &mut Window) {
    if step < 3. {
        return;
    }
    let stroke = px(1. / window.scale_factor());
    for x in cell_range(bounds.origin.x, visible.origin.x, visible.size.width, step) {
        let start = point(bounds.origin.x + px(step * x as f32), visible.origin.y);
        let line = Bounds::new(start, size(stroke, visible.size.height)).intersect(&visible);
        if line.size.width > px(0.) {
            window.paint_quad(fill(line, rgb(color)));
        }
    }
    for y in cell_range(bounds.origin.y, visible.origin.y, visible.size.height, step) {
        let start = point(visible.origin.x, bounds.origin.y + px(step * y as f32));
        let line = Bounds::new(start, size(visible.size.width, stroke)).intersect(&visible);
        if line.size.height > px(0.) {
            window.paint_quad(fill(line, rgb(color)));
        }
    }
}

pub(crate) fn sample() -> impl IntoElement {
    let colors = ui::image_colors();
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let w = f32::from(b.size.width).min(320.) - 24.;
            if w <= 0. {
                return;
            }
            let bounds = Bounds::new(b.center() - point(px(w / 2.), px(48.)), size(px(w), px(96.)));
            chess(bounds, bounds, colors, window);
            let right = Bounds::new(bounds.origin + point(px(w / 2.), px(0.)), size(px(w / 2.), px(96.)));
            grid(right, right, 12., colors.grid, window);
        },
    )
    .w_full()
    .h(px(146.))
}

impl Picture {
    fn viewport(&self, colors: ui::ImageColors, show_chess: bool, show_grid: bool, cx: &mut Context<RootView>) -> impl IntoElement + use<> {
        let data = self.source.read(cx).data.clone();
        let state = self.motion.clone();
        let scroll = self.motion.clone();
        let down = self.motion.clone();
        let drag = self.motion.clone();
        let up = self.motion.clone();
        let outside = self.motion.clone();
        let sheet = canvas(
            move |bounds, window, _| {
                let mut view = state.0.get();
                if view.viewport != bounds {
                    let before = view.scale();
                    view.viewport = bounds;
                    view.clamp();
                    state.0.set(view);
                    if (before - view.scale()).abs() > 0.0001 {
                        window.refresh();
                    }
                }
                view
            },
            move |bounds, view, window, _| {
                let full = view.bounds();
                let visible = full.intersect(&bounds);
                if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
                    return;
                }
                if show_chess {
                    chess(full, visible, colors, window);
                }
                let _ = window.paint_image(bounds, full, Default::default(), data, 0, false);
                if show_grid {
                    grid(full, visible, view.scale(), colors.grid, window);
                }
            },
        )
        .size_full();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(rgb(colors.background))
            .on_scroll(cx.listener(move |_, ev: &ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(32.));
                let (x, y) = (f32::from(delta.x), f32::from(delta.y));
                if ev.modifiers.secondary(cx) && y != 0. {
                    let action = if y > 0. { Action::In } else { Action::Out };
                    scroll.update(|view| view.adjust(action, Some(ev.position)));
                } else if ev.modifiers.shift && x == 0. {
                    scroll.update(|view| view.shift(y, 0.));
                } else {
                    scroll.update(|view| view.shift(x, y));
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, ev: &MouseDownEvent, _, _| {
                    down.update(|view| view.drag = Some(ev.position));
                }),
            )
            .on_mouse_move(cx.listener(move |_, ev: &MouseMoveEvent, _, cx| {
                if drag.0.get().drag.is_none() {
                    return;
                }
                drag.update(|view| {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        view.drag = None;
                    } else if let Some(start) = view.drag.replace(ev.position) {
                        let diff = ev.position - start;
                        view.shift(f32::from(diff.x), f32::from(diff.y));
                    }
                });
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, move |_, _, _| up.update(|view| view.drag = None))
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| outside.update(|view| view.drag = None))
            .child(sheet)
    }
}

impl RootView {
    fn toggle_image_option(&mut self, action: Action, cx: &mut Context<Self>) {
        let mut draft = self.settings.clone();
        let flag = match action {
            Action::Grid => &mut draft.preferences.image_grid,
            Action::Chess => &mut draft.preferences.image_chessboard,
            _ => return,
        };
        *flag = !*flag;
        match draft.save(&self.settings_path) {
            Ok(()) => self.accept_settings(draft, cx),
            Err(err) => self.git.error = Some(format!("{} · {err}", preferences::tr("saveError"))),
        }
        cx.notify();
    }

    pub(super) fn image_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(pic) = self.project.active.picture.as_ref() else {
            return false;
        };
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if mods.alt {
            return false;
        }
        if mods.secondary(cx) {
            let action = match key {
                "'" => Action::Grid,
                "/" => Action::Actual,
                "+" | "=" => Action::In,
                "-" => Action::Out,
                _ => return false,
            };
            if action == Action::Grid {
                self.toggle_image_option(action, cx);
            } else {
                pic.motion.update(|view| view.adjust(action, None));
            }
        } else {
            let page = f32::from(pic.motion.0.get().viewport.size.height) * 0.9;
            let (x, y) = match key {
                "left" => (32., 0.),
                "right" => (-32., 0.),
                "up" => (0., 32.),
                "down" => (0., -32.),
                "pageup" => (0., page),
                "pagedown" => (0., -page),
                _ => return false,
            };
            pic.motion.update(|view| view.shift(x, y));
        }
        cx.notify();
        true
    }

    pub(super) fn image_panel(&self, pic: &Picture, cx: &mut Context<Self>) -> gpui::Div {
        let p = ui::palette();
        let opts = &self.settings.preferences;
        let image = pic.source.read(cx);
        let view = pic.motion.0.get();
        let mut toolbar = div()
            .flex()
            .items_center()
            .flex_none()
            .w_full()
            .bg(rgb(p.bg))
            .px(px(6.))
            .gap(px(2.))
            .h(px(34.))
            .border_b_1()
            .border_color(rgb(p.border));
        for &(action, title, icon) in TOOLS {
            if action == Action::In {
                toolbar = toolbar.child(div().h(px(16.)).w(px(1.)).mx(px(5.)).bg(rgb(p.border)));
            }
            let active = match action {
                Action::Chess => opts.image_chessboard,
                Action::Grid => opts.image_grid,
                Action::Fit => view.zoom.is_none(),
                _ => false,
            };
            let motion = pic.motion.clone();
            toolbar = toolbar.child(
                ui::action(title, icon, tr(title), active).on_click(cx.listener(move |this, _, _, cx| {
                    if matches!(action, Action::Chess | Action::Grid) {
                        this.toggle_image_option(action, cx);
                    } else {
                        motion.update(|view| view.adjust(action, None));
                        cx.notify();
                    }
                })),
            );
        }
        let units = if image.bytes < 1024 {
            format!("{} B", image.bytes)
        } else if image.bytes < 1024 * 1024 {
            format!("{:.1} KB", image.bytes as f32 / 1024.)
        } else {
            format!("{:.1} MB", image.bytes as f32 / (1024. * 1024.))
        };
        let info = format!("{} × {}   {}   {}", image.width, image.height, image.kind, units);
        toolbar = toolbar
            .child(
                div()
                    .flex_none()
                    .ml(px(6.))
                    .text_color(rgb(ui::fg()))
                    .child(format!("{:.0}%", view.scale() * 100.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr(px(8.))
                    .ml(px(10.))
                    .text_right()
                    .truncate()
                    .text_color(rgb(p.muted))
                    .child(info),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(toolbar)
            .child(pic.viewport(ui::image_colors(), opts.image_chessboard, opts.image_grid, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_image_decoder_reads_bmp_and_rejects_header_only_pixels() {
        let mut bytes = vec![0u8; 58];
        bytes[..2].copy_from_slice(b"BM");
        bytes[2] = 58;
        bytes[10] = 54;
        bytes[14] = 40;
        bytes[18] = 1;
        bytes[22] = 1;
        bytes[26] = 1;
        bytes[28] = 24;
        bytes[34] = 4;
        bytes[54..].copy_from_slice(&[7, 20, 93, 0]);
        let renderer = SvgRenderer::new(Arc::new(ui::Assets));
        let mut raster = Raster {
            format: RasterFormat::Bmp,
            width: 1,
            height: 1,
            encoded: bytes.clone(),
        };
        let result = Decoded::read(&mut raster, renderer.clone()).unwrap();
        assert_eq!((result.width, result.height, result.kind), (1, 1, "BMP"));
        assert_eq!(result.data.as_bytes(0).unwrap(), [7, 20, 93, 255]);
        assert!(raster.encoded.is_empty());
        raster.encoded = bytes[..54].to_vec();
        assert!(Decoded::read(&mut raster, renderer).is_none());
    }

    fn view(width: u32, height: u32) -> View {
        let mut view = View::new(width, height);
        view.viewport = Bounds::new(point(px(50.), px(100.)), size(px(404.), px(304.)));
        view
    }
    #[test]
    fn m5_image_fit_scales_small_icons_and_large_photos() {
        assert_eq!(view(16, 16).scale(), 8.);
        assert_eq!(view(16, 32).scale(), 6.);
        assert_eq!(view(320, 250).scale(), 1.);
        assert_eq!(view(800, 300).scale(), 0.5);
        let mut v = view(600, 600);
        assert_eq!(v.scale(), 0.5);
        v.adjust(Action::In, None);
        assert_eq!(v.scale(), 0.75);
        v.adjust(Action::In, None);
        assert_eq!(v.scale(), 1.);
        v.adjust(Action::In, None);
        assert_eq!(v.scale(), 2.);
        v.adjust(Action::Out, None);
        assert_eq!(v.scale(), 1.);
        v.adjust(Action::Fit, None);
        assert_eq!(v.scale(), 0.5);
    }

    #[test]
    fn m5_image_wheel_keeps_cursor_over_source_and_clamps_pan() {
        let mut v = view(1000, 500);
        v.adjust(Action::Actual, None);
        let anchor = point(px(192.), px(271.));
        let before = anchor - v.bounds().origin;
        v.adjust(Action::In, Some(anchor));
        let after = anchor - v.bounds().origin;
        assert_eq!(after.x, before.x * 2.);
        assert_eq!(after.y, before.y * 2.);
        v.shift(100000., -100000.);
        assert_eq!(v.bounds().origin.x, v.viewport.origin.x);
        assert_eq!(v.bounds().bottom(), v.viewport.bottom());
        v.adjust(Action::Fit, None);
        v.shift(100., 500.);
        assert_eq!(v.pan, point(0., 0.));
    }

    #[test]
    fn m5_image_grid_visits_only_visible_cells_at_deep_zoom() {
        assert_eq!(cell_range(px(-20000.), px(0.), px(101.), 5.), 4000..4021);
        let mut v = view(4096, 1024);
        for _ in 0..40 {
            v.adjust(Action::In, None);
        }
        assert_eq!(v.scale(), 32.);
        for _ in 0..40 {
            v.adjust(Action::Out, None);
        }
        assert!(v.scale() > 0.03 && v.scale() < 0.04);
    }
}
