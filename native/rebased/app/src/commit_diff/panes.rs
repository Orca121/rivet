use super::*;
use gpui::component::menu::PopupMenuItem as Item;
use gpui::component::scroll::{Scrollbar, ScrollbarMode, ScrollbarPlacement};
use layout::{Fill, Line};
use selection::DisplayMap;
use std::ops::Range;
use ui::ContextMenuExt;

const DIVIDER: f32 = 24.;
const TEXT_PADDING: f32 = 7.;
pub(super) const SIGN_WIDTH: f32 = 18.;

pub(super) fn text_padding(width: f32, unified: bool, font: f32) -> f32 {
    let space = width - if unified { SIGN_WIDTH } else { 0. };
    ((space - font * 0.63) / 2.).floor().clamp(0., TEXT_PADDING)
}

fn backdrop(fill: Option<Fill>, e: colors::Editor) -> u32 {
    let Some(fill) = fill else { return e.bg };
    let color = fill.color(e);
    if fill != Fill::Modified {
        return color;
    }
    let blend = |shift: u32| (((e.bg >> shift) & 255) * 3 + ((color >> shift) & 255) * 2) / 5;
    (blend(16) << 16) | (blend(8) << 8) | blend(0)
}

pub(super) fn display_text(model: &Layout, row: &Line) -> (String, DisplayMap) {
    let full = layout::text(&model.page.lines[row.source]);
    let slice = &full[row.slice.clone()];
    let options = model.format.options;
    let tabs = model.format.tab_size.max(1);
    let mut map = DisplayMap::new(row);
    if !options.whitespace && !options.guides && !slice.contains('\t') {
        return (slice.to_owned(), map);
    }
    let mut result = String::with_capacity(slice.len());
    let mut indent = row.slice.start == 0;
    let mut column = 0;
    for (offset, ch) in slice.char_indices() {
        let start = result.len();
        if matches!(ch, ' ' | '\t') {
            let spaces = layout::width(ch, column, tabs);
            for i in 0..spaces {
                result.push(if options.guides && indent && column > 0 && column % tabs == 0 {
                    '│'
                } else if !options.whitespace {
                    ' '
                } else if ch == '\t' && i == 0 {
                    '→'
                } else {
                    '·'
                });
                column += 1;
            }
        } else {
            indent = false;
            column += layout::width(ch, column, tabs);
            result.push(ch);
        }
        if matches!(ch, ' ' | '\t') {
            map.replace(offset, start..result.len());
        }
    }
    (result, map)
}

fn divider_paint(model: Rc<Layout>, viewer: Rc<Viewer>) -> impl IntoElement {
    let colors = ui::diff();
    let pitch = ui::editor_height();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let offsets = [viewer.scroll(0).offset().y, viewer.scroll(1).offset().y];
            let top = bounds.origin.y;
            let left = bounds.origin.x;
            let right = left + bounds.size.width;
            let mid = left + bounds.size.width * 0.5;
            let bottom = top + bounds.size.height;
            let y = |side: usize, row: usize| top + offsets[side] + px(pitch * row as f32);
            let start = model
                .regions
                .partition_point(|b| y(0, b.sides[0].end) < top && y(1, b.sides[1].end) < top);
            for block in &model.regions[start..] {
                let a = y(0, block.sides[0].start);
                let b = y(1, block.sides[1].start);
                if a > bottom && b > bottom {
                    break;
                }
                let c = y(0, block.sides[0].end);
                let d = y(1, block.sides[1].end);
                let mut path = PathBuilder::fill();
                path.move_to(point(left, a));
                path.cubic_bezier_to(point(right, b), point(mid, a), point(mid, b));
                path.line_to(point(right, d));
                path.cubic_bezier_to(point(left, c), point(mid, d), point(mid, c));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(backdrop(Some(block.fill), colors)));
                }
                for (start, end) in [(a, b), (c, d)] {
                    if start == end {
                        continue;
                    }
                    let mut edge = PathBuilder::stroke(px(1.));
                    edge.move_to(point(left, start));
                    edge.cubic_bezier_to(point(right, end), point(mid, start), point(mid, end));
                    if let Ok(path) = edge.build() {
                        window.paint_path(path, rgb(block.fill.color(colors)));
                    }
                }
            }
        },
    )
    .size_full()
}

