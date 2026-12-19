//! Project creation commands, separate from Git's index.
use super::*;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{AnyElement, Entity, Subscription};
use rebased_core::project::{create_entry, create_with_content, initial_bytes, EntryKind, ProjectEntry, ProjectTree};
use std::sync::Arc;
use ui::message as tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    Directory,
    Scratch,
}
impl Kind {
    pub fn title(self) -> &'static str {
        tr(match self {
            Self::File => "project.new.file",
            Self::Directory => "project.new.directory",
            Self::Scratch => "project.new.scratch",
        })
    }
}

pub(super) struct Prompt {
    field: Entity<InputState>,
    _subscription: Subscription,
    kind: Kind,
    parent: PathBuf,
    error: Option<String>,
    focus: bool,
}

pub(super) fn scratch_root(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or(Path::new(".")).join("scratches");
    std::path::absolute(&dir).unwrap_or(dir)
}

pub(super) fn append_scratches(tree: &mut ProjectTree, root: PathBuf, open: bool) {
    tree.rows.push(Arc::new(ProjectEntry {
        path: root.clone(),
        kind: EntryKind::Directory,
    }));
    if !open {
        return;
    }
    match std::fs::symlink_metadata(&root) {
        Ok(meta) if meta.is_dir() && !meta.is_symlink() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        _ => {
            tree.errors.insert(root, tr("project.unavailable").into());
            return;
        }
    }
    let scratches = ProjectTree::load(&root, &[PathBuf::new()].into_iter().collect(), Default::default());
    if let Some(message) = scratches.errors.get(Path::new("")) {
        tree.errors.insert(root.clone(), message.clone());
    }
    tree.rows
        .extend(scratches.rows.iter().filter(|e| e.kind == EntryKind::File).map(|e| {
            Arc::new(ProjectEntry {
                path: root.join(&e.path),
                kind: EntryKind::File,
            })
        }));
}

impl RootView {
    pub(super) fn new_project_entry(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if self.git.session.is_none() || self.preferences.is_some() {
            return;
        }
        let selected = self.project_selection();
        let parent = if kind == Kind::Scratch {
            scratch_root(&self.settings_path)
        } else {
            selected.filter(|p| !p.is_absolute()).unwrap_or_default()
        };
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(tr("project.name")));
        let sub = cx.subscribe_in(&field, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.create_project_entry(window, cx),
            InputEvent::Change => {
                if let Some(prompt) = &mut this.new_entry {
                    prompt.error = None;
                }
                cx.notify();
            }
            _ => {}
        });
        self.new_entry = Some(Prompt {
            field,
            _subscription: sub,
            kind,
            parent,
            error: None,
            focus: true,
        });
        cx.notify();
    }

    pub(super) fn sync_new_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = &mut self.new_entry {
            if std::mem::take(&mut prompt.focus) {
                prompt.field.update(cx, |v, cx| v.focus(window, cx));
            }
        }
    }

    pub(super) fn cancel_project_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_entry = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn create_project_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = &mut self.new_entry else { return };
        let name = prompt.field.read(cx).value().trim().to_owned();
        let kind = prompt.kind;
        let folder = kind == Kind::Directory;
        let result = if name.is_empty() {
            Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, tr("project.empty.name")))
        } else if kind == Kind::Scratch {
            let root = &prompt.parent;
            std::fs::create_dir_all(root).and_then(|_| {
                let meta = std::fs::symlink_metadata(root)?;
                if meta.is_symlink() || !meta.is_dir() {
                    return Err(std::io::Error::other(tr("project.unavailable")));
                }
                create_entry(root, Path::new(""), &name, false).map(|file| root.join(file))
            })
        } else {
            let bytes = if folder {
                Vec::new()
            } else {
                initial_bytes(&name, &self.settings.preferences)
            };
            create_with_content(&self.git.repo_path, &prompt.parent, &name, folder, &bytes)
        };
        match result {
            Err(e) => {
                prompt.error = Some(format!("{} · {e}", tr("project.create.failed")));
                cx.notify();
            }
            Ok(path) => {
                self.cancel_project_entry(window, cx);
                if kind != Kind::Scratch {
                    self.git.refresh();
                }
                self.project_created(path, folder, window, cx);
            }
        }
    }
    pub(super) fn project_entry_dialog(&self, prompt: &Prompt, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let heading = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().child(prompt.kind.title()))
            .child(
                ui::action("dismiss-create", "icons/close.svg", tr("project.cancel"), false)
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_project_entry(window, cx))),
            );
        let form = div()
            .w(px(420.))
            .max_w(gpui::relative(0.95))
            .flex()
            .flex_col()
            .gap_2()
            .bg(rgb(p.bg))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.outline))
            .shadow_xl()
            .p_3()
            .child(heading)
            .child(ui::field(
                Input::new(&prompt.field).aria_label(tr("project.name")),
                ui::metrics::FIELD,
            ))
            .child(
                div()
                    .truncate()
                    .text_color(rgb(p.muted))
                    .child(self.git.repo_path.join(&prompt.parent).display().to_string()),
            )
            .when_some(prompt.error.as_ref(), |el, msg| {
                el.child(div().text_color(rgb(p.error)).child(msg.clone()))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        ui::button("create-project-entry", tr("project.create"), true)
                            .on_click(cx.listener(|this, _, window, cx| this.create_project_entry(window, cx))),
                    )
                    .child(
                        ui::button("cancel-project-entry", tr("project.cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel_project_entry(window, cx))),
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
