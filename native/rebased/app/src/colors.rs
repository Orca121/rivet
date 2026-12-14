//! Appearance values from the original Windows settings registry.
use super::*;
use rebased_core::settings::Preferences;
use serde_json::Value;
use std::sync::OnceLock;

fn registry() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../assets/appearance.json")).expect("embedded colors"))
}
pub(super) fn themes() -> &'static [Value] {
    registry()["themes"].as_array().unwrap()
}
pub(super) fn schemes() -> impl Iterator<Item = &'static str> {
    registry()["schemes"].as_object().unwrap().keys().map(String::as_str)
}
fn color(data: &Value, key: &str) -> u32 {
    u32::from_str_radix(data[key].as_str().expect("embedded RGB"), 16).expect("hex RGB")
}
pub(super) fn dark(theme: &Value) -> bool {
    color(theme, "Tree.background") >> 16 < 128
}
pub(super) fn lookup(name: &str) -> Option<&'static Value> {
    themes().iter().find(|v| v["name"] == name || v["id"] == name)
}
pub(super) fn select(settings: &mut Settings, name: &str) {
    if let Some(theme) = lookup(name) {
        settings.preferences.theme_id = theme["id"].as_str().unwrap().into();
        settings.theme = if dark(theme) { ThemeMode::Dark } else { ThemeMode::Light };
    }
}
pub(super) fn theme(settings: &Settings, os_dark: bool) -> &'static Value {
    let is_dark = match settings.theme {
        ThemeMode::System => os_dark,
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };
    lookup(&settings.preferences.theme_id)
        .filter(|t| dark(t) == is_dark)
        .unwrap_or(&themes()[usize::from(!is_dark)])
}
pub(super) fn scheme_name(settings: &Settings, os_dark: bool) -> &'static str {
    schemes()
        .find(|name| *name == settings.preferences.color_scheme)
        .unwrap_or_else(|| theme(settings, os_dark)["scheme"].as_str().unwrap_or("Darcula"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Editor {
    pub bg: u32,
    pub fg: u32,
    pub gutter: u32,
    pub numbers: u32,
    pub active_number: u32,
    pub current: u32,
    pub selection: u32,
    pub caret: u32,
    pub added: u32,
    pub removed: u32,
    pub changed: u32,
    pub conflict: u32,
    pub keyword: u32,
    pub comment: u32,
    pub string: u32,
    pub number: u32,
    pub function: u32,
}
impl Editor {
    pub fn from_name(name: &str) -> Self {
        let v = &registry()["schemes"][name];
        let get = |key| color(v, key);
        Self {
            bg: get("background"),
            fg: get("foreground"),
            gutter: get("GUTTER_BACKGROUND"),
            numbers: get("LINE_NUMBERS_COLOR"),
            active_number: if v["LINE_NUMBER_ON_CARET_ROW_COLOR"].is_string() {
                get("LINE_NUMBER_ON_CARET_ROW_COLOR")
            } else {
                get("foreground")
            },
            current: get("CARET_ROW_COLOR"),
            selection: get("SELECTION_BACKGROUND"),
            caret: get("CARET_COLOR"),
            added: get("DIFF_INSERTED_BG"),
            removed: get("DIFF_DELETED_BG"),
            changed: get("DIFF_MODIFIED_BG"),
            conflict: get("DIFF_CONFLICT_BG"),
            keyword: get("DEFAULT_KEYWORD"),
            comment: get("DEFAULT_LINE_COMMENT"),
            string: get("DEFAULT_STRING"),
            number: get("DEFAULT_NUMBER"),
            function: get("DEFAULT_FUNCTION_DECLARATION"),
        }
    }
}
pub(super) fn palette(t: &Value, options: &Preferences) -> ui::Palette {
    let mut p = if dark(t) { ui::Palette::DARK } else { ui::Palette::LIGHT };
    let get = |key| color(t, key);
    p.fg = get("Tree.foreground");
    p.bg = get("Tree.background");
    p.panel = p.bg;
    p.chrome = get("MainToolbar.background");
    p.outline = get("Component.borderColor");
    p.accent = get("Button.default.startBackground");
    p.selection = get("Tree.selectionBackground");
    p.disabled = get("Label.disabledForeground");
    if p.bg == 0 {
        p.log = 0;
        p.graph = 0xffffff;
        p.muted = 0xe0e0e0;
        p.icon = 0xffffff;
        p.border = p.outline;
        p.button = 0;
        p.hover = 0x222255;
        p.inactive = 0x444444;
    } else if t["name"] != "Islands Dark" {
        p.border = if p.chrome == p.bg || (p.chrome >> 16 < 128) != dark(t) {
            p.outline
        } else {
            p.chrome
        };
        p.button = p.bg;
    }
    if options.separate_background {
        p.panel = if dark(t) { p.bg + 0x0b0b0b } else { p.bg - 0x0c0c0c };
    }
    p
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Style {
    pub theme: &'static str,
    pub editor: Editor,
    pub options: Preferences,
}
impl Style {
    pub(super) fn resolve(settings: &Settings, os_dark: bool) -> Self {
        let theme = theme(settings, os_dark);
        Self {
            theme: theme["id"].as_str().unwrap(),
            editor: Editor::from_name(scheme_name(settings, os_dark)),
            options: settings.preferences.clone(),
        }
    }
    pub(super) fn install(&self, cx: &mut App) {
        let t = lookup(self.theme).unwrap();
        ui::set_style(self.clone());
        skin::apply(cx, dark(t), palette(t, &self.options));
    }
}

use gpui::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope, RopeExt,
};
use std::ops::Range;

struct SourceHighlighter(Rope);

pub(super) fn editor_highlighter(enabled: bool) -> InputHighlighterFactory {
    std::rc::Rc::new(move |_| enabled.then(|| Box::new(SourceHighlighter(Rope::new())) as Box<dyn InputHighlighter>))
}

impl InputHighlighter for SourceHighlighter {
    fn language(&self) -> gpui::SharedString {
        "rivet".into()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, _: bool, _: &mut gpui::Window, _: &mut gpui::Context<EditorState>) {
        self.0 = text.clone();
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
        source_styles(&self.0, range.clone(), ui::editor())
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

fn source_styles(text: &Rope, range: Range<usize>, editor: Editor) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
    let mut result = Vec::new();
    let mut next = range.start;
    if !range.is_empty() && range.end <= text.len() {
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end.saturating_sub(1)).row;
        for line in first..=last {
            let offset = text.line_start_offset(line);
            if text.line_len(line) > 16384 {
                continue;
            }
            for (run, style) in spans(&text.slice_line(line).to_string(), editor) {
                let start = (offset + run.start).max(range.start);
                let end = (offset + run.end).min(range.end);
                if start >= end {
                    continue;
                }
                if next < start {
                    result.push((next..start, gpui::HighlightStyle::default()));
                }
                result.push((start..end, style));
                next = end;
            }
        }
    }
    if next < range.end {
        result.push((next..range.end, gpui::HighlightStyle::default()));
    }
    result
}

fn spans(text: &str, e: Editor) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut declaration = false;
    while let Some((start, c)) = chars.next() {
        let tint = if c == '/' && chars.peek().is_some_and(|x| x.1 == '/') || c == '#' && !text[start..].starts_with("#[") {
            out.push((
                start..text.len(),
                gpui::HighlightStyle {
                    color: Some(rgb(e.comment).into()),
                    ..Default::default()
                },
            ));
            break;
        } else if c == '"' || c == '\'' || c == '\u{60}' {
            let mut escape = false;
            for (_, ch) in chars.by_ref() {
                if ch == c && !escape {
                    break;
                }
                escape = !escape && ch == '\\';
            }
            e.string
        } else if c.is_ascii_digit() {
            while chars
                .peek()
                .is_some_and(|x| x.1.is_ascii_alphanumeric() || matches!(x.1, '.' | '_'))
            {
                chars.next();
            }
            e.number
        } else if c.is_alphabetic() || c == '_' {
            while chars.peek().is_some_and(|x| x.1.is_alphanumeric() || x.1 == '_') {
                chars.next();
            }
            let word = &text[start..chars.peek().map_or(text.len(), |v| v.0)];
            if declaration {
                declaration = false;
                e.function
            } else {
                match word {
                    "fn" | "fun" | "def" | "function" => {
                        declaration = true;
                        e.keyword
                    }
                    "use" | "mod" | "if" | "else" | "while" | "for" | "in" | "match" | "loop" | "pub" | "let" | "mut" | "var" | "const"
                    | "enum" | "trait" | "struct" | "impl" | "type" | "return" | "break" | "continue" | "new" | "true" | "false"
                    | "None" | "Some" | "import" | "from" | "export" | "self" | "static" | "async" | "await" | "class" | "public"
                    | "private" | "void" | "int" | "null" | "val" | "as" | "where" | "package" | "try" | "catch" => e.keyword,
                    _ => continue,
                }
            }
        } else {
            continue;
        };
        let end = chars.peek().map_or(text.len(), |v| v.0);
        out.push((
            start..end,
            gpui::HighlightStyle {
                color: Some(rgb(tint).into()),
                ..Default::default()
            },
        ));
    }
    out
}
pub(super) fn source(text: String, e: Editor, options: &Preferences) -> gpui::StyledText {
    let text = text.replace('\t', &" ".repeat(options.tab_size as usize));
    let text = if options.whitespace { text.replace(' ', "·") } else { text };
    let highlights = if options.highlight_syntax { spans(&text, e) } else { Vec::new() };
    gpui::StyledText::new(text).with_highlights(highlights)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_visible_theme_defaults_and_explicit_schemes() {
        let mut s = Settings::default();
        assert_eq!(themes().len(), 8);
        assert_eq!(schemes().count(), 8);
        for t in themes() {
            select(&mut s, t["name"].as_str().unwrap());
            let style = Style::resolve(&s, !dark(t));
            assert_eq!(style.theme, t["id"].as_str().unwrap());
            assert_ne!(palette(t, &s.preferences).fg, palette(t, &s.preferences).bg);
            for name in schemes() {
                s.preferences.color_scheme = name.into();
                let e = Style::resolve(&s, false).editor;
                assert_ne!(e.bg, e.fg);
                assert_eq!(e, Editor::from_name(name));
            }
            s.preferences.color_scheme.clear();
        }
        s.theme = ThemeMode::System;
        assert_eq!(scheme_name(&s, false), "Light");
        s.preferences.theme_id.clear();
        assert_eq!(scheme_name(&s, true), "Islands Dark");
    }
    #[test]
    fn m5_editor_highlights_cover_the_requested_bytes_without_splitting_unicode() {
        let text = "fn 测试() {\n    // 你好\n    let x = 42;\n}";
        let rope = Rope::from(text);
        let region = text.find('测').unwrap()..text.find(';').unwrap();
        let runs = source_styles(&rope, region.clone(), Editor::from_name("Islands Dark"));
        let mut cursor = region.start;
        let mut colored = Vec::new();
        for (range, style) in runs {
            assert_eq!(range.start, cursor);
            cursor = range.end;
            if style.color.is_some() {
                colored.push(&text[range]);
            }
        }
        assert_eq!(cursor, region.end);
        assert_eq!(colored, ["测试", "// 你好", "let", "42"]);
    }

    #[test]
    fn m5_preview_colors_use_character_boundaries() {
        let line = "fn 名字() { let 值 = \"👋\"; } // 说明";
        let items = spans(line, Editor::from_name("Islands Dark"));
        assert_eq!(
            items.into_iter().map(|(r, _)| &line[r]).collect::<Vec<_>>(),
            ["fn", "名字", "let", "\"👋\"", "// 说明"]
        );
    }
}
