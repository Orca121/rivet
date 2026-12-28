//! Virtual Git Log rows, commit actions, and branch lanes.
mod issues;
mod signatures;
use super::*;
use gpui::{
    component::{menu::PopupMenuItem as Item, scroll::Scrollbar},
    fill, AnyElement, ClipboardItem,
};
use rebased_core::{LogReference, ReferenceKind};
use ui::{message as tr, ContextMenuExt};

#[derive(Clone, Copy, PartialEq, Eq)]
struct LogDisplay {
    show_refs: bool,
    first_ref: bool,
    tags: bool,
    left: bool,
    commit_time: bool,
    signature: bool,
    hover_ms: Option<u16>,
    issues: issues::Options,
    columns: [bool; 3],
}

impl LogDisplay {
    fn reference_text<'a>(&self, refs: impl Iterator<Item = (&'a str, ReferenceKind)>) -> String {
        refs.filter(|(_, kind)| self.tags || *kind != ReferenceKind::Tag)
            .map(|(name, _)| name)
            .take(if self.first_ref { 1 } else { usize::MAX })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub(super) struct LogTable {
    pub(super) total: usize,
    pub(super) session: Option<RepositorySession>,
    pub(super) query: LogQuery,
    pub(super) requested: Option<usize>,
    pub(super) loading: bool,
    pub(super) root: WeakEntity<RootView>,
    pub(super) selected: Rows,
    pub(super) revision: u64,
    pub(super) commits: Vec<CommitSummary>,
    pub(super) roots: Option<multi::Roots>,
    colors: Vec<u32>,
    more: bool,
    pending_read: bool,
    pub(super) graph_rows: Vec<GraphRow>,
    pub(super) log_start: usize,
    pub(super) vertical_scroll_handle: UniformListScrollHandle,
    wheel: wheel::Wheel,
    head_oid: String,
    refs: std::sync::Arc<Vec<LogReference>>,
    labels: BTreeMap<String, Vec<usize>>,
    focused: bool,
    pub(super) author_width: f32,
    display: LogDisplay,
    signatures: signatures::Cache,
    hover: Option<issues::Preview>,
}

fn graph_width(row: &GraphRow) -> f32 {
    22.0 + 14.0 * row.width.saturating_sub(1).min(13) as f32
}

fn graph_canvas(row: GraphRow, head: bool, continuation: bool) -> impl IntoElement {
    let width = graph_width(&row);
    let palette = ui::palette();
    let colors = [palette.graph, 0x8c73b7, 0xc49747, 0x6ea67a, 0xb45f91, 0x6489cd];
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let x = |lane: usize| f32::from(bounds.origin.x) + 11.25 + 14.0 * lane as f32;
            let top = f32::from(bounds.origin.y);
            let bottom = top + f32::from(bounds.size.height);
            let middle = (top + bottom) * 0.5;
            let color = |lane: usize| colors[lane % colors.len()];
            let mut stroke = |start: usize, from: f32, end: usize, to: f32, ink: u32| {
                let mut path = PathBuilder::stroke(px(1.5));
                path.move_to(point(px(x(start)), px(from)));
                if start == end {
                    path.line_to(point(px(x(end)), px(to)));
                } else {
                    path.curve_to(point(px(x(end)), px(to)), point(px(x(start)), px(to)));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(ink));
                }
            };
            for &lane in &row.before {
                let to = if lane != row.lane && row.after.contains(&lane) {
                    bottom
                } else {
                    middle
                };
                stroke(lane, top, lane, to, color(lane));
            }
            if continuation && row.before.is_empty() && !head {
                stroke(row.lane, top, row.lane, middle, color(row.lane));
            }
            for &lane in &row.parents {
                stroke(row.lane, middle, lane, bottom, color(lane));
            }
            let mut circle = |radius: f32, ink: u32| {
                let bounds = Bounds::new(
                    point(px(x(row.lane) - radius), px(middle - radius)),
                    size(px(2.0 * radius), px(2.0 * radius)),
                );
                window.paint_quad(fill(bounds, rgb(ink)).corner_radii(px(radius)));
            };
            if head {
                circle(6.5, color(row.color));
                circle(4.5, palette.log);
                circle(2.5, color(row.color));
            } else {
                circle(4.25, color(row.color));
            }
        },
    )
    .w(px(width))
    .h(px(ui::log_row()))
    .flex_none()
}

