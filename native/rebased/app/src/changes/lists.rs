use super::*;
use gpui::component::input::{Input, InputState};
use gpui::component::menu::PopupMenu;
use std::collections::BTreeMap;

type SavedLists = (Vec<String>, usize, BTreeMap<String, usize>);

#[derive(Clone, Default, Debug)]
pub(super) struct Lists {
    file: Option<PathBuf>,
    names: Vec<String>,
    pub(super) active: usize,
    paths: BTreeMap<String, usize>,
    load_error: Option<String>,
}

impl Lists {
    pub(super) fn len(&self) -> usize {
        self.names.len() + 2
    }

    pub(super) fn title(&self, id: usize) -> &str {
        match id {
            0 => tr("changes.title"),
            UNTRACKED => tr("changes.untracked"),
            _ => &self.names[id - 2],
        }
    }

    fn valid(&self, id: usize) -> bool {
        id != UNTRACKED && id < self.len()
    }

    pub(super) fn group(&self, entry: &StatusEntry) -> usize {
        if entry.index == '?' || entry.worktree == '?' {
            UNTRACKED
        } else {
            self.paths.get(&entry.path).copied().unwrap_or(self.active)
        }
    }

    fn check_name(&self, name: &str, current: Option<usize>) -> Result<(), String> {
        if name.trim().is_empty() || name.chars().any(char::is_control) || name.chars().count() > 100 {
            return Err(tr("list.invalid").into());
        }
        let key = name.to_lowercase();
        if (0..self.len()).any(|i| Some(i) != current && self.title(i).to_lowercase() == key) {
            return Err(tr("list.duplicate").into());
        }
        Ok(())
    }

    fn load(path: &Path) -> Result<Self, String> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err.to_string()),
        };
        let (names, active, paths): SavedLists = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let mut lists = Self::default();
        for name in names {
            lists.check_name(&name, None)?;
            lists.names.push(name);
        }
        if !lists.valid(active) || paths.values().any(|id| !lists.valid(*id)) {
            return Err(tr("list.invalid.data").into());
        }
        lists.active = active;
        lists.paths = paths;
        Ok(lists)
    }

    fn save(&self) -> Result<(), String> {
        if let Some(error) = &self.load_error {
            return Err(error.clone());
        }
        let Some(file) = &self.file else { return Ok(()) };
        let write = || -> std::io::Result<()> {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = serde_json::to_vec(&(&self.names, self.active, &self.paths))?;
            let temp = file.with_extension(format!("{}.tmp", std::process::id()));
            std::fs::write(&temp, bytes)?;
            std::fs::rename(temp, file)
        };
        write().map_err(|err| err.to_string())
    }

    fn reconcile(&mut self, status: &[StatusEntry]) -> bool {
        if self.names.is_empty() {
            return false;
        }
        let mut next = BTreeMap::new();
        for entry in status {
            if self.group(entry) == UNTRACKED {
                continue;
            }
            let id = self
                .paths
                .get(&entry.path)
                .or_else(|| {
                    entry
                        .original_path
                        .as_ref()
                        .filter(|_| entry.index == 'R')
                        .and_then(|old| self.paths.get(old))
                })
                .copied()
                .unwrap_or(self.active);
            if id != 0 || self.active != 0 {
                next.insert(entry.path.clone(), id);
            }
        }
        if self.paths == next {
            return false;
        }
        self.paths = next;
        true
    }
}

#[derive(Clone)]
enum Edit {
    New(Vec<String>),
    Rename(usize),
    Remove(usize),
    Activate(usize),
    Move(usize, Vec<String>),
}

impl GitPanel {
    pub(crate) fn load_changelists(&mut self, settings: &Path) {
        let path = settings.with_extension(format!("changelists-{:016x}.json", path_key(&self.repo_path)));
        let mut lists = Lists::load(&path).unwrap_or_else(|error| {
            self.last_write_note = Some(error.clone());
            Lists {
                load_error: Some(error),
                ..Default::default()
            }
        });
        lists.file = Some(path);
        self.changes.lists = lists;
    }

