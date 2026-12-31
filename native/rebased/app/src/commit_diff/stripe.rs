//! Project visible Diff changes and text matches onto the outer scrollbars.
use super::*;
use layout::Fill;
use std::ops::Range;

const SLOP: f32 = 4.;
const MIN_HEIGHT: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Change(usize, Fill),
    Match(usize),
}

#[derive(Clone, Copy, Debug)]
struct Mark {
    target: Target,
    top: f32,
    bottom: f32,
}

fn project(data: &Layout, side: usize, height: f32, pitch: f32, matches: &[(usize, usize)]) -> Vec<Mark> {
    let rows = &data.lines[side];
    let unit = (height / rows.len().max(1) as f32).min(pitch);
    let mut marks: Vec<Mark> = Vec::new();
    let mut add = |range: Range<usize>, target: Target| {
        let top = (unit * range.start as f32).floor().min((height - MIN_HEIGHT).max(0.));
        let end = (unit * range.end.saturating_sub(1) as f32).floor();
        let bottom = end.max(top + MIN_HEIGHT).min(height);
        if let Some(previous) = marks
            .last_mut()
            .filter(|m| m.top == top && matches!(m.target, Target::Match(_)) == matches!(target, Target::Match(_)))
        {
            previous.bottom = previous.bottom.max(bottom);
            return;
        }
        marks.push(Mark { target, top, bottom });
    };
    if data.format.options.unified {
        for change in data.changes.iter().filter(|c| c.visible) {
            let mut first = change.sides[0].start;
            while first < change.sides[0].end {
                let row = &rows[first];
                let mut end = first + 1;
                while end < change.sides[0].end && rows[end].fill == row.fill && data.region(rows[end].source) == data.region(row.source) {
                    end += 1;
                }
                if let Some(color) = row.fill {
                    add(first..end, Target::Change(row.source, color));
                }
                first = end;
            }
        }
    } else {
        for region in &data.regions {
            let range = region.sides[side].clone();
            let source = rows[range.clone()]
                .iter()
                .find(|r| r.content == Content::Text)
                .map_or(region.source, |r| r.source);
            add(range, Target::Change(source, region.fill));
        }
    }
    for &(row, index) in matches {
        add(row..row + 1, Target::Match(index));
    }
    marks
}

fn nearest(marks: &[Mark], y: f32) -> Option<Target> {
    marks
        .iter()
        .filter(|m| y >= m.top - SLOP && y <= m.bottom + SLOP)
        .rev()
        .min_by(|a, b| (a.top - y).abs().total_cmp(&(b.top - y).abs()))
        .map(|m| m.target)
}

impl Viewer {
    fn jump_to_mark(&self, data: &Layout, side: usize, source: usize) {
        self.clear_text();
        self.side.set(side);
        let index = data.locate(side, source);
        if let Some(row) = data.lines[side]
            .get(index)
            .filter(|r| r.content == Content::Text && r.source == source)
        {
            self.select_text(side, index, row.slice.start, None);
            self.end_drag();
            self.reveal_caret.set(true);
        } else {
            self.select_change(source);
        }
        self.lists[side].scroll_to_item_strict(index, ScrollStrategy::Center);
    }
}

