//! Appearance values from the original Windows settings registry.
use super::*;
use rebased_core::settings::{FontTarget, Preferences, SchemeColors, Typeface};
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
        .unwrap_or_else(|| default_scheme(theme(settings, os_dark)))
}

fn default_scheme(theme: &'static Value) -> &'static str {
    theme["scheme"].as_str().unwrap_or("Darcula")
}

fn dark_background(rgb: u32) -> bool {
    let (r, g, b) = (rgb >> 16, (rgb >> 8) & 255, rgb & 255);
    299 * r + 587 * g + 114 * b < 128_000
}

fn diff_editor(t: &'static Value, editor: Editor, options: &Preferences) -> Editor {
    if dark_background(editor.bg) == dark(t) {
        return editor;
    }
    let fallback = Editor::resolve(default_scheme(t), &options.scheme_colors, options.red_green_support);
    if dark_background(fallback.bg) == dark(t) {
        fallback
    } else {
        Editor::resolve(default_scheme(t), &SchemeColors::default(), options.red_green_support)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tokens {
    pub keyword: u32,
    pub comment: u32,
    pub string: u32,
    pub number: u32,
    pub function: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FindColors {
    pub fg: Option<u32>,
    pub bg: u32,
    pub stripe: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LineColors {
    pub added: u32,
    pub deleted: u32,
    pub modified: u32,
    pub whitespace: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Editor {
    pub lines: LineColors,
    pub find: FindColors,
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
    pub html: Tokens,
    pub xml: Tokens,
    pub custom: Tokens,
}

impl Editor {
    #[cfg(test)]
    pub fn from_name(name: &str) -> Self {
        Self::resolve(name, &SchemeColors::default(), false)
    }

    fn resolve(name: &str, overrides: &SchemeColors, red_green: bool) -> Self {
        let v = &registry()["schemes"][name];
        let get = |key| {
            overrides.get(name, key).unwrap_or_else(|| {
                let base = color(v, key);
                match (red_green, key, base) {
                    (true, "MODIFIED_LINES_COLOR", 0x88adf7) => 0x9ca9bf,
                    (true, "DIFF_INSERTED_BG", 0x294436) => 0x29452e,
                    (true, "DIFF_CONFLICT_BG", 0x45302b) => 0x453900,
                    (true, "DIFF_CONFLICT_BG", 0xffd5cc) => 0xffec8c,
                    _ => base,
                }
            })
        };
        let tokens = |prefix: &str| {
            let inherit = |kind, key| overrides.get(name, &format!("{prefix}.{kind}")).unwrap_or_else(|| get(key));
            Tokens {
                keyword: inherit("keyword", "DEFAULT_KEYWORD"),
                function: inherit("function", "DEFAULT_FUNCTION_DECLARATION"),
                comment: inherit("comment", "DEFAULT_LINE_COMMENT"),
                string: inherit("string", "DEFAULT_STRING"),
                number: inherit("number", "DEFAULT_NUMBER"),
            }
        };
        let (background, stripe) = match (red_green, name) {
            (true, "Dark" | "Islands Dark" | "Darcula" | "Darcula Contrast") => (0x363827, 0x65a878),
            (true, "Default") => (0xffff00, 0x998f00),
            (true, "Light") => (0xfcd47e, 0x998f00),
            (true, "IntelliJ Light") => (0xffe959, 0x998f00),
            _ => (get("TEXT_SEARCH_RESULT_ATTRIBUTES_BG"), get("TEXT_SEARCH_RESULT_ATTRIBUTES_STRIPE")),
        };
        Self {
            lines: LineColors {
                added: get("ADDED_LINES_COLOR"),
                deleted: get("DELETED_LINES_COLOR"),
                modified: get("MODIFIED_LINES_COLOR"),
                whitespace: get("WHITESPACES_MODIFIED_LINES_COLOR"),
            },
            find: FindColors {
                fg: overrides.get(name, "search.match").or_else(|| {
                    v["TEXT_SEARCH_RESULT_ATTRIBUTES"]
                        .is_string()
                        .then(|| get("TEXT_SEARCH_RESULT_ATTRIBUTES"))
                }),
                bg: overrides.get(name, "search.background").unwrap_or(background),
                stripe,
            },
            bg: get("background"),
            fg: get("foreground"),
            gutter: get("GUTTER_BACKGROUND"),
            numbers: get("LINE_NUMBERS_COLOR"),
            active_number: if overrides.get(name, "LINE_NUMBER_ON_CARET_ROW_COLOR").is_some()
                || v["LINE_NUMBER_ON_CARET_ROW_COLOR"].is_string()
            {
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
            html: tokens("html"),
            xml: tokens("xml"),
            custom: tokens("custom"),
        }
    }

    pub fn with_tokens(self, tokens: Tokens) -> Self {
        Self {
            keyword: tokens.keyword,
            function: tokens.function,
            comment: tokens.comment,
            string: tokens.string,
            number: tokens.number,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Status {
    pub changed: u32,
    pub added: u32,
    pub removed: u32,
    pub untracked: u32,
    pub conflict: u32,
}

impl Status {
    fn resolve(name: &str, options: &Preferences, p: ui::Palette) -> Self {
        let get = |key, fallback| options.scheme_colors.get(name, key).unwrap_or(fallback);
        let dark = (p.panel >> 16) < 128;
        let (added, untracked, conflict) = match (options.red_green_support, dark) {
            (true, true) => (0x62d8ca, 0xd4a6ff, 0xffca60),
            (true, false) => (0x006b66, 0x7935a5, 0x925100),
            (false, true) => (0x73bd79, 0xff8577, p.error),
            (false, false) => (0x067d17, 0xbf5700, p.error),
        };
        Self {
            changed: get("vcs.modified", if dark { 0x69a6fa } else { 0x185dcc }),
            added: get("vcs.added", added),
            removed: get("vcs.deleted", p.muted),
            untracked: get("vcs.unversioned", untracked),
            conflict: get("vcs.conflict", conflict),
        }
    }
}

pub(super) const ANSI_KEYS: [&str; 16] = [
    "ansiBlack",
    "ansiRed",
    "ansiGreen",
    "ansiYellow",
    "ansiBlue",
    "ansiMagenta",
    "ansiCyan",
    "ansiWhite",
    "ansiBrightBlack",
    "ansiBrightRed",
    "ansiBrightGreen",
    "ansiBrightYellow",
    "ansiBrightBlue",
    "ansiBrightMagenta",
    "ansiBrightCyan",
    "ansiBrightWhite",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Console {
    pub fg: u32,
    pub bg: u32,
    pub ansi: [u32; 16],
}

impl Console {
    pub const BASE: [u32; 16] = [
        0x161819, 0xd35b5b, 0x5eaa68, 0xc49b4a, 0x548af7, 0xb577c9, 0x48a2af, 0xbbbdc0, 0x797b80, 0xff7575, 0x85d484, 0xf1c56b, 0x7aa7ff,
        0xe1a4eb, 0x76d4db, 0xffffff,
    ];

    fn resolve(name: &str, overrides: &SchemeColors, e: Editor) -> Self {
        let get = |key, fallback| overrides.get(name, key).unwrap_or(fallback);
        Self {
            fg: get("console.foreground", e.fg),
            bg: get("console.background", e.bg),
            ansi: std::array::from_fn(|i| get(ANSI_KEYS[i], Self::BASE[i])),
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
    p.find_error = t["SearchField.errorForeground"]
        .as_str()
        .map_or(p.error, |_| get("SearchField.errorForeground"));
    p.find_status = t["Label.errorForeground"]
        .as_str()
        .map_or(p.error, |_| get("Label.errorForeground"));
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
    pub scheme: &'static str,
    pub editor: Editor,
    pub diff: Editor,
    pub editor_face: Typeface,
    pub console_face: Typeface,
    pub status: Status,
    pub console: Console,
    pub options: Preferences,
}
impl Style {
    pub(super) fn matches(&self, settings: &Settings, os_dark: bool) -> bool {
        self.options == settings.preferences && theme(settings, os_dark)["id"] == self.theme
    }

    pub(super) fn resolve(settings: &Settings, os_dark: bool) -> Self {
        let theme = theme(settings, os_dark);
        let scheme = scheme_name(settings, os_dark);
        let overrides = &settings.preferences.scheme_colors;
        let editor = Editor::resolve(scheme, overrides, settings.preferences.red_green_support);
        Self {
            theme: theme["id"].as_str().unwrap(),
            scheme,
            editor,
            diff: diff_editor(theme, editor, &settings.preferences),
            editor_face: settings.preferences.effective_face(scheme, FontTarget::Editor),
            console_face: settings.preferences.effective_face(scheme, FontTarget::Console),
            status: Status::resolve(scheme, &settings.preferences, palette(theme, &settings.preferences)),
            console: Console::resolve(scheme, overrides, editor),
            options: settings.preferences.clone(),
        }
    }
    pub(super) fn install(&self, cx: &mut App) {
        let t = lookup(self.theme).unwrap();
        ui::set_style(self.clone());
        skin::apply(cx, dark(t), palette(t, &self.options), self.options.contrast_scrollbars);
    }
}

use gpui::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope, RopeExt,
};
use std::ops::Range;

use rebased_core::language::Language;

#[derive(Clone)]
pub(crate) struct Syntax {
    pub base: Language,
    pub profile: Option<std::sync::Arc<crate::textmate::Profile>>,
}

impl PartialEq for Syntax {
    fn eq(&self, other: &Self) -> bool {
        self.base == other.base
            && match (&self.profile, &other.profile) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Syntax {
    pub fn native(base: Language) -> Self {
        Self { base, profile: None }
    }

    pub(super) fn resolve(
        path: Option<&std::path::Path>,
        root: &std::path::Path,
        prefs: &Preferences,
        bundles: &crate::textmate::Registry,
    ) -> Self {
        let Some(file) = path else {
            return Self::native(Language::Plain);
        };
        if let Some(mapped) = prefs.languages.configured(root, file) {
            return Self::native(mapped);
        }
        Self {
            base: Language::detect(file),
            profile: bundles.profile(file, prefs),
        }
    }

    pub fn name(&self) -> &str {
        self.profile
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or_else(|| crate::preferences::language_name(self.base))
    }

    pub fn comment(&self) -> Option<&str> {
        self.profile
            .as_ref()
            .and_then(|p| p.line_comment.as_deref())
            .or_else(|| self.base.comment())
    }

    fn highlights(&self) -> bool {
        self.base != Language::Plain || self.profile.as_ref().is_some_and(|p| p.has_rules())
    }

    pub(super) fn spans(&self, text: &str, e: Editor) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
        if let Some(profile) = self.profile.as_ref().filter(|p| p.has_rules()) {
            profile.spans(text, e.with_tokens(e.custom))
        } else {
            language_spans(text, e, self.base)
        }
    }
}

struct SourceHighlighter(Rope, Syntax);

pub(super) fn editor_highlighter(enabled: bool, language: Syntax) -> InputHighlighterFactory {
    std::rc::Rc::new(move |_| {
        (enabled && language.highlights()).then(|| Box::new(SourceHighlighter(Rope::new(), language.clone())) as Box<dyn InputHighlighter>)
    })
}

impl InputHighlighter for SourceHighlighter {
    fn language(&self) -> gpui::SharedString {
        "rivet".into()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, _: bool, _: &mut gpui::Window, _: &mut gpui::Context<EditorState>) {
        self.0 = text.clone();
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
        source_styles(&self.0, range.clone(), ui::editor(), &self.1)
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

fn source_styles(text: &Rope, range: Range<usize>, editor: Editor, language: &Syntax) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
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
            for (run, style) in language.spans(&text.slice_line(line).to_string(), editor) {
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

fn keyword(language: Language, word: &str) -> bool {
    use Language::*;
    let list = match language {
        Plain | Markdown | Xml | Html => "",
        Rust => "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while Some None Ok Err",
        Javascript | Typescript => "as async await boolean break case catch class const continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface let new null of private protected public readonly return set static super switch this throw true try type typeof undefined var void while with yield",
        Python => "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case",
        Json | Jsonc | Toml => "true false null",
        Yaml => "true false True False null Null yes no",
        Shell => "case do done elif else esac export fi for function if in local return set then until while",
        Go => "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var true false nil",
        Sql => return "SELECT FROM WHERE AND OR NOT JOIN LEFT RIGHT CROSS OUTER GROUP ORDER BY LIMIT AS DESC ASC INTO VALUES INSERT UPDATE SET DELETE CREATE TABLE PRIMARY KEY NULL DEFAULT ON INNER HAVING UNION IS IN DISTINCT DROP ALTER COUNT TRUE FALSE".split_whitespace().any(|key| key.eq_ignore_ascii_case(word)),
        Lua => "and break do else elseif end false for function if in local nil not or repeat return then true until while",
        Ruby => "class module def if elsif else end begin rescue do while unless when case then yield return break next require true false self nil",
        Css => "important inherit initial unset auto none",
        _ => "fun if else while for in var const enum struct type return break continue new true false import from export self static async await class public private protected override final abstract void int float bool null val as package try catch switch case extends throw throws this super interface include namespace using auto",
    };
    list.split_ascii_whitespace().any(|candidate| candidate == word)
}

fn configuration_spans(text: &str, e: Editor, language: Language) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
    let raw = text.trim_start();
    let start = text.len() - raw.len();
    let properties = language == Language::Properties;
    let (end, color) = if raw.starts_with('#') || raw.starts_with(if properties { '!' } else { ';' }) {
        (raw.len(), e.comment)
    } else {
        if !properties && raw.starts_with('[') {
            return Vec::new();
        }
        let mut escaped = false;
        let mut end = None;
        for (i, ch) in raw.char_indices() {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if matches!(ch, '=' | ':') || (properties && ch.is_ascii_whitespace()) {
                end = Some(i);
                break;
            }
        }
        let key = match end {
            Some(i) if !properties => raw[..i].trim_end().len(),
            Some(i) => i,
            None if properties => raw.len(),
            None => return Vec::new(),
        };
        (key, e.keyword)
    };
    if end == 0 {
        return Vec::new();
    }
    vec![(
        start..start + end,
        gpui::HighlightStyle {
            color: Some(rgb(color).into()),
            ..Default::default()
        },
    )]
}

fn language_spans(text: &str, e: Editor, language: Language) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
    use Language::*;
    if matches!(language, Ini | Properties) {
        return configuration_spans(text, e, language);
    }
    if language == Plain {
        return vec![];
    }
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    let marker = language.comment();
    let markup = matches!(language, Html | Xml);
    let e = match language {
        Html => e.with_tokens(e.html),
        Xml => e.with_tokens(e.xml),
        _ => e,
    };
    let mut in_tag = false;
    let mut declaration = false;
    while let Some((start, c)) = chars.next() {
        let rest = &text[start..];
        if markup && c == '>' {
            in_tag = false;
        }
        let tint = if marker.is_some_and(|token| rest.starts_with(token)) || (markup && rest.starts_with("<!--")) {
            out.push((
                start..text.len(),
                gpui::HighlightStyle {
                    color: Some(rgb(e.comment).into()),
                    ..Default::default()
                },
            ));
            break;
        } else if language == Markdown && c == '#' && start == text.len() - text.trim_start().len() {
            while chars.peek().is_some() {
                chars.next();
            }
            e.keyword
        } else if markup && c == '<' {
            declaration = true;
            in_tag = true;
            continue;
        } else if markup && !in_tag {
            continue;
        } else if c == '"'
            || (c == '\'' && !matches!(language, Json | Jsonc))
            || (c == '\u{60}' && matches!(language, Javascript | Typescript | Go | Markdown | Sql | Shell))
        {
            if language == Rust
                && c == '\''
                && chars.peek().is_some_and(|v| v.1.is_alphabetic() || v.1 == '_')
                && rest.chars().nth(2) != Some('\'')
            {
                continue;
            }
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
                if keyword(language, word) {
                    declaration = matches!(word, "fn" | "func" | "fun" | "def" | "function" | "class" | "struct" | "enum");
                    e.keyword
                } else if in_tag {
                    e.keyword
                } else {
                    continue;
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
pub(super) fn source(text: String, e: Editor, options: &Preferences, language: &Syntax) -> gpui::StyledText {
    let text = text.replace('\t', &" ".repeat(options.tab_size as usize));
    let text = if options.whitespace { text.replace(' ', "·") } else { text };
    let highlights = if options.highlight_syntax && text.len() <= 16384 {
        language.spans(&text, e)
    } else {
        Vec::new()
    };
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
    fn m5_vision_colors_follow_diff_brightness_and_keep_scheme_overrides() {
        let mut s = Settings::default();
        s.preferences.color_scheme = "Darcula".into();
        select(&mut s, "Islands Light");
        let original = Style::resolve(&s, false);
        s.preferences.red_green_support = true;
        let light = Style::resolve(&s, false);
        assert_eq!(light.editor.added, 0x29452e);
        assert_eq!(light.editor.conflict, 0x453900);
        assert_eq!(light.diff.conflict, 0xffec8c);
        assert_eq!(light.diff.removed, original.diff.removed);
        assert_ne!(light.status.added, original.status.added);
        assert_ne!(light.status.conflict, original.status.conflict);
        s.preferences.red_green_support = false;
        assert_eq!(Style::resolve(&s, false), original);
        s.preferences.red_green_support = true;
        assert!(s.preferences.scheme_colors.set("Light", "DIFF_CONFLICT_BG", 0x112233));
        assert!(s.preferences.scheme_colors.set("Darcula", "vcs.added", 0x123456));
        let custom = Style::resolve(&s, false);
        assert_eq!(custom.diff.conflict, 0x112233);
        assert_eq!(custom.status.added, 0x123456);
        select(&mut s, "High contrast");
        s.preferences.color_scheme = "High contrast".into();
        assert_eq!(Style::resolve(&s, false).editor, Editor::from_name("High contrast"));
    }

    #[test]
    fn m0_gutter_colors_follow_the_effective_scheme_and_keep_independent_overrides() {
        let sample: Value = serde_json::from_str(include_str!("../../evidence/samples/m0-merge-gutter-appearance.json")).unwrap();
        let expected = sample["schemes"].as_object().unwrap();
        assert_eq!(schemes().count(), expected.len());
        for name in schemes() {
            let lines = Editor::from_name(name).lines;
            let values = &expected[name];
            assert_eq!(lines.added, color(values, "ADDED_LINES_COLOR"));
            assert_eq!(lines.modified, color(values, "MODIFIED_LINES_COLOR"));
            assert_eq!(lines.deleted, color(values, "DELETED_LINES_COLOR"));
            assert_eq!(lines.whitespace, color(values, "WHITESPACES_MODIFIED_LINES_COLOR"));
        }
        let mut overrides = SchemeColors::default();
        assert_eq!(Editor::resolve("Light", &overrides, true).lines.modified, 0x9ca9bf);
        assert!(overrides.set("Light", "MODIFIED_LINES_COLOR", 0x123456));
        let custom = Editor::resolve("Light", &overrides, true);
        assert_eq!(custom.lines.modified, 0x123456);
        assert_eq!(custom.changed, Editor::from_name("Light").changed);
        assert_eq!(Editor::resolve("Dark", &overrides, false).lines.modified, 0x375fad);
    }

    #[test]
    fn m0_diff_find_colors_follow_the_effective_scheme_and_accessibility_settings() {
        let mut s = Settings::default();
        s.preferences.color_scheme = "Islands Dark".into();
        select(&mut s, "Islands Dark");
        let dark = Style::resolve(&s, true).diff.find;
        assert_eq!((dark.fg, dark.bg, dark.stripe), (None, 0x114957, 0x72d6d6));
        s.preferences.red_green_support = true;
        let accessible = Style::resolve(&s, true).diff.find;
        assert_eq!((accessible.bg, accessible.stripe), (0x363827, 0x65a878));
        s.preferences.red_green_support = false;
        select(&mut s, "Islands Light");
        let light = Style::resolve(&s, false).diff.find;
        assert_eq!((light.fg, light.bg, light.stripe), (Some(0), 0xfcd47e, 0xc47233));
        assert!(s.preferences.scheme_colors.set("Light", "search.background", 0xaabbcc));
        assert!(s.preferences.scheme_colors.set("Light", "search.match", 0x332211));
        let updated = Style::resolve(&s, false);
        assert_eq!((updated.diff.find.bg, updated.diff.find.fg), (0xaabbcc, Some(0x332211)));
        assert_eq!(updated.editor.find, dark);
    }

    #[test]
    fn m5_diff_tracks_theme_brightness_without_replacing_the_editor_scheme() {
        let mut s = Settings::default();
        for t in themes() {
            select(&mut s, t["name"].as_str().unwrap());
            for name in schemes() {
                s.preferences.color_scheme = name.into();
                let style = Style::resolve(&s, !dark(t));
                assert_eq!(style.editor, Editor::from_name(name));
                assert_eq!(dark_background(style.diff.bg), dark(t), "{name} / {}", t["name"]);
                let expected = if dark_background(style.editor.bg) == dark(t) {
                    name
                } else {
                    default_scheme(t)
                };
                assert_eq!(style.diff, Editor::from_name(expected));
            }
        }
        s.preferences.color_scheme = "Darcula".into();
        select(&mut s, "Islands Light");
        assert!(s.preferences.scheme_colors.set("Light", "DIFF_INSERTED_BG", 0xa8efc3));
        let mut expected = Editor::from_name("Light");
        expected.added = 0xa8efc3;
        assert_eq!(Style::resolve(&s, true).diff, expected);
        assert_eq!(s.preferences.color_scheme, "Darcula");
        s.theme = ThemeMode::System;
        assert_eq!(Style::resolve(&s, false).diff, expected);
        assert_eq!(Style::resolve(&s, true).diff, Editor::from_name("Darcula"));
        assert!(s.preferences.scheme_colors.set("Light", "background", 0x191a1c));
        assert_eq!(Style::resolve(&s, false).diff, Editor::from_name("Light"));
    }

    #[test]
    fn m5_editor_highlights_cover_the_requested_bytes_without_splitting_unicode() {
        let text = "fn 测试() {\n    // 你好\n    let x = 42;\n}";
        let rope = Rope::from(text);
        let region = text.find('测').unwrap()..text.find(';').unwrap();
        let runs = source_styles(
            &rope,
            region.clone(),
            Editor::from_name("Islands Dark"),
            &Syntax::native(Language::Rust),
        );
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
    fn m0_configuration_keys_use_the_scheme_and_keep_literal_values_plain() {
        use Language::*;
        for e in [Editor::from_name("Islands Dark"), Editor::from_name("Light")] {
            let runs = |line: &str, language| {
                language_spans(line, e, language)
                    .into_iter()
                    .map(|(r, style)| (line[r].to_owned(), style.color))
                    .collect::<Vec<_>>()
            };
            let keyword = Some(rgb(e.keyword).into());
            let comment = Some(rgb(e.comment).into());
            assert_eq!(runs("\t标题.色彩 = light #literal", Ini), [("标题.色彩".to_owned(), keyword)]);
            assert_eq!(runs(r"host\:port: 8000", Ini), [(r"host\:port".to_owned(), keyword)]);
            assert!(runs("  [editor] ", Ini).is_empty());
            assert_eq!(runs("  ; note", Ini), [("; note".to_owned(), comment)]);
            assert_eq!(runs(r"名\ 称\=id value", Properties), [(r"名\ 称\=id".to_owned(), keyword)]);
            assert_eq!(runs("! comment", Properties), [("! comment".to_owned(), comment)]);
            assert!(runs(" = no key", Ini).is_empty());
            assert!(runs("  ", Properties).is_empty());
        }
    }

    #[test]
    fn m5_language_highlights_distinguish_operators_comments_and_markup() {
        let e = Editor::from_name("Islands Dark");
        let parts = |line: &str, lang| {
            language_spans(line, e, lang)
                .into_iter()
                .map(|(r, _)| line[r].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(parts("v = 8 // 2 # result", Language::Python), ["8", "2", "# result"]);
        assert_eq!(parts("let x = 5; // ok", Language::Rust), ["let", "5", "// ok"]);
        assert_eq!(parts("select '中' -- 你好", Language::Sql), ["select", "'中'", "-- 你好"]);
        assert_eq!(parts("<div id=\"x\">if</div>", Language::Html), ["div", "id", "\"x\"", "div"]);
        assert_eq!(parts("let v = true", Language::Json), ["true"]);
        assert_eq!(parts("&'a str // borrowed", Language::Rust), ["// borrowed"]);
        assert!(parts("foo() 123 # abc", Language::Plain).is_empty());
    }

    #[test]
    fn m5_custom_editor_colors_inherit_defaults_and_keep_explicit_markup_independent() {
        let mut settings = Settings::default();
        let p = &mut settings.preferences;
        p.color_scheme = "Darcula".into();
        for (key, value) in [
            ("foreground", 0x000111),
            ("DEFAULT_FUNCTION_DECLARATION", 0xabc123),
            ("html.function", 0x123456),
            ("vcs.modified", 0x010203),
            ("ansiGreen", 0x456789),
        ] {
            assert!(p.scheme_colors.set("Darcula", key, value));
        }
        let active = Style::resolve(&settings, false);
        assert!(active.matches(&settings, false));
        assert!(!active.matches(&settings, true));
        let e = active.editor;
        assert_eq!(e.function, 0xabc123);
        assert_eq!(e.xml.function, 0xabc123);
        assert_eq!(e.custom.function, 0xabc123);
        assert_eq!(active.status.changed, 0x010203);
        assert_eq!(active.console.ansi[2], 0x456789);
        assert_eq!(active.console.fg, 0x000111);
        for (lang, color) in [(Language::Html, 0x123456), (Language::Xml, 0xabc123)] {
            let runs = language_spans("<foo id=\"test\">", e, lang);
            assert_eq!(runs[0].1.color, Some(rgb(color).into()));
        }
        settings.preferences.color_scheme = "Light".into();
        assert!(!active.matches(&settings, false));
        assert_eq!(Style::resolve(&settings, false).editor, Editor::from_name("Light"));
        settings.preferences.color_scheme = "Darcula".into();
        settings.preferences.scheme_colors.remove("Darcula", "html.function");
        assert_eq!(Style::resolve(&settings, true).editor.html.function, 0xabc123);
    }

    #[test]
    fn m5_preview_colors_use_character_boundaries() {
        let line = "fn 名字() { let 值 = \"👋\"; } // 说明";
        let items = language_spans(line, Editor::from_name("Islands Dark"), Language::Rust);
        assert_eq!(
            items.into_iter().map(|(r, _)| &line[r]).collect::<Vec<_>>(),
            ["fn", "名字", "let", "\"👋\"", "// 说明"]
        );
    }
}