    pub(crate) fn sync_changelists(&mut self) {
        if self.changes.lists.reconcile(&self.status) {
            if let Err(error) = self.changes.lists.save() {
                self.last_write_note = Some(error);
            }
        }
    }

    fn edit_list(&mut self, edit: &Edit, name: &str) -> Result<(), String> {
        let mut next = self.changes.lists.clone();
        let name = name.trim();
        let target = match edit {
            Edit::New(_) => {
                next.check_name(name, None)?;
                next.names.push(name.to_owned());
                next.len() - 1
            }
            Edit::Rename(id) if *id >= 2 && next.valid(*id) => {
                next.check_name(name, Some(*id))?;
                next.names[*id - 2] = name.to_owned();
                *id
            }
            Edit::Activate(id) if next.valid(*id) => {
                for entry in &self.status {
                    let group = next.group(entry);
                    if group != UNTRACKED {
                        next.paths.insert(entry.path.clone(), group);
                    }
                }
                next.active = *id;
                *id
            }
            Edit::Remove(id) if *id >= 2 && next.valid(*id) => {
                next.names.remove(*id - 2);
                for group in next.paths.values_mut().chain([&mut next.active]) {
                    if *group == *id {
                        *group = 0;
                    } else if *group > *id {
                        *group -= 1;
                    }
                }
                if next.names.is_empty() {
                    next.paths.clear();
                }
                0
            }
            Edit::Move(id, _) if next.valid(*id) => *id,
            _ => return Err(tr("list.stale").into()),
        };
        let moved = match edit {
            Edit::Move(_, paths) | Edit::New(paths) => paths.as_slice(),
            _ => &[],
        };
        let mut indices = HashSet::new();
        for path in moved {
            let Some(&i) = self.status_by_path.get(path) else {
                return Err(tr("list.stale").into());
            };
            if next.group(&self.status[i]) == UNTRACKED {
                return Err(tr("list.stale").into());
            }
            indices.insert(i);
            next.paths.insert(path.clone(), target);
        }
        next.reconcile(&self.status);
        next.save()?;
        if let Edit::Remove(id) = edit {
            self.changes.groups.remove(*id);
        }
        self.changes.lists = next;
        self.changes.groups.resize_with(self.changes.lists.len(), Group::default);
        let group = &mut self.changes.groups[target];
        group.closed = false;
        if self.changes.directories {
            for path in moved {
                group
                    .expanded
                    .extend(path.match_indices('/').map(|(end, _)| path[..end].to_owned()));
            }
        }
        self.rebuild_change_tree();
        if let Some(&(row, _)) = self.changes.offsets.iter().find(|(_, id)| *id == target) {
            self.select_change(row);
            if !indices.is_empty() {
                let selected: Rows = self.changes.groups[target]
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(offset, node)| match node {
                        ChangeRow::File { index, .. } if indices.contains(index) => Some(row + 1 + offset),
                        _ => None,
                    })
                    .collect();
                if let Some(first) = selected.first() {
                    self.select_change(first);
                    self.changes.selection = selected;
                }
            }
        }
        Ok(())
    }
}

pub(crate) struct ListPrompt {
    edit: Edit,
    field: gpui::Entity<InputState>,
    focus: bool,
    error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tracked(name: &str) -> StatusEntry {
        StatusEntry {
            path: name.into(),
            index: ' ',
            worktree: 'M',
            original_path: None,
        }
    }

