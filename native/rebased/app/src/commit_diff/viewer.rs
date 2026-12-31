use super::*;
use std::cell::{Cell, OnceCell, RefCell};

#[derive(Default)]
pub(crate) struct Viewer {
    pub(super) find: RefCell<Option<find::Find>>,
    pub(super) toolbar_bottom: Cell<gpui::Pixels>,
    pub(super) overflow: Cell<bool>,
    pub(super) menu: RefCell<Option<gpui::Entity<gpui::component::menu::PopupMenu>>>,
    pub(super) lists: [UniformListScrollHandle; 2],
    pub(super) wheel: [wheel::Wheel; 2],
    pub(super) writing: Cell<bool>,
    pub(super) highlights_off: Cell<bool>,
    pub(super) selection: Cell<Option<selection::Selection>>,
    pub(super) goal_column: Cell<Option<usize>>,
    pub(super) reveal_caret: Cell<bool>,
    pub(super) edge: Cell<Option<edge::Edge>>,
    text_focus: [OnceCell<FocusHandle>; 2],
    pub(super) selecting: Cell<Option<usize>>,
    pub(super) problem: RefCell<Option<String>>,
    pub(super) side: Cell<usize>,
    pub(super) cursor: Cell<usize>,
    visual: Cell<Option<(usize, usize)>>,
    pub(super) split: Cell<Option<f32>>,
    pub(super) bounds: Cell<Bounds<gpui::Pixels>>,
    last: Cell<[gpui::Point<gpui::Pixels>; 2]>,
    viewports: Cell<[gpui::Size<gpui::Pixels>; 2]>,
    layout: RefCell<Option<Rc<Layout>>>,
    editable: RefCell<Option<(PathBuf, u64, bool)>>,
    opened: RefCell<BTreeSet<usize>>,
    rebuild: Cell<bool>,
}

fn split_for(ratio: f32, width: f32) -> f32 {
    let min = (92. / width.max(1.)).clamp(0.05, 0.5);
    ratio.clamp(min, 1. - min)
}

impl Viewer {
    pub(super) fn is_editable(&self, git: &GitPanel, path: &Path) -> bool {
        let file = git.repo_path.join(path);
        if let Some((_, _, yes)) = self
            .editable
            .borrow()
            .as_ref()
            .filter(|(previous, rev, _)| previous == &file && *rev == git.status_revision)
        {
            return *yes;
        }
        let yes = file.is_file();
        *self.editable.borrow_mut() = Some((file, git.status_revision, yes));
        yes
    }

    pub(super) fn ratio(&self, fallback: f32) -> f32 {
        let saved = self.split.get().unwrap_or(fallback);
        self.split.set(Some(saved));
        let width = f32::from(self.bounds.get().size.width);
        if width == 0. {
            saved
        } else {
            split_for(saved, width)
        }
    }

    pub(super) fn change_split(&self, x: gpui::Pixels) -> f32 {
        let bounds = self.bounds.get();
        let width = f32::from(bounds.size.width);
        let ratio = split_for(f32::from(x - bounds.origin.x) / width.max(1.), width);
        self.split.set(Some(ratio));
        ratio
    }

    #[cfg(test)]
    pub(super) fn with_layout(data: Layout) -> Self {
        Self {
            layout: RefCell::new(Some(Rc::new(data))),
            ..Self::default()
        }
    }

    pub(super) fn current(&self) -> Option<Rc<Layout>> {
        self.layout.borrow().clone()
    }

