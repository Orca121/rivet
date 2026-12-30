use super::*;
use crate::workspace_skin::WorkspaceSkin;
use gpui::component::dock::{register_panel, DockAreaState, DockEvent, PanelId, PanelInfo, PanelState};
use gpui::component::dock::{DockState, PaneRef};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PaneSizes {
    pub(super) branches: f32,
    pub(super) details: Option<f32>,
    pub(super) summary: f32,
    pub(super) message: f32,
    pub(super) preview_height: f32,
    pub(super) preview_width: f32,
    pub(super) diff_split: f32,
}

impl Default for PaneSizes {
    fn default() -> Self {
        Self {
            branches: 210.,
            details: None,
            summary: 218.,
            message: 212.,
            preview_height: 240.,
            preview_width: 420.,
            diff_split: 0.5,
        }
    }
}

impl PaneSizes {
    pub(super) fn resize(&mut self, pane: ui::SplitHandle, size: f32, delta: f32) {
        use ui::SplitHandle::*;
        match pane {
            Summary => self.summary = (size + delta).clamp(size.min(76.), 590.),
            PreviewBottom => self.preview_height = (size + delta).clamp(size.min(112.), 1200.),
            PreviewRight => self.preview_width = (size + delta).clamp(size.min(220.), 1600.),
            Details => self.details = Some((size + delta).clamp(size.min(210.), 800.)),
            Branches => self.branches = (size - delta).clamp(size.min(124.), 520.),
            Message => self.message = (size + delta).clamp(54., 360.),
        }
    }

    fn from_json(value: &serde_json::Value) -> Self {
        let mut sizes = Self::default();
        let read = |key: &str, min: f32, max: f32| value[key].as_f64().map(|v| v as f32).filter(|v| (min..=max).contains(v));
        sizes.branches = read("branches", 124., 520.).unwrap_or(sizes.branches);
        sizes.details = read("details", 210., 800.);
        sizes.summary = read("summary", 76., 590.).unwrap_or(sizes.summary);
        sizes.message = read("message", 54., 360.).unwrap_or(sizes.message);
        sizes.preview_height = read("preview_height", 112., 1200.).unwrap_or(sizes.preview_height);
        sizes.preview_width = read("preview_width", 220., 1600.).unwrap_or(sizes.preview_width);
        sizes.diff_split = read("diff_split", 0.05, 0.95).unwrap_or(sizes.diff_split);
        sizes
    }
}

fn encode_layout(state: &DockAreaState, sizes: PaneSizes) -> serde_json::Result<Vec<u8>> {
    let mut data = serde_json::to_value(state)?;
    data["pane_sizes"] = serde_json::json!({
        "branches": sizes.branches,
        "details": sizes.details,
        "summary": sizes.summary,
        "message": sizes.message,
        "preview_height": sizes.preview_height,
        "preview_width": sizes.preview_width,
        "diff_split": sizes.diff_split,
    });
    serde_json::to_vec(&data)
}

fn decode_layout(bytes: &[u8]) -> Option<(DockAreaState, PaneSizes)> {
    let mut data: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let sizes = PaneSizes::from_json(&data.as_object_mut()?.remove("pane_sizes").unwrap_or_default());
    let state = restore_layout(serde_json::from_value(data).ok()?)?;
    Some((state, sizes))
}

pub(super) struct Workspace {
    mode: LogLayout,
    _skin: Rc<WorkspaceSkin>,
    _changes: gpui::Subscription,
    project: PanelId,
    file: gpui::Entity<WorkspacePanel>,
    right_file: gpui::Entity<WorkspacePanel>,
    commit: PanelId,
    log: PanelId,
    diff: PanelId,
    console: PanelId,
    path: PathBuf,
    pending: Option<(DockAreaState, PaneSizes)>,
    save: Option<gpui::Task<()>>,
}

