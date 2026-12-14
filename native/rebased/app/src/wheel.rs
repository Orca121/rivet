//! Smooth discrete wheel input. Precise trackpad deltas stay with GPUI.
use super::*;
use gpui::{Pixels, ScrollDelta, ScrollEvent};
use std::cell::Cell;

#[derive(Default, Clone)]
pub(super) struct Wheel(Rc<Cell<Option<Motion>>>);

#[derive(Clone, Copy)]
struct Motion {
    started: Instant,
    from: Pixels,
    previous: Pixels,
    to: Pixels,
}

fn target(current: Pixels, pending: Option<Pixels>, delta: Pixels, max: Pixels) -> Pixels {
    let base = pending
        .filter(|&end| (end > current && delta > px(0.)) || (end < current && delta < px(0.)))
        .unwrap_or(current);
    (base + delta).clamp(-max.max(px(0.)), px(0.))
}

impl Wheel {
    pub fn list(&self, list: &UniformListScrollHandle) -> impl IntoElement + use<> {
        self.layer(&list.0.borrow().base_handle)
    }

    pub fn layer(&self, scroll: &ScrollHandle) -> impl IntoElement + use<> {
        let wheel = self.clone();
        let scroll = scroll.clone();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_scroll(move |event: &ScrollEvent, window, cx| {
                if !ui::smooth_scrolling() || event.modifiers.shift || event.modifiers.secondary(cx) || event.delta.precise() {
                    wheel.0.set(None);
                    return;
                }
                let ScrollDelta::Lines(lines) = event.delta else { return };
                if lines.y == 0. || lines.x != 0. || !lines.y.is_finite() {
                    return;
                }
                let current = scroll.offset().y;
                let previous = wheel.0.get();
                let pending = previous.filter(|m| (m.previous - current).abs() < px(1.)).map(|m| m.to);
                let to = target(current, pending, window.line_height() * lines.y, scroll.max_offset().y);
                if current == to {
                    wheel.0.set(None);
                    return;
                }
                wheel.0.set(Some(Motion {
                    started: Instant::now(),
                    from: current,
                    previous: current,
                    to,
                }));
                cx.stop_propagation();
                if previous.is_none() {
                    wheel.clone().schedule(scroll.clone(), window);
                }
            })
    }

    fn schedule(self, scroll: ScrollHandle, window: &Window) {
        window.on_next_frame(move |window, _| {
            let Some(mut motion) = self.0.take() else { return };
            let mut pos = scroll.offset();
            if !ui::smooth_scrolling() || (pos.y - motion.previous).abs() >= px(1.) {
                return;
            }
            let t = (motion.started.elapsed().as_secs_f32() / 0.11).min(1.);
            let step = 1. - (1. - t).powi(3);
            pos.y = (motion.from + (motion.to - motion.from) * step).clamp(-scroll.max_offset().y.max(px(0.)), px(0.));
            scroll.set_offset(pos);
            window.refresh();
            if t < 1. {
                motion.previous = pos.y;
                self.0.set(Some(motion));
                self.schedule(scroll, window);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_wheel_accumulates_lines_and_reverses_immediately() {
        let scroll = |delta| target(px(-20.), Some(px(-60.)), px(delta), px(100.));
        assert_eq!(scroll(-20.), px(-80.));
        assert_eq!(scroll(10.), px(-10.));
        assert_eq!(scroll(-100.), px(-100.));
        assert_eq!(scroll(90.), px(0.));
        assert_eq!(target(px(0.), None, px(-40.), px(0.)), px(0.));
    }
}
