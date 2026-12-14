//! Rebased tab bars on GPUI Kit's dock geometry, resizing and drag handling.
use super::*;
use gpui::{
    base::ResizeHandleContext,
    component::dock::{DockAreaRenderer, DockContext, DragPanel, DropIndicator, TabGroupContext, TabGroupRenderer},
    AnyElement, Div, Pixels, Stateful,
};
use ui::{message as tr, metrics as m};

pub(super) struct WorkspaceSkin {
    base: Rc<DockSkin>,
    root: WeakEntity<RootView>,
}

impl WorkspaceSkin {
    pub(super) fn new(root: WeakEntity<RootView>, cx: &mut Context<DockArea>) -> Rc<Self> {
        Rc::new(Self {
            base: DockSkin::new(cx),
            root,
        })
    }
}

impl DockAreaRenderer for WorkspaceSkin {
    fn frame(&self, _: &mut Window, _: &mut App) -> Stateful<Div> {
        div().id("workspace-area").bg(rgb(ui::chrome()))
    }

    fn closed_dock_extent(&self, _: DockPlacement) -> Pixels {
        px(0.0)
    }

    fn render_split_handle(&self, handle: &ResizeHandleContext, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        self.base.render_split_handle(handle, window, cx)
    }

    fn render_dock(&self, dock: &DockContext, content: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
        if !dock.is_open() {
            return div().size_0().into_any_element();
        }
        let gutter = px(m::GUTTER);
        let inner = div()
            .flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .when(dock.placement() == DockPlacement::Left, |el| el.pr(gutter))
            .when(dock.placement() == DockPlacement::Right, |el| el.pl(gutter))
            .when(dock.placement() == DockPlacement::Bottom, |el| el.pt(gutter))
            .child(content);
        self.base.render_dock(dock, inner.into_any_element(), window, cx)
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(Tabs {
            base: self.base.tab_group_renderer(),
            root: self.root.clone(),
        })
    }
}

struct Tabs {
    base: Rc<dyn TabGroupRenderer>,
    root: WeakEntity<RootView>,
}

struct MovingTab(&'static str);

impl Render for MovingTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .h(px(m::CONTROL))
            .w(px(112.0))
            .px_3()
            .rounded(px(m::RADIUS))
            .bg(rgb(ui::selection_dim()))
            .text_color(rgb(ui::fg()))
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .child(self.0)
    }
}

impl WorkspacePanelKind {
    fn from_name(name: &str) -> Self {
        match name {
            "RivetProject" => Self::Project,
            "RivetFile" => Self::File,
            "RivetCommit" => Self::Commit,
            "RivetConsole" => Self::Console,
            "RivetDiff" => Self::Diff,
            _ => Self::Log,
        }
    }
    fn label(self) -> &'static str {
        tr(match self {
            Self::Project => "project",
            Self::File => "file",
            Self::Commit => "commit",
            Self::Console => "console",
            Self::Log => "log",
            Self::Diff => "diff",
        })
    }
}

impl TabGroupRenderer for Tabs {
    fn frame(&self, _: &TabGroupContext, _: &mut Window, _: &mut App) -> Stateful<Div> {
        div()
            .id("workspace-group")
            .min_w_0()
            .min_h_0()
            .rounded(px(m::ISLAND))
            .overflow_hidden()
            .bg(rgb(ui::panel()))
            .font_family(ui::font())
            .text_size(px(ui::body()))
            .text_color(rgb(ui::fg()))
    }