fn ref_color(kind: ReferenceKind) -> u32 {
    match kind {
        ReferenceKind::Local => ui::success(),
        ReferenceKind::Remote => 0x5190cf,
        ReferenceKind::Tag => 0xc49537,
    }
}

pub(super) fn ref_mark(kind: ReferenceKind) -> impl IntoElement {
    ui::tinted_icon("icons/refMarker.svg", 15.0, ref_color(kind))
}

impl LogTable {
    fn references(&self, oid: &str, global: usize) -> Option<AnyElement> {
        if !self.display.show_refs {
            return None;
        }
        let indices = if let Some(roots) = &self.roots {
            self.labels.get(&format!("{}/{oid}", roots.indices[global]))?
        } else {
            self.labels.get(oid)?
        };
        let mut marks = div()
            .flex()
            .items_center()
            .flex_none()
            .max_w(gpui::relative(0.26))
            .overflow_hidden()
            .mr(px(7.0));
        for (i, &pos) in indices.iter().take(3).enumerate() {
            marks = marks.child(div().when(i > 0, |el| el.ml(px(-7.0))).child(ref_mark(self.refs[pos].kind)));
        }
        let names = self
            .display
            .reference_text(indices.iter().map(|&pos| (self.refs[pos].name.as_str(), self.refs[pos].kind)));
        let tip = indices
            .iter()
            .map(|&pos| self.refs[pos].name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let label_width = if self.display.first_ref { 110.0 } else { 230.0 };
        Some(
            marks
                .id(("refs", global))
                .when(!names.is_empty(), |el| {
                    el.child(
                        div()
                            .ml(px(3.))
                            .min_w_0()
                            .max_w(px(label_width))
                            .truncate()
                            .text_size(px(ui::small()))
                            .text_color(rgb(ui::muted()))
                            .child(names),
                    )
                })
                .tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
                .into_any_element(),
        )
    }

    fn row(&self, global: usize, first: usize, cx: &Context<Self>) -> AnyElement {
        let Some(index) = global.checked_sub(self.log_start) else {
            return placeholder();
        };
        let Some(commit) = self.commits.get(index) else {
            return placeholder();
        };
        let selected = self.selected.contains(global);
        let head = self
            .roots
            .as_ref()
            .and_then(|r| r.at(global))
            .map_or_else(|| self.head_oid == commit.oid, |r| r.head.as_ref() == Some(&commit.oid));
        let p = ui::palette();
        let mut row = div()
            .id(("git-log", global))
            .h(px(ui::log_row()))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .pl(px(6.0))
            .pr(px(5.0))
            .text_size(px(ui::body()))
            .text_color(rgb(p.fg))
            .rounded(px(4.0))
            .when(selected, |el| el.bg(rgb(if self.focused { p.selection } else { p.inactive })))
            .when(!selected, |el| el.hover(move |s| s.bg(rgb(p.hover))));
        if let Some(roots) = &self.roots {
            let slot = roots.indices[global];
            let root = &roots.roots[slot];
            let tip = root.repo.display().to_string();
            let owner = self.root.clone();
            let start = global == 0 || roots.indices[global - 1] != slot;
            let end = roots.indices.get(global + 1) != Some(&slot);
            let stripe = div()
                .flex_none()
                .w(px(if roots.names { 104. } else { 5. }))
                .h_full()
                .when(start, |s| s.pt(px(1.)))
                .when(end, |s| s.pb(px(1.)))
                .child(
                    div()
                        .size_full()
                        .bg(rgb(self.colors[slot]))
                        .when(start, |s| s.rounded_t(px(2.)))
                        .when(end, |s| s.rounded_b(px(2.)))
                        .when(roots.names && (start || global == first), |s| {
                            s.flex()
                                .items_center()
                                .justify_center()
                                .px_1()
                                .text_color(rgb(0xffffff))
                                .child(div().min_w_0().truncate().child(roots.labels[slot].clone()))
                        }),
                );
            row = row.child(
                div()
                    .id(("log-root", global))
                    .h_full()
                    .pr(px(4.))
                    .flex_none()
                    .cursor_pointer()
                    .child(stripe)
                    .tooltip(move |window, cx| ui::row_tooltip(tip.clone(), window, cx))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(h) = &mut this.git.multi {
                                h.view.names = !h.view.names;
                                this.git.log_revision += 1;
                                this.git.preserve_log_view = true;
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            }
                        });
                    })
                    .on_click(|_, _, cx| cx.stop_propagation()),
            );
        }
        if let Some(graph) = self.graph_rows.get(index) {
            row = row.child(graph_canvas(graph.clone(), head, global > 0 && index == 0));
        }
        if self.display.left {
            row = row.children(self.references(&commit.oid, global));
        }
        row = row.child(self.subject(commit, global, cx));
        if !self.display.left {
            row = row.children(self.references(&commit.oid, global));
        }
        let root = self.root.clone();
        let choose = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            let extend = event.modifiers.shift;
            let toggle = event.modifiers.secondary(cx);
            let _ = root.update(cx, |this, cx| {
                this.input = None;
                this.log_focused = true;
                this.surface = Surface::CommitLog;
                window.focus(&this.focus_handle, cx);
                this.detail_selected = None;
                if event.button == MouseButton::Right && selected {
                    cx.notify();
                    return;
                }
                if extend || toggle {
                    this.change_log_selection(global, extend, toggle, cx);
                } else if this.git.selected != Some(global) || this.git.selected_commits.len() > 1 {
                    this.select_commit(global, cx);
                } else {
                    cx.notify();
                }
            });
        };
        let open = self.root.clone();
        let owner = self.root.clone();
        let hash = commit.oid.clone();
        let subject = commit.subject.clone();
        let repo = self
            .roots
            .as_ref()
            .and_then(|r| r.at(global))
            .map(|r| r.repo.clone())
            .or_else(|| self.session.as_ref().map(|s| s.path().to_path_buf()));
        let author = commit.author_name.clone();
        row.when(self.display.columns[0], |row| {
            row.child(
                div()
                    .id(("author", global))
                    .flex_none()
                    .w(px(self.author_width))
                    .max_w(gpui::relative(0.14))
                    .pr(px(8.0))
                    .truncate()
                    .child(author.clone())
                    .tooltip(move |window, cx| ui::row_tooltip(author.clone(), window, cx)),
            )
        })
        .when(self.display.columns[1], |row| {
            let date = if self.display.commit_time {
                commit.commit_local_time.clone()
            } else {
                commit.local_time.clone()
            };
            row.child(
                div()
                    .id(("date", global))
                    .w(px(116.0))
                    .max_w(gpui::relative(0.31))
                    .flex_none()
                    .truncate()
                    .child(date.clone())
                    .tooltip(move |window, cx| ui::row_tooltip(date.clone(), window, cx)),
            )
        })
        .when(self.display.columns[2], |row| {
            row.child(
                div()
                    .w(px(78.))
                    .max_w(gpui::relative(0.12))
                    .flex_none()
                    .truncate()
                    .font_family(ui::FONT_MONO)
                    .child(hash.chars().take(8).collect::<String>()),
            )
        })
        .when(self.display.signature, |row| {
            row.child(self.signatures.cell(&self.signature_key(index), global))
        })
        .on_mouse_down(MouseButton::Left, choose.clone())
        .on_mouse_down(MouseButton::Right, choose)
        .on_click(move |event, window, cx| {
            if event.click_count() == 2 {
                let _ = open.update(cx, |this, cx| this.workspace_selected(WorkspacePanelKind::Diff, window, cx));
            }
        })
        .context_menu(move |menu, _, cx| {
            let diff = owner.clone();
            let reset = owner.clone();
            let rebase = owner.clone();
            let first = hash.clone();
            let target = hash.clone();
            let allow_rewrite = owner.upgrade().is_some_and(|root| root.read(cx).can_rewrite_from(&target));
            let reference = |kind: log_reference::Kind| {
                let owner = owner.clone();
                let repo = repo.clone();
                let oid = hash.clone();
                let enabled = owner
                    .upgrade()
                    .is_some_and(|root| repo.as_ref().is_some_and(|p| root.read(cx).can_create_ref(p, &oid)));
                Item::new(kind.menu()).disabled(!enabled).on_click(move |_, window, cx| {
                    if let Some(path) = &repo {
                        let _ = owner.update(cx, |this, cx| this.begin_reference(kind, path, &oid, window, cx));
                    }
                })
            };
            let hash = hash.clone();
            let message = subject.clone();
            let parent = owner.clone();
            let child = owner.clone();
            menu.min_w(px(201.0))
                .item(Item::new(tr("show.diff")).on_click(move |_, window, cx| {
                    let _ = diff.update(cx, |this, cx| this.workspace_selected(WorkspacePanelKind::Diff, window, cx));
                }))
                .separator()
                .item(Item::new(tr("copy.hash")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()))))
                .item(
                    Item::new(tr("copy.subject"))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(message.clone()))),
                )
                .separator()
                .item(Item::new(tr("parent")).on_click(move |_, _, cx| {
                    let _ = parent.update(cx, |this, cx| this.select_log_related(true, cx));
                }))
                .item(Item::new(tr("child")).on_click(move |_, _, cx| {
                    let _ = child.update(cx, |this, cx| this.select_log_related(false, cx));
                }))
                .separator()
                .item(Item::new(tr("reset.menu")).disabled(!allow_rewrite).on_click(move |_, window, cx| {
                    let _ = reset.update(cx, |this, cx| this.begin_reset(&target, window, cx));
                }))
                .item(Item::new(tr("rebase.menu")).disabled(!allow_rewrite).on_click(move |_, _, cx| {
                    let _ = rebase.update(cx, |this, cx| {
                        if this.can_rewrite_from(&first) {
                            this.begin_rebase(Some(first.clone()), cx);
                        }
                    });
                }))
                .separator()
                .item(reference(log_reference::Kind::Branch))
                .item(reference(log_reference::Kind::Tag))
        })
        .into_any_element()
    }
}

