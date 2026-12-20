//! Single-caret actions for the project editor.
use super::*;
use gpui::component::input::RopeExt;
use gpui::EntityInputHandler;
use rebased_core::settings::Preferences;
use std::ops::Range;
use std::path::Path;

#[derive(Debug, PartialEq)]
struct Line {
    offset: usize,
    text: String,
    selection: Range<usize>,
}

impl Line {
    fn read(state: &EditorState) -> Option<Self> {
        if state.selections().len() != 1 {
            return None;
        }
        let text = state.text();
        let selection = state.selected_range();
        let row = text.offset_to_point(selection.start).row;
        let offset = text.line_start_offset(row);
        if text.line_len(row) > 16384 || selection.end > offset + text.line_len(row) {
            return None;
        }
        let line = text.slice_line(row).to_string();
        let selection = selection.start - offset..selection.end - offset;
        line.get(selection.clone())?;
        Some(Self {
            offset,
            text: line,
            selection,
        })
    }

    fn abbreviation(&self, file: &Path, language: &colors::Syntax, prefs: &Preferences) -> Option<expansion::Expansion> {
        if !self.selection.is_empty() || self.text[self.selection.end..].starts_with(word_char) {
            return None;
        }
        let prefix = &self.text[..self.selection.start];
        expansion::expand(prefix, file, prefs).or_else(|| {
            let (before, text, caret) = language.profile.as_ref()?.snippet(prefix, file)?;
            Some(expansion::Expansion { before, text, caret })
        })
    }

    fn target(&self) -> Range<usize> {
        if !self.selection.is_empty() {
            return self.selection.clone();
        }
        let cursor = self.selection.start;
        let left = self.text[..cursor].trim_end_matches(word_char).len();
        let right = self.text.len() - self.text[cursor..].trim_start_matches(word_char).len();
        left..right
    }

    fn actions(&self, language: &colors::Syntax, prefs: &Preferences) -> Vec<Edit> {
        let mut edits = Vec::new();
        let target = self.target();
        let word = &self.text[target.clone()];
        if !word.is_empty() {
            if prefs.intent_case {
                for (key, text) in [("intent.upper", word.to_uppercase()), ("intent.lower", word.to_lowercase())] {
                    if text != word {
                        let end = text.len();
                        edits.push(Edit::new(key, target.clone(), text, 0..end));
                    }
                }
            }
            if prefs.intent_quote {
                edits.push(Edit::new("intent.quote", target, format!("\"{word}\""), 1..word.len() + 1));
            }
        }
        if prefs.intent_comment && !self.text.trim().is_empty() {
            if let Some(symbol) = language.comment() {
                let content = self.text.trim_start();
                let start = self.text.len() - content.len();
                if let Some(rest) = content.strip_prefix(symbol) {
                    let count = symbol.len() + usize::from(rest.starts_with(' '));
                    edits.push(Edit::new("intent.uncomment", start..start + count, String::new(), 0..0));
                } else {
                    let text = format!("{symbol} ");
                    let caret = text.len();
                    edits.push(Edit::new("intent.comment", start..start, text, caret..caret));
                }
            }
        }
        if prefs.intent_duplicate {
            let end = self.text.len();
            let caret = 1 + self.selection.end;
            edits.push(Edit::new("intent.duplicate", end..end, format!("\n{}", self.text), caret..caret));
        }
        edits
    }