fn checkbox(
    doc: &Document,
    file: &Arc<WorktreeView>,
    row: Option<usize>,
    checked: bool,
    partial: bool,
    cx: &Context<RootView>,
) -> gpui::Stateful<gpui::Div> {
    let view = doc.view.clone();
    let expected = file.clone();
    let label = match (row, checked) {
        (Some(_), true) => "diff.exclude.change",
        (Some(_), false) => "diff.include.change",
        (None, true) => "diff.exclude",
        (None, false) => "diff.include",
    };
    let mut tip = if row.is_some() {
        doc.toggle_tip.clone()
    } else {
        tr("diff.toggle.file").into()
    };
    if doc.layout.format.options.ignore != DiffIgnore::None {
        tip.push_str(&format!("\n{}", tr("diff.toggle.whitespace")));
    }
    let busy = doc.updating || view.writing.get();
    ui::interactive(("diff-inclusion", row.unwrap_or(usize::MAX)))
        .role(gpui::Role::CheckBox)
        .aria_label(tr(label))
        .aria_toggled(if partial {
            gpui::Toggled::Mixed
        } else if checked {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .child(
            ui::check_state(checked, partial)
                .size(px(14.))
                .rounded(px(2.))
                .when(!checked && !partial, |el| {
                    el.bg(gpui::transparent_black())
                        .border_color(rgb(if ui::is_dark() { 0xb4b8bf } else { 0x6c707e }))
                }),
        )
        .tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
        .when(busy, |button| button.opacity(0.45))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if !busy {
                let target = row.map_or(Inclusion::File(!checked), Inclusion::Change);
                this.set_diff_inclusion(view.clone(), expected.clone(), target, cx);
            }
        }))
}

#[derive(Clone, Copy)]
struct Column {
    width: f32,
    gutter: f32,
    numbers: bool,
}

impl Column {
    fn new(doc: &Document, side: usize) -> Self {
        let data = &doc.layout;
        let options = data.format.options;
        let full = f32::from(doc.view.bounds.get().size.width);
        let ratio = doc.view.ratio(0.5);
        let width = if full == 0. {
            f32::INFINITY
        } else if options.unified {
            full
        } else {
            full * if side == 0 { ratio } else { 1. - ratio } - DIVIDER * 0.5
        };
        let controls = (options.unified || side == 1) && doc.worktree.as_ref().is_some_and(|f| f.included_count().is_some());
        let digits = data.page.total_rows.max(1).ilog10() as f32 + 1.;
        Self::fit(
            width,
            options.numbers.unwrap_or_else(ui::show_numbers),
            options.unified,
            controls,
            ui::editor_size(),
            digits,
        )
    }

    fn fit(width: f32, numbers: bool, unified: bool, controls: bool, font: f32, digits: f32) -> Self {
        let preferred = (font * 3.8).max(44.);
        let padding = if controls { 23. } else { 10. };
        let required = (font * 0.63 * digits + 4. + padding) * if unified { 2. } else { 1. };
        let space = width - 10. - TEXT_PADDING - if unified { SIGN_WIDTH } else { 0. };
        let numbers = numbers && space >= required + font;
        let gutter = if numbers {
            let normal = if unified { 2. * preferred } else { preferred + 8. };
            normal.min(space - 5. * font).max(required)
        } else if controls {
            (space - font).clamp(20., 27.)
        } else {
            0.
        };
        Self { width, gutter, numbers }
    }
}