    #[test]
    fn m5_changelists_keep_existing_files_when_activating_and_reassign_on_removal() {
        let mut panel = GitPanel::empty();
        let mut files = vec![tracked("src/a"), tracked("src/b")];
        panel.install_status(files.clone());
        panel.edit_list(&Edit::New(vec!["src/a".into()]), " 一 ").unwrap();
        panel.edit_list(&Edit::New(vec![]), "Documentation").unwrap();
        panel.edit_list(&Edit::Activate(3), "").unwrap();
        files.push(tracked("src/c"));
        panel.install_status(files);
        let members = |p: &GitPanel, id| p.members(&Node::Group(id));
        assert_eq!(members(&panel, 0), [1]);
        assert_eq!(members(&panel, 2), [0]);
        assert_eq!(members(&panel, 3), [2]);
        panel.edit_list(&Edit::Rename(2), "Fix").unwrap();
        assert!(panel.edit_list(&Edit::Rename(2), "documentation").is_err());
        assert!(panel.edit_list(&Edit::New(vec![]), "  ").is_err());
        assert!(panel.edit_list(&Edit::New(vec![]), "Changes").is_err());
        panel.edit_list(&Edit::Remove(2), "").unwrap();
        assert_eq!(panel.changes.lists.active, 2);
        assert_eq!(panel.changes.lists.title(2), "Documentation");
        assert_eq!(members(&panel, 0), [0, 1]);
        panel.edit_list(&Edit::Move(0, vec!["src/c".into()]), "").unwrap();
        assert_eq!(members(&panel, 0), [0, 1, 2]);
        assert_eq!(panel.selected_changes(), [2]);
        panel.edit_list(&Edit::Remove(2), "").unwrap();
        assert_eq!(panel.changes.lists.active, 0);
        assert!(panel.changes.lists.paths.is_empty());
    }

    #[test]
    fn m5_changelist_directories_and_selections_stay_inside_their_group() {
        let mut panel = GitPanel::empty();
        panel.changes.directories = true;
        let mut untracked = tracked("src/new");
        untracked.index = '?';
        panel.install_status(vec![tracked("src/a"), tracked("src/b"), untracked]);
        panel.edit_list(&Edit::New(vec!["src/b".into()]), "UI").unwrap();
        panel.all_changes(true);
        panel.select_change(4);
        assert_eq!(panel.selected_changes(), [1]);
        panel.toggle_node(&panel.change_node(4).unwrap());
        assert!(panel.expanded(&panel.change_node(1).unwrap()));
        assert!(!panel.expanded(&panel.change_node(4).unwrap()));
        assert!(panel.edit_list(&Edit::Move(2, vec!["src/a".into(), "src/new".into()]), "").is_err());
        assert_eq!(panel.members(&Node::Group(0)), [0]);
        assert_eq!(panel.members(&Node::Group(UNTRACKED)), [2]);
        let mut rename = tracked("src/renamed");
        rename.index = 'R';
        rename.original_path = Some("src/b".into());
        panel.install_status(vec![rename]);
        assert_eq!(panel.members(&Node::Group(2)), [0]);
        panel.install_status(Vec::new());
        assert!(panel.changes.lists.paths.is_empty());
    }

    #[test]
    fn m5_moving_into_a_collapsed_list_only_stages_the_moved_file_on_space() {
        let dir = Fixture(create_fixture().unwrap());
        std::fs::create_dir_all(dir.0.join("src")).unwrap();
        for path in ["src/one", "src/two"] {
            std::fs::write(dir.0.join(path), "base\n").unwrap();
        }
        fixture_commit(&dir.0, "Prepare named lists").unwrap();
        for path in ["src/one", "src/two"] {
            std::fs::write(dir.0.join(path), "changed\n").unwrap();
        }
        let mut p = GitPanel::empty();
        p.repo_path = dir.0.clone();
        p.session = Some(RepositorySession::open(&dir.0).unwrap());
        p.changes.directories = true;
        p.refresh_status();
        let before = p.session.as_ref().unwrap().status().unwrap();
        p.edit_list(&Edit::New(vec!["src/one".into()]), "UI").unwrap();
        p.all_changes(false);
        p.edit_list(&Edit::Move(2, vec!["src/two".into()]), "").unwrap();
        let fresh = p.session.as_ref().unwrap().status().unwrap();
        assert_eq!(
            before.iter().map(StatusEntry::code).collect::<Vec<_>>(),
            fresh.iter().map(StatusEntry::code).collect::<Vec<_>>()
        );
        assert_eq!(p.selected_changes(), [p.status_by_path["src/two"]]);
        p.check_selection(None);
        let read = p.session.as_ref().unwrap().status().unwrap();
        assert_eq!(read.iter().find(|s| s.path == "src/one").unwrap().code(), [' ', 'M']);
        assert_eq!(read.iter().find(|s| s.path == "src/two").unwrap().code(), ['M', ' ']);
        assert_eq!(p.selected_changes(), [p.status_by_path["src/two"]]);
    }