    fn content_frame(&self, _: &TabGroupContext, _: &mut Window, _: &mut App) -> Stateful<Div> {
        div()
            .id("workspace-body")
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(ui::panel()))
    }

    fn render_drop_indicator(&self, indicator: DropIndicator, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        self.base.render_drop_indicator(indicator, window, cx)
    }

    fn render_tab_bar(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> AnyElement {
        if group.is_collapsed() {
            return div().into_any_element();
        }
        let mut bar = div()
            .flex()
            .h(px(m::HEADER))
            .flex_none()
            .items_center()
            .gap(px(3.0))
            .rounded_t(px(m::ISLAND))
            .px(px(m::GUTTER))
            .border_b_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::panel()));
        let mut active_kind = None;
        let mut active_id = None;
        let mut active_placement = None;
        let root = self.root.upgrade();
        let alt_drag = root.as_ref().is_some_and(|r| r.read(cx).settings.preferences.alt_drag);
        let can_drag = group.is_draggable() && (!alt_drag || window.modifiers().alt);
        for (ix, panel) in group.panels().iter().enumerate() {
            let kind = WorkspacePanelKind::from_name(panel.panel_name(cx));
            let id = panel.panel_id(cx);
            let active = group.active_ix() == ix;
            let placement = root.as_ref().and_then(|root| root.read(cx).panel_location(id, cx));
            if active {
                active_kind = Some(kind);
                active_id = Some(id);
                active_placement = placement;
            }
            let shared_editor = placement == Some(DockPlacement::Center) && group.panels().len() > 1;
            let is_diff = matches!(kind, WorkspacePanelKind::Diff);
            let is_file = matches!(kind, WorkspacePanelKind::File);
            if is_diff && shared_editor && !active && root.as_ref().is_some_and(|r| !r.read(cx).diff_open) {
                continue;
            }
            let tool = placement.is_some_and(|p| p != DockPlacement::Center);
            let side_tools = tool
                && group
                    .panels()
                    .iter()
                    .all(|p| matches!(p.panel_name(cx), "RivetCommit" | "RivetProject"));
            if side_tools && !active {
                continue;
            }
            let single = tool && (side_tools || group.panels().len() == 1);
            let owner = self.root.clone();
            let select = group.clone();
            let zoom = group.clone();
            let drop_here = group.clone();
            let title = kind.label();
            let mut label = if is_file {
                root.as_ref()
                    .and_then(|r| {
                        r.read(cx)
                            .project
                            .file
                            .as_ref()?
                            .file_name()
                            .map(|p| p.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| title.into())
            } else if is_diff {
                root.as_ref()
                    .and_then(|r| {
                        let state = r.read(cx);
                        state.detail_selected.clone().or_else(|| {
                            state
                                .git
                                .detail
                                .as_ref()
                                .and_then(|d| (d.changed_paths.len() == 1).then(|| d.changed_paths[0].clone()))
                        })
                    })
                    .map(|name| format!("{}  {}", tr("repo.diff"), name.rsplit('/').next().unwrap_or(&name)))
                    .unwrap_or_else(|| title.into())
            } else {
                title.to_string()
            };
            if is_file && root.as_ref().is_some_and(|r| r.read(cx).project.diff.is_some()) {
                label = format!("{}: {}", tr("commit"), label);
            } else if is_file && root.as_ref().is_some_and(|r| r.read(cx).editor_dirty()) {
                label.push_str(" *");
            }
            let close = self.root.clone();
            let tab = ui::interactive(("workspace-tab", ix))
                .h(px(28.0))
                .px(px(7.0))
                .gap(px(5.0))
                .when(active && !single, |el| {
                    el.bg(rgb(ui::chrome())).border_color(rgb(ui::palette().outline))
                })
                .when(single, |el| el.font_weight(gpui::FontWeight::BOLD))
                .when(!tool, |el| {
                    if is_file {
                        if let Some(path) = root.as_ref().and_then(|r| r.read(cx).project.file.as_ref()) {
                            return el.child(ui::file_type(&path.to_string_lossy()));
                        }
                    }
                    el.child(ui::icon(match kind {
                        WorkspacePanelKind::Project => "icons/project.svg",
                        WorkspacePanelKind::File => "icons/file.svg",
                        WorkspacePanelKind::Log => "icons/vcs.svg",
                        WorkspacePanelKind::Commit => "icons/commit.svg",
                        WorkspacePanelKind::Diff => "icons/diff.svg",
                        WorkspacePanelKind::Console => "icons/vcs.svg",
                    }))
                })
                .child(div().max_w(px(250.0)).truncate().child(label))
                .when(is_file || is_diff && shared_editor, |el| {
                    el.child(
                        ui::action(
                            if is_file { "close-project-file" } else { "close-diff" },
                            "icons/close.svg",
                            tr("close"),
                            false,
                        )
                        .size(px(18.0))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = close.update(cx, |this, cx| {
                                if is_file {
                                    this.close_project_file(window, cx);
                                    return;
                                }
                                this.diff_open = false;
                                this.workspace_selected(WorkspacePanelKind::Log, window, cx);
                            });
                        }),
                    )
                })
                .on_click(move |event, window, cx| {
                    select.select_tab(ix, window, cx);
                    let _ = owner.update(cx, |this, cx| this.workspace_selected(kind, window, cx));
                    if event.click_count() == 2 {
                        zoom.toggle_zoom(window, cx);
                    }
                })
                .on_drop(move |drag: &DragPanel, window, cx| {
                    cx.stop_propagation();
                    drop_here.drop_panel(drag.clone(), Some(ix), true, window, cx);
                });
            let tab = if let Some(drag) = group.drag_panel(ix, cx).filter(|_| can_drag) {
                tab.on_drag(drag, move |drag, offset, _, cx| {
                    cx.stop_propagation();
                    drag.set_drag_offset(offset);
                    drag.set_preview_size(size(px(112.0), px(m::CONTROL)));
                    cx.new(|_| MovingTab(title))
                })
            } else {
                tab
            };
            bar = bar.child(tab);
        }

        let end = group.clone();
        bar = bar.child(div().flex_1().h_full().on_drop(move |drag: &DragPanel, window, cx| {
            cx.stop_propagation();
            end.drop_panel(drag.clone(), None, true, window, cx);
        }));
        if matches!(active_kind, Some(WorkspacePanelKind::Project)) {
            let create = self.root.clone();
            let collapse = self.root.clone();
            let expand = self.root.clone();
            let locate = self.root.clone();
            let linked = root.as_ref().is_some_and(|r| r.read(cx).project.file.is_some());
            let new = shell::trigger("new-project-file", tr("project.new"))
                .px_0()
                .w(px(33.))
                .h(px(26.))
                .child(ui::icon("icons/add.svg"))
                .child(ui::tinted_icon("icons/chevronDown.svg", 10., ui::palette().icon))
                .dropdown_menu(move |mut menu, _, _| {
                    for kind in [project_new::Kind::File, project_new::Kind::Directory, project_new::Kind::Scratch] {
                        let owner = create.clone();
                        menu = menu.item(Item::new(kind.title()).on_click(move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| this.new_project_entry(kind, window, cx));
                        }));
                    }
                    menu
                });
            bar = bar
                .child(new)
                .child(div().h(px(18.)).w(px(1.)).bg(rgb(ui::border())))
                .child(
                    ui::action("locate-file", "icons/locate.svg", tr("project.locate"), false)
                        .when(!linked, |el| el.opacity(0.4))
                        .on_click(move |_, window, cx| {
                            let _ = locate.update(cx, |this, cx| this.locate_project_file(window, cx));
                        }),
                )
                .child(
                    ui::action("expand-project", "icons/expandAll.svg", tr("expand"), false).on_click(move |_, window, cx| {
                        let _ = expand.update(cx, |this, cx| this.expand_project(window, cx));
                    }),
                )
                .child(
                    ui::action("collapse-project", "icons/collapseAll.svg", tr("collapse"), false).on_click(move |_, window, cx| {
                        let _ = collapse.update(cx, |this, cx| this.collapse_project(window, cx));
                    }),
                );
        }
        let zoom = group.clone();
        let zoom_label = if group.is_zoomed() { tr("restore") } else { tr("maximize") };
        let owner = self.root.clone();
        let show_layout = matches!(active_kind, Some(WorkspacePanelKind::Log));
        let project = matches!(active_kind, Some(WorkspacePanelKind::Project));
        let commit = matches!(active_kind, Some(WorkspacePanelKind::Commit));
        let more = super::shell::trigger("tab-menu", tr("more"))
            .w(px(ui::log_row()))
            .px_0()
            .child(ui::icon("icons/moreVertical.svg"));
        use gpui::component::menu::{DropdownMenu, PopupMenuItem as Item};
        bar = bar.child(more.dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _, _| {
            let full = zoom.clone();
            let owner = owner.clone();
            let menu = menu.item(Item::new(zoom_label).on_click(move |_, window, cx| full.toggle_zoom(window, cx)));
            if project || commit {
                let refresh = owner.clone();
                menu.separator()
                    .item(Item::new(tr("refresh")).on_click(move |_, window, cx| {
                        let _ = refresh.update(cx, |this, cx| {
                            window.focus(&this.focus_handle, cx);
                            this.git.refresh();
                            this.refresh_project(cx);
                            cx.notify();
                        });
                    }))
                    .item(
                        Item::new(tr(if project { "project.options" } else { "settings" })).on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.open_settings(if project { "advanced" } else { "changelists" }, cx)
                            });
                        }),
                    )
            } else if show_layout {
                menu.item(
                    Item::new(tr("log.editor"))
                        .checked(active_placement == Some(DockPlacement::Center))
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.toggle_log_placement(cx);
                                this.set_surface(Surface::CommitLog, cx);
                            });
                        }),
                )
            } else {
                menu
            }
        }));
        if let (Some(id), Some(placement)) = (active_id, active_placement) {
            if placement != DockPlacement::Center {
                let owner = self.root.clone();
                let unzoom = group.clone();
                bar = bar.child(
                    ui::action("hide-panel", "icons/hide.svg", tr("hide.tool"), false).on_click(move |_, window, cx| {
                        if unzoom.is_zoomed() {
                            unzoom.toggle_zoom(window, cx);
                        }
                        let _ = owner.update(cx, |this, cx| this.hide_panel(id, window, cx));
                    }),
                );
            }
        }
        bar.into_any_element()
    }
}