    pub(super) fn model(&self, page: Arc<RowPage>, mut options: DiffOptions, align: bool, tab_size: usize, cx: &App) -> Rc<Layout> {
        if self.highlights_off.get() {
            options.highlight = DiffHighlight::Off;
        }
        let columns = std::array::from_fn(|side| {
            if !options.wrap {
                return usize::MAX;
            }
            let available = f32::from(self.scroll(side).bounds().size.width);
            if available <= 0. {
                return usize::MAX;
            }
            let sign = if options.unified { panes::SIGN_WIDTH } else { 0. };
            let padding = 2. * panes::text_padding(available, options.unified, ui::editor_size()) + sign + 2.;
            let system = cx.text_system();
            let font = system.resolve_font(&gpui::font(ui::editor_font()));
            let advance = f32::from(system.layout_width(font, px(ui::editor_size()), '0')).max(1.);
            ((available - padding) / advance).floor().max(1.) as usize
        });
        let format = Format {
            options,
            align,
            columns,
            tab_size,
        };
        let old = self.current();
        let same = old.as_ref().is_some_and(|data| Arc::ptr_eq(&page, &data.page));
        let force = self.rebuild.replace(false);
        if let Some(data) = old.as_ref().filter(|d| same && !force && d.format == format) {
            return data.clone();
        }
        if !same
            || old
                .as_ref()
                .is_some_and(|d| d.format.options.expand != options.expand || d.format.options.context != options.context)
        {
            self.opened.borrow_mut().clear();
        }
        let data = Rc::new(Layout::new(page, format, &self.opened.borrow()));
        self.visual.set(None);
        if !same || old.as_ref().is_some_and(|d| d.format.options.unified != options.unified) {
            self.clear_text();
        }
        if !same {
            self.overflow.set(false);
            self.cursor.set(data.regions.first().map_or(0, |r| r.source));
            self.side.set(usize::from(!options.unified));
            for side in 0..2 {
                self.scroll(side).set_offset(Default::default());
            }
        } else if options.unified {
            self.side.set(0);
        }
        if options.wrap {
            for side in 0..=usize::from(!options.unified) {
                let scroll = self.scroll(side);
                scroll.set_offset(point(px(0.), scroll.offset().y));
            }
        }
        if !same
            || old.as_ref().is_some_and(|d| {
                d.format.options.unified != options.unified
                    || d.format.options.expand != options.expand
                    || d.format.align != align
                    || d.format.options.wrap != options.wrap
            })
        {
            self.reveal(&data, self.cursor.get(), ScrollStrategy::Center);
        } else if let Some(old) = old {
            for side in 0..=usize::from(!options.unified) {
                let handle = self.scroll(side);
                let top = (-f32::from(handle.offset().y) / ui::editor_height()).floor() as usize;
                if let Some(row) = old.lines[side].get(top) {
                    let target = data.locate(side, row.source);
                    if top != target {
                        self.lists[side].scroll_to_item_strict(target, ScrollStrategy::Top);
                    }
                }
            }
        }
        *self.layout.borrow_mut() = Some(data.clone());
        data
    }

    pub(super) fn scroll(&self, side: usize) -> ScrollHandle {
        self.lists[side].0.borrow().base_handle.clone()
    }

    pub(super) fn expand(&self, source: usize) {
        self.opened.borrow_mut().insert(source);
        self.rebuild.set(true);
    }

    pub(super) fn reveal(&self, data: &Layout, source: usize, how: ScrollStrategy) {
        self.select_change(source);
        for side in 0..=usize::from(!data.format.options.unified) {
            if !data.lines[side].is_empty() {
                self.lists[side].scroll_to_item_strict(data.locate(side, source), how);
            }
        }
    }

    pub(super) fn step(&self, forward: bool) -> Option<usize> {
        self.current()?.step(self.cursor.get(), forward)
    }

    pub(super) fn navigate(&self, forward: bool) {
        if let (Some(data), Some(next)) = (self.current(), self.step(forward)) {
            self.clear_text();
            self.reveal(&data, next, ScrollStrategy::Center);
        }
    }

    pub(super) fn select_change(&self, source: usize) {
        self.cursor.set(source);
        self.visual.set(None);
    }

    pub(super) fn text_focus(&self, side: usize, cx: &App) -> &FocusHandle {
        self.text_focus[side].get_or_init(|| cx.focus_handle())
    }

    pub(super) fn text_focused(&self, window: &Window, cx: &App) -> bool {
        self.text_focus
            .iter()
            .filter_map(OnceCell::get)
            .any(|focus| focus.contains_focused(window, cx))
    }

    pub(super) fn clear_text(&self) {
        self.selection.set(None);
        self.goal_column.set(None);
        self.reveal_caret.set(false);
        self.end_drag();
    }

    pub(super) fn select_row(&self, side: usize, index: usize, source: usize) {
        self.clear_text();
        self.side.set(side);
        self.cursor.set(source);
        self.visual.set(Some((side, index)));
    }

    pub(super) fn focus_opposite(&self) {
        let Some(data) = self.current() else { return };
        if data.format.options.unified {
            return;
        }
        let side = self.side.get();
        let row = match self.visual.get() {
            Some((active, index)) if active == side => index,
            _ => data.locate(side, self.cursor.get()),
        };
        self.clear_text();
        let other = 1 - side;
        let target = data.transfer(side, row as f32).floor() as usize;
        if let Some(line) = data.lines[other].get(target).filter(|line| line.content != Content::Blank) {
            self.select_row(other, target, line.source);
        } else {
            self.side.set(other);
            self.visual.set(None);
        }
    }

