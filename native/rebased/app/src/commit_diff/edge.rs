//! Follow a selection when the pointer leaves the Diff viewport.
use super::*;
use gpui::{MouseMoveEvent, Pixels, Point};
use std::time::Instant;

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pointer: Point<Pixels>,
    since: Instant,
}

fn clamped(p: Point<Pixels>, bounds: Bounds<Pixels>) -> Point<Pixels> {
    point(
        p.x.max(bounds.left()).min((bounds.right() - px(1.)).max(bounds.left())),
        p.y.max(bounds.top()).min((bounds.bottom() - px(1.)).max(bounds.top())),
    )
}

fn offset(distance: Pixels, elapsed: f32) -> Pixels {
    let distance = f32::from(distance);
    if distance == 0. {
        return px(0.);
    }
    px(distance.signum() * (90. + distance.abs() * 18.).min(1440.) * elapsed.clamp(0.004, 0.05))
}

impl Viewer {
    pub(super) fn end_drag(&self) {
        self.selecting.set(None);
        self.edge.set(None);
    }

    pub(super) fn track_edge(&self, event: &MouseMoveEvent, window: &mut Window) {
        let Some(side) = self.selecting.get() else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_drag();
            return;
        }
        let inside = clamped(event.position, self.scroll(side).bounds());
        if inside == event.position {
            self.edge.set(None);
        } else {
            self.edge.set(Some(Edge {
                pointer: event.position,
                since: self.edge.get().map_or_else(Instant::now, |edge| edge.since),
            }));
            window.refresh();
        }
    }

    pub(super) fn drag_target(&self, side: usize, data: &Layout) -> Option<(usize, Point<Pixels>)> {
        let edge = self.edge.get().filter(|_| self.selecting.get() == Some(side))?;
        let scroll = self.scroll(side);
        let bounds = scroll.bounds();
        let at = clamped(edge.pointer, bounds);
        let rows = &data.lines[side];
        let pitch = ui::editor_height();
        let row = |y| (f32::from(y) / pitch).floor().max(0.) as usize;
        let first = row(-scroll.offset().y);
        let last = row(bounds.size.height - scroll.offset().y - px(1.)).min(rows.len().checked_sub(1)?);
        if first > last {
            return None;
        }
        let index = row(at.y - bounds.top() - scroll.offset().y).clamp(first, last);
        let target = (first..=last)
            .filter(|&i| rows[i].content == Content::Text)
            .min_by_key(|&i| i.abs_diff(index))?;
        Some((target, at))
    }

    pub(super) fn extend_edge(&self, side: usize, index: usize, at: Point<Pixels>, byte: usize, window: &mut Window) {
        let Some(data) = self.current() else { return };
        if self.drag_target(side, &data) != Some((index, at)) {
            return;
        }
        let previous = self.selection.get();
        let edge = self.edge.get();
        self.select_text(side, index, byte, None);
        self.edge.set(edge);
        if previous != self.selection.get() {
            window.refresh();
        }
    }

    pub(super) fn scroll_edge(&self, side: usize, window: &mut Window) {
        let Some(edge) = self.edge.get().filter(|_| self.selecting.get() == Some(side)) else {
            return;
        };
        let at = clamped(edge.pointer, self.scroll(side).bounds());
        let scroll = self.scroll(side);
        let elapsed = edge.since.elapsed().as_secs_f32();
        let before = scroll.offset();
        let limit = scroll.max_offset();
        let x = before.x - offset(edge.pointer.x - at.x, elapsed);
        let y = before.y - offset(edge.pointer.y - at.y, elapsed);
        let next = point(x.max(-limit.x).min(px(0.)), y.max(-limit.y).min(px(0.)));
        self.edge.set(Some(Edge {
            pointer: edge.pointer,
            since: Instant::now(),
        }));
        if before != next {
            scroll.set_offset(next);
            window.refresh();
        }
    }

    pub(super) fn reveal_x(&self, side: usize, x: Pixels, window: &mut Window) {
        if !self.reveal_caret.replace(false) {
            return;
        }
        let scroll = self.scroll(side);
        let bounds = scroll.bounds();
        let unified = self.current().is_some_and(|d| d.format.options.unified);
        let sign = if unified { panes::SIGN_WIDTH } else { 0. };
        let padding = panes::text_padding(f32::from(bounds.size.width), unified, ui::editor_size());
        let left = bounds.left() + px(padding + sign);
        let right = (bounds.right() - px(padding.max(1.))).max(left);
        let offset = scroll.offset();
        let target = (offset.x + x.clamp(left, right) - x).clamp(-scroll.max_offset().x.max(px(0.)), px(0.));
        if target != offset.x {
            scroll.set_offset(point(target, offset.y));
            window.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m0_edge_drag_tracks_only_the_axis_outside_the_pane() {
        let bounds = Bounds::new(point(px(120.), px(40.)), size(px(200.), px(80.)));
        assert_eq!(clamped(point(px(160.), px(130.)), bounds), point(px(160.), px(119.)));
        assert_eq!(clamped(point(px(90.), px(30.)), bounds), point(px(120.), px(40.)));
        assert_eq!(offset(px(0.), 0.02), px(0.));
        assert!(offset(px(-5.), 0.02) < px(0.));
        assert!(offset(px(24.), 0.02) > offset(px(4.), 0.02));
        assert!(offset(px(1000.), 2.) <= px(72.));
    }
}
