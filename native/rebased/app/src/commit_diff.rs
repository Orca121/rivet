mod comparison;
mod cross_file;
mod edge;
mod find;
mod jump;
mod layout;
mod overflow;
mod panes;
mod selection;
mod stripe;
mod toolbar;
mod viewer;

use super::*;
use gpui::AnyElement;
pub(super) use jump::Location;
use layout::{Content, Format, Layout};
use rebased_core::{
    repo::WorktreeView,
    settings::{DiffHighlight, DiffIgnore, DiffOptions},
    RowPage,
};
use std::{collections::BTreeSet, sync::Arc};
use ui::{message as tr, metrics};
pub(super) use viewer::Viewer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Log,
    Change(bool),
}

impl Source {
    fn id(self) -> &'static str {
        match self {
            Self::Log => "log-diff",
            Self::Change(false) => "change-diff",
            Self::Change(true) => "right-change-diff",
        }
    }

    fn options(self, settings: &mut Settings) -> &mut DiffOptions {
        match self {
            Self::Log => &mut settings.preferences.log_diff,
            Self::Change(_) => &mut settings.preferences.change_diff,
        }
    }
}

#[derive(Clone, Copy)]
enum Inclusion {
    Change(usize),
    File(bool),
}

struct Document {
    source: Source,
    worktree: Option<Arc<WorktreeView>>,
    updating: bool,
    toggle_tip: String,
    view: Rc<Viewer>,
    layout: Rc<Layout>,
    path: Option<PathBuf>,
    left: String,
    right: String,
}

impl RootView {
    pub(super) fn active_diff(&self) -> Option<&Rc<Viewer>> {
        match self.surface {
            Surface::CommitDiff => Some(&self.diff_view),
            Surface::ProjectFile if self.project.active.diff.is_some() => Some(&self.project.active.diff_view),
            _ => None,
        }
    }

    fn select_diff(&mut self, source: Source) {
        match source {
            Source::Change(right) => {
                if let Some(index) = self.project.front_index(right) {
                    self.project.activate(index);
                }
                self.surface = Surface::ProjectFile;
            }
            Source::Log => {
                self.surface = Surface::CommitDiff;
            }
        }
        self.log_focused = false;
    }

    fn activate_diff(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        self.select_diff(source);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn scroll_diff(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(view) = self.active_diff() else { return };
        if !view.move_row(delta) && self.surface == Surface::CommitDiff {
            self.turn_diff_page(delta > 0, cx);
        }
        cx.notify();
    }

    fn turn_diff_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.git.load_diff_page(forward) {
            let data = self.commit_layout(cx);
            let source = if forward { 0 } else { data.page.len().saturating_sub(1) };
            self.diff_view.reveal(&data, source, ScrollStrategy::Top);
            cx.notify();
        }
    }

    fn commit_layout(&self, cx: &App) -> Rc<Layout> {
        let p = &self.settings.preferences;
        self.diff_view
            .model(self.git.diff.clone(), p.log_diff, p.align_changes, p.tab_size as usize, cx)
    }

    fn current_diff_path(&self, source: Source) -> Option<PathBuf> {
        if let Source::Change(right) = source {
            return self.project.front(right)?.file.clone();
        }
        self.detail_selected.as_ref().map(PathBuf::from).or_else(|| {
            self.git
                .detail
                .as_ref()
                .filter(|d| d.changed_paths.len() == 1)
                .map(|d| PathBuf::from(&d.changed_paths[0]))
        })
    }