    #[test]
    fn m5_changelists_restart_per_repository_and_preserve_invalid_data() {
        let dir = Fixture(create_fixture().unwrap());
        let config = dir.0.join(".git/settings.txt");
        let open = |repo: &str| {
            let mut panel = GitPanel::empty();
            panel.repo_path = dir.0.join(repo);
            panel.load_changelists(&config);
            panel.install_status(vec![tracked("file")]);
            panel
        };
        let mut a = open("a");
        a.edit_list(&Edit::New(vec!["file".into()]), "UI").unwrap();
        a.edit_list(&Edit::Activate(2), "").unwrap();
        let b = open("b");
        assert_eq!(b.changes.lists.len(), 2);
        let restored = open("a");
        assert_eq!(restored.changes.lists.active, 2);
        assert_eq!(restored.members(&Node::Group(2)), [0]);
        let path = restored.changes.lists.file.unwrap();
        std::fs::write(&path, b"broken").unwrap();
        let mut invalid = open("a");
        assert!(invalid.edit_list(&Edit::New(vec![]), "Test").is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"broken");
    }
}

impl RootView {
    pub(super) fn list_menu(
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        pos: usize,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let Some(root) = owner.upgrade() else { return menu };
        let git = &root.read(cx).git;
        let lists = &git.changes.lists;
        let group = match git.change_node(pos) {
            Some(Node::Group(id)) if lists.valid(id) => Some(id),
            _ => None,
        };
        let selected = git.selected_changes();
        let movable = !selected.is_empty() && selected.iter().all(|&i| lists.group(&git.status[i]) != UNTRACKED);
        let paths = if movable {
            selected.iter().map(|&i| git.status[i].path.clone()).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let destinations: Vec<_> = (0..lists.len())
            .filter(|&id| lists.valid(id) && selected.iter().any(|&i| lists.group(&git.status[i]) != id))
            .map(|id| (id, lists.title(id).to_owned()))
            .collect();
        let active = lists.active;
        let item = |key, edit: Edit| {
            let root = owner.clone();
            Item::new(tr(key)).on_click(move |_, window, cx| {
                let _ = root.update(cx, |this, cx| this.begin_list_edit(edit.clone(), window, cx));
            })
        };
        if let Some(id) = group {
            menu = menu.separator().item(item("list.new", Edit::New(Vec::new())));
            if id != active {
                menu = menu.item(item("list.activate", Edit::Activate(id)));
            }
            if id >= 2 {
                menu = menu
                    .item(item("list.edit", Edit::Rename(id)))
                    .item(item("list.remove", Edit::Remove(id)));
            }
        }
        if !movable {
            return menu;
        }
        let root = owner.clone();
        let paths = std::sync::Arc::new(paths);
        menu.separator().submenu(tr("list.move"), window, cx, move |mut sub, _, _| {
            for (id, name) in &destinations {
                let root = root.clone();
                let paths = paths.clone();
                let id = *id;
                sub = sub.item(Item::new(name.clone()).on_click(move |_, window, cx| {
                    let _ = root.update(cx, |this, cx| this.begin_list_edit(Edit::Move(id, (*paths).clone()), window, cx));
                }));
            }
            let root = root.clone();
            let paths = paths.clone();
            sub.item(Item::new(tr("list.new")).on_click(move |_, window, cx| {
                let _ = root.update(cx, |this, cx| this.begin_list_edit(Edit::New((*paths).clone()), window, cx));
            }))
        })
    }

    pub(super) fn new_changelist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_list_edit(Edit::New(Vec::new()), window, cx);
    }