fn placeholder() -> AnyElement {
    div().h(px(ui::log_row())).w_full().into_any_element()
}

pub(super) fn author_width(commits: &[CommitSummary]) -> f32 {
    let letters = commits.iter().take(80).map(|c| c.author_name.chars().count()).max().unwrap_or(6);
    (letters as f32 * 7.6 + 12.0).clamp(46.0, 145.0)
}

impl Render for LogTable {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = uniform_list(
            "git-log-rows",
            self.total,
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                if this.roots.is_some() {
                    if this.more && range.end.saturating_add(12) >= this.total {
                        this.more = false;
                        let owner = this.root.clone();
                        let revision = this.revision;
                        cx.spawn(async move |_, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                if this.git.log_revision == revision {
                                    this.read_combined_page(true, cx);
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                }
                this.request_viewport(range.clone(), cx);
                this.request_signatures(range.clone(), cx);
                let first = range.start;
                range.map(|index| this.row(index, first, cx)).collect()
            }),
        )
        .track_scroll(&self.vertical_scroll_handle)
        .size_full();
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(ui::palette().log))
            .child(div().flex_1().min_h_0().pr(px(13.0)).child(list))
            .child(self.wheel.list(&self.vertical_scroll_handle))
            .child(Scrollbar::vertical(&self.vertical_scroll_handle).viewport_from_layout())
            .when(self.total == 0, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(30.0))
                        .left(px(24.0))
                        .text_color(rgb(ui::muted()))
                        .child(tr(if self.pending_read { "multi.loading" } else { "log.empty" })),
                )
            })
    }
}