impl Workspace {
    pub(super) fn id(&self, kind: WorkspacePanelKind) -> PanelId {
        match kind {
            WorkspacePanelKind::Project => self.project,
            WorkspacePanelKind::File => PanelId::from(self.file.entity_id()),
            WorkspacePanelKind::RightFile => PanelId::from(self.right_file.entity_id()),
            WorkspacePanelKind::Commit => self.commit,
            WorkspacePanelKind::Log => self.log,
            WorkspacePanelKind::Diff => self.diff,
            WorkspacePanelKind::Console => self.console,
        }
    }
    fn flush(&mut self) {
        if let Some((state, sizes)) = self.pending.take() {
            let result = encode_layout(&state, sizes)
                .map_err(std::io::Error::other)
                .and_then(|bytes| std::fs::write(&self.path, bytes));
            if let Err(error) = result {
                eprintln!("Cannot save {}: {error}", self.path.display());
            }
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.flush();
    }
}

fn layout_path(settings: &Path, mode: LogLayout) -> PathBuf {
    settings.with_extension(match mode {
        LogLayout::EditorArea => "editor.dock.json",
        LogLayout::ToolWindow => "tool.dock.json",
    })
}

impl Surface {
    pub(super) fn workspace(self) -> bool {
        matches!(
            self,
            Self::Status | Self::CommitLog | Self::CommitDiff | Self::Project | Self::ProjectFile
        )
    }
}

fn layout_panels(state: &DockAreaState) -> Option<Vec<&str>> {
    fn visit<'a>(node: &'a PanelState, names: &mut Vec<&'a str>) -> bool {
        match &node.info {
            PanelInfo::Panel(_) => {
                names.push(&node.panel_name);
                node.children.is_empty()
            }
            PanelInfo::Tabs { active_index } => {
                *active_index < node.children.len()
                    && node
                        .children
                        .iter()
                        .all(|child| matches!(child.info, PanelInfo::Panel(_)) && visit(child, names))
            }
            PanelInfo::Stack { axis, .. } => {
                *axis <= 1 && !node.children.is_empty() && node.children.iter().all(|child| visit(child, names))
            }
        }
    }
    let mut names = Vec::new();
    if state.version != Some(1) || !visit(&state.center, &mut names) {
        return None;
    }
    for dock in [&state.bottom_dock, &state.left_dock, &state.right_dock].into_iter().flatten() {
        if !visit(dock.panel(), &mut names) {
            return None;
        }
    }
    names.sort_unstable();
    Some(names)
}

fn valid_layout(state: &DockAreaState) -> bool {
    matches!(
        layout_panels(state).as_deref(),
        Some(
            ["RivetCommit", "RivetConsole", "RivetDiff", "RivetLog", "RivetProject"]
                | ["RivetCommit", "RivetConsole", "RivetDiff", "RivetFile", "RivetLog", "RivetProject"]
                | [
                    "RivetCommit",
                    "RivetConsole",
                    "RivetDiff",
                    "RivetLog",
                    "RivetProject",
                    "RivetRightFile"
                ]
                | [
                    "RivetCommit",
                    "RivetConsole",
                    "RivetDiff",
                    "RivetFile",
                    "RivetLog",
                    "RivetProject",
                    "RivetRightFile"
                ]
        )
    )
}

fn restore_layout(mut state: DockAreaState) -> Option<DockAreaState> {
    if valid_layout(&state) {
        return Some(state);
    }
    if layout_panels(&state)? != ["RivetCommit", "RivetConsole", "RivetDiff", "RivetLog"] {
        return None;
    }
    let (mut panel, size, open) = if let Some(left) = state.left_dock.take() {
        (left.panel().clone(), left.size(), left.open())
    } else {
        let mut panel = PanelState::new("TabPanel");
        panel.info = PanelInfo::tabs(0);
        (panel, px(365.), false)
    };
    let mut group = &mut panel;
    while matches!(group.info, PanelInfo::Stack { .. }) {
        group = group.children.first_mut()?;
    }
    if !matches!(group.info, PanelInfo::Tabs { .. }) {
        return None;
    }
    group.children.push(PanelState::new("RivetProject"));
    state.left_dock = Some(DockState::new(panel, DockPlacement::Left, size, open));
    valid_layout(&state).then_some(state)
}

impl RootView {
    pub(super) fn panel_location(&self, panel: PanelId, cx: &App) -> Option<DockPlacement> {
        let dock = self.workspace_dock.as_ref()?.read(cx);
        [
            DockPlacement::Center,
            DockPlacement::Left,
            DockPlacement::Bottom,
            DockPlacement::Right,
        ]
        .into_iter()
        .find(|&placement| dock.layout(placement).is_some_and(|tree| tree.find_panel_node(panel).is_some()))
    }