    fn begin_list_edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let initial = match &edit {
            Edit::Rename(id) | Edit::Remove(id) if self.git.changes.lists.valid(*id) => self.git.changes.lists.title(*id).to_owned(),
            Edit::New(_) => String::new(),
            Edit::Move(..) | Edit::Activate(_) => {
                if let Err(error) = self.git.edit_list(&edit, "") {
                    self.git.last_write_note = Some(error);
                }
                self.close_list_prompt(window, cx);
                return;
            }
            _ => return,
        };
        self.list_prompt = Some(ListPrompt {
            field: cx.new(|cx| InputState::new(window, cx).default_value(initial)),
            edit,
            focus: true,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn sync_list_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.list_prompt {
            if std::mem::take(&mut p.focus) {
                if matches!(p.edit, Edit::Remove(_)) {
                    window.focus(&self.focus_handle, cx);
                } else {
                    p.field.update(cx, |input, cx| {
                        input.focus(window, cx);
                        input.select_all(window, cx);
                    });
                }
            }
        }
    }

    fn close_list_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_prompt = None;
        self.status_scroll.scroll_to_item(self.git.changes.cursor, ScrollStrategy::Center);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn apply_list_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.list_prompt else { return };
        match self.git.edit_list(&p.edit, &p.field.read(cx).value()) {
            Ok(()) => self.close_list_prompt(window, cx),
            Err(error) => {
                p.error = Some(error);
                p.focus = true;
                cx.notify();
            }
        }
    }

    pub(crate) fn changelist_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close_list_prompt(window, cx),
            "enter" => self.apply_list_prompt(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(crate) fn changelist_dialog(&self, prompt: &ListPrompt, cx: &mut Context<Self>) -> AnyElement {
        let p = ui::palette();
        let title = match prompt.edit {
            Edit::Remove(_) => "list.remove",
            Edit::Rename(_) => "list.edit",
            _ => "list.create",
        };
        let removing = matches!(prompt.edit, Edit::Remove(_));
        let form = div()
            .w(px(420.))
            .max_w(gpui::relative(0.95))
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgb(p.bg))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.outline))
            .shadow_xl()
            .p_4()
            .child(div().font_weight(gpui::FontWeight::BOLD).child(tr(title)))
            .when(removing, |el| {
                el.child(div().truncate().child(prompt.field.read(cx).value().to_string()))
            })
            .when(!removing, |el| {
                el.child(
                    div().flex().items_center().gap_2().child(tr("list.name")).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(ui::field(Input::new(&prompt.field).aria_label(tr("list.name")), ui::metrics::FIELD)),
                    ),
                )
            })
            .child(
                div()
                    .whitespace_normal()
                    .text_color(rgb(p.muted))
                    .child(tr(if removing { "list.remove.note" } else { "list.hint" })),
            )
            .when_some(prompt.error.as_ref(), |el, error| {
                el.child(div().whitespace_normal().text_color(rgb(p.error)).child(error.clone()))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        ui::button("apply-changelist", tr(if removing { "list.remove" } else { "list.confirm" }), true)
                            .on_click(cx.listener(|this, _, window, cx| this.apply_list_prompt(window, cx))),
                    )
                    .child(
                        ui::button("cancel-changelist", tr("cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.close_list_prompt(window, cx))),
                    ),
            );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(gpui::rgba(0x00000044))
            .flex()
            .items_center()
            .justify_center()
            .child(form)
            .into_any_element()
    }
}