impl RootView {
    pub(super) fn sync_log_table(&mut self, cx: &mut Context<Self>) {
        let focused = self.surface == Surface::CommitLog || self.log_focused;
        let head = self
            .git
            .branches
            .iter()
            .find(|b| b.current)
            .map(|b| b.oid.as_str())
            .unwrap_or_default();
        let o = &self.settings.preferences;
        let display = LogDisplay {
            show_refs: o.log_refs,
            first_ref: o.log_first_ref,
            tags: o.log_tag_names,
            left: o.log_refs_left,
            commit_time: o.log_committer_time,
            signature: o.log_signature,
            hover_ms: (o.log_issue_hover && self.git.multi.is_none()).then_some(o.log_issue_delay),
            issues: issues::Options {
                hash: o.issue_hash,
                merge: o.issue_mr,
                key: o.issue_keys,
                open: o.issue_open && self.git.multi.is_none(),
            },
            columns: [o.log_author, o.log_date, o.log_hash],
        };
        if let Some(table) = &self.log_table {
            let page = table.read(cx);
            if page.revision == self.git.log_revision
                && page.head_oid == head
                && page.more == self.git.multi.as_ref().is_some_and(multi::History::more)
                && (self.git.multi.is_some() || std::sync::Arc::ptr_eq(&self.git.log_refs, &page.refs))
            {
                if page.selected != self.git.selected_commits || page.focused != focused || page.display != display {
                    table.update(cx, |page, cx| {
                        page.focused = focused;
                        if !display.signature {
                            page.signatures = Default::default();
                        }
                        if page.display != display || page.selected != self.git.selected_commits {
                            page.hover = None;
                        }
                        page.selected.clone_from(&self.git.selected_commits);
                        page.display = display;
                        cx.notify();
                    });
                }
                return;
            }
        }
        let mut labels: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let current = self.git.branches.iter().find(|b| b.current).map(|b| b.refname.as_str());
        let mut colors = Vec::new();
        let refs = if let Some(h) = &self.git.multi {
            let mut refs = Vec::new();
            for (slot, root) in h.view.roots.iter().enumerate() {
                colors.push(multi::root_color(&self.settings.recent, &root.repo));
                for r in &root.refs {
                    labels.entry(format!("{slot}/{}", r.oid)).or_default().push(refs.len());
                    refs.push(r.clone());
                }
            }
            std::sync::Arc::new(refs)
        } else {
            for (index, r) in self.git.log_refs.iter().enumerate() {
                let list = labels.entry(r.oid.clone()).or_default();
                if current == Some(r.refname.as_str()) {
                    list.insert(0, index);
                } else {
                    list.push(index);
                }
            }
            self.git.log_refs.clone()
        };
        let mut page = LogTable {
            roots: self.git.multi.as_ref().map(|h| h.view.clone()),
            colors,
            more: self.git.multi.as_ref().is_some_and(multi::History::more),
            pending_read: self.git.multi.as_ref().is_some_and(multi::History::busy),
            total: self.git.log_total,
            session: self.git.session.clone(),
            query: self.git.log_query(),
            requested: None,
            loading: false,
            root: cx.weak_entity(),
            selected: self.git.selected_commits.clone(),
            revision: self.git.log_revision,
            commits: self.git.commits.clone(),
            graph_rows: self.git.graph_rows.clone(),
            log_start: self.git.log_start,
            vertical_scroll_handle: UniformListScrollHandle::new(),
            wheel: wheel::Wheel::default(),
            author_width: author_width(&self.git.commits),
            display,
            signatures: Default::default(),
            hover: None,
            head_oid: head.to_string(),
            refs,
            labels,
            focused,
        };
        let selected = self.git.selected.unwrap_or(0);
        if let Some(table) = &self.log_table {
            table.update(cx, |old, cx| {
                let preserve = self.git.preserve_log_view || old.revision == page.revision;
                if preserve {
                    log_refresh::restore_scroll(old, &self.git);
                }
                page.vertical_scroll_handle = old.vertical_scroll_handle.clone();
                page.wheel = old.wheel.clone();
                if !preserve || page.commits.is_empty() {
                    page.vertical_scroll_handle.scroll_to_item_strict(selected, ScrollStrategy::Top);
                }
                *old = page;
                cx.notify();
            });
        } else {
            if selected > 0 {
                page.vertical_scroll_handle.scroll_to_item_strict(selected, ScrollStrategy::Top);
            }
            self.log_table = Some(cx.new(|_| page));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_log_reference_names_keep_tags_and_compact_mode_independent() {
        use ReferenceKind::{Local, Remote, Tag};
        let mut display = LogDisplay {
            show_refs: true,
            first_ref: true,
            tags: false,
            left: false,
            commit_time: false,
            signature: false,
            hover_ms: Some(500),
            issues: Default::default(),
            columns: [true; 3],
        };
        let refs = [("main", Local), ("origin/main", Remote), ("rc1", Tag)];
        assert_eq!(display.reference_text(refs.into_iter()), "main");
        assert_eq!(display.reference_text([("v1", Tag)].into_iter()), "");
        display.first_ref = false;
        assert_eq!(display.reference_text(refs.into_iter()), "main, origin/main");
        display.tags = true;
        assert_eq!(display.reference_text(refs.into_iter()), "main, origin/main, rc1");
        display.first_ref = true;
        assert_eq!(display.reference_text([("v1", Tag)].into_iter()), "v1");
    }

    #[test]
    fn m1_graph_and_date_columns_leave_space_for_the_subject() {
        let root = layout_graph_lanes(&[("root", &[])]).remove(0);
        assert_eq!(graph_width(&root), 22.0);
        assert_eq!(graph_width(&GraphRow { width: usize::MAX, ..root }), 204.0);
        assert!((46.0..=145.0).contains(&author_width(&[])));
    }
}