    pub(super) fn panel_visible(&self, kind: WorkspacePanelKind, cx: &App) -> bool {
        if !self.surface.workspace() {
            return false;
        }
        let (Some(workspace), Some(dock)) = (&self.workspace, &self.workspace_dock) else {
            return false;
        };
        let id = workspace.id(kind);
        let Some(placement) = self.panel_location(id, cx) else {
            return false;
        };
        let area = dock.read(cx);
        if placement != DockPlacement::Center && !area.is_dock_open(placement) {
            return false;
        }
        let Some(tree) = area.layout(placement) else { return false };
        let Some(node) = tree.find_panel_node(id) else { return false };
        if area.zoomed_group().is_some_and(|other| other != node) {
            return false;
        }
        matches!(tree.find_node(node).map(|n| n.kind()),Some(PaneRef::Tabs{panels,active_ix}) if panels.get(active_ix)==Some(&id))
    }

    pub(super) fn workspace_selected(&mut self, kind: WorkspacePanelKind, window: &mut Window, cx: &mut Context<Self>) {
        match kind {
            WorkspacePanelKind::Project => self.set_surface(Surface::Project, cx),
            WorkspacePanelKind::File | WorkspacePanelKind::RightFile => self.set_surface(Surface::ProjectFile, cx),
            WorkspacePanelKind::Commit => self.set_surface(Surface::Status, cx),
            WorkspacePanelKind::Log => self.set_surface(Surface::CommitLog, cx),
            WorkspacePanelKind::Diff => self.set_surface(Surface::CommitDiff, cx),
            WorkspacePanelKind::Console => {
                self.show_console_tab(self.console_tab, window, cx);
                return;
            }
        }
        if matches!(kind, WorkspacePanelKind::File | WorkspacePanelKind::RightFile) && self.focus_project_editor(window, cx) {
            return;
        }
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn hide_panel(&mut self, id: PanelId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(placement) = self.panel_location(id, cx) else { return };
        if placement == DockPlacement::Center {
            return;
        }
        if let Some(dock) = &self.workspace_dock {
            dock.update(cx, |area, cx| {
                if area.is_dock_open(placement) {
                    area.toggle_dock(placement, window, cx);
                }
            });
        }
        self.workspace_target = None;
        let log = self.panel_visible(WorkspacePanelKind::Log, cx);
        self.log_focused = log;
        self.surface = if self.panel_visible(self.project.file_panel(), cx) {
            Surface::ProjectFile
        } else if log {
            Surface::CommitLog
        } else if self.panel_visible(WorkspacePanelKind::Commit, cx) {
            Surface::Status
        } else {
            Surface::CommitDiff
        };
        self.input = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn hide_visible(&mut self, kind: WorkspacePanelKind, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.panel_visible(kind, cx) {
            return false;
        }
        let Some(id) = self.workspace.as_ref().map(|w| w.id(kind)) else {
            return false;
        };
        if self.panel_location(id, cx) == Some(DockPlacement::Center) {
            return false;
        }
        self.hide_panel(id, window, cx);
        true
    }

    pub(super) fn toggle_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hide_visible(WorkspacePanelKind::Project, window, cx) {
            self.workspace_selected(WorkspacePanelKind::Project, window, cx);
        }
    }

    pub(super) fn toggle_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hide_visible(WorkspacePanelKind::Commit, window, cx) {
            self.workspace_selected(WorkspacePanelKind::Commit, window, cx);
        }
    }

    pub(super) fn toggle_console(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.console_tab == tab && self.hide_visible(WorkspacePanelKind::Console, window, cx) {
            return;
        }
        if !self.surface.workspace() {
            self.set_surface(Surface::Status, cx);
        }
        self.show_console_tab(tab, window, cx);
    }