fn title(doc: &Document, side: usize, column: Column, cx: &Context<RootView>, git: &GitPanel) -> gpui::Stateful<gpui::Div> {
    let file = doc.path.as_deref().and_then(project::git_path);
    let name = doc
        .path
        .as_deref()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let unified = doc.layout.format.options.unified;
    let space = if unified { (column.width - 36.) / 2. } else { column.width - 12. };
    let label = if unified {
        format!("{}  {}  →  {}", doc.left, name, doc.right)
    } else if side == 0 {
        format!("{}  {}", doc.left, name)
    } else {
        doc.right.clone()
    };
    let title = div()
        .id(("diff-revision", side))
        .when(space < 220., |title| {
            title.tooltip(move |window, cx| ui::row_tooltip(label.clone(), window, cx))
        })
        .flex()
        .items_center()
        .flex_none()
        .gap(px(4.))
        .px(px(6.))
        .w_full()
        .h(px(29.))
        .bg(rgb(ui::diff().bg))
        .text_color(rgb(ui::diff().fg))
        .border_b_1()
        .border_color(rgb(if !doc.layout.format.options.unified && side == doc.view.side.get() {
            ui::palette().accent
        } else {
            ui::border()
        }))
        .overflow_hidden();
    let old = div()
        .flex()
        .items_center()
        .gap(px(3.))
        .min_w_0()
        .overflow_hidden()
        .child(ui::icon("icons/locked.svg"))
        .when(space >= 48., |old| {
            let hash = overflow::label_width(&doc.left, cx);
            old.child(
                div()
                    .min_w_0()
                    .when(space >= 19. + hash, |id| id.flex_none())
                    .truncate()
                    .child(doc.left.clone()),
            )
            .when(space >= 50. + hash && !name.is_empty(), |old| {
                old.child(div().ml(px(5.)).min_w_0().text_color(rgb(ui::muted())).truncate().child(name))
            })
        });
    let mut current = div().flex().items_center().gap(px(8.)).min_w_0().overflow_hidden();
    let mut remaining = space;
    if let Some(path) = file.filter(|_| doc.source != Source::Log) {
        if let Some(entry) = git
            .status_by_path
            .get(&path)
            .and_then(|&index| git.status.get(index))
            .filter(|e| !e.is_unmerged())
        {
            let all = changes::fully_included(entry);
            let partial = changes::checked(entry) && !all;
            if let Some(file) = doc.worktree.as_ref().filter(|f| !partial || f.included_count().is_some()) {
                let inset = if !unified && file.included_count().is_some() {
                    (column.gutter - 27.).max(0.)
                } else {
                    0.
                };
                current = current.ml(px(inset));
                remaining -= inset + 30.;
                current = current.child(checkbox(doc, file, None, all, partial, cx).size(px(22.)));
            }
        }
    } else if doc.source == Source::Log {
        current = current.child(ui::icon("icons/locked.svg"));
        remaining -= 24.;
    }
    if remaining >= 25. {
        current = current.child(div().min_w_0().truncate().child(doc.right.clone()));
    }
    if unified {
        title.child(old).child(ui::icon("icons/arrowRight.svg")).child(current)
    } else if side == 0 {
        title.child(old)
    } else {
        title.child(current)
    }
}

