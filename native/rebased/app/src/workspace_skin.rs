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

struct MovingTab(String);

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
            .child(self.0.clone())
    }
}

impl WorkspacePanelKind {
    fn from_name(name: &str) -> Self {
        match name {
            "RivetProject" => Self::Project,
            "RivetFile" => Self::File,
            "RivetRightFile" => Self::RightFile,
            "RivetCommit" => Self::Commit,
            "RivetConsole" => Self::Console,
            "RivetDiff" => Self::Diff,
            _ => Self::Log,
        }
    }
    fn label(self) -> &'static str {
        tr(match self {
            Self::Project => "project",
            Self::File | Self::RightFile => "file",
            Self::Commit => "commit",
            Self::Console => "console",
            Self::Log => "log",
            Self::Diff => "diff",
        })
    }
}

#[derive(Clone)]
struct FileDrag(usize, String);

impl Tabs {
    fn file_tabs(&self, group: &TabGroupContext, panel_ix: usize, can_drag: bool, project: &project::ProjectView, cx: &App) -> AnyElement {
        use gpui::component::{
            menu::{ContextMenuExt, DropdownMenu, PopupMenuItem as Item},
            tooltip::Tooltip,
        };
        let right = group.panels()[panel_ix].panel_name(cx) == "RivetRightFile";
        let indices: Vec<_> = project
            .tabs()
            .enumerate()
            .filter_map(|(i, t)| (t.right == right).then_some(i))
            .collect();
        let multiple = indices.len() > 1;
        let split = right || project.front_index(true).is_some();
        let selected = project.front_index(right).unwrap_or_default();
        let mut strip = div()
            .id("project-tabs")
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(3.))
            .overflow_x_scroll()
            .track_scroll(&project.tab_scroll[right as usize]);
        let mut paths = Vec::new();
        for (index, entry) in project.tabs().enumerate().filter(|(_, entry)| entry.right == right) {
            let Some(path) = entry.file.as_deref() else { continue };
            let mut full = path.to_string_lossy().into_owned();
            let mut label = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if entry.change {
                label = format!("{}: {label}", tr("commit"));
                full = format!("{}: {full}", tr("commit"));
            } else if entry.editor.as_ref().is_some_and(|e| e.dirty) {
                label.push_str(" *");
                full.push_str(" *");
            }
            paths.push((index, full.clone()));
            let owner = self.root.clone();
            let close = owner.clone();
            let middle = owner.clone();
            let reorder = owner.clone();
            let menu_owner = owner.clone();
            let first = indices[0];
            let last = indices[indices.len() - 1];
            let copy_path = path.to_string_lossy().into_owned();
            let select = group.clone();
            let active = panel_ix == group.active_ix() && index == selected;
            let mut tab = ui::interactive(("file-tab", index))
                .h(px(28.))
                .px(px(7.))
                .gap(px(5.))
                .when(active, |el| el.bg(rgb(ui::chrome())).border_color(rgb(ui::palette().outline)))
                .child(if entry.change {
                    ui::icon("icons/diff.svg").into_any_element()
                } else {
                    ui::file_type(&path.to_string_lossy()).into_any_element()
                })
                .child(div().max_w(px(210.)).truncate().child(label.clone()))
                .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                .child(
                    ui::action(("close-file-tab", index), "icons/close.svg", tr("close"), false)
                        .size(px(18.))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = close.update(cx, |this, cx| this.close_project_tab(index, window, cx));
                        }),
                )
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = middle.update(cx, |this, cx| this.close_project_tab(index, window, cx));
                })
                .on_click(move |event, window, cx| {
                    select.select_tab(panel_ix, window, cx);
                    let _ = owner.update(cx, |this, cx| this.select_project_tab(index, window, cx));
                    if event.click_count() == 2 {
                        select.toggle_zoom(window, cx);
                    }
                })
                .on_drop(move |drag: &FileDrag, window, cx| {
                    cx.stop_propagation();
                    let _ = reorder.update(cx, |this, cx| {
                        this.drop_project_tab(drag.0, right, Some(index), window, cx);
                    });
                });
            if (multiple || split) && can_drag {
                tab = tab.on_drag(FileDrag(index, label), |drag, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| MovingTab(drag.1.clone()))
                });
            } else if let Some(drag) = group.drag_panel(panel_ix, cx).filter(|_| can_drag) {
                tab = tab.on_drag(drag, move |drag, offset, _, cx| {
                    cx.stop_propagation();
                    drag.set_drag_offset(offset);
                    drag.set_preview_size(size(px(112.), px(m::CONTROL)));
                    cx.new(|_| MovingTab(label.clone()))
                });
            }
            strip = strip.child(tab.context_menu(move |mut menu, _, _| {
                use project::CloseTabs;
                for (key, close, enabled) in [
                    ("close", CloseTabs::One(index), true),
                    ("project.close.others", CloseTabs::Others(index), multiple),
                    ("project.close.all", CloseTabs::Pane(right), true),
                    ("project.close.left", CloseTabs::Left(index), index > first),
                    ("project.close.right", CloseTabs::Right(index), index < last),
                ] {
                    let owner = menu_owner.clone();
                    menu = menu.item(Item::new(tr(key)).disabled(!enabled).on_click(move |_, window, cx| {
                        let _ = owner.update(cx, |this, cx| this.close_project_tabs(close, window, cx));
                    }));
                }
                let split_owner = menu_owner.clone();
                let action = if split { "project.move.opposite" } else { "project.split.right" };
                menu = menu.separator().item(Item::new(tr(action)).on_click(move |_, window, cx| {
                    let _ = split_owner.update(cx, |this, cx| {
                        this.drop_project_tab(index, !right, None, window, cx);
                    });
                }));
                if split {
                    let owner = menu_owner.clone();
                    menu = menu.item(Item::new(tr("project.unsplit")).on_click(move |_, window, cx| {
                        let _ = owner.update(cx, |this, cx| this.unsplit_project_tabs(index, window, cx));
                    }));
                }
                let copy = copy_path.clone();
                let locate = menu_owner.clone();
                menu.separator()
                    .item(Item::new(tr("copy.path")).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                    }))
                    .item(Item::new(tr("project.select.in.tree")).on_click(move |_, window, cx| {
                        let _ = locate.update(cx, |this, cx| {
                            this.select_project_tab(index, window, cx);
                            this.locate_project_file(window, cx);
                        });
                    }))
            }));
        }
        let owner = self.root.clone();
        let drop_here = group.clone();
        div()
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .child(strip)
            .on_drop(move |drag: &DragPanel, window, cx| {
                cx.stop_propagation();
                drop_here.drop_panel(drag.clone(), Some(panel_ix), true, window, cx);
            })
            .when(multiple, |el| {
                el.child(
                    shell::trigger("project-tab-list", tr("project.tabs"))
                        .px_0()
                        .size(px(24.))
                        .child(ui::icon("icons/chevronDown.svg"))
                        .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |mut menu, _, _| {
                            for &(index, ref path) in &paths {
                                let owner = owner.clone();
                                menu = menu.item(Item::new(path.clone()).checked(selected == index).on_click(move |_, window, cx| {
                                    let _ = owner.update(cx, |this, cx| this.select_project_tab(index, window, cx));
                                }));
                            }
                            menu
                        }),
                )
            })
            .into_any_element()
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
        let mut file_side = None;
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
            let is_file = matches!(kind, WorkspacePanelKind::File | WorkspacePanelKind::RightFile);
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
            if is_file {
                file_side = Some(matches!(kind, WorkspacePanelKind::RightFile));
                if let Some(root) = &root {
                    bar = bar.child(self.file_tabs(group, ix, can_drag, &root.read(cx).project, cx));
                }
                continue;
            }
            let single = tool && (side_tools || group.panels().len() == 1);
            let owner = self.root.clone();
            let select = group.clone();
            let zoom = group.clone();
            let drop_here = group.clone();
            let title = kind.label();
            let label = if is_diff {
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
                    el.child(ui::icon(match kind {
                        WorkspacePanelKind::Project => "icons/project.svg",
                        WorkspacePanelKind::File | WorkspacePanelKind::RightFile => "icons/file.svg",
                        WorkspacePanelKind::Log => "icons/vcs.svg",
                        WorkspacePanelKind::Commit => "icons/commit.svg",
                        WorkspacePanelKind::Diff => "icons/diff.svg",
                        WorkspacePanelKind::Console => "icons/vcs.svg",
                    }))
                })
                .child(div().max_w(px(250.0)).truncate().child(label))
                .when(is_diff && shared_editor, |el| {
                    el.child(
                        ui::action("close-diff", "icons/close.svg", tr("close"), false)
                            .size(px(18.0))
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                let _ = close.update(cx, |this, cx| {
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
                    cx.new(|_| MovingTab(title.into()))
                })
            } else {
                tab
            };
            bar = bar.child(tab);
        }

        let end = group.clone();
        let mut trailing = div().flex_1().h_full().on_drop(move |drag: &DragPanel, window, cx| {
            cx.stop_propagation();
            end.drop_panel(drag.clone(), None, true, window, cx);
        });
        if file_side.is_none()
            && group.panels().iter().any(|panel| panel.panel_name(cx) == "RivetLog")
            && root.as_ref().is_some_and(|r| {
                let view = r.read(cx);
                view.log_layout == LogLayout::EditorArea && view.project.front_index(false).is_none()
            })
        {
            file_side = Some(false);
        }
        if let Some(right) = file_side {
            let owner = self.root.clone();
            trailing = trailing.on_drop(move |drag: &FileDrag, window, cx| {
                cx.stop_propagation();
                let _ = owner.update(cx, |this, cx| this.drop_project_tab(drag.0, right, None, window, cx));
            });
        }
        bar = bar.child(trailing);
        if matches!(active_kind, Some(WorkspacePanelKind::Project)) {
            let create = self.root.clone();
            let collapse = self.root.clone();
            let expand = self.root.clone();
            let locate = self.root.clone();
            let linked = root.as_ref().is_some_and(|r| r.read(cx).project.active.file.is_some());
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
