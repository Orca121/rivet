use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Text,
    Blank,
    File,
    Fold(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fill {
    Added,
    Removed,
    Modified,
}

impl Fill {
    pub(super) fn color(self, e: colors::Editor) -> u32 {
        match self {
            Self::Added => e.added,
            Self::Removed => e.removed,
            Self::Modified => e.changed,
        }
    }
}

pub(super) struct Line {
    pub source: usize,
    pub content: Content,
    pub slice: Range<usize>,
    pub fill: Option<Fill>,
    pub emphasis: Vec<Range<usize>>,
}

impl Line {
    fn special(source: usize, content: Content) -> Self {
        Self {
            source,
            content,
            slice: 0..0,
            fill: None,
            emphasis: Vec::new(),
        }
    }

    pub fn numbers(&self, page: &RowPage) -> (Option<usize>, Option<usize>) {
        if self.content == Content::Text && self.slice.start == 0 {
            page.coordinates[self.source]
        } else {
            (None, None)
        }
    }
}

#[derive(Debug)]
pub(super) struct Change {
    pub source: Range<usize>,
    pub sides: [Range<usize>; 2],
    pub visible: bool,
}

pub(super) struct Region {
    pub source: usize,
    pub sides: [Range<usize>; 2],
    pub fill: Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Format {
    pub options: DiffOptions,
    pub align: bool,
    pub columns: [usize; 2],
    pub tab_size: usize,
}

pub(super) struct Layout {
    pub page: Arc<RowPage>,
    pub format: Format,
    pub lines: [Vec<Line>; 2],
    pub widest: [usize; 2],
    pub changes: Vec<Change>,
    pub regions: Vec<Region>,
    by_source: Vec<Option<usize>>,
}

pub(super) fn text(line: &DiffLine) -> &str {
    match line {
        DiffLine::Context(s) | DiffLine::Added(s) | DiffLine::Removed(s) => s,
    }
}

pub(super) fn width(ch: char, column: usize, tab_size: usize) -> usize {
    match ch {
        '\t' => ui::tab_advance(column, tab_size),
        '\u{0300}'..='\u{036f}' | '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' => 0,
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff01}'..='\u{ff60}'
        | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

impl Layout {
    pub(super) fn new(page: Arc<RowPage>, format: Format, opened: &BTreeSet<usize>) -> Self {
        let mut layout = Self {
            by_source: vec![None; page.len()],
            page,
            format,
            lines: Default::default(),
            widest: [0, 0],
            changes: Vec::new(),
            regions: Vec::new(),
        };
        let mut i = 0;
        let mut widths = [0; 2];
        while i < layout.page.len() {
            let start = i;
            if layout.page.coordinates[i] == (None, None) {
                if (start == 0 && layout.page.file_at(start) != layout.page.file_at(layout.page.len() - 1))
                    || (start != 0 && layout.page.file_at(start) != layout.page.file_at(start - 1))
                {
                    layout.both(start, Content::File);
                } else if start != 0 || layout.page.first_row != 0 {
                    let a = layout
                        .page
                        .coordinates
                        .get(start.wrapping_sub(1))
                        .and_then(|c| c.0.or(c.1))
                        .unwrap_or(0);
                    let b = layout.page.coordinates.get(start + 1).and_then(|c| c.0.or(c.1)).unwrap_or(0);
                    layout.both(start, Content::Fold(b.saturating_sub(a + 1)));
                }
                i += 1;
                continue;
            }
            if matches!(layout.page.lines[i], DiffLine::Context(_)) {
                while i < layout.page.len()
                    && layout.page.coordinates[i] != (None, None)
                    && matches!(layout.page.lines[i], DiffLine::Context(_))
                {
                    i += 1;
                }
                let context = usize::from(format.options.context.unwrap_or_default());
                let before = start > 0 && layout.page.coordinates[start - 1] != (None, None);
                let after = i < layout.page.len() && layout.page.coordinates[i] != (None, None);
                let first = start + if before { context } else { 0 };
                let end = i.saturating_sub(if after { context } else { 0 });
                let fold = format.options.context.is_some() && !format.options.expand && end > first + 1 && !opened.contains(&first);
                for row in start..i {
                    if fold && (first..end).contains(&row) {
                        if row == first {
                            layout.both(row, Content::Fold(end - first));
                        }
                        continue;
                    }
                    layout.add(0, row, None, Vec::new(), &mut widths);
                    if !format.options.unified {
                        layout.add(1, row, None, Vec::new(), &mut widths);
                        if format.align {
                            layout.pad(row);
                        }
                    }
                }
            } else {
                while i < layout.page.len() && !matches!(layout.page.lines[i], DiffLine::Context(_)) {
                    i += 1;
                }
                layout.block(start..i, &mut widths);
            }
        }
        layout
    }

    fn both(&mut self, source: usize, content: Content) {
        self.lines[0].push(Line::special(source, content));
        if !self.format.options.unified {
            self.lines[1].push(Line::special(source, content));
        }
    }

    fn add(&mut self, side: usize, source: usize, fill: Option<Fill>, emphasis: Vec<Range<usize>>, widths: &mut [usize; 2]) {
        let s = text(&self.page.lines[source]);
        let limit = self.format.columns[side].max(1);
        let lines = &mut self.lines[side];
        let mut start = 0;
        let mut cols = 0;
        for (at, ch) in s.char_indices() {
            let mut next = width(ch, cols, self.format.tab_size);
            if cols > 0 && cols + next > limit {
                lines.push(Line {
                    source,
                    content: Content::Text,
                    slice: start..at,
                    fill,
                    emphasis: emphasis[emphasis.partition_point(|r| r.end <= start)..emphasis.partition_point(|r| r.start < at)].to_vec(),
                });
                start = at;
                cols = 0;
                next = width(ch, cols, self.format.tab_size);
            }
            cols += next;
        }
        if cols > widths[side] {
            widths[side] = cols;
            self.widest[side] = lines.len();
        }
        lines.push(Line {
            source,
            content: Content::Text,
            slice: start..s.len(),
            fill,
            emphasis: if start == 0 {
                emphasis
            } else {
                emphasis[emphasis.partition_point(|r| r.end <= start)..].to_vec()
            },
        });
    }

    fn pad(&mut self, source: usize) {
        let height = self.lines[0].len().max(self.lines[1].len());
        for lines in &mut self.lines {
            let anchor = lines.last().map_or(source, |line| line.source.max(source));
            lines.resize_with(height, || Line::special(anchor, Content::Blank));
        }
    }

    fn block(&mut self, source: Range<usize>, widths: &mut [usize; 2]) {
        let mut rows = [Vec::new(), Vec::new()];
        for i in source.clone() {
            let side = usize::from(matches!(self.page.lines[i], DiffLine::Added(_)));
            rows[side].push(i);
        }
        let starts = [self.lines[0].len(), self.lines[1].len()];
        let fill = if rows[0].is_empty() {
            Fill::Added
        } else if rows[1].is_empty() {
            Fill::Removed
        } else {
            Fill::Modified
        };
        let options = self.format.options;
        let mut previous = None;
        let first_region = self.regions.len();
        let mut additions = Vec::new();
        let page = Arc::clone(&self.page);
        for pair in comparison::pairs(&page, &rows, options.ignore) {
            let [old, new] = pair.sources;
            let visible = pair.visible && options.highlight != DiffHighlight::Off;
            let kind = match (old, new) {
                (None, _) => Fill::Added,
                (_, None) => Fill::Removed,
                _ => Fill::Modified,
            };
            let split = options.highlight == DiffHighlight::Split && (kind == Fill::Modified || previous != Some(kind));
            if visible && (previous.is_none() || split) {
                self.regions.push(Region {
                    source: old.or(new).unwrap(),
                    sides: std::array::from_fn(|side| self.lines[side].len()..self.lines[side].len()),
                    fill: kind,
                });
            }
            let region = if visible {
                let i = self.regions.len() - 1;
                if self.regions[i].fill != kind {
                    self.regions[i].fill = Fill::Modified;
                }
                Some(i)
            } else {
                None
            };
            let parts = old
                .zip(new)
                .filter(|_| visible)
                .map(|(a, b)| {
                    comparison::emphasis(
                        text(&self.page.lines[a]),
                        text(&self.page.lines[b]),
                        options.highlight,
                        options.ignore,
                    )
                })
                .unwrap_or_default();
            for (side, (id, ranges)) in pair.sources.into_iter().zip(parts).enumerate() {
                if let Some(row) = id {
                    self.by_source[row] = region;
                    if options.unified {
                        if side == 1 {
                            additions.push((row, visible.then_some(Fill::Added), ranges));
                        } else {
                            self.add(0, row, visible.then_some(Fill::Removed), ranges, widths);
                        }
                    } else {
                        let fill = region.map(|_| if options.highlight == DiffHighlight::Split { kind } else { fill });
                        self.add(side, row, fill, ranges, widths);
                    }
                }
            }
            if !options.unified {
                if self.format.align {
                    self.pad(source.start);
                }
                if let Some(i) = region {
                    for side in 0..2 {
                        self.regions[i].sides[side].end = self.lines[side].len();
                    }
                }
            }
            previous = visible.then_some(kind);
        }
        for (row, fill, ranges) in additions {
            self.add(0, row, fill, ranges, widths);
        }
        let sides = std::array::from_fn(|side| starts[side]..self.lines[side].len());
        self.changes.push(Change {
            source,
            sides,
            visible: first_region != self.regions.len(),
        });
    }

    pub fn current(&self, source: usize) -> Option<usize> {
        let i = self.changes.partition_point(|c| c.source.end <= source);
        self.changes.get(i).filter(|c| c.source.contains(&source)).map(|_| i)
    }

    pub fn region(&self, source: usize) -> Option<usize> {
        self.by_source.get(source).copied().flatten()
    }

    pub fn step(&self, source: usize, forward: bool) -> Option<usize> {
        let i = if let Some(index) = self.region(source) {
            if forward {
                index + 1
            } else {
                index.checked_sub(1)?
            }
        } else if forward {
            self.regions.partition_point(|r| r.source <= source)
        } else {
            self.regions.partition_point(|r| r.source < source).checked_sub(1)?
        };
        self.regions.get(i).map(|r| r.source)
    }

    pub fn locate(&self, side: usize, source: usize) -> usize {
        let lines = &self.lines[side];
        let index = lines.partition_point(|line| line.source < source);
        if index > 0 && matches!(lines[index-1].content,Content::Fold(n) if lines[index-1].source + n > source) {
            return index - 1;
        }
        if let Some(i) = self.current(source) {
            let block = &self.changes[i].sides[side];
            if !block.contains(&index) || lines.get(index).is_none_or(|row| row.source != source) {
                if let Some(region) = self.region(source).filter(|_| !self.format.options.unified) {
                    return self.regions[region].sides[side].start.min(lines.len().saturating_sub(1));
                }
                return block.start.min(lines.len().saturating_sub(1));
            }
        }
        index.min(lines.len().saturating_sub(1))
    }

    pub fn transfer(&self, side: usize, position: f32) -> f32 {
        if self.format.align {
            return position;
        }
        let rows = &self.lines[side];
        if rows.is_empty() {
            return 0.;
        }
        let index = position.floor().max(0.) as usize;
        let Some(row) = rows.get(index) else {
            return self.lines[1 - side].len() as f32;
        };
        if let Some(i) = self.current(row.source) {
            let sides = &self.changes[i].sides;
            let part = (position - sides[side].start as f32) / sides[side].len().max(1) as f32;
            return sides[1 - side].start as f32 + part * sides[1 - side].len() as f32;
        }
        let first = rows.partition_point(|r| r.source < row.source);
        let end = rows.partition_point(|r| r.source <= row.source);
        let other = &self.lines[1 - side];
        let to = other.partition_point(|r| r.source < row.source);
        let last = other.partition_point(|r| r.source <= row.source);
        to as f32 + (position - first as f32) * (last - to) as f32 / (end - first).max(1) as f32
    }
}
