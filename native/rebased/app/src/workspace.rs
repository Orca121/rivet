use super::*;
use gpui::component::dock::{register_panel, DockAreaState, DockEvent, PanelId, PanelInfo, PanelState};

pub(super) struct Workspace {
    mode: LogLayout,
    _skin: Rc<DockSkin>,
    _changes: gpui::Subscription,
    commit: PanelId,
    log: PanelId,
    diff: PanelId,
    console: PanelId,
    pending: Option<(PathBuf, Vec<u8>)>,
    save: Option<gpui::Task<()>>,
}

impl Workspace {
    fn flush(&mut self) {
        if let Some((path, bytes)) = self.pending.take() {
            if let Err(error) = std::fs::write(&path, bytes) {
                eprintln!("Cannot save {}: {error}", path.display());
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

fn valid_layout(state: &DockAreaState) -> bool {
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
        return false;
    }
    for dock in [&state.bottom_dock, &state.left_dock, &state.right_dock].into_iter().flatten() {
        if !visit(dock.panel(), &mut names) {
            return false;
        }
    }
    names.sort_unstable();
    names == ["RivetCommit", "RivetConsole", "RivetDiff", "RivetLog"]
}

impl RootView {
    pub(super) fn sync_workspace_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.surface, Surface::Status | Surface::CommitLog | Surface::CommitDiff) {
            return;
        }
        if self.workspace.as_ref().is_none_or(|w| w.mode != self.log_layout) {
            self.create_workspace(window, cx);
        }
        let (Some(workspace), Some(dock)) = (&self.workspace, &self.workspace_dock) else {
            return;
        };
        let panel = match self.workspace_target.take() {
            Some(WorkspacePanelKind::Log) => workspace.log,
            Some(WorkspacePanelKind::Diff) => workspace.diff,
            Some(WorkspacePanelKind::Commit) => workspace.commit,
            Some(WorkspacePanelKind::Console) => workspace.console,
            _ => return,
        };
        dock.update(cx, |area, cx| {
            for placement in [DockPlacement::Bottom, DockPlacement::Left, DockPlacement::Right] {
                if area.layout(placement).is_some_and(|tree| tree.find_panel_node(panel).is_some()) && !area.is_dock_open(placement) {
                    area.toggle_dock(placement, window, cx);
                }
            }
            area.select_panel(panel, window, cx);
        });
    }

    pub(super) fn hide_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(workspace), Some(dock)) = (&self.workspace, &self.workspace_dock) {
            dock.update(cx, |area, cx| {
                for placement in [DockPlacement::Bottom, DockPlacement::Left, DockPlacement::Right] {
                    if area
                        .layout(placement)
                        .is_some_and(|tree| tree.find_panel_node(workspace.log).is_some())
                        && area.is_dock_open(placement)
                    {
                        area.toggle_dock(placement, window, cx);
                    }
                }
            });
        }
        self.set_surface(Surface::CommitDiff, cx);
    }

    fn create_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace = None;
        let mode = self.log_layout;
        let path = layout_path(&self.settings_path, mode);
        let saved = std::fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice::<DockAreaState>(&data).ok())
            .filter(valid_layout);
        let (dock, skin) = DockSkin::dock_area("rivet-workspace", Some(1), window, cx);
        let weak = cx.entity().downgrade();
        let mut make = |kind| {
            let view = cx.new(|cx| WorkspacePanel::new(weak.clone(), kind, cx));
            let name = view.read(cx).panel_name();
            let handle = panel_handle(view);
            let restored = handle.clone();
            register_panel(cx, name, move |_, _, _| restored.clone());
            handle
        };
        let commit = make(WorkspacePanelKind::Commit);
        let log = make(WorkspacePanelKind::Log);
        let diff = make(WorkspacePanelKind::Diff);
        let console = make(WorkspacePanelKind::Console);
        let ids = (commit.panel_id(cx), log.panel_id(cx), diff.panel_id(cx), console.panel_id(cx));
        dock.update(cx, |area, cx| {
            if saved.is_some_and(|state| area.load(state, window, cx).is_ok()) {
                return;
            }
            let mut editor = DockLayout::tabs();
            let mut bottom = DockLayout::tabs();
            match mode {
                LogLayout::EditorArea => editor = editor.panel_view(log, cx),
                LogLayout::ToolWindow => bottom = bottom.panel_view(log, cx),
            }
            area.set_center(
                DockLayout::h_split()
                    .child(DockLayout::tabs().panel_view(commit, cx), Some(px(280.0)))
                    .child(editor.panel_view(diff, cx), None),
                window,
                cx,
            );
            area.set_dock(DockPlacement::Bottom, bottom.panel_view(console, cx), window, cx);
            let height = if mode == LogLayout::ToolWindow { 310.0 } else { 150.0 };
            area.set_dock_size(DockPlacement::Bottom, px(height), window, cx);
        });
        let changes = cx.subscribe(&dock, move |this, dock, event, cx| {
            if !matches!(event, DockEvent::LayoutChanged) || this.workspace_dock.as_ref() != Some(&dock) {
                return;
            }
            let Some(workspace) = &mut this.workspace else { return };
            let state = dock.read(cx).dump(cx);
            if valid_layout(&state) {
                if let Ok(bytes) = serde_json::to_vec(&state) {
                    workspace.pending = Some((path.clone(), bytes));
                    workspace.save = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
                        let _ = this.update(cx, |this, _| {
                            if let Some(workspace) = &mut this.workspace {
                                workspace.flush();
                            }
                        });
                    }));
                }
            }
        });
        self.workspace_dock = Some(dock);
        self.workspace = Some(Workspace {
            mode,
            _skin: skin,
            _changes: changes,
            commit: ids.0,
            log: ids.1,
            diff: ids.2,
            console: ids.3,
            pending: None,
            save: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::component::dock::DockState;

    fn tabs(names: &[&str]) -> PanelState {
        let mut panel = PanelState::new("tabs");
        panel.info = PanelInfo::tabs(0);
        panel.children = names.iter().map(|name| PanelState::new(*name)).collect();
        panel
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
        assert!(valid_layout(&restored));
        assert_eq!(state, restored);
        let path = Path::new("settings.txt");
        assert_ne!(layout_path(path, LogLayout::EditorArea), layout_path(path, LogLayout::ToolWindow));
    }

    #[test]
    fn m1_reject_stale_duplicate_and_invalid_dock_tabs() {
        let mut state = DockAreaState {
            version: Some(1),
            center: tabs(&["RivetCommit", "RivetDiff", "RivetLog", "RivetConsole"]),
            ..Default::default()
        };
        assert!(valid_layout(&state));
        state.version = Some(0);
        assert!(!valid_layout(&state));
        state.version = Some(1);
        state.center.info = PanelInfo::tabs(4);
        assert!(!valid_layout(&state));
        state.center.info = PanelInfo::tabs(0);
        state.center.children[0] = PanelState::new("RivetLog");
        assert!(!valid_layout(&state));
    }
}