fn gutter(doc: &Document, side: usize, column: Column, cx: &Context<RootView>) -> AnyElement {
    let model = &doc.layout;
    let unified = model.format.options.unified;
    let inclusion = doc
        .worktree
        .as_ref()
        .filter(|f| (unified || side == 1) && f.included_count().is_some());
    if !column.numbers && inclusion.is_none() {
        return div().into_any_element();
    }
    let e = ui::diff();
    let pitch = ui::editor_height();
    let rows = &model.lines[side];
    let scroll = doc.view.scroll(side);
    let offset = -f32::from(scroll.offset().y);
    let first = (offset / pitch).floor().max(0.) as usize;
    let count = (f32::from(scroll.bounds().size.height) / pitch).ceil() as usize + 2;
    let active = doc.view.cursor.get();
    let current = model.region(active);
    let mut gutter = ui::editor_text(div())
        .relative()
        .h_full()
        .flex_none()
        .overflow_hidden()
        .w(px(column.gutter))
        .bg(rgb(e.bg));
    if column.numbers {
        for (index, row) in rows.iter().enumerate().skip(first).take(count) {
            let numbers = row.numbers(&model.page);
            let selected = row.source == active || current.is_some() && current == model.region(row.source);
            let number = |n: Option<usize>, last: bool| {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .pr(px(if last && inclusion.is_some() { 23. } else { 10. }))
                    .child(n.map(|n| n.to_string()).unwrap_or_default())
            };
            let view = doc.view.clone();
            let source = row.source;
            let mut line = div()
                .id(("diff-line-number", index))
                .absolute()
                .left_0()
                .top(px(index as f32 * pitch - offset))
                .w_full()
                .h(px(pitch))
                .flex()
                .items_center()
                .text_color(rgb(if selected { e.active_number } else { e.numbers }))
                .bg(rgb(backdrop(row.fill, e)))
                .when(selected, |line| line.border_l_2().border_color(rgb(ui::palette().accent)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    view.select_row(side, index, source);
                    cx.notify();
                }));
            line = if unified {
                line.child(number(numbers.0, false)).child(number(numbers.1, true))
            } else {
                line.child(number(if side == 0 { numbers.0 } else { numbers.1 }, true))
            };
            gutter = gutter.child(line);
        }
    }
    if let Some(file) = inclusion {
        let position = |block: &layout::Change| block.sides[side].start.min(rows.len().saturating_sub(1));
        let from = model.changes.partition_point(|block| position(block) < first);
        for block in &model.changes[from..] {
            let index = position(block);
            if index >= first + count {
                break;
            }
            let source = block.source.start;
            if let Some(checked) = file.included(source) {
                gutter = gutter.child(
                    checkbox(doc, file, Some(source), checked, false, cx)
                        .absolute()
                        .top(px(index as f32 * pitch - offset))
                        .right_0()
                        .h(px(pitch))
                        .w(px(20.)),
                );
            }
        }
    }
    gutter.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_keep_diff_controls_reachable_at_narrow_widths() {
        let normal = Column::fit(480., true, false, true, 13., 2.);
        let narrow = Column::fit(80., true, false, true, 13., 2.);
        let tiny = Column::fit(38., true, false, true, 13., 2.);
        assert!(normal.numbers && narrow.numbers && !tiny.numbers);
        assert!(narrow.gutter < normal.gutter);
        assert_eq!(tiny.gutter, 20.);
        assert_eq!(Column::fit(38., true, false, false, 13., 2.).gutter, 0.);
        assert_eq!(Column::fit(480., false, false, true, 13., 2.).gutter, 27.);
        assert!(Column::fit(480., true, true, true, 13., 2.).gutter > normal.gutter);
        assert!(!Column::fit(80., true, true, true, 13., 2.).numbers);
        assert_eq!(normal.gutter, 13. * 3.8 + 8.);
        assert_eq!(text_padding(tiny.width - tiny.gutter - 10., false, 13.), 0.);
        assert_eq!(text_padding(25., true, 13.), 0.);
        assert_eq!(text_padding(480., true, 13.), TEXT_PADDING);
    }
}

struct CodeRows<'a> {
    data: &'a Layout,
    side: usize,
    view: &'a Rc<Viewer>,
    active: bool,
    padding: f32,
    target: Option<(usize, gpui::Point<gpui::Pixels>)>,
}

