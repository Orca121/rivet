//! The editable Project tab and its unsaved changes dialog.
mod assists;
mod expansion;
use super::*;
pub(crate) use assists::Intentions;
use gpui::component::input::{Editor, EditorState, GutterStyle, InputEvent, Position, RopeExt, TabSize};
use gpui::{AnyElement, Entity, Subscription};
use rebased_core::language::Language;
use rebased_core::project::{BuildScripts, Document, SaveError};
use ui::message as tr;

pub(super) enum Leave {
    Close(project::CloseTabs),
    Exit,
    Repository(PathBuf),
    Reload,
}

pub(super) struct FileEditor {
    field: Entity<EditorState>,
    document: Document,
    pub(super) dirty: bool,
    saving: bool,
    error: Option<String>,
    options: Options,
    pub(super) position: Jump,
    _cursor: Subscription,
    _subscription: Subscription,
}

#[derive(Clone, PartialEq)]
struct Options {
    numbers: bool,
    whitespace: bool,
    tab: usize,
    syntax: bool,
    language: colors::Syntax,
    wrap: bool,
    guides: bool,
    hard_tabs: bool,
    auto_close_pairs: bool,
    smart_indent: bool,
}

impl Options {
    fn tabs(&self) -> TabSize {
        TabSize {
            tab_size: self.tab,
            hard_tabs: self.hard_tabs,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Jump {
    pub(super) line: u32,
    column: u32,
    viewport: Option<gpui::Point<gpui::Pixels>>,
}

impl Jump {
    pub(super) fn line(line: u32) -> Self {
        Self {
            line,
            column: 0,
            viewport: None,
        }
    }

    fn capture(state: &EditorState) -> Self {
        let pos = state.cursor_position();
        Self {
            line: pos.line,
            column: pos.character,
            viewport: Some(state.scroll_offset()),
        }
    }

    fn apply(self, state: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
        if self == Self::capture(state) {
            state.focus(window, cx);
            return;
        }
        state.set_cursor_position(Position::new(self.line, self.column), window, cx);
        if let Some(offset) = self.viewport {
            state.set_scroll_offset(offset, cx);
            return;
        }
        let (Some(bounds), Some(height)) = (state.text_bounds(), state.line_height()) else {
            return;
        };
        let row = state.display_map().offset_to_display_row(state.cursor(), false);
        let pitch = f64::from(f32::from(height));
        let viewport = f64::from(f32::from(bounds.size.height));
        let top = (row as f64 + 0.5) * pitch - viewport / 2.;
        state.set_scroll_y_f64(-top.max(0.), cx);
    }
}

impl FileEditor {
    pub(super) fn coordinates(&self, cx: &App) -> (usize, usize) {
        let state = self.field.read(cx);
        let pos = state.cursor_position();
        let line = pos.line as usize;
        let text = state.text().slice_line(line);
        (line, goto::column(text.chars().take(pos.character as usize), self.options.tab))
    }

    pub(super) fn go_to(&mut self, address: goto::Address, window: &mut Window, cx: &mut Context<RootView>) {
        let tabs = self.options.tab;
        self.position = self.field.update(cx, |state, cx| {
            let at = state.cursor_position().line as usize;
            let (line, column) = address.resolve(at, state.text().lines_len());
            let text = state.text().slice_line(line);
            let character = goto::character(text.chars().take_while(|&ch| ch != '\r'), column, tabs);
            Jump {
                line: line as u32,
                column: character as u32,
                viewport: None,
            }
            .apply(state, window, cx);
            Jump::capture(state)
        });
    }

    pub(super) fn has_pending_edits(&self) -> bool {
        self.dirty || self.saving
    }

    pub(super) fn needs_guard(&self, cx: &App) -> bool {
        self.saving || self.modified(cx)
    }

    fn modified(&self, cx: &App) -> bool {
        let value = self.field.read(cx);
        value.text().len() != self.document.text().len() || value.value().as_ref() != self.document.text()
    }
}

fn save_error(error: SaveError) -> String {
    match error {
        SaveError::Changed => tr("project.changed").into(),
        SaveError::InvalidText => tr("project.save.invalid").into(),
        SaveError::TooLarge => tr("project.save.limit").into(),
        SaveError::Io(e) => format!("{} · {e}", tr("project.save.failed")),
    }
}

impl RootView {
    pub(super) fn file_language(&self, path: Option<&Path>) -> colors::Syntax {
        let options = self.style.as_ref().map_or(&self.settings.preferences, |style| &style.options);
        colors::Syntax::resolve(path, &self.git.settings_root, options, &self.textmate)
    }

    pub(super) fn sync_project_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.leave.is_some() {
            if !self.focus_handle.is_focused(window) {
                window.focus(&self.focus_handle, cx);
            }
            return;
        }
        let prefs = &self.style.as_ref().expect("installed appearance").options;
        let options = Options {
            numbers: prefs.line_numbers,
            whitespace: prefs.whitespace,
            tab: prefs.tab_size as usize,
            syntax: prefs.highlight_syntax,
            language: colors::Syntax::native(Language::Plain),
            wrap: prefs.soft_wrap,
            guides: prefs.indent_guides,
            hard_tabs: prefs.hard_tabs,
            auto_close_pairs: prefs.auto_close_pairs,
            smart_indent: prefs.smart_indent,
        };
        let mut focus = false;
        let root = &self.git.settings_root;
        for (index, tab) in self.project.all_tabs_mut().enumerate() {
            let language = colors::Syntax::resolve(tab.file.as_deref(), root, prefs, &self.textmate);
            let options = Options {
                language,
                ..options.clone()
            };
            let created = Self::sync_file_editor(tab, options, window, cx);
            if index == 0 && created {
                focus = true;
            }
        }
        if focus && self.surface == Surface::ProjectFile && self.preferences.is_none() && self.new_entry.is_none() && !self.finder.visible()
        {
            self.focus_project_editor(window, cx);
        }
    }

    fn sync_file_editor(tab: &mut project::FileTab, options: Options, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(editor) = &mut tab.editor {
            if let Some(jump) = tab.jump.take() {
                editor.position = editor.field.update(cx, |state, cx| {
                    jump.apply(state, window, cx);
                    Jump::capture(state)
                });
            }
            if editor.options != options {
                editor.field.update(cx, |state, cx| {
                    state.set_line_number(options.numbers, window, cx);
                    state.set_indent_guides(options.guides, window, cx);
                    state.set_soft_wrap(options.wrap, window, cx);
                    state.set_show_whitespaces(options.whitespace, window, cx);
                    state.set_tab_size(options.tabs(), cx);
                    state.set_auto_close(options.auto_close_pairs, window, cx);
                    state.set_smart_indent(options.smart_indent, window, cx);
                    state.set_highlighter_factory(colors::editor_highlighter(options.syntax, options.language.clone()), cx);
                });
                editor.options = options;
            }
            return false;
        }
        let Some(document) = tab.pending.take() else {
            return false;
        };
        let field = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("rivet")
                .default_value(document.text().to_owned())
                .line_number(options.numbers)
                .show_whitespaces(options.whitespace)
                .tab_size(options.tabs())
                .auto_close(options.auto_close_pairs)
                .smart_indent(options.smart_indent)
                .indent_guides(options.guides)
                .soft_wrap(options.wrap)
                .searchable(true);
            state.set_highlighter_factory(colors::editor_highlighter(options.syntax, options.language.clone()), cx);
            state
        });
        let changes = cx.subscribe(&field, |this, field, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    let Some(editor) = this
                        .project
                        .all_tabs_mut()
                        .filter_map(|t| t.editor.as_mut())
                        .find(|e| e.field == field)
                    else {
                        return;
                    };
                    editor.dirty = editor.modified(cx);
                    if !editor.dirty {
                        editor.error = None;
                    }
                }
                InputEvent::Focus if this.surface.workspace() && this.preferences.is_none() && this.new_entry.is_none() => {
                    let index = this
                        .project
                        .tabs()
                        .position(|t| t.editor.as_ref().is_some_and(|e| e.field == field));
                    let Some(index) = index else { return };
                    this.project.activate(index);
                    this.surface = Surface::ProjectFile;
                    this.log_focused = false;
                    this.input = None;
                }
                _ => return,
            }
            cx.notify();
        });
        let cursor = cx.observe(&field, |this, field, cx| {
            let Some(tab) = this
                .project
                .all_tabs_mut()
                .find(|tab| tab.editor.as_ref().is_some_and(|editor| editor.field == field))
            else {
                return;
            };
            let Some(editor) = &mut tab.editor else { return };
            let position = Jump::capture(field.read(cx));
            let old = std::mem::replace(&mut editor.position, position);
            if (old.line, old.column) != (position.line, position.column) {
                cx.notify();
            } else if old.viewport != position.viewport {
                this.navigation.track_viewport(tab.file.as_deref(), position);
            }
        });
        if let Some(jump) = tab.jump.take() {
            field.update(cx, |state, cx| jump.apply(state, window, cx));
        }
        tab.editor = Some(FileEditor {
            position: Jump::capture(field.read(cx)),
            _cursor: cursor,
            field,
            document,
            dirty: false,
            saving: false,
            error: None,
            options,
            _subscription: changes,
        });
        true
    }

    pub(super) fn reload_clean_editors(&mut self, cx: &mut Context<Self>) {
        let files = self
            .project
            .tabs()
            .filter(|tab| tab.editor.as_ref().is_some_and(|e| !e.has_pending_edits()))
            .filter_map(|tab| tab.file.clone())
            .collect::<Vec<_>>();
        for file in files {
            self.read_project_file(file, cx);
        }
    }

    pub(super) fn editor_dirty(&self) -> bool {
        self.project.active.editor.as_ref().is_some_and(|editor| editor.dirty)
    }

    pub(super) fn restore_project_focus(&self, window: &mut Window, cx: &Context<Self>) {
        let Some(editor) = self.project.active.editor.as_ref() else {
            return;
        };
        let field = editor.field.entity_id();
        let owner = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = owner.update(cx, |this, cx| {
                if this.surface == Surface::ProjectFile
                    && this.project.leave.is_none()
                    && this.preferences.is_none()
                    && this.new_entry.is_none()
                    && !this.finder.visible()
                    && this.input.is_none()
                    && this
                        .project
                        .active
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.field.entity_id() == field)
                    && this.panel_visible(this.project.file_panel(), cx)
                {
                    this.focus_project_editor(window, cx);
                }
            });
        });
    }

    pub(super) fn focus_project_editor(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = &self.project.active.editor else { return false };
        editor.field.update(cx, |v, cx| v.focus(window, cx));
        true
    }

    pub(super) fn editor_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = &self.project.active.editor else { return false };
        if !editor.field.read(cx).focus_handle(cx).contains_focused(window, cx) {
            return false;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape" && self.panel_visible(WorkspacePanelKind::Project, cx) {
            self.workspace_selected(WorkspacePanelKind::Project, window, cx);
            cx.stop_propagation();
        } else if self.shortcut_action(event, cx) == Some("menu.reload") {
            self.reload_project_editor(cx);
            cx.stop_propagation();
        }
        true
    }

    pub(super) fn protect_editor(&mut self, action: Leave, cx: &mut Context<Self>) -> bool {
        if self.project.leave.is_some() {
            return true;
        }
        if self.conflict_editor.is_some() {
            match &action {
                Leave::Exit if self.protect_merge(conflict_editor::Leave::Exit, cx) => return true,
                Leave::Repository(path) if self.protect_merge(conflict_editor::Leave::Repository(path.clone()), cx) => return true,
                _ => {}
            }
        }
        let closing = match &action {
            Leave::Close(tabs) => *tabs,
            Leave::Reload => project::CloseTabs::One(self.project.tab_index),
            Leave::Repository(_) | Leave::Exit => project::CloseTabs::All,
        };
        let Some(index) = self.project.guarded_tab(closing, cx) else {
            return false;
        };
        if index != self.project.tab_index {
            self.project.activate(index);
            self.set_surface(Surface::ProjectFile, cx);
        }
        self.project.leave.get_or_insert(action);
        cx.notify();
        true
    }

    pub(super) fn reload_project_editor(&mut self, cx: &mut Context<Self>) {
        if !self.protect_editor(Leave::Reload, cx) {
            if let Some(path) = self.project.active.file.clone() {
                self.read_project_file(path, cx);
            }
        }
    }

    fn cancel_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project.leave = None;
        for tab in self.project.all_tabs_mut() {
            tab.confirmed = false;
        }
        if self.panel_visible(self.project.file_panel(), cx) && self.preferences.is_none() && self.new_entry.is_none() {
            self.workspace_selected(self.project.file_panel(), window, cx);
        }
        cx.notify();
    }

    fn finish_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.active.editor.as_ref().is_some_and(|e| e.saving) {
            return;
        }
        let Some(action) = self.project.leave.take() else { return };
        match action {
            Leave::Close(closing) => {
                self.project.active.confirmed = true;
                self.close_project_tabs(closing, window, cx);
            }
            Leave::Repository(path) => {
                self.project.active.confirmed = true;
                self.open_repository(path, cx);
            }
            Leave::Exit => {
                self.project.active.confirmed = true;
                if !self.protect_editor(Leave::Exit, cx) {
                    window.remove_window();
                }
            }
            Leave::Reload => {
                if let Some(path) = self.project.active.file.clone() {
                    self.read_project_file(path, cx);
                }
            }
        }
    }

    pub(super) fn saving_build_script(&self) -> bool {
        self.project
            .tabs()
            .any(|t| t.editor.as_ref().is_some_and(|editor| editor.saving) && t.file.as_deref().and_then(BuildScripts::name).is_some())
    }

    pub(super) fn save_project_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.project.active.editor else { return };
        if editor.saving {
            return;
        }
        if !editor.modified(cx) {
            self.finish_leave(window, cx);
            return;
        }
        if self.project.leave.is_none() && self.surface == Surface::ProjectFile {
            editor.field.update(cx, |state, cx| state.focus(window, cx));
        }
        let tracked_root = self.project.active.file.as_ref().is_some_and(|path| !path.is_absolute());
        let script = self.project.active.file.as_deref().and_then(BuildScripts::name);
        let repo = self.git.repo_path.clone();
        let document = editor.document.clone();
        let text = editor.field.read(cx).text().clone();
        let field = editor.field.clone();
        editor.error = None;
        editor.saving = true;
        cx.notify();
        cx.spawn_in(window, async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let document = document.save(&text.to_string())?;
                    let saved = script.and_then(|name| BuildScripts::stamp(&repo, name).ok().map(|stamp| (name, stamp)));
                    Ok((document, saved))
                })
                .await;
            let _ = owner.update_in(cx, |this, window, cx| {
                let active = this.project.active.editor.as_ref().is_some_and(|e| e.field == field);
                let Some(editor) = this
                    .project
                    .all_tabs_mut()
                    .filter_map(|t| t.editor.as_mut())
                    .find(|e| e.field == field)
                else {
                    return;
                };
                editor.saving = false;
                match result {
                    Ok((document, saved)) => {
                        editor.document = document;
                        editor.dirty = editor.modified(cx);
                        let clean = !editor.dirty;
                        if tracked_root {
                            this.refresh_file_status(cx);
                            this.after_project_save(saved, cx);
                        }
                        if clean && active {
                            this.finish_leave(window, cx);
                        }
                    }
                    Err(error) => editor.error = Some(save_error(error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn unsaved_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel_leave(window, cx),
            "enter" => self.save_project_editor(window, cx),
            _ if self.shortcut_action(event, cx) == Some("project.save") => self.save_project_editor(window, cx),
            _ => {}
        }
        cx.stop_propagation();
    }

    pub(super) fn unsaved_dialog(&self, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let name = self
            .project
            .active
            .file
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy();
        let editor = self.project.active.editor.as_ref().expect("unsaved editor");
        let row = div()
            .flex()
            .gap_2()
            .justify_end()
            .when(!editor.saving, |row| {
                row.child(
                    ui::button("save-file", tr("project.save"), true)
                        .on_click(cx.listener(|this, _, window, cx| this.save_project_editor(window, cx))),
                )
                .child(
                    ui::button("discard-file", tr("project.discard"), false)
                        .on_click(cx.listener(|this, _, window, cx| this.finish_leave(window, cx))),
                )
            })
            .when(editor.saving, |row| row.child(ui::disabled_button(tr("project.saving"))))
            .child(
                ui::button("cancel-file", tr("cancel"), false).on_click(cx.listener(|this, _, window, cx| this.cancel_leave(window, cx))),
            );
        let dialog = div()
            .w(px(430.))
            .max_w(gpui::relative(0.95))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(8.))
            .shadow_xl()
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .truncate()
                    .child(format!("{} “{name}”?", tr("project.unsaved"))),
            )
            .child(tr("project.unsaved.detail"))
            .when_some(editor.error.clone(), |el, msg| el.child(div().text_color(rgb(p.error)).child(msg)))
            .child(row);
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
            .child(dialog)
            .into_any_element()
    }

    pub(super) fn project_editor_panel(&self, editor: &FileEditor, right: bool, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let e = ui::editor();
        let gutter = GutterStyle::default()
            .with_gap(px(12.))
            .with_line_number_color(rgb(e.numbers).into())
            .with_active_line_number_color(rgb(e.active_number).into());
        let view = ui::editor_text(Editor::new(&editor.field))
            .appearance(false)
            .bordered(false)
            .aria_label(tr("project.editor"))
            .gutter_style(gutter)
            .bg(rgb(e.bg))
            .text_color(rgb(e.fg))
            .h(gpui::relative(1.));
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .bg(rgb(e.bg))
            .overflow_hidden()
            .capture_action(cx.listener(|this, _: &gpui::component::input::IndentInline, window, cx| this.expand_at_caret(window, cx)))
            .when_some(editor.error.clone(), |el, msg| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .bg(rgb(p.panel))
                        .text_color(rgb(p.error))
                        .child(div().flex_1().child(msg))
                        .child(
                            ui::button("reload-file", tr("project.reload"), false).on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(index) = this.project.front_index(right) {
                                    this.project.activate(index);
                                    this.reload_project_editor(cx);
                                }
                            })),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(view)
                    .children(self.editor_hint(editor, cx)),
            )
            .into_any_element()
    }

    pub(super) fn editor_status(&self, cx: &Context<Self>) -> AnyElement {
        let Some(editor) = &self.project.active.editor else {
            return div().into_any_element();
        };
        let Jump { line, column: col, .. } = editor.position;
        let prefs = &self.settings.preferences;
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                ui::interactive("project-language")
                    .child(editor.options.language.name().to_owned())
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings("templateLanguages", cx))),
            )
            .when(
                prefs.intent_case || prefs.intent_quote || prefs.intent_comment || prefs.intent_duplicate,
                |el| {
                    el.child(
                        ui::action("editor-intentions", "icons/more.svg", tr("intent.show"), self.intentions.is_some()).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.show_intentions(window, cx);
                            }),
                        ),
                    )
                },
            )
            .child(format!("{}:{}", line + 1, col + 1))
            .child(if editor.document.crlf() { "CRLF" } else { "LF" })
            .child(if editor.document.bom() { "UTF-8 BOM" } else { "UTF-8" })
            .when(editor.saving, |el| el.child(tr("project.saving")))
            .when(editor.dirty && !editor.saving, |el| {
                el.child(
                    ui::interactive("save-document")
                        .w(px(56.))
                        .justify_center()
                        .text_color(rgb(ui::accent()))
                        .child(tr("project.save"))
                        .on_click(cx.listener(|this, _, window, cx| this.save_project_editor(window, cx))),
                )
            })
            .into_any_element()
    }
}