    pub(super) fn move_row(&self, delta: isize) -> bool {
        let Some(data) = self.current() else { return false };
        let side = self.side.get();
        let rows = &data.lines[side];
        if rows.is_empty() {
            return false;
        }
        let current = match self.visual.get() {
            Some((active, index)) if active == side => index,
            _ => data.locate(side, self.cursor.get()),
        };
        let mut target = current.saturating_add_signed(delta).min(rows.len() - 1);
        while rows[target].content == Content::Blank {
            let next = target.saturating_add_signed(delta.signum()).min(rows.len() - 1);
            if target == next {
                while target > 0 && rows[target].content == Content::Blank {
                    target -= 1;
                }
                break;
            }
            target = next;
        }
        if current == target && !matches!(delta, isize::MAX | isize::MIN) {
            return false;
        }
        self.select_row(side, target, rows[target].source);
        self.lists[side].scroll_to_item(target, ScrollStrategy::Center);
        true
    }

    pub(super) fn sync(&self, data: &Layout) -> bool {
        let handles = [self.scroll(0), self.scroll(1)];
        let viewports = std::array::from_fn(|side| handles[side].bounds().size);
        let resized = self.viewports.replace(viewports) != viewports;
        let mut now = [handles[0].offset(), handles[1].offset()];
        let previous = self.last.get();
        if previous == now {
            return resized;
        }
        if !data.format.options.unified && data.format.options.sync {
            let source = if now[0] == previous[0] {
                1
            } else if now[1] == previous[1] {
                0
            } else {
                self.side.get()
            };
            let other = 1 - source;
            let offset = now[source];
            let limit = handles[other].max_offset();
            let mut updated = now[other];
            if offset.x != previous[source].x {
                updated.x = offset.x.max(-limit.x);
            }
            if offset.y != previous[source].y {
                let step = ui::editor_height();
                let top = -f32::from(offset.y) / step;
                let middle = f32::from(handles[source].bounds().size.height) / (step * 2.);
                let position = if top <= 0. {
                    0.
                } else if -offset.y >= handles[source].max_offset().y {
                    f32::from(limit.y) / step
                } else {
                    data.transfer(source, top + middle) - middle
                };
                updated.y = px(-position.max(0.) * step).max(-limit.y);
            }
            if updated != now[other] {
                handles[other].set_offset(updated);
                now[other] = updated;
            }
        }
        self.last.set(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_cross_soft_wraps_and_skip_alignment_padding() {
        let patch = "@@ -1,3 +1,3 @@\n abcdefgh\n-old\n+longer\n z\n";
        let data = Layout::new(
            paged_rows(patch, 0, 99).into(),
            Format {
                options: DiffOptions {
                    wrap: true,
                    ..Default::default()
                },
                align: true,
                columns: [8, 4],
                tab_size: 4,
            },
            &BTreeSet::new(),
        );
        assert_eq!(data.lines[0].len(), data.lines[1].len());
        assert!(data
            .lines
            .iter()
            .all(|rows| rows.windows(2).all(|pair| pair[0].source <= pair[1].source)));
        assert_eq!(data.transfer(1, 2.75), 2.75);
        assert_eq!(data.lines[0][1].content, Content::Blank);
        assert_eq!(data.lines[0][3].content, Content::Blank);
        let view = Viewer::with_layout(data);
        for (side, targets) in [(0, vec![2, 4]), (1, vec![1, 2, 3, 4])] {
            view.select_row(side, 0, 1);
            for &i in &targets {
                assert!(view.move_row(1));
                assert_eq!(view.visual.get(), Some((side, i)));
            }
            assert!(!view.move_row(1));
            for _ in &targets {
                assert!(view.move_row(-1));
            }
            assert_eq!(view.visual.get(), Some((side, 0)));
        }
    }

    #[test]
    fn split_keeps_the_gutter_on_screen() {
        assert_eq!(split_for(0.35, 900.), 0.35);
        assert_eq!(split_for(-1., 500.), 92. / 500.);
        assert_eq!(split_for(1., 500.), 1. - 92. / 500.);
        assert_eq!(split_for(0.2, 100.), 0.5);
        assert_eq!(split_for(0.01, 2000.), 0.05);
    }
}