    fn hint(&self, file: &Path, language: &colors::Syntax, prefs: &Preferences) -> Option<String> {
        if !self.selection.is_empty() || self.selection.end != self.text.len() {
            return None;
        }
        if prefs.inlay_templates {
            if let Some(expansion) = self.abbreviation(file, language, prefs) {
                let mut chars = expansion.text.lines().next()?.chars();
                let preview: String = chars.by_ref().take(42).collect();
                let dots = if chars.next().is_some() || expansion.text.contains('\n') {
                    "…"
                } else {
                    ""
                };
                return Some(format!("{}  →  {preview}{dots}", tr("hint.tab")));
            }
        }
        if prefs.inlay_types {
            return literal_hint(&self.text, language.base);
        }
        None
    }
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn literal_hint(line: &str, language: Language) -> Option<String> {
    let (name, value) = line.trim().split_once('=')?;
    let rust = language == Language::Rust;
    let python = language == Language::Python;
    let name = if rust {
        let name = name.trim().strip_prefix("let ")?;
        name.strip_prefix("mut ").unwrap_or(name)
    } else if matches!(language, Language::Javascript | Language::Typescript) {
        let name = name.trim();
        name.strip_prefix("let ")
            .or_else(|| name.strip_prefix("const "))
            .or_else(|| name.strip_prefix("var "))?
    } else if python {
        name
    } else {
        return None;
    }
    .trim();
    if name.is_empty() || name.len() > 64 || name.starts_with(|c: char| c.is_ascii_digit()) || !name.chars().all(word_char) {
        return None;
    }
    let value = value.trim().strip_suffix(';').unwrap_or(value.trim()).trim();
    let number = value.strip_prefix('-').unwrap_or(value);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let quoted = |q| {
        value
            .strip_prefix(q)
            .and_then(|s| s.strip_suffix(q))
            .is_some_and(|s| !s.contains(q))
    };
    let label = if digits(number) {
        if python {
            "int"
        } else if rust {
            tr("hint.integer")
        } else {
            "number"
        }
    } else if number.split_once('.').is_some_and(|(a, b)| digits(a) && digits(b)) {
        if python || rust {
            "float"
        } else {
            "number"
        }
    } else if (python && matches!(value, "True" | "False")) || (!python && matches!(value, "true" | "false")) {
        if python || rust {
            "bool"
        } else {
            "boolean"
        }
    } else if quoted('"') || (!rust && quoted('\'')) {
        if python {
            "str"
        } else if rust {
            "&str"
        } else {
            "string"
        }
    } else {
        return None;
    };
    Some(format!("{name}: {label}"))
}

#[derive(Debug)]
struct Edit {
    label: &'static str,
    range: Range<usize>,
    text: String,
    selection: Range<usize>,
}

impl Edit {
    fn new(label: &'static str, range: Range<usize>, text: String, selection: Range<usize>) -> Self {
        Self {
            label,
            range,
            text,
            selection,
        }
    }

    fn apply(&self, offset: usize, state: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
        let start = offset + self.range.start;
        state.set_selected_range(start..offset + self.range.end, cx);
        state.replace_text_in_range(None, &self.text, window, cx);
        state.set_selected_range(start + self.selection.start..start + self.selection.end, cx);
    }
}

pub(crate) struct Intentions {
    field: gpui::EntityId,
    line: Line,
    actions: Vec<Edit>,
    selected: usize,
    anchor: gpui::Point<gpui::Pixels>,
}

impl RootView {
    fn action_target(&self) -> Option<(&FileEditor, &Path)> {
        if self.surface != Surface::ProjectFile
            || self.project.leave.is_some()
            || self.preferences.is_some()
            || self.new_entry.is_some()
            || self.finder.visible()
            || self.input.is_some()
            || self.menu.is_some()
        {
            return None;
        }
        let tab = &self.project.active;
        let editor = tab.editor.as_ref()?;
        (!editor.saving).then_some((editor, tab.file.as_deref()?))
    }

