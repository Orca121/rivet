use super::*;
use rebased_core::{language::Language, RowPage};
use ui::{message as tr, metrics};

#[derive(Default)]
pub(super) struct SideRow {
    pub old_no: Option<usize>,
    pub old_text: String,
    pub old_changed: bool,
    pub new_no: Option<usize>,
    pub new_text: String,
    pub new_changed: bool,
    source: usize,
}

pub(super) fn rows(page: &RowPage, unified: bool) -> Vec<SideRow> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < page.len() {
        let (old_no, new_no) = page.coordinates[i];
        if let DiffLine::Context(text) = &page.lines[i] {
            let label = page.files.get(&i).map_or_else(|| text.clone(), |file| format!("{file}    {text}"));
            result.push(SideRow {
                old_no,
                new_no,
                old_text: label,
                new_text: text.clone(),
                source: i,
                ..Default::default()
            });
            i += 1;
            continue;
        }
        let first = i;
        let mut removed = Vec::new();
        let mut added = Vec::new();
        while i < page.len() {
            match &page.lines[i] {
                DiffLine::Removed(text) => removed.push((i, text)),
                DiffLine::Added(text) => added.push((i, text)),
                DiffLine::Context(_) => break,
            }
            i += 1;
            if unified {
                break;
            }
        }
        for j in 0..removed.len().max(added.len()) {
            let mut row = SideRow {
                source: first + j,
                ..Default::default()
            };
            if let Some(&(at, text)) = removed.get(j) {
                row.old_no = page.coordinates[at].0;
                row.old_text.clone_from(text);
                row.old_changed = true;
            }
            if let Some(&(at, text)) = added.get(j) {
                row.new_no = page.coordinates[at].1;
                row.new_text.clone_from(text);
                row.new_changed = true;
                if !row.old_changed {
                    row.source = at;
                }
            }
            result.push(row);
        }
    }
    result
}

pub(super) fn side_by_side_rows(page: &RowPage) -> Vec<SideRow> {
    rows(page, false)
}

fn gutter(number: Option<usize>) -> impl IntoElement {
    div()
        .w(px(if ui::show_numbers() { 62. } else { 0. }))
        .overflow_hidden()
        .bg(rgb(ui::diff().gutter))
        .flex_none()
        .pr_2()
        .text_right()
        .text_color(rgb(ui::diff().numbers))
        .child(number.map(|n| n.to_string()).unwrap_or_default())
}

fn row_background(row: &SideRow, right: bool, e: colors::Editor) -> u32 {
    match (row.old_changed, row.new_changed, right) {
        (true, true, _) => e.changed,
        (true, _, false) => e.removed,
        (_, true, true) => e.added,
        _ => e.bg,
    }
}

fn code(text: &str, bg: u32, language: &colors::Syntax) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .px_2()
        .bg(rgb(bg))
        .child(ui::diff_source(text.to_owned(), language))
}

pub(super) fn render_row(row: &SideRow, unified: bool, language: &colors::Syntax) -> impl IntoElement {
    let plain = colors::Syntax::native(Language::Plain);
    let language = if row.old_no.is_none() && row.new_no.is_none() {
        &plain
    } else {
        language
    };
    let line = ui::editor_text(div())
        .flex()
        .w_full()
        .h(px(ui::editor_height()))
        .items_center()
        .overflow_hidden()
        .text_color(rgb(ui::diff().fg))
        .bg(rgb(ui::diff().bg));
    if row.old_no.is_none() && row.new_no.is_none() {
        return line
            .px_3()
            .bg(rgb(ui::hover()))
            .text_color(rgb(ui::muted()))
            .child(row.old_text.clone());
    }
    let line = line.child(gutter(row.old_no));
    let background = |right| row_background(row, right, ui::diff());
    if unified {
        let (marker, text) = if row.new_changed {
            ("+", &row.new_text)
        } else if row.old_changed {
            ("−", &row.old_text)
        } else {
            (" ", &row.old_text)
        };
        line.child(gutter(row.new_no))
            .child(div().w(px(18.)).child(marker))
            .child(code(text, background(row.new_changed), language))
    } else {
        line.child(code(&row.old_text, background(false), language))
            .child(div().w(px(1.)).h_full().bg(rgb(ui::border())))
            .child(gutter(row.new_no))
            .child(code(&row.new_text, background(true), language))
    }
}