    pub(super) fn toggle_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.log_layout == LogLayout::EditorArea {
            self.toggle_console(1, window, cx);
        } else if !self.hide_visible(WorkspacePanelKind::Log, window, cx) {
            self.workspace_selected(WorkspacePanelKind::Log, window, cx);
        }
    }

    pub(super) fn sync_workspace_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.surface.workspace() {
            return;
        }
        if self.workspace.as_ref().is_none_or(|w| w.mode != self.log_layout) {
            self.create_workspace(window, cx);
        }
        let (Some(workspace), Some(dock)) = (&self.workspace, &self.workspace_dock) else {
            return;
        };
        let file_id = workspace.id(WorkspacePanelKind::File);
        let open = self.project.front_index(false).is_some();
        if open != dock.read(cx).panel(file_id).is_some() {
            dock.update(cx, |area, cx| {
                if open {
                    area.add_panel_view(panel_handle(workspace.file.clone()), DockPlacement::Center, None, window, cx);
                } else {
                    area.remove_panel(workspace.file.clone(), window, cx);
                }
            });
        }
        let right_id = workspace.id(WorkspacePanelKind::RightFile);
        let split = self.project.front_index(true).is_some();
        if split != dock.read(cx).panel(right_id).is_some() {
            dock.update(cx, |area, cx| {
                if !split {
                    area.remove_panel(workspace.right_file.clone(), window, cx);
                    return;
                }
                let anchor = area.layout(DockPlacement::Center).and_then(|tree| {
                    [file_id, workspace.log, workspace.diff].into_iter().find_map(|id| {
                        let node = tree.find_panel_node(id)?;
                        let PaneRef::Tabs { panels, active_ix } = tree.find_node(node)?.kind() else {
                            return None;
                        };
                        Some((node, *panels.get(active_ix)?))
                    })
                });
                area.add_panel_view(panel_handle(workspace.right_file.clone()), DockPlacement::Center, None, window, cx);
                if let Some((node, previous)) = anchor {
                    area.move_panel(
                        right_id,
                        gpui::component::dock::InsertTarget::Split {
                            node,
                            placement: gpui::component::Placement::Right,
                            size: None,
                        },
                        window,
                        cx,
                    );
                    area.select_panel(previous, window, cx);
                }
            });
        }
        let Some(target) = self.workspace_target.take() else { return };
        let panel = workspace.id(target);
        dock.update(cx, |area, cx| {
            if let Some(zoom) = area.zoomed_group() {
                if ![
                    DockPlacement::Center,
                    DockPlacement::Bottom,
                    DockPlacement::Left,
                    DockPlacement::Right,
                ]
                .into_iter()
                .any(|side| area.layout(side).is_some_and(|tree| tree.find_panel_node(panel) == Some(zoom)))
                {
                    area.set_zoomed_out(window, cx);
                }
            }
            for placement in [DockPlacement::Bottom, DockPlacement::Left, DockPlacement::Right] {
                if area.layout(placement).is_some_and(|tree| tree.find_panel_node(panel).is_some()) && !area.is_dock_open(placement) {
                    area.toggle_dock(placement, window, cx);
                }
            }
            area.select_panel(panel, window, cx);
        });
        if matches!(target, WorkspacePanelKind::File | WorkspacePanelKind::RightFile) {
            self.restore_project_focus(window, cx);
        }
    }

    pub(super) fn queue_layout_save(&mut self, dock_changed: bool, cx: &mut Context<Self>) {
        let (Some(workspace), Some(dock)) = (&mut self.workspace, &self.workspace_dock) else {
            return;
        };
        if dock_changed || workspace.pending.is_none() {
            let state = dock.read(cx).dump(cx);
            if !valid_layout(&state) {
                return;
            }
            workspace.pending = Some((state, self.pane_sizes));
        } else if let Some((_, sizes)) = &mut workspace.pending {
            *sizes = self.pane_sizes;
        }
        workspace.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
            let _ = this.update(cx, |this, _| {
                if let Some(workspace) = &mut this.workspace {
                    workspace.flush();
                }
            });
        }));
    }

    fn create_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace = None;
        self.drag_split = None;
        self.pane_sizes = PaneSizes::default();
        let mode = self.log_layout;
        let path = layout_path(&self.settings_path, mode);
        let saved = std::fs::read(&path).ok().and_then(|data| decode_layout(&data));
        let root = cx.weak_entity();
        let mut skin = None;
        let dock = cx.new(|cx| {
            let renderer = WorkspaceSkin::new(root, cx);
            skin = Some(renderer.clone());
            DockArea::new("rivet-workspace", Some(1), window, cx).with_renderer(renderer)
        });
        let skin = skin.expect("dock skin");
        let weak = cx.entity().downgrade();
        let file = cx.new(|cx| WorkspacePanel::new(weak.clone(), WorkspacePanelKind::File, cx));
        let right_file = cx.new(|cx| WorkspacePanel::new(weak.clone(), WorkspacePanelKind::RightFile, cx));
        let restored_right = panel_handle(right_file.clone());
        register_panel(cx, "RivetRightFile", move |_, _, _| restored_right.clone());
        let restored_file = panel_handle(file.clone());
        register_panel(cx, "RivetFile", move |_, _, _| restored_file.clone());
        let mut make = |kind| {
            let view = cx.new(|cx| WorkspacePanel::new(weak.clone(), kind, cx));
            let name = view.read(cx).panel_name();
            let handle = panel_handle(view);
            let restored = handle.clone();
            register_panel(cx, name, move |_, _, _| restored.clone());
            handle
        };
        let project = make(WorkspacePanelKind::Project);
        let commit = make(WorkspacePanelKind::Commit);
        let log = make(WorkspacePanelKind::Log);
        let diff = make(WorkspacePanelKind::Diff);
        let console = make(WorkspacePanelKind::Console);
        let project_id = project.panel_id(cx);
        let ids = (commit.panel_id(cx), log.panel_id(cx), diff.panel_id(cx), console.panel_id(cx));
        dock.update(cx, |area, cx| {
            if let Some((state, sizes)) = saved {
                if area.load(state, window, cx).is_ok() {
                    self.pane_sizes = sizes;
                    return;
                }
            }
            let mut editor = DockLayout::tabs();
            let mut bottom = DockLayout::tabs();
            match mode {
                LogLayout::EditorArea => editor = editor.panel_view(log, cx),
                LogLayout::ToolWindow => bottom = bottom.panel_view(log, cx),
            }
            area.set_center(editor.panel_view(diff, cx), window, cx);
            area.set_dock(
                DockPlacement::Left,
                DockLayout::tabs().panel_view(commit, cx).panel_view(project, cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Left, px(365.0), window, cx);
            area.set_dock(DockPlacement::Bottom, bottom.panel_view(console, cx), window, cx);
            area.set_dock_size(DockPlacement::Bottom, px(310.0), window, cx);
            for (placement, open) in [
                (DockPlacement::Left, matches!(self.surface, Surface::Status | Surface::Project)),
                (DockPlacement::Bottom, mode == LogLayout::ToolWindow),
            ] {
                if open != area.is_dock_open(placement) {
                    area.toggle_dock(placement, window, cx);
                }
            }
        });
        let changes = cx.subscribe(&dock, move |this, dock, event, cx| {
            if !matches!(event, DockEvent::LayoutChanged) || this.workspace_dock.as_ref() != Some(&dock) {
                return;
            }
            cx.notify();
            this.queue_layout_save(true, cx);
        });
        self.workspace_dock = Some(dock);
        self.workspace = Some(Workspace {
            mode,
            _skin: skin,
            _changes: changes,
            project: project_id,
            file,
            right_file,
            commit: ids.0,
            log: ids.1,
            diff: ids.2,
            console: ids.3,
            path,
            pending: None,
            save: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(names: &[&str]) -> PanelState {
        let mut panel = PanelState::new("tabs");
        panel.info = PanelInfo::tabs(0);
        panel.children = names.iter().map(|name| PanelState::new(*name)).collect();
        panel
    }

    #[test]
    fn m1_layout_restores_dragged_panes_and_keeps_both_preview_axes() {
        use ui::SplitHandle::*;
        let state = DockAreaState {
            version: Some(1),
            center: tabs(&["RivetCommit", "RivetDiff", "RivetLog", "RivetConsole", "RivetProject"]),
            ..Default::default()
        };
        let mut sizes = PaneSizes::default();
        for (pane, size, delta) in [
            (Message, 212., 56.),
            (Details, 394., 58.),
            (Branches, 210., -42.),
            (Summary, 218., 64.),
            (PreviewBottom, 240., -22.5),
            (PreviewRight, 420., -16.),
        ] {
            sizes.resize(pane, size, delta);
        }
        assert_eq!(
            sizes,
            PaneSizes {
                branches: 252.,
                details: Some(452.),
                summary: 282.,
                message: 268.,
                preview_height: 217.5,
                preview_width: 404.,
                diff_split: 0.5,
            }
        );
        sizes.diff_split = 0.37;
        let bytes = encode_layout(&state, sizes).unwrap();
        assert_eq!(serde_json::from_slice::<DockAreaState>(&bytes).unwrap(), state);
        assert_eq!(decode_layout(&bytes), Some((state, sizes)));
    }

    #[test]
    fn m1_layout_accepts_legacy_and_partial_pane_sizes_but_rejects_invalid_docks() {
        let state = DockAreaState {
            version: Some(1),
            center: tabs(&["RivetCommit", "RivetDiff", "RivetLog", "RivetConsole", "RivetProject"]),
            ..Default::default()
        };
        let mut data = serde_json::to_value(&state).unwrap();
        let decode = |data: &serde_json::Value| decode_layout(&serde_json::to_vec(data).unwrap());
        assert_eq!(decode(&data), Some((state.clone(), PaneSizes::default())));
        data["pane_sizes"] = serde_json::json!({
            "summary": 168, "message": -1, "details": 1, "preview_width": 45000, "branches": "bad", "diff_split": 0.99
        });
        assert_eq!(
            decode(&data),
            Some((
                state,
                PaneSizes {
                    summary: 168.,
                    ..Default::default()
                }
            ))
        );
        data["version"] = 400.into();
        assert!(decode(&data).is_none());
        assert!(decode_layout(b"[]").is_none());
    }

    #[test]
    fn m1_restore_tool_log_with_console_active_and_bottom_hidden() {
        let mut bottom = tabs(&["RivetLog", "RivetConsole"]);
        bottom.info = PanelInfo::tabs(1);
        let state = DockAreaState {
            version: Some(1),
            center: tabs(&["RivetCommit", "RivetDiff"]),
            bottom_dock: Some(DockState::new(bottom, DockPlacement::Bottom, px(319.0), false)),
            ..Default::default()
        };
        let restored = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(state, restored);
        let upgraded = restore_layout(restored).unwrap();
        assert!(valid_layout(&upgraded));
        assert_eq!(state.bottom_dock, upgraded.bottom_dock);
        assert!(!upgraded.left_dock.unwrap().open());
        let path = Path::new("settings.txt");
        assert_ne!(layout_path(path, LogLayout::EditorArea), layout_path(path, LogLayout::ToolWindow));
    }

    #[test]
    fn m5_upgrade_keeps_left_width_visibility_and_active_tab() {
        let state = DockAreaState {
            version: Some(1),
            center: tabs(&["RivetLog", "RivetDiff", "RivetConsole"]),
            left_dock: Some(DockState::new(tabs(&["RivetCommit"]), DockPlacement::Left, px(489.), true)),
            ..Default::default()
        };
        let restored = restore_layout(state).unwrap();
        let left = restored.left_dock.as_ref().unwrap();
        assert_eq!(left.size(), px(489.));
        assert!(left.open());
        assert_eq!(left.panel().info, PanelInfo::tabs(0));
        assert_eq!(left.panel().children[1].panel_name, "RivetProject");
        assert_eq!(restore_layout(restored.clone()), Some(restored));
    }

    #[test]
    fn m5_split_layout_accepts_one_right_editor_with_or_without_left_files() {
        let mut state = DockAreaState {
            version: Some(1),
            center: tabs(&[
                "RivetCommit",
                "RivetDiff",
                "RivetLog",
                "RivetConsole",
                "RivetProject",
                "RivetRightFile",
            ]),
            ..Default::default()
        };
        assert!(valid_layout(&state));
        state.center.children.push(PanelState::new("RivetFile"));
        let saved = serde_json::to_vec(&state).unwrap();
        assert_eq!(restore_layout(serde_json::from_slice(&saved).unwrap()), Some(state.clone()));
        state.center.children.push(PanelState::new("RivetRightFile"));
        assert!(!valid_layout(&state));
    }

    #[test]
    fn m1_reject_stale_duplicate_and_invalid_dock_tabs() {
        let mut state = DockAreaState {
            version: Some(1),
            center: tabs(&["RivetCommit", "RivetDiff", "RivetLog", "RivetConsole", "RivetProject"]),
            ..Default::default()
        };
        assert!(valid_layout(&state));
        state.version = Some(0);
        assert!(!valid_layout(&state));
        state.version = Some(1);
        state.center.info = PanelInfo::tabs(5);
        assert!(!valid_layout(&state));
        state.center.info = PanelInfo::tabs(0);
        state.center.children[0] = PanelState::new("RivetLog");
        assert!(!valid_layout(&state));
    }
}