    pub(super) fn expand_at_caret(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editor, file)) = self.action_target() else { return };
        let done = editor.field.update(cx, |state, cx| {
            if !state.focus_handle(cx).is_focused(window) || state.marked_text_range(window, cx).is_some() {
                return false;
            }
            let Some(line) = Line::read(state) else { return false };
            let Some(item) = line.abbreviation(file, &editor.options.language, &self.settings.preferences) else {
                return false;
            };
            let caret = line.selection.start;
            let edit = Edit::new("hint.tab", caret - item.before..caret, item.text, item.caret..item.caret);
            edit.apply(line.offset, state, window, cx);
            true
        });
        if done {
            cx.stop_propagation();
            window.prevent_default();
        }
    }

    pub(super) fn editor_hint(&self, editor: &FileEditor, cx: &Context<Self>) -> Option<AnyElement> {
        let prefs = &self.settings.preferences;
        if self.intentions.is_some() || (!prefs.inlay_templates && !prefs.inlay_types) {
            return None;
        }
        let (active, file) = self.action_target()?;
        if active.field != editor.field {
            return None;
        }
        let hint = Line::read(editor.field.read(cx))?.hint(file, &editor.options.language, prefs)?;
        let field = editor.field.clone();
        Some(
            canvas(
                move |_, window, cx| {
                    let state = field.read(cx);
                    if !state.focus_handle(cx).is_focused(window) {
                        return None;
                    }
                    let geometry = state.prepaint_caret_geometry()?;
                    let cursor = geometry.cursor_bounds();
                    let bounds = geometry.input_bounds();
                    let height = geometry.line_height();
                    let x = cursor.right() + px(10.);
                    let y = cursor.top();
                    let width = (bounds.right() - x - px(16.)).min(px(360.));
                    if x < bounds.left() || width < px(54.) || y < bounds.top() || y + height > bounds.bottom() + px(1.) {
                        return None;
                    }
                    let mut label = div()
                        .w(width)
                        .h(height)
                        .line_height(height)
                        .text_size(px((ui::editor_size() - 1.).max(10.)))
                        .font_family(ui::font())
                        .text_color(rgb(ui::editor().comment))
                        .truncate()
                        .child(hint)
                        .into_any_element();
                    label.prepaint_as_root(point(x, y), size(width, height).into(), window, cx);
                    Some(label)
                },
                |_, label, window, cx| {
                    if let Some(mut label) = label {
                        label.paint(window, cx);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    pub(super) fn show_intentions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((editor, _)) = self.action_target() else { return false };
        let options = editor.field.update(cx, |state, cx| {
            if state.marked_text_range(window, cx).is_some() {
                return None;
            }
            let line = Line::read(state)?;
            let actions = line.actions(&editor.options.language, &self.settings.preferences);
            if actions.is_empty() {
                return None;
            }
            let bounds = state.input_bounds();
            let anchor = state
                .prepaint_caret_geometry()
                .map(|geometry| geometry.cursor_bounds().bottom_left())
                .filter(|p| bounds.contains(p))
                .unwrap_or_else(|| bounds.center());
            Some(Intentions {
                field: editor.field.entity_id(),
                line,
                actions,
                selected: 0,
                anchor,
            })
        });
        let Some(menu) = options else { return false };
        self.intentions = Some(menu);
        window.focus(&self.focus_handle, cx);
        cx.notify();
        true
    }

    fn close_intentions(&mut self, choice: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.intentions.take() else { return };
        if let Some((editor, _)) = self.action_target() {
            if editor.field.entity_id() == menu.field {
                editor.field.update(cx, |state, cx| {
                    state.focus(window, cx);
                    if let Some(action) = choice.and_then(|i| menu.actions.get(i)) {
                        if state.marked_text_range(window, cx).is_none() && Line::read(state).as_ref() == Some(&menu.line) {
                            action.apply(menu.line.offset, state, window, cx);
                        }
                    }
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn intentions_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if let Some(menu) = &mut self.intentions {
            let index = menu.selected;
            let count = menu.actions.len();
            match key {
                "escape" => self.close_intentions(None, window, cx),
                "enter" | "space" => self.close_intentions(Some(index), window, cx),
                "up" => menu.selected = (index + count - 1) % count,
                "down" => menu.selected = (index + 1) % count,
                "home" => menu.selected = 0,
                "end" => menu.selected = count - 1,
                _ => {}
            }
            cx.notify();
        } else if key != "enter"
            || !mods.alt
            || mods.shift
            || mods.secondary(cx)
            || !self
                .action_target()
                .is_some_and(|(e, _)| e.field.read(cx).focus_handle(cx).is_focused(window))
            || !self.show_intentions(window, cx)
        {
            return false;
        }
        window.prevent_default();
        cx.stop_propagation();
        true
    }

    pub(crate) fn intentions_popup(&self, menu: &Intentions, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let mut list = div()
            .occlude()
            .w(px(270.))
            .flex()
            .flex_col()
            .p(px(5.))
            .rounded(px(8.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(p.panel))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, action) in menu.actions.iter().enumerate() {
            list = list.child(
                ui::interactive(("intention", i))
                    .justify_start()
                    .px(px(8.))
                    .h(px(26.))
                    .when(i == menu.selected, |d| d.bg(rgb(p.selection)))
                    .child(tr(action.label))
                    .on_click(cx.listener(move |this, _, window, cx| this.close_intentions(Some(i), window, cx))),
            );
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_intentions(None, window, cx);
                    cx.stop_propagation()
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    this.close_intentions(None, window, cx);
                    cx.stop_propagation()
                }),
            )
            .child(gpui::deferred(
                gpui::anchored()
                    .position(menu.anchor)
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window()
                    .child(list),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, selection: Range<usize>) -> Line {
        Line {
            offset: 12,
            text: text.into(),
            selection,
        }
    }

    #[test]
    fn m5_context_actions_use_utf8_ranges_and_respect_disabled_items() {
        let rust = &colors::Syntax::native(Language::Rust);
        let mut prefs = Preferences::default();
        let text = "  straße中文()";
        let cursor = text.find('中').unwrap();
        let actions = line(text, cursor..cursor).actions(rust, &prefs);
        let edit = &actions[0];
        assert_eq!(edit.label, "intent.upper");
        assert_eq!(&text[edit.range.clone()], "straße中文");
        assert_eq!(edit.text, "STRASSE中文");
        assert_eq!(edit.selection, 0..edit.text.len());
        assert_eq!(actions[1].text, "\"straße中文\"");
        assert_eq!(actions[2].text, "// ");
        assert_eq!(actions[2].range, 2..2);
        assert_eq!(actions[3].text, format!("\n{text}"));
        let line = line(" // 你好", 4..7);
        assert_eq!(line.actions(rust, &prefs)[0].text, "\"你\"");
        prefs.intent_duplicate = false;
        prefs.intent_quote = false;
        assert!(line.actions(&colors::Syntax::native(Language::Json), &prefs).is_empty());
        let edits = line.actions(rust, &prefs);
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].label, "intent.uncomment");
        assert_eq!(edits[0].range, 1..4);
        prefs.intent_comment = false;
        assert!(line.actions(rust, &prefs).is_empty());
    }

    #[test]
    fn m5_inlay_hints_ignore_selections_and_non_literals() {
        let file = Path::new("file.rs");
        let mut prefs = Preferences::default();
        let literal = "let 名字 = true;";
        let assignment = line(literal, literal.len()..literal.len());
        assert!(assignment.hint(file, &colors::Syntax::native(Language::Rust), &prefs).is_none());
        prefs.inlay_types = true;
        assert_eq!(
            assignment.hint(file, &colors::Syntax::native(Language::Rust), &prefs).as_deref(),
            Some("名字: bool")
        );
        assert_eq!(literal_hint("const x = -1.5;", Language::Javascript).as_deref(), Some("x: number"));
        assert_eq!(literal_hint("n = 'vue'", Language::Python).as_deref(), Some("n: str"));
        for bogus in [
            "let a = 1 + 2;",
            "let a = ;",
            "let s = \"x\" + \"y\";",
            "let a: u64 = 3;",
            "let b == true;",
        ] {
            assert_eq!(literal_hint(bogus, Language::Rust), None, "{bogus}");
        }
        let eligible = line("todo", 4..4);
        assert!(eligible
            .hint(file, &colors::Syntax::native(Language::Rust), &prefs)
            .unwrap()
            .contains("TODO:"));
        assert!(line("todo", 0..4)
            .abbreviation(file, &colors::Syntax::native(Language::Rust), &prefs)
            .is_none());
        assert!(line("todoList", 4..4)
            .abbreviation(file, &colors::Syntax::native(Language::Rust), &prefs)
            .is_none());
        prefs.inlay_templates = false;
        assert!(eligible.hint(file, &colors::Syntax::native(Language::Rust), &prefs).is_none());
        assert!(eligible
            .abbreviation(file, &colors::Syntax::native(Language::Rust), &prefs)
            .is_some());
    }
}