impl RootView {
    fn toggle_diff_mode(&mut self, cx: &mut Context<Self>) {
        let top = self.diff_scroll.0.borrow().base_handle.top_item();
        let source = rows(&self.git.diff, self.unified_diff).get(top).map_or(0, |row| row.source);
        self.unified_diff = !self.unified_diff;
        let next = rows(&self.git.diff, self.unified_diff)
            .partition_point(|r| r.source <= source)
            .saturating_sub(1);
        self.seek_diff_row(next, cx);
    }

    pub(super) fn seek_diff_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(page) = self.git.diff_page.as_mut() {
            page.scroll_row = index;
        }
        self.diff_scroll.scroll_to_item_strict(index, ScrollStrategy::Top);
        cx.notify();
    }

    pub(super) fn move_difference(&mut self, forward: bool, cx: &mut Context<Self>) {
        let top = self.diff_scroll.0.borrow().base_handle.top_item();
        let lines = rows(&self.git.diff, self.unified_diff);
        let changed = |r: &SideRow| r.old_changed || r.new_changed;
        let mut starts = (0..lines.len()).filter(|&i| changed(&lines[i]) && (i == 0 || !changed(&lines[i - 1])));
        let target = if forward {
            starts.find(|&i| i > top)
        } else {
            starts.rfind(|&i| i < top)
        };
        if let Some(index) = target {
            self.seek_diff_row(index, cx);
        }
    }

    pub(super) fn commit_diff_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let unified = self.unified_diff;
        let lines = rows(&self.git.diff, unified);
        let mut toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .h(px(metrics::ACTION_BAR))
            .px_2()
            .flex_none()
            .bg(rgb(ui::panel()));
        for forward in [false, true] {
            let (key, icon) = if forward {
                ("diff.next", "icons/chevronDown.svg")
            } else {
                ("diff.previous", "icons/chevronUp.svg")
            };
            toolbar = toolbar.child(
                ui::action(key, icon, self.shortcut_tip(key, key), false)
                    .on_click(cx.listener(move |this, _, _, cx| this.move_difference(forward, cx))),
            );
        }
        for mode in [false, true] {
            let key = if mode { "diff.unified" } else { "diff.split" };
            toolbar = toolbar.child(
                div()
                    .id(key)
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(mode == unified, |el| el.bg(rgb(ui::selection())))
                    .hover(|el| el.bg(rgb(ui::hover())))
                    .child(tr(key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if mode != this.unified_diff {
                            this.toggle_diff_mode(cx);
                        }
                    })),
            );
        }
        toolbar = toolbar.child(div().flex_1());
        if let Some(page) = &self.git.diff_page {
            toolbar = toolbar.child(format!(
                "{}–{} / {}",
                page.first_row + 1,
                page.first_row + self.git.diff.len(),
                page.total_rows
            ));
            for forward in [false, true] {
                let (key, icon) = if forward {
                    ("diff.page.next", "icons/arrowRight.svg")
                } else {
                    ("diff.page.previous", "icons/arrowLeft.svg")
                };
                toolbar = toolbar.child(ui::action(key, icon, tr(key), false).on_click(cx.listener(move |this, _, _, cx| {
                    if this.git.load_diff_page(forward) {
                        this.seek_diff_row(0, cx);
                    }
                })));
            }
        }
        let mut panel = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .text_size(px(ui::body()))
            .bg(rgb(ui::diff().bg))
            .overflow_hidden()
            .child(toolbar);
        if let Some(detail) = &self.git.detail {
            let base = detail
                .parents
                .get(self.git.diff_parent)
                .map(|id| id[..id.len().min(8)].to_string())
                .unwrap_or_else(|| tr("diff.root").to_owned());
            let mut tip = format!("{}  {}", detail.summary.short_oid, detail.summary.subject);
            if let Some(name) = self.git.selected_root_name() {
                tip = format!("{name}  ·  {tip}");
            }
            let label = |s: String| div().flex_1().min_w_0().truncate().px_3().child(s);
            let mut header = div()
                .flex()
                .h(px(30.))
                .flex_none()
                .items_center()
                .text_color(rgb(ui::muted()))
                .bg(rgb(ui::panel()));
            header = if unified {
                header.child(label(format!("{base}  →  {tip}")))
            } else {
                header.child(label(base)).child(label(tip))
            };
            panel = panel.child(header);
        }
        if lines.is_empty() {
            return panel.child(div().p_4().text_color(rgb(ui::muted())).child(tr("diff.empty")));
        }
        panel.child(
            uniform_list(
                "commit-diff-lines",
                lines.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, _| {
                    range
                        .map(|index| {
                            let row = &lines[index];
                            render_row(row, unified, &this.file_language(this.git.diff.file_at(row.source)))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .w_full()
            .bg(rgb(ui::diff().bg))
            .track_scroll(&self.diff_scroll)
            .flex_1()
            .min_h_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3_file_pages_keep_scope_and_line_numbers() {
        let dir = create_fixture().unwrap();
        fixture_commit(&dir, "Record the initial work tree").unwrap();
        std::fs::write(dir.join("a.txt"), "unrelated\n").unwrap();
        let text = (1..=4500).map(|n| format!("row {n}\n")).collect::<String>();
        std::fs::write(dir.join("b.txt"), text).unwrap();
        fixture_commit(&dir, "Add two files").unwrap();
        let session = RepositorySession::open(&dir).unwrap();
        let mut panel = GitPanel::empty();
        panel.commits = session.log(0, 1).unwrap();
        panel.log_total = session.commit_count().unwrap();
        panel.session = Some(session);
        panel.load_commit(0);
        assert_eq!(panel.diff.total_rows, 4503);
        panel.load_file_diff("b.txt");
        assert_eq!(panel.diff.total_rows, 4501);
        assert_eq!(panel.diff.len(), DIFF_ROW_PAGE);
        assert!(!panel.load_diff_page(false));
        assert!(panel.load_diff_page(true));
        assert_eq!(panel.diff.coordinates[0], (None, Some(2000)));
        assert_eq!(panel.diff.lines[0], DiffLine::Added("row 2000".into()));
        assert!(panel.load_diff_page(true));
        assert_eq!(panel.diff.len(), 501);
        assert!(!panel.load_diff_page(true));
        assert!(panel.load_diff_page(false));
        assert_eq!(panel.diff.first_row, 2000);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m3_unified_and_split_keep_coordinate_gaps() {
        let page = paged_rows("@@ -88,2 +91,1 @@\n-old\n-removed\n+new\n@@ -129 +143 @@\n tail\n", 0, 10);
        let split = rows(&page, false);
        assert_eq!(split.len(), 5);
        assert_eq!((split[1].old_no, split[1].new_no), (Some(88), Some(91)));
        assert_eq!((split[2].old_no, split[2].new_no), (Some(89), None));
        assert!(!split[2].new_changed);
        let e = colors::Editor::from_name("Islands Dark");
        assert_eq!(row_background(&split[1], false, e), e.changed);
        assert_eq!(row_background(&split[1], true, e), e.changed);
        assert_eq!(row_background(&split[2], true, e), e.bg);
        assert_eq!(row_background(&split[2], false, e), e.removed);
        let unified = rows(&page, true);
        assert_eq!(unified.len(), 6);
        assert_eq!(unified[3].new_text, "new");
        assert_eq!(row_background(&unified[3], true, e), e.added);
        assert_eq!(unified[5].new_no, Some(143));
    }
}