    pub(super) fn commit_diff_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let layout = self.diff_view.arrive_in(self.commit_layout(cx), cx);
        let path = self.current_diff_path(Source::Log);
        let mut left = String::new();
        let mut right = String::new();
        if let Some(detail) = &self.git.detail {
            left = detail
                .parents
                .get(self.git.diff_parent)
                .map(|id| id.chars().take(8).collect())
                .unwrap_or_else(|| tr("diff.root").into());
            right = format!("{}  {}", detail.summary.short_oid, detail.summary.subject);
            if let Some(name) = self.git.selected_root_name() {
                right = format!("{name}  ·  {right}");
            }
        }
        self.diff_panel(
            Document {
                source: Source::Log,
                worktree: None,
                updating: false,
                toggle_tip: String::new(),
                view: self.diff_view.clone(),
                layout,
                path,
                left,
                right,
            },
            cx,
        )
    }

    pub(super) fn change_diff_panel(&self, tab: &project::FileTab, diff: Arc<WorktreeView>, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.settings.preferences;
        let layout = tab
            .diff_view
            .model(diff.page.clone(), p.change_diff, p.align_changes, p.tab_size as usize, cx);
        let updating = tab.diff_updating(self.git.status_revision);
        let layout = if updating { layout } else { tab.diff_view.arrive_in(layout, cx) };
        let left = diff
            .base
            .as_ref()
            .map(|s| s.chars().take(8).collect())
            .unwrap_or_else(|| tr("diff.root").into());
        self.diff_panel(
            Document {
                source: Source::Change(tab.right),
                worktree: Some(diff),
                updating,
                toggle_tip: self.shortcut_tip("diff.toggle", "diff.toggle"),
                view: tab.diff_view.clone(),
                layout,
                path: tab.file.clone(),
                left,
                right: tr("diff.current").to_string(),
            },
            cx,
        )
    }

    fn set_diff_inclusion(&mut self, view: Rc<Viewer>, expected: Arc<WorktreeView>, target: Inclusion, cx: &mut Context<Self>) {
        let Some(session) = self.git.session.clone() else { return };
        if view.writing.replace(true) {
            return;
        }
        if let Inclusion::Change(row) = target {
            view.select_change(row);
        }
        let repo = self.git.repo_path.clone();
        view.problem.take();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match target {
                        Inclusion::Change(source) => session.toggle_inclusion(&expected, source),
                        Inclusion::File(include) => session.set_view_included(&expected, include),
                    }
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                view.writing.set(false);
                if this.git.repo_path == repo {
                    *view.problem.borrow_mut() = result.err().map(|e| e.to_string());
                    this.git.refresh_status();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn diff_panel(&self, doc: Document, cx: &mut Context<Self>) -> AnyElement {
        let source = doc.source;
        if self.active_diff().is_none_or(|active| !Rc::ptr_eq(active, &doc.view)) || !self.settings.preferences.diff_next_file {
            doc.view.crossing.cancel();
        }
        let toolbar = self.diff_toolbar(&doc, cx);
        let find = self.diff_find_bar(&doc, cx);
        let anchor = doc.view.clone();
        let empty = doc.layout.page.is_empty();
        let view = doc.view.clone();
        let problem = view.problem.borrow().clone();
        let body = self.diff_body(doc, cx);
        div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(bar) = children.first() {
                    anchor.toolbar_bottom.set(bar.bottom());
                }
            })
            .id(source.id())
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .bg(rgb(ui::diff().bg))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.activate_diff(source, window, cx)),
            )
            .child(toolbar)
            .children(find)
            .when_some(problem, |panel, text| {
                panel.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .px(px(6.))
                        .text_color(rgb(ui::error()))
                        .child(div().flex_1().min_w_0().child(text))
                        .child(
                            ui::interactive("diff-dismiss")
                                .size(px(22.))
                                .aria_label(tr("close"))
                                .child(ui::icon("icons/close.svg"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    view.problem.take();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(empty, |panel| {
                panel.child(div().p_3().text_color(rgb(ui::muted())).child(tr("diff.empty")))
            })
            .child(body)
            .into_any_element()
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
        panel.read_commit_diff(Some("b.txt"), DiffStart::Row(3123));
        assert_eq!(panel.diff.first_row, 2000);
        panel.read_commit_diff(Some("b.txt"), DiffStart::Last);
        assert_eq!(panel.diff.first_row, 4000);
        assert_eq!(panel.diff.lines[0], DiffLine::Added("row 4000".into()));
        assert!(!panel.load_diff_page(true));
        assert!(panel.load_diff_page(false));
        assert_eq!(panel.diff.first_row, 2000);
        std::fs::remove_dir_all(dir).unwrap();
    }

    pub(super) fn sample(text: &str, opts: DiffOptions, align: bool) -> Layout {
        Layout::new(
            paged_rows(text, 0, 999).into(),
            Format {
                options: opts,
                align,
                columns: [usize::MAX; 2],
                tab_size: 4,
            },
            &BTreeSet::new(),
        )
    }

    #[test]
    fn m3_unified_and_split_keep_coordinate_gaps() {
        let patch = "@@ -88,2 +91,1 @@\n-old\n-removed\n+new\n@@ -129 +143 @@\n tail\n";
        let split = sample(patch, Default::default(), true);
        assert_eq!(split.lines[0].len(), 4);
        assert_eq!(split.lines[0][0].numbers(&split.page).0, Some(88));
        assert_eq!(split.lines[1][0].numbers(&split.page).1, Some(91));
        assert_eq!(split.lines[0][1].numbers(&split.page).0, Some(89));
        assert_eq!(split.lines[1][1].content, Content::Blank);
        assert_eq!(split.lines[0][1].fill, Some(layout::Fill::Modified));
        assert_eq!(split.lines[1][1].fill, None);
        let unified = sample(
            patch,
            DiffOptions {
                unified: true,
                ..Default::default()
            },
            false,
        );
        assert_eq!(unified.lines[0].len(), 5);
        assert_eq!(layout::text(&unified.page.lines[unified.lines[0][2].source]), "new");
        assert_eq!(unified.lines[0][2].fill, Some(layout::Fill::Added));
        assert_eq!(unified.lines[0][4].numbers(&unified.page).1, Some(143));
    }

    #[test]
    fn side_by_side_pairs_removed_and_added_lines() {
        let split = sample("@@ -1,3 +1,3 @@\n same\n-old\n+new\n tail\n", Default::default(), false);
        let [old, new] = &split.lines;
        assert_eq!((old.len(), new.len()), (3, 3));
        assert_eq!(old[0].numbers(&split.page), (Some(1), Some(1)));
        assert_eq!(layout::text(&split.page.lines[old[1].source]), "old");
        assert_eq!(layout::text(&split.page.lines[new[1].source]), "new");
        assert!(old[1].fill.is_some() && new[1].fill.is_some());
        assert_eq!(old[2].numbers(&split.page), (Some(3), Some(3)));
        assert_eq!(layout::text(&split.page.lines[old[2].source]), "tail");
    }

    #[test]
    fn navigation_uses_the_selected_block_even_if_both_fit_the_viewport() {
        let patch = "@@ -1,5 +1,6 @@\n a\n-b\n+B\n+C\n c\n-d\n+D\n e\n";
        for unified in [false, true] {
            let data = sample(
                patch,
                DiffOptions {
                    unified,
                    ..Default::default()
                },
                false,
            );
            assert_eq!(data.changes.len(), 2);
            assert_eq!(data.step(2, false), None);
            assert_eq!(data.step(2, true), Some(6));
            assert_eq!(data.step(4, true), Some(6));
            assert_eq!(data.step(6, true), None);
            assert_eq!(data.step(7, false), Some(2));
            assert_eq!(data.locate(0, 6), if unified { 5 } else { 3 });
            if !unified {
                assert_eq!(data.locate(1, 6), 4);
                assert_eq!(data.transfer(0, 2.5), 3.5);
                assert_eq!(data.transfer(1, 3.5), 2.5);
            }
        }
    }

    #[test]
    fn m0_ignored_edits_stay_in_the_git_coordinate_space() {
        let patch = "@@ -1,7 +1,8 @@\n- value\n+value \n same\n-a = b\n+a=b\n gap\n+ \n c\n-old\n+new\n end\n";
        for unified in [false, true] {
            for (ignore, expected) in [
                (DiffIgnore::None, vec![1, 4, 7, 9]),
                (DiffIgnore::Trim, vec![4, 7, 9]),
                (DiffIgnore::Whitespaces, vec![7, 9]),
                (DiffIgnore::EmptyLines, vec![9]),
            ] {
                let data = sample(
                    patch,
                    DiffOptions {
                        unified,
                        ignore,
                        ..Default::default()
                    },
                    false,
                );
                assert_eq!(data.changes.len(), 4);
                assert_eq!(data.current(2), Some(0));
                assert_eq!(data.current(7), Some(2));
                assert_eq!(data.regions.iter().map(|r| r.source).collect::<Vec<_>>(), expected);
                assert_eq!(data.step(0, true), Some(expected[0]));
                assert_eq!(data.step(9, false), expected.iter().rev().nth(1).copied());
                assert_eq!(data.lines[0][0].fill.is_some(), ignore == DiffIgnore::None);
                assert!(!data.lines[0][data.locate(0, 9)].emphasis.is_empty());
            }
            let data = sample(
                patch,
                DiffOptions {
                    unified,
                    highlight: DiffHighlight::Off,
                    ..Default::default()
                },
                true,
            );
            assert_eq!(data.changes.len(), 4);
            assert!(data.regions.is_empty());
            assert!(data.lines.iter().flatten().all(|row| row.emphasis.is_empty() && row.fill.is_none()));
        }
    }

    #[test]
    fn m0_mixed_whitespace_groups_keep_raw_rows_but_only_mark_real_edits() {
        let patch = "@@ -1,5 +1,6 @@\n keep\n-red\n-code = keep\n-blue\n+redder\n+\t\n+code=keep\n+green\n tail\n";
        for unified in [false, true] {
            for align in [false, true] {
                let data = sample(
                    patch,
                    DiffOptions {
                        unified,
                        ignore: DiffIgnore::EmptyLines,
                        ..Default::default()
                    },
                    align,
                );
                assert_eq!(data.changes.len(), 1);
                assert_eq!(data.changes[0].source, 2..9);
                assert_eq!(data.regions.len(), 2);
                assert_eq!(data.step(2, true), Some(4));
                assert_eq!(data.step(5, true), Some(4));
                assert_eq!(data.step(8, false), Some(2));
                assert_eq!(data.region(8), data.region(4));
                for row in data.lines.iter().flatten().filter(|row| row.content == Content::Text) {
                    assert_eq!(row.fill.is_some(), matches!(row.source, 2 | 4 | 5 | 8));
                }
                if !unified {
                    assert_eq!(data.lines[1][data.locate(1, 4)].source, 8);
                    assert_eq!(data.lines[0][data.locate(0, 8)].source, 4);
                }
            }
        }
    }

    #[test]
    fn m0_split_changes_uses_each_pair_and_keeps_one_git_block() {
        let patch = "@@ -1,4 +1,5 @@\n a\n-old\n-old2\n+new\n+new2\n+new3\n b\n";
        for unified in [false, true] {
            let data = sample(
                patch,
                DiffOptions {
                    unified,
                    highlight: DiffHighlight::Split,
                    ..Default::default()
                },
                false,
            );
            assert_eq!(data.changes.len(), 1);
            assert_eq!(data.regions.iter().map(|r| r.source).collect::<Vec<_>>(), [2, 3, 6]);
            assert_eq!(data.step(2, true), Some(3));
            assert_eq!(data.step(4, true), Some(3));
            assert_eq!(data.step(5, false), Some(2));
            assert_eq!(data.step(3, true), Some(6));
            assert_eq!(data.step(6, false), Some(3));
            if !unified {
                assert_eq!(data.locate(1, 3), 2);
                assert_eq!(data.locate(0, 5), 2);
            }
        }
    }

    #[test]
    fn m0_no_context_and_disabled_folding_have_different_rows() {
        let patch = "@@ -1,6 +1,6 @@\n-a\n+A\n b\n c\n d\n e\n-f\n+F\n";
        for (context, expected) in [(None, None), (Some(0), Some(4)), (Some(1), Some(2)), (Some(4), None)] {
            let data = sample(
                patch,
                DiffOptions {
                    context,
                    expand: false,
                    ..Default::default()
                },
                false,
            );
            for side in &data.lines {
                let folded = side.iter().find_map(|line| match line.content {
                    Content::Fold(n) => Some(n),
                    _ => None,
                });
                assert_eq!(folded, expected);
            }
        }
    }

    #[test]
    fn folding_wraps_and_unicode_keep_the_original_line_numbers() {
        let patch = "@@ -1,8 +1,8 @@\n-主题 dark\n+主题 light\n one\n two\n three\n four\n five\n six\n-a\n+b\n";
        let opts = DiffOptions {
            context: Some(1),
            expand: false,
            wrap: true,
            ..Default::default()
        };
        let fmt = Format {
            options: opts,
            align: false,
            columns: [5, 6],
            tab_size: 4,
        };
        let data = Layout::new(paged_rows(patch, 0, 100).into(), fmt, &BTreeSet::new());
        assert!(data.lines[0][0].emphasis.is_empty());
        assert_eq!(data.lines[0][1].emphasis, [7..11]);
        assert_eq!(data.lines[0][1].numbers(&data.page), (None, None));
        assert_eq!(data.lines[0][3].content, Content::Fold(4));
        assert_eq!(data.locate(0, 6), 3);
        let open = Layout::new(data.page.clone(), fmt, &BTreeSet::from([4]));
        assert_eq!(open.lines[0].len(), 9);
        assert_eq!(open.lines[0][8].numbers(&open.page).0, Some(8));
        assert_eq!(open.lines[1][8].numbers(&open.page).1, Some(8));
    }
}