impl CodeRows<'_> {
    fn render(&self, index: usize, syntax: &[(Range<usize>, gpui::HighlightStyle)], cx: &Context<RootView>) -> AnyElement {
        let Self {
            data,
            side,
            view,
            active,
            padding,
            target,
        } = *self;
        let target = target.filter(|(idx, _)| *idx == index).map(|(_, point)| point);
        let row = &data.lines[side][index];
        let e = ui::diff();
        let source = row.source;
        let mut line = ui::editor_text(div())
            .id(("diff-content-row", index))
            .flex()
            .items_center()
            .h(px(ui::editor_height()))
            .min_w_full()
            .px(px(padding))
            .whitespace_nowrap()
            .bg(rgb(backdrop(row.fill, e)))
            .text_color(rgb(e.fg));
        match row.content {
            Content::File => {
                let name = data
                    .page
                    .file_at(row.source)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                line = line.bg(rgb(ui::panel())).text_color(rgb(ui::muted())).child(name);
            }
            Content::Fold(count) => {
                let hidden = if count > 0 {
                    format!("… {count} {} …", tr("diff.hidden"))
                } else {
                    "…".to_owned()
                };
                line = line.bg(rgb(e.gutter)).text_color(rgb(e.active_number)).child(hidden);
                if data.page.coordinates[source] != (None, None) {
                    let view = view.clone();
                    line = line
                        .cursor_pointer()
                        .hover(|line| line.bg(rgb(ui::hover())))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            view.expand(source);
                            cx.notify();
                        }));
                }
            }
            Content::Blank => {}
            Content::Text => {
                let (text, map) = display_text(data, row);
                let syntax = syntax
                    .iter()
                    .filter_map(|(r, style)| map.visible_range(row, r).map(|bytes| (bytes, *style)));
                let spans = row.emphasis.iter().filter_map(|r| map.visible_range(row, r)).collect();
                let selected = view.selection.get().and_then(|s| s.range(side, row)).map(|r| map.display_range(r));
                if data.format.options.unified {
                    let sign = match &data.page.lines[source] {
                        DiffLine::Added(_) => "+",
                        DiffLine::Removed(_) => "−",
                        _ => " ",
                    };
                    line = line.child(div().w(px(SIGN_WIDTH)).child(sign));
                }
                let matches = view.find_ranges(side, row, &map);
                let outline = view.current_match().and_then(|s| s.range(side, row)).map(|r| map.display_range(r));
                let styled = ui::diff_source(text, syntax, spans, selected, matches);
                let layout = styled.layout().clone();
                let caret = view
                    .selection
                    .get()
                    .filter(|_| active || view.reveal_caret.get())
                    .and_then(|s| s.caret(side, row, &map, layout::text(&data.page.lines[source]).len()));
                let caret_layout = layout.clone();
                let hit = Rc::new(move |at| map.hit(&layout, at));
                let after = view.clone();
                let inside = hit.clone();
                let down = view.clone();
                let start = hit.clone();
                let drag = view.clone();
                line = line
                    .cursor_text()
                    .relative()
                    .child(div().flex_none().child(styled))
                    .when(caret.is_some() || target.is_some() || outline.is_some(), |line| {
                        line.child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, window, _| {
                                    if let Some(at) = target {
                                        let byte = inside(at);
                                        let view = after.clone();
                                        window.on_next_frame(move |window, _| view.extend_edge(side, index, at, byte, window));
                                    }
                                    if let Some(range) = outline {
                                        if let (Some(start), Some(end)) = (
                                            caret_layout.position_for_index(range.start),
                                            caret_layout.position_for_index(range.end),
                                        ) {
                                            let width = (end.x - start.x).abs() + px(2.);
                                            let area = Bounds::new(
                                                point(start.x.min(end.x) - px(1.), bounds.top()),
                                                size(width, bounds.size.height),
                                            );
                                            window.paint_quad(
                                                gpui::outline(area, rgb(e.caret), gpui::BorderStyle::Solid).corner_radii(px(3.)),
                                            );
                                        }
                                    }
                                    let Some(at) = caret else { return };
                                    let x = caret_layout.position_for_index(at).unwrap_or(caret_layout.bounds().origin).x;
                                    if after.reveal_caret.get() {
                                        window.on_next_frame(move |window, _| {
                                            if after.side.get() == side {
                                                after.reveal_x(side, x, window);
                                            }
                                        });
                                    }
                                    let area = Bounds::new(
                                        point(x, bounds.top() + px(1.)),
                                        size(px(1.), (bounds.size.height - px(2.)).max(px(1.))),
                                    );
                                    if active {
                                        window.paint_quad(gpui::fill(area, rgb(e.fg)));
                                    }
                                },
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, ev: &MouseDownEvent, window, cx| {
                            window.focus(down.text_focus(side, cx), cx);
                            window.prevent_default();
                            cx.stop_propagation();
                            down.select_text(side, index, start(ev.position), Some(ev));
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |_, ev: &gpui::MouseMoveEvent, _, cx| {
                        if drag.selecting.get() == Some(side) && ev.pressed_button == Some(MouseButton::Left) {
                            drag.select_text(side, index, hit(ev.position), None);
                            cx.notify();
                        }
                    }));
            }
        }
        line.into_any_element()
    }
}