pub(super) fn track(doc: &Document, side: usize, left: bool, cx: &Context<RootView>) -> impl IntoElement + use<> {
    let data = doc.layout.clone();
    let view = doc.view.clone();
    let colors = ui::diff();
    let pitch = ui::editor_height();
    let matches = view.find_markers(side, &data);
    let marks = canvas(
        move |bounds, window, _| {
            let height = f32::from(bounds.size.height);
            project(&data, side, height, pitch, matches.as_deref().unwrap_or_default())
                .into_iter()
                .map(|mark| {
                    let rect = |top, end| Bounds::new(point(bounds.left(), bounds.top() + px(top)), size(bounds.size.width, px(end - top)));
                    let target = rect((mark.top - SLOP).max(0.), (mark.bottom + SLOP).min(height));
                    let hitbox = window.insert_hitbox(target, gpui::HitboxBehavior::Normal);
                    let color = match mark.target {
                        Target::Change(_, fill) => fill.color(colors),
                        Target::Match(_) => colors.find.stripe,
                    };
                    (rect(mark.top, mark.bottom), color, hitbox)
                })
                .collect::<Vec<_>>()
        },
        move |_, marks, window, _| {
            for (area, color, hitbox) in marks {
                window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
                window.paint_quad(gpui::fill(area, rgb(color)));
            }
        },
    )
    .size_full();
    div()
        .id(("diff-stripe", side))
        .absolute()
        .top_0()
        .when(left, |c| c.left_0())
        .when(!left, |c| c.right_0())
        .h_full()
        .w(px(10.))
        .child(marks)
        .on_click(cx.listener(move |_, event: &gpui::ClickEvent, window, cx| {
            let gpui::ClickEvent::Mouse(click) = event else { return };
            if (click.up.position - click.down.position).magnitude() > 3. {
                return;
            }
            let Some(data) = view.current() else { return };
            let bounds = view.scroll(side).bounds();
            let matches = view.find_markers(side, &data);
            let marks = project(
                &data,
                side,
                f32::from(bounds.size.height),
                pitch,
                matches.as_deref().unwrap_or_default(),
            );
            let y = f32::from(click.up.position.y - bounds.top());
            if let Some(target) = nearest(&marks, y) {
                window.focus(view.text_focus(side, cx), cx);
                match target {
                    Target::Change(source, _) => view.jump_to_mark(&data, side, source),
                    Target::Match(index) => view.jump_to_match(&data, index),
                }
                cx.notify();
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample;
    use super::*;

    const PATCH: &str = "@@ -1,4 +1,5 @@\n a\n-old\n+new\n+added\n b\n c\n";

    #[test]
    fn m0_short_diff_marks_use_the_line_pitch_and_pick_the_clicked_revision() {
        let data = sample(PATCH, DiffOptions::default(), false);
        let left = project(&data, 0, 500., 21., &[]);
        let right = project(&data, 1, 500., 21., &[]);
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].top, left[0].bottom), (21., 23.));
        assert_eq!((right[0].top, right[0].bottom), (21., 42.));
        assert_eq!(nearest(&left, 24.), Some(Target::Change(2, Fill::Modified)));
        assert_eq!(nearest(&left, 36.), None);
        assert_eq!(nearest(&right, 36.), Some(Target::Change(3, Fill::Modified)));
        let view = Viewer::with_layout(data);
        let layout = view.current().unwrap();
        view.select_all_text(1);
        let Target::Change(source, _) = right[0].target else {
            panic!("expected a change")
        };
        view.jump_to_mark(&layout, 1, source);
        assert_eq!(view.copy_text(1).unwrap(), "new");
        assert!(view.reveal_caret.get());
        assert!(view.selecting.get().is_none());
    }

    #[test]
    fn m0_unified_marks_distinguish_additions_and_removals_and_skip_hidden_changes() {
        let unified = |highlight| {
            sample(
                PATCH,
                DiffOptions {
                    unified: true,
                    highlight,
                    ..Default::default()
                },
                false,
            )
        };
        let marks = project(&unified(DiffOptions::default().highlight), 0, 60., 21., &[]);
        assert_eq!(marks.len(), 2);
        assert_eq!(nearest(&marks, 11.), Some(Target::Change(2, Fill::Removed)));
        assert_eq!(nearest(&marks, 21.), Some(Target::Change(3, Fill::Added)));
        let split = project(&unified(DiffHighlight::Split), 0, 60., 21., &[]);
        assert_eq!(nearest(&split, 31.), Some(Target::Change(4, Fill::Added)));
        assert!(project(&unified(DiffHighlight::Off), 0, 60., 21., &[]).is_empty());
    }

    #[test]
    fn m0_find_marks_take_priority_only_at_the_same_position() {
        let data = sample(PATCH, DiffOptions::default(), false);
        let marks = project(&data, 1, 500., 21., &[(1, 2), (1, 3), (4, 6)]);
        assert_eq!(marks.len(), 3);
        assert_eq!(nearest(&marks, 22.), Some(Target::Match(2)));
        assert_eq!(nearest(&marks, 39.), Some(Target::Change(3, Fill::Modified)));
        assert_eq!(nearest(&marks, 84.), Some(Target::Match(6)));
        assert_eq!(nearest(&marks, 72.), None);
    }

    #[test]
    fn m0_end_of_file_deletion_marks_stay_on_the_track_without_selecting_a_context_line() {
        let data = sample("@@ -1,3 +1,2 @@\n same\n here\n-last\n", DiffOptions::default(), false);
        let marks = project(&data, 1, 12., 21., &[]);
        assert_eq!((marks[0].top, marks[0].bottom), (10., 12.));
        let view = Viewer::with_layout(data);
        let Target::Change(source, _) = marks[0].target else {
            panic!("expected a deletion")
        };
        view.jump_to_mark(&view.current().unwrap(), 1, source);
        assert_eq!(view.cursor.get(), 3);
        assert!(view.selection.get().is_none());
    }
}
