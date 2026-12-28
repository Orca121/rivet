//! The file tree and message split in the Git Log.
use super::*;
use gpui::{component::menu::PopupMenuItem as Item, AnyElement, ClipboardItem};
use log_rows::ref_mark;
use log_view::LogUi;
use rebased_core::ReferenceKind;
use ui::{message as tr, metrics as m, ContextMenuExt, DropdownMenu};

fn all_folders(nodes: &[DetailFileNode], out: &mut HashSet<String>) {
    for node in nodes.iter().filter(|n| n.dir) {
        out.insert(node.path.clone());
        all_folders(&node.children, out);
    }
}

impl RootView {
    fn file_entry(&self, node: &DetailFileNode, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let expanded = self.detail_expanded.contains(&node.path);
        let selected = self.detail_selected.as_deref() == Some(node.path.as_str());
        let path = node.path.clone();
        let copy = path.clone();
        let diff = path.clone();
        let folder = node.dir;
        let owner = cx.weak_entity();
        ui::interactive(format!("log-file-{path}"))
            .justify_start()
            .w_full()
            .h(px(ui::tree_row()))
            .gap(px(5.0))
            .pl(px(4.0 + 16.0 * depth as f32))
            .pr_1()
            .text_size(px(ui::body()))
            .when(selected, |el| el.bg(rgb(ui::selection())))
            .when(!folder, |el| {
                el.text_color(rgb(if ui::palette() == ui::Palette::DARK { 0x69a6fa } else { 0x185dcc }))
            })
            .child(div().size(px(13.0)).flex_none().when(folder, |el| {
                el.child(ui::tinted_icon(
                    if expanded {
                        "icons/chevronDown.svg"
                    } else {
                        "icons/chevronRight.svg"
                    },
                    13.0,
                    ui::palette().icon,
                ))
            }))
            .child(ui::icon(if folder { "icons/folder.svg" } else { "icons/file.svg" }))
            .child(div().truncate().child(node.name.clone()))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if folder {
                    if !this.detail_expanded.remove(&path) {
                        this.detail_expanded.insert(path.clone());
                    }
                } else {
                    this.log_focused = false;
                    if this.detail_selected.as_ref() != Some(&path) {
                        this.detail_selected = Some(path.clone());
                        this.git.load_file_diff(&path);
                        this.seek_diff_row(0, cx);
                    }
                    if event.click_count() == 2 || matches!(event, gpui::ClickEvent::Keyboard(_)) {
                        this.workspace_selected(WorkspacePanelKind::Diff, window, cx);
                    }
                }
                cx.notify();
            }))
            .context_menu(move |menu, _, _| {
                let owner = owner.clone();
                let diff = diff.clone();
                let copy = copy.clone();
                let menu = if folder {
                    menu
                } else {
                    menu.item(Item::new(tr("show.diff")).on_click(move |_, window, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            this.detail_selected = Some(diff.clone());
                            this.git.load_file_diff(&diff);
                            this.workspace_selected(WorkspacePanelKind::Diff, window, cx);
                        });
                    }))
                };
                menu.item(
                    Item::new(tr("copy.path")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))),
                )
            })
            .into_any_element()
    }

    fn file_rows(&self, nodes: &[DetailFileNode], depth: usize, rows: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        for node in nodes {
            rows.push(self.file_entry(node, depth, cx));
            if node.dir && self.detail_expanded.contains(&node.path) {
                self.file_rows(&node.children, depth + 1, rows, cx);
            }
        }
    }

    fn detail_menu(&self, ui: &LogUi, cx: &Context<Self>) -> AnyElement {
        let tree = ui.tree;
        let owner = cx.weak_entity();
        shell::trigger("log-file-view", tr("view.options"))
            .size(px(26.))
            .px_0()
            .child(ui::icon("icons/show.svg"))
            .dropdown_menu(move |menu, _, _| {
                let view = owner.clone();
                let settings = owner.clone();
                menu.item(Item::new(tr("tree")).checked(tree).on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        if let Some(ui) = &mut this.log_ui {
                            ui.tree = !tree;
                        }
                        cx.notify();
                    });
                }))
                .item(Item::new(tr("settings")).on_click(move |_, _, cx| {
                    let _ = settings.update(cx, |this, cx| this.open_settings("log", cx));
                }))
            })
            .into_any_element()
    }

    pub(super) fn compare_parent(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.git.select_diff_parent(index) {
            self.detail_selected = None;
            self.detail_expanded.clear();
            if let Some(ui) = &mut self.log_ui {
                ui.files_open = true;
            }
            self.seek_diff_row(0, cx);
        }
        cx.notify();
    }

    fn parent_picker(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let detail = self.git.detail.as_ref()?;
        if self.git.selected_commits.len() != 1 || !self.settings.preferences.log_merge_parents || detail.parents.len() < 2 {
            return None;
        }
        let owner = cx.weak_entity();
        let selected = self.git.diff_parent;
        let names: Vec<_> = detail
            .parents
            .iter()
            .enumerate()
            .map(|(i, id)| format!("{} {}  {}", tr("log.parent"), i + 1, id.chars().take(8).collect::<String>()))
            .collect();
        let name = names.get(selected)?.clone();
        Some(
            shell::trigger("log-compare-parent", tr("log.compare.parent"))
                .w_full()
                .h(px(ui::tree_row()))
                .px_2()
                .justify_start()
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(ui::icon("icons/chevronDown.svg"))
                .dropdown_menu(move |mut menu, _, _| {
                    for (index, name) in names.iter().enumerate() {
                        let root = owner.clone();
                        menu = menu.item(Item::new(name.clone()).checked(index == selected).on_click(move |_, _, cx| {
                            let _ = root.update(cx, |this, cx| this.compare_parent(index, cx));
                        }));
                    }
                    menu
                })
                .into_any_element(),
        )
    }

    fn log_files(&self, ui: &LogUi, cx: &mut Context<Self>) -> AnyElement {
        if self.git.selected_commits.is_empty() {
            let muted = ui::secondary();
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(m::ACTION_BAR))
                        .px(px(8.))
                        .gap(px(10.))
                        .child(ui::tinted_icon("icons/diff.svg", 16., muted))
                        .child(ui::tinted_icon("icons/undo.svg", 16., muted))
                        .child(self.detail_menu(ui, cx))
                        .child(div().flex_1())
                        .child(ui::tinted_icon("icons/expandAll.svg", 16., muted))
                        .child(ui::tinted_icon("icons/collapseAll.svg", 16., muted)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_1()
                        .text_color(rgb(muted))
                        .text_size(px(ui::body()))
                        .child(tr("log.select")),
                )
                .into_any_element();
        }
        let mut paths = if self.git.selected_commits.len() > 1 {
            self.git
                .multi_detail
                .iter()
                .flat_map(|detail| detail.changed_paths.iter().cloned())
                .collect::<Vec<_>>()
        } else {
            self.git.detail.as_ref().map(|d| d.changed_paths.clone()).unwrap_or_default()
        };
        paths.sort();
        paths.dedup();
        let count = paths.len();
        let tree = if ui.tree {
            build_detail_tree(&paths)
        } else {
            paths
                .into_iter()
                .map(|path| DetailFileNode {
                    name: path.clone(),
                    path,
                    dir: false,
                    children: vec![],
                })
                .collect()
        };
        let selected = self.detail_selected.clone();
        let tools = div()
            .flex()
            .items_center()
            .h(px(m::ACTION_BAR))
            .flex_none()
            .gap(px(1.0))
            .child(
                ui::action("log-files-diff", "icons/diff.svg", tr("show.diff"), false).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(path) = &selected {
                        this.git.load_file_diff(path);
                    }
                    this.workspace_selected(WorkspacePanelKind::Diff, window, cx);
                })),
            )
            .child(
                ui::action("log-tree", "icons/showAsTree.svg", tr("tree"), ui.tree).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(ui) = &mut this.log_ui {
                        ui.tree = !ui.tree;
                    }
                    cx.notify();
                })),
            )
            .child(div().flex_1())
            .child(
                ui::action("expand-files", "icons/expandAll.svg", tr("expand"), false).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(ui) = &mut this.log_ui {
                        ui.files_open = true;
                    }
                    if let Some(d) = &this.git.detail {
                        all_folders(&build_detail_tree(&d.changed_paths), &mut this.detail_expanded);
                    }
                    cx.notify();
                })),
            )
            .child(
                ui::action("collapse-files", "icons/collapseAll.svg", tr("collapse"), false).on_click(cx.listener(|this, _, _, cx| {
                    this.detail_expanded.clear();
                    if let Some(ui) = &mut this.log_ui {
                        ui.files_open = false;
                    }
                    cx.notify();
                })),
            );
        let caption = if count == 1 { tr("file") } else { tr("files") };
        let root = ui::interactive("log-file-root")
            .justify_start()
            .w_full()
            .h(px(ui::tree_row()))
            .gap_2()
            .pl_1()
            .child(ui::icon(if ui.files_open {
                "icons/chevronDown.svg"
            } else {
                "icons/chevronRight.svg"
            }))
            .child(ui::icon("icons/folder.svg"))
            .child(div().text_color(rgb(ui::muted())).child(format!("{count} {caption}")))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(ui) = &mut this.log_ui {
                    ui.files_open = !ui.files_open;
                }
                cx.notify();
            }));
        let mut rows = Vec::new();
        if ui.files_open {
            self.file_rows(&tree, 1, &mut rows, cx);
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(5.0))
            .child(tools)
            .children(self.parent_picker(cx))
            .child(
                div()
                    .id("log-files")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(root)
                    .children(rows),
            )
            .into_any_element()
    }

    fn summary_text(&self, ui: &LogUi, cx: &mut Context<Self>) -> AnyElement {
        if self.git.selected_commits.is_empty() {
            return div()
                .flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_color(rgb(ui::secondary()))
                .text_size(px(ui::body()))
                .child(tr("log.details"))
                .into_any_element();
        }
        let mut body = div()
            .id("log-message")
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .gap(px(9.0))
            .p(px(13.0))
            .overflow_y_scroll()
            .text_size(px(ui::body()))
            .text_color(rgb(ui::fg()));
        if self.git.selected_commits.len() > 1 {
            let count = self.git.selected_commits.len();
            body = body.child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("{count} {}", tr("selected.commits"))),
            );
            for d in &self.git.multi_detail {
                body = body.child(div().truncate().child(format!("{}  {}", d.summary.short_oid, d.summary.subject)));
            }
            if count > self.git.multi_detail.len() {
                body = body.child(
                    div()
                        .text_color(rgb(ui::muted()))
                        .child(format!("{} {}", tr("displayed"), self.git.multi_detail.len())),
                );
            }
            return body.into_any_element();
        }
        let Some(detail) = self.git.detail.as_ref() else {
            return body.into_any_element();
        };
        let row = &detail.summary;
        let hash = row.oid.clone();
        let hash_copy = hash.clone();
        let subject = div()
            .font_family(ui::FONT_MONO)
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(row.subject.clone());
        body = body.child(subject);
        let body_text = detail.body.strip_prefix(&row.subject).unwrap_or(&detail.body).trim();
        if !body_text.is_empty() {
            body = body.child(div().font_family(ui::FONT_MONO).child(body_text.to_string()));
        }
        let short = row.oid.chars().take(8).collect::<String>();
        let mut authors = div()
            .flex()
            .flex_wrap()
            .items_center()
            .mt(px(6.0))
            .gap(px(4.0))
            .child(
                div()
                    .id("copy-hash")
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(short)
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(hash_copy.clone()))),
            )
            .child(row.author_name.clone());
        if !row.author_email.is_empty() {
            let email = row.author_email.clone();
            authors = authors.child(
                div()
                    .id("copy-author")
                    .cursor_pointer()
                    .text_color(rgb(0x538fea))
                    .hover(|s| s.underline())
                    .child(format!("<{email}>"))
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(email.clone()))),
            );
        }
        body = body.child(authors.child(format!("{} {}", tr("on"), row.local_time)));
        let mut labels = div().flex().flex_wrap().items_center().gap(px(6.0));
        let root = self.git.selected_root();
        let head = root.map_or_else(
            || self.git.branches.iter().any(|b| b.current && b.oid == hash),
            |r| r.head.as_ref() == Some(&hash),
        );
        if let (Some(root), Some(name)) = (root, self.git.selected_root_name()) {
            let path = root.repo.display().to_string();
            let color = multi::root_color(&self.settings.recent, &root.repo);
            body = body.child(
                div()
                    .id("log-detail-root")
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(div().w(px(5.)).h(px(16.)).rounded(px(2.)).flex_none().bg(rgb(color)))
                    .child(div().max_w(gpui::relative(0.65)).flex_none().truncate().child(name.to_owned()))
                    .when_some(root.repo.parent(), |el, parent| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(ui::secondary()))
                                .child(parent.display().to_string()),
                        )
                    })
                    .tooltip(move |window, cx| ui::row_tooltip(path.clone(), window, cx)),
            );
        }
        if head {
            labels = labels.child(div().flex().gap_1().child(ref_mark(ReferenceKind::Tag)).child("HEAD"));
        }
        let refs = root.map_or(self.git.log_refs.as_slice(), |r| r.refs.as_slice());
        for reference in refs.iter().filter(|r| r.oid == hash) {
            let branch = reference.refname.clone();
            labels = labels.child(
                div()
                    .id(format!("ref-detail-{branch}"))
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .child(ref_mark(reference.kind))
                    .child(reference.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.browse_log_branch(&branch);
                        cx.notify();
                    })),
            );
        }
        body = body.child(labels);
        let mut names = match &ui.containing {
            None => return body.child(tr("log.containing.loading")).into_any_element(),
            Some(Err(error)) => {
                return body
                    .child(div().text_color(rgb(ui::palette().error)).child(error.clone()))
                    .into_any_element()
            }
            Some(Ok(names)) => names.clone(),
        };
        if head {
            if let Some(branch) = self.git.branches.iter().find(|b| b.current && root.is_none()) {
                if let Some(index) = names.iter().position(|n| n == &branch.name) {
                    names.swap(0, index);
                }
            }
            names.insert(0, "HEAD".into());
        }
        if names.is_empty() {
            return body.child(tr("log.containing.empty")).into_any_element();
        }
        let title = if names.len() == 1 {
            tr("log.containing.one").to_owned()
        } else {
            tr("log.containing.many").replace("{count}", &names.len().to_string())
        };
        let available = ui.extents.details.get() - 26.;
        let font = cx.text_system().resolve_font(&gpui::font(ui::font()));
        let measure = |c| f32::from(cx.text_system().layout_width(font, px(ui::body()), c));
        let suffix = format!(" … {}", tr("log.containing.show"));
        let remaining = available - title.chars().chain(suffix.chars()).map(measure).sum::<f32>();
        let (text, overflow) = if ui.all_branches {
            (title, true)
        } else {
            let (short, overflow) = short_names(&names, remaining, measure);
            (format!("{title} {short}"), overflow)
        };
        let link = if ui.all_branches { tr("hide") } else { tr("log.containing.show") };
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().min_w_0().truncate().child(text))
                .when(overflow, |row| {
                    row.child(
                        div()
                            .id("toggle-containing-branches")
                            .flex_none()
                            .text_color(rgb(ui::accent()))
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(link)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(log) = &mut this.log_ui {
                                    log.all_branches = !log.all_branches;
                                    cx.notify();
                                }
                            })),
                    )
                }),
        );
        if ui.all_branches {
            body = body.child(div().flex_none().child(names.join("\n")));
        }
        body.into_any_element()
    }

    pub(super) fn log_details(&self, ui: &LogUi, cx: &mut Context<Self>) -> AnyElement {
        let splitter = self.pane_split("log-summary-split", ui::SplitHandle::Summary, cx);
        let extents = ui.extents.clone();
        div()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(summary) = bounds.last() {
                    extents.summary.set(summary.size.height.into());
                }
            })
            .flex()
            .flex_col()
            .flex_initial()
            .w(px(self.pane_sizes.details.unwrap_or(394.)))
            .max_w(gpui::relative(if self.pane_sizes.details.is_some() {
                0.55
            } else if self.panel_visible(WorkspacePanelKind::Commit, cx) || self.panel_visible(WorkspacePanelKind::Project, cx) {
                0.284
            } else {
                0.39
            }))
            .h_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(ui::panel()))
            .child(self.log_files(ui, cx))
            .child(splitter)
            .child(
                div()
                    .h(px(self.pane_sizes.summary))
                    .max_h(gpui::relative(0.55))
                    .flex_none()
                    .overflow_hidden()
                    .child(self.summary_text(ui, cx)),
            )
            .into_any_element()
    }
}

fn short_names(names: &[String], mut available: f32, width: impl Fn(char) -> f32) -> (String, bool) {
    let mut text = String::new();
    for (i, name) in names.iter().enumerate() {
        let separator = if i == 0 { "" } else { ", " };
        for ch in separator.chars().chain(name.chars()) {
            available -= width(ch);
            if available <= 0. {
                text.push('…');
                return (text, true);
            }
            text.push(ch);
        }
    }
    (text, false)
}

#[cfg(test)]
mod tests {
    use super::short_names;

    #[test]
    fn m5_containing_names_respect_the_remaining_width() {
        let names = ["main".into(), "分支".into()];
        let measure = |ch: char| if ch.is_ascii() { 1. } else { 2. };
        assert_eq!(short_names(&names, 0., measure), ("…".into(), true));
        assert_eq!(short_names(&names, 9., measure), ("main, 分…".into(), true));
        assert_eq!(short_names(&names, 11., measure), ("main, 分支".into(), false));
    }
}