impl RootView {
    fn diff_column(&self, doc: &Document, side: usize, cx: &mut Context<Self>) -> AnyElement {
        let data = doc.layout.clone();
        let view = doc.view.clone();
        let column = Column::new(doc, side);
        let label = title(doc, side, column, cx, &self.git);
        let gutter = gutter(doc, side, column, cx);
        let source = doc.source;
        let lang = doc.path.as_deref().map(|path| self.file_language(Some(path)));
        let list = uniform_list(
            ("diff-code", side),
            data.lines[side].len(),
            cx.processor(move |this, range: Range<usize>, window, cx| {
                let active = (this.focus_handle.is_focused(window) || view.text_focused(window, cx))
                    && this.active_diff().is_some_and(|v| Rc::ptr_eq(v, &view));
                let rows = CodeRows {
                    data: &data,
                    side,
                    view: &view,
                    active,
                    padding: text_padding(
                        f32::from(view.scroll(side).bounds().size.width),
                        data.format.options.unified,
                        ui::editor_size(),
                    ),
                    target: view.drag_target(side, &data),
                };
                let mut previous = None;
                let mut syntax = Vec::new();
                range
                    .map(|idx| {
                        let row = &data.lines[side][idx];
                        if row.content == Content::Text && previous != Some(row.source) {
                            let file;
                            let language = if let Some(lang) = &lang {
                                lang
                            } else {
                                file = this.file_language(data.page.file_at(row.source));
                                &file
                            };
                            syntax = ui::diff_syntax(layout::text(&data.page.lines[row.source]), language);
                            previous = Some(row.source);
                        }
                        rows.render(idx, &syntax, cx)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&doc.view.lists[side])
        .with_width_from_item((!doc.layout.lines[side].is_empty()).then_some(doc.layout.widest[side]))
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .size_full();
        let scroll = &doc.view.lists[side];
        let outer_left = side == 0 && !doc.layout.format.options.unified;
        let placement = if outer_left {
            ScrollbarPlacement::BottomLeft
        } else {
            ScrollbarPlacement::BottomRight
        };
        let up = doc.view.clone();
        let outside = up.clone();
        let menu_view = up.clone();
        let owner = cx.weak_entity();
        let code = div()
            .id(("diff-text", side))
            .track_focus(doc.view.text_focus(side, cx))
            .on_mouse_up(MouseButton::Left, move |_, _, _| up.end_drag())
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| outside.end_drag())
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(
                div()
                    .size_full()
                    .when(outer_left, |code| code.pl(px(10.)))
                    .when(!outer_left, |code| code.pr(px(10.)))
                    .child(list),
            )
            .child(doc.view.wheel[side].list(scroll))
            .child(
                div().absolute().top_0().left_0().size_full().child(
                    Scrollbar::vertical(scroll)
                        .id("diff-v")
                        .placement(placement)
                        .mode(ScrollbarMode::Always)
                        .styles(|styles| styles.track(|t| t.width(px(10.))).thumb(|t| t.width(px(7.)).inset(px(1.5))))
                        .viewport_from_layout(),
                ),
            )
            .child(stripe::track(doc, side, outer_left, cx))
            .when(!doc.layout.format.options.wrap, |el| {
                el.child(
                    div().absolute().top_0().left_0().size_full().child(
                        Scrollbar::horizontal(scroll)
                            .id("diff-h")
                            .placement(placement)
                            .viewport_from_layout(),
                    ),
                )
            })
            .context_menu(move |menu, _, _| {
                let copy = menu_view.clone();
                let all = menu_view.clone();
                let find = menu_view.clone();
                let search = owner.clone();
                let jump = owner.clone();
                let owner = owner.clone();
                menu.item(Item::new(tr("diff.copy")).on_click(move |_, _, cx| {
                    if let Some(text) = copy.copy_text(side) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    }
                }))
                .item(Item::new(tr("diff.select.all")).on_click(move |_, window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        this.activate_diff(source, window, cx);
                        all.select_all_text(side);
                        cx.notify();
                    });
                }))
                .separator()
                .item(Item::new(tr("diff.find")).on_click(move |_, window, cx| {
                    let _ = search.update(cx, |this, cx| {
                        this.activate_diff(source, window, cx);
                        find.side.set(side);
                        find.open_find(window, cx);
                    });
                }))
                .item(Item::new(tr("nav.goto")).on_click(move |_, window, cx| {
                    let _ = jump.update(cx, |this, cx| {
                        this.activate_diff(source, window, cx);
                        if let Some(view) = this.active_diff() {
                            view.side.set(side);
                        }
                        this.open_goto(window, cx);
                    });
                }))
            });
        let view = doc.view.clone();
        let display = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .overflow_hidden()
            .when(side == 0 && !doc.layout.format.options.unified, |r| r.flex_row_reverse())
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    view.side.set(side);
                    this.activate_diff(source, window, cx);
                }
            }))
            .child(gutter)
            .child(code)
            .when(doc.view.selecting.get() == Some(side), |display| {
                let view = doc.view.clone();
                display.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            if view.edge.get().is_some() {
                                let next = view.clone();
                                window.on_next_frame(move |window, _| next.scroll_edge(side, window));
                            }
                            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, _| {
                                if phase.capture() {
                                    view.track_edge(event, window);
                                }
                            });
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            });
        div()
            .id(("diff-pane", side))
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(label)
            .child(display)
            .into_any_element()
    }

    pub(super) fn diff_body(&self, doc: Document, cx: &mut Context<Self>) -> AnyElement {
        let view = doc.view.clone();
        let model = doc.layout.clone();
        let ratio = view.ratio(self.pane_sizes.diff_split);
        let a = self.diff_column(&doc, 0, cx);
        let owner = cx.weak_entity();
        let mut body = div()
            .flex()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(ui::diff().bg))
            .on_children_prepainted(move |children, window, _| {
                let (Some(first), Some(last)) = (children.first(), children.get(usize::from(!model.format.options.unified))) else {
                    return;
                };
                let bounds = Bounds::new(
                    first.origin,
                    size(last.origin.x + last.size.width - first.origin.x, first.size.height),
                );
                let resized = view.bounds.replace(bounds) != bounds;
                if view.sync(&model) || resized {
                    let owner = owner.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            });
        let hint = doc.view.crossing_hint();
        if doc.layout.format.options.unified {
            return body.child(a).children(hint).into_any_element();
        }
        let b = self.diff_column(&doc, 1, cx);
        let source = doc.source;
        let active = doc.view.clone();
        let restore = doc.view.clone();
        let splitter = ui::splitter(
            "diff-divider",
            source,
            |_, _, _| {},
            cx.listener(move |this, event: &gpui::DragMoveEvent<Source>, _, cx| {
                if *event.drag(cx) == source {
                    this.pane_sizes.diff_split = active.change_split(event.event.position.x);
                    this.queue_layout_save(false, cx);
                    cx.notify();
                }
            }),
        )
        .absolute()
        .top_0()
        .left(gpui::relative(ratio))
        .ml(px(-DIVIDER / 2.))
        .w(px(DIVIDER))
        .tooltip(|window, cx| ui::row_tooltip(tr("diff.reset"), window, cx))
        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
            if event.click_count() == 2 {
                restore.split.set(Some(0.5));
                this.pane_sizes.diff_split = 0.5;
                this.queue_layout_save(false, cx);
                cx.notify();
            }
        }));
        let bridge = div()
            .absolute()
            .top(px(29.))
            .bottom_0()
            .left(gpui::relative(ratio))
            .ml(px(-DIVIDER / 2.))
            .w(px(DIVIDER))
            .overflow_hidden()
            .child(divider_paint(doc.layout, doc.view));
        body = body
            .child(div().flex_none().h_full().w(gpui::relative(ratio)).pr(px(DIVIDER / 2.)).child(a))
            .child(div().flex_1().min_w_0().h_full().pl(px(DIVIDER / 2.)).child(b))
            .child(bridge)
            .child(splitter)
            .children(hint);
        body.into_any_element()
    }
}
