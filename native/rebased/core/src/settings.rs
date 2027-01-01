//! Plain-text settings and repository discovery for the Rebased app.
//!
//! The module uses the standard library only. A settings file holds one
//! `key=value` pair per line. Unknown keys are ignored, so a newer file does
//! not break an older build.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Current settings schema version.
pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BUNDLES: usize = 12;

/// Automatic project refresh after a build script changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BuildSync {
    pub enabled: bool,
    pub any: bool,
}

impl Default for BuildSync {
    fn default() -> Self {
        Self { enabled: true, any: false }
    }
}

impl BuildSync {
    fn parse(name: &str) -> Option<Self> {
        let (enabled, any) = match name {
            "external" => (true, false),
            "all" => (true, true),
            "off_external" => (false, false),
            "off_all" => (false, true),
            _ => return None,
        };
        Some(Self { enabled, any })
    }

    fn name(self) -> &'static str {
        match (self.enabled, self.any) {
            (true, false) => "external",
            (true, true) => "all",
            (false, false) => "off_external",
            (false, true) => "off_all",
        }
    }
}

/// The colour mode of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Follow the operating system appearance.
    #[default]
    System,
    /// Always use the light palette.
    Light,
    /// Always use the dark palette.
    Dark,
}

impl ThemeMode {
    /// The value stored in the settings file.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Parse a stored value. Unknown values fall back to the system mode.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    /// The next mode in the System, Light, Dark cycle.
    pub const fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum InspectionLevel {
    WeakWarning,
    #[default]
    Warning,
    Error,
}

impl InspectionLevel {
    pub const ALL: [Self; 3] = [Self::Error, Self::Warning, Self::WeakWarning];

    fn name(self) -> &'static str {
        match self {
            Self::WeakWarning => "weak_warning",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    fn parse(value: &str) -> Self {
        Self::ALL.into_iter().find(|level| level.name() == value).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MainMenu {
    #[default]
    Hamburger,
    Merged,
    Separate,
}

impl MainMenu {
    pub const ALL: [Self; 3] = [Self::Hamburger, Self::Merged, Self::Separate];

    pub fn name(self) -> &'static str {
        match self {
            Self::Hamburger => "UNDER_HAMBURGER_BUTTON",
            Self::Merged => "MERGED_WITH_MAIN_TOOLBAR",
            Self::Separate => "SEPARATE_TOOLBAR",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name().eq_ignore_ascii_case(value))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateMethod {
    #[default]
    BranchDefault,
    Merge,
    Rebase,
}

impl UpdateMethod {
    pub const ALL: [Self; 3] = [Self::BranchDefault, Self::Merge, Self::Rebase];

    pub fn name(self) -> &'static str {
        match self {
            Self::BranchDefault => "default",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FetchTags {
    #[default]
    Auto,
    Sync,
    Always,
    Never,
}

impl FetchTags {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Sync, Self::Always, Self::Never];

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Sync => "sync",
            Self::Always => "always",
            Self::Never => "never",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReviewState {
    #[default]
    All,
    Open,
    Closed,
    Merged,
}

impl ReviewState {
    pub const ALL: [Self; 4] = [Self::All, Self::Open, Self::Closed, Self::Merged];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| value == v.name())
    }
}

/// Per-scheme overrides. Deleting the last attribute restores the original record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemeColors(BTreeMap<String, BTreeMap<String, u32>>);

impl SchemeColors {
    pub fn get(&self, scheme: &str, key: &str) -> Option<u32> {
        self.0.get(scheme)?.get(key).copied()
    }

    pub fn modified(&self, scheme: &str) -> bool {
        self.0.contains_key(scheme)
    }

    pub fn set(&mut self, scheme: &str, key: &str, value: u32) -> bool {
        if scheme.is_empty()
            || scheme.trim() != scheme
            || !valid_name(scheme)
            || !(1..=64).contains(&key.len())
            || !key.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_'))
            || value > 0xffffff
            || (self.0.len() >= 32 && !self.0.contains_key(scheme))
        {
            return false;
        }
        let attributes = self.0.entry(scheme.into()).or_default();
        if attributes.len() >= 256 && !attributes.contains_key(key) {
            return false;
        }
        attributes.insert(key.into(), value);
        true
    }

    pub fn remove(&mut self, scheme: &str, key: &str) {
        if let Some(attributes) = self.0.get_mut(scheme) {
            attributes.remove(key);
            if attributes.is_empty() {
                self.clear(scheme);
            }
        }
    }

    pub fn clear(&mut self, scheme: &str) {
        self.0.remove(scheme);
    }

    fn parse(&mut self, record: &str) {
        if let Some((key, tail)) = record.split_once('=') {
            if let Some((rgb, scheme)) = tail.split_once('=') {
                if rgb.len() == 6 && rgb.bytes().all(|v| v.is_ascii_hexdigit()) {
                    if let Ok(value) = u32::from_str_radix(rgb, 16) {
                        self.set(scheme, key, value);
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontTarget {
    Editor,
    Console,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typeface {
    pub family: String,
    pub size: u8,
    pub spacing: u8,
    pub ligatures: bool,
    pub monospaced: bool,
}

impl Typeface {
    fn valid(&self) -> bool {
        valid_name(&self.family) && !self.family.trim().is_empty() && (8..=36).contains(&self.size) && (8..=24).contains(&self.spacing)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontOverride {
    pub enabled: bool,
    pub face: Typeface,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SchemeFonts {
    editor: BTreeMap<String, FontOverride>,
    console: BTreeMap<String, FontOverride>,
}

impl SchemeFonts {
    pub fn get(&self, scheme: &str, target: FontTarget) -> Option<&FontOverride> {
        match target {
            FontTarget::Editor => self.editor.get(scheme),
            FontTarget::Console => self.console.get(scheme),
        }
    }

    pub fn set(&mut self, scheme: &str, target: FontTarget, record: Option<FontOverride>) -> bool {
        if scheme.is_empty() || scheme.trim() != scheme || scheme.contains('=') || !valid_name(scheme) {
            return false;
        }
        let map = match target {
            FontTarget::Editor => &mut self.editor,
            FontTarget::Console => &mut self.console,
        };
        if let Some(record) = record {
            if !record.face.valid() || (map.len() >= 32 && !map.contains_key(scheme)) {
                return false;
            }
            map.insert(scheme.to_owned(), record);
        } else {
            map.remove(scheme);
        }
        true
    }

    fn parse(&mut self, target: FontTarget, text: &str) -> Option<()> {
        let mut fields = text.splitn(7, '=');
        let enabled = fields.next()?.parse().ok()?;
        let size = fields.next()?.parse().ok()?;
        let spacing = fields.next()?.parse().ok()?;
        let ligatures = fields.next()?.parse().ok()?;
        let monospaced = fields.next()?.parse().ok()?;
        let scheme = fields.next()?;
        let family = fields.next()?.to_owned();
        self.set(
            scheme,
            target,
            Some(FontOverride {
                enabled,
                face: Typeface {
                    family,
                    size,
                    spacing,
                    ligatures,
                    monospaced,
                },
            }),
        )
        .then_some(())
    }
}

/// Control when a Diff editor can be a Back or Forward destination.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffHistory {
    Always,
    #[default]
    OnlyIfOpen,
    Never,
}

impl DiffHistory {
    pub const ALL: [Self; 3] = [Self::Always, Self::OnlyIfOpen, Self::Never];

    fn name(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::OnlyIfOpen => "only_if_open",
            Self::Never => "never",
        }
    }
}

/// Whitespace rules for comparing the displayed revisions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffIgnore {
    #[default]
    None,
    Trim,
    Whitespaces,
    EmptyLines,
}

impl DiffIgnore {
    pub const ALL: [Self; 4] = [Self::None, Self::Trim, Self::Whitespaces, Self::EmptyLines];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Trim => "trim",
            Self::Whitespaces => "whitespaces",
            Self::EmptyLines => "empty_lines",
        }
    }
}

/// The detail level used for highlighting a text change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffHighlight {
    Lines,
    #[default]
    Words,
    Split,
    Characters,
    Off,
}

impl DiffHighlight {
    pub const ALL: [Self; 5] = [Self::Lines, Self::Words, Self::Split, Self::Characters, Self::Off];

    pub fn name(self) -> &'static str {
        match self {
            Self::Lines => "lines",
            Self::Words => "words",
            Self::Split => "split",
            Self::Characters => "characters",
            Self::Off => "off",
        }
    }
}

/// Options for one diff location. Missing number preferences follow the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffOptions {
    pub ignore: DiffIgnore,
    pub highlight: DiffHighlight,
    pub unified: bool,
    pub sync: bool,
    pub expand: bool,
    pub context: Option<u8>,
    pub numbers: Option<bool>,
    pub whitespace: bool,
    pub wrap: bool,
    pub guides: bool,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            ignore: DiffIgnore::default(),
            highlight: DiffHighlight::default(),
            unified: false,
            sync: true,
            expand: true,
            context: Some(4),
            numbers: None,
            whitespace: false,
            wrap: false,
            guides: false,
        }
    }
}

impl DiffOptions {
    fn parse_field(&mut self, key: &str, value: &str) {
        let flag = match key {
            "ignore" => {
                self.ignore = DiffIgnore::ALL.into_iter().find(|mode| mode.name() == value).unwrap_or_default();
                return;
            }
            "highlight" => {
                self.highlight = DiffHighlight::ALL
                    .into_iter()
                    .find(|mode| *mode != DiffHighlight::Off && mode.name() == value)
                    .unwrap_or_default();
                return;
            }
            "unified" => &mut self.unified,
            "sync" => &mut self.sync,
            "expand" => &mut self.expand,
            "whitespace" => &mut self.whitespace,
            "wrap" => &mut self.wrap,
            "guides" => &mut self.guides,
            "numbers" => {
                self.numbers = value.parse().ok();
                return;
            }
            "context" => {
                self.context = match value.parse::<i16>() {
                    Ok(-1) => None,
                    Ok(lines @ 0..=100) => Some(lines as u8),
                    _ => self.context,
                };
                return;
            }
            _ => return,
        };
        *flag = value.parse().unwrap_or(*flag);
    }

    fn render(&self, place: &str, text: &mut String) {
        use std::fmt::Write;
        for (key, flag) in [
            ("unified", self.unified),
            ("sync", self.sync),
            ("expand", self.expand),
            ("whitespace", self.whitespace),
            ("wrap", self.wrap),
            ("guides", self.guides),
        ] {
            let _ = writeln!(text, "{place}_{key}={flag}");
        }
        if let Some(numbers) = self.numbers {
            let _ = writeln!(text, "{place}_numbers={numbers}");
        }
        let _ = writeln!(text, "{place}_context={}", self.context.map_or(-1, i16::from));
        let _ = writeln!(text, "{place}_ignore={}", self.ignore.name());
        if self.highlight != DiffHighlight::Off {
            let _ = writeln!(text, "{place}_highlight={}", self.highlight.name());
        }
    }
}

/// Display and workspace preferences. Empty names select the current theme defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    pub theme_id: String,
    pub color_scheme: String,
    pub scheme_colors: SchemeColors,
    pub scheme_fonts: SchemeFonts,
    pub main_menu: MainMenu,
    pub ui_font: String,
    pub editor_font: String,
    pub ui_size: u8,
    pub editor_size: u8,
    pub line_spacing: u8,
    pub tab_size: u8,
    pub subject_limit: u8,
    pub body_limit: u8,
    pub custom_font: bool,
    pub compact: bool,
    pub separate_background: bool,
    pub full_path: bool,
    pub project_colors: bool,
    pub keep_popups: bool,
    pub alt_drag: bool,
    pub smooth_scrolling: bool,
    pub contrast_scrollbars: bool,
    pub red_green_support: bool,
    pub control_mnemonics: bool,
    pub menu_mnemonics: bool,
    pub menu_icons: bool,
    pub keymap: crate::keymap::Keymap,
    pub git_executable: String,
    pub update_method: UpdateMethod,
    pub fetch_tags: FetchTags,
    pub quick_name: String,
    pub quick_actions: Vec<String>,
    pub presentation: bool,
    pub presentation_seconds: u8,
    pub presentation_size: u8,
    pub presentation_position: u8,
    pub tree_guides: bool,
    pub single_click: bool,
    pub image_chessboard: bool,
    pub image_grid: bool,
    pub show_hidden: bool,
    pub line_numbers: bool,
    pub change_diff: DiffOptions,
    pub log_diff: DiffOptions,
    pub align_changes: bool,
    pub diff_next_file: bool,
    pub diff_history: DiffHistory,
    pub merge_gutter: bool,
    pub ligatures: bool,
    pub monospaced: bool,
    pub soft_wrap: bool,
    pub reader_mode: bool,
    pub reader_ligatures: bool,
    pub reader_line_spacing: bool,
    pub indent_guides: bool,
    pub hard_tabs: bool,
    pub auto_close_pairs: bool,
    pub smart_indent: bool,
    pub highlight_line: bool,
    pub whitespace: bool,
    pub highlight_syntax: bool,
    pub show_unversioned: bool,
    pub group_changes: bool,
    pub check_blank: bool,
    pub check_subject: bool,
    pub check_body: bool,
    pub blank_severity: InspectionLevel,
    pub subject_severity: InspectionLevel,
    pub body_severity: InspectionLevel,
    pub clear_initial: bool,
    pub commit_dialog: bool,
    pub log_refs: bool,
    pub log_first_ref: bool,
    pub log_tag_names: bool,
    pub log_committer_time: bool,
    pub log_refs_left: bool,
    pub log_merge_parents: bool,
    pub log_preview: bool,
    pub log_preview_right: bool,
    pub log_details: bool,
    pub log_author: bool,
    pub log_date: bool,
    pub log_hash: bool,
    pub log_issue_delay: u16,
    pub log_issue_hover: bool,
    pub log_signature: bool,
    pub log_branches: bool,
    pub log_tool_branches: bool,
    pub show_status_bar: bool,
    pub show_toolbars: bool,
    pub locations: crate::locations::Locations,
    pub terminal_directory: String,
    pub textmate_enabled: bool,
    pub textmate_disabled: std::collections::BTreeSet<String>,
    pub textmate_bundles: std::collections::BTreeMap<PathBuf, bool>,
    pub languages: crate::language::Languages,
    pub build_sync: std::collections::BTreeMap<PathBuf, BuildSync>,
    pub reset_modes: std::collections::BTreeMap<PathBuf, crate::write_ops::ResetMode>,
    pub terminal_enabled: bool,
    pub github_enabled: bool,
    pub gitlab_enabled: bool,
    pub required_plugins: std::collections::BTreeMap<PathBuf, std::collections::BTreeSet<String>>,
    pub terminal_scrollback: u16,
    pub terminal_scroll_on_input: bool,
    pub terminal_block_cursor: bool,
    pub terminal_powershell: bool,
    pub notification_badge: bool,
    pub notify_vcs_status: bool,
    pub confirm_stash_drop: bool,
    pub confirm_shelf_delete: bool,
    pub shelf_keep_changes: bool,
    pub shelf_stage: bool,
    pub github_state: ReviewState,
    pub gitlab_state: ReviewState,
    pub github_limit: u8,
    pub gitlab_limit: u8,
    pub github_diff: bool,
    pub ignored_names: String,
    pub search_scope: String,
    pub new_utf8_bom: bool,
    pub template_enabled: bool,
    pub template_crlf: bool,
    pub template_files: String,
    pub template_body: String,
    pub issue_hash: bool,
    pub issue_mr: bool,
    pub issue_keys: bool,
    pub issue_open: bool,
    pub live_enabled: bool,
    pub live_key: String,
    pub live_body: String,
    pub live_files: String,
    pub emmet_enabled: bool,
    pub emmet_self_close: bool,
    pub emmet_files: String,
    pub inlay_templates: bool,
    pub inlay_types: bool,
    pub intent_case: bool,
    pub intent_quote: bool,
    pub intent_comment: bool,
    pub intent_duplicate: bool,
    pub show_file_colors: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme_id: "".into(),
            color_scheme: "".into(),
            scheme_colors: SchemeColors::default(),
            scheme_fonts: Default::default(),
            main_menu: MainMenu::default(),
            ui_font: "".into(),
            editor_font: "JetBrains Mono".into(),
            ui_size: 12,
            editor_size: 13,
            line_spacing: 12,
            tab_size: 4,
            subject_limit: 72,
            body_limit: 72,
            custom_font: false,
            compact: false,
            separate_background: false,
            full_path: false,
            project_colors: true,
            keep_popups: true,
            alt_drag: false,
            smooth_scrolling: true,
            contrast_scrollbars: false,
            red_green_support: false,
            control_mnemonics: true,
            menu_mnemonics: true,
            menu_icons: true,
            keymap: Default::default(),
            git_executable: String::new(),
            update_method: Default::default(),
            fetch_tags: Default::default(),
            quick_name: String::new(),
            quick_actions: ["project", "commit", "log", "branches", "terminal", "settings"]
                .map(String::from)
                .to_vec(),
            presentation: false,
            presentation_seconds: 4,
            presentation_size: 1,
            presentation_position: 4,
            tree_guides: false,
            single_click: false,
            image_chessboard: false,
            image_grid: false,
            show_hidden: false,
            line_numbers: true,
            change_diff: DiffOptions::default(),
            log_diff: DiffOptions::default(),
            align_changes: false,
            diff_next_file: true,
            diff_history: DiffHistory::default(),
            merge_gutter: true,
            ligatures: false,
            monospaced: false,
            soft_wrap: false,
            reader_mode: false,
            reader_ligatures: false,
            reader_line_spacing: false,
            indent_guides: true,
            hard_tabs: false,
            auto_close_pairs: true,
            smart_indent: true,
            highlight_line: true,
            whitespace: false,
            highlight_syntax: true,
            show_unversioned: true,
            group_changes: false,
            check_blank: false,
            check_subject: false,
            check_body: false,
            blank_severity: InspectionLevel::Warning,
            subject_severity: InspectionLevel::Warning,
            body_severity: InspectionLevel::Warning,
            clear_initial: true,
            commit_dialog: false,
            log_refs: true,
            log_first_ref: true,
            log_tag_names: false,
            log_committer_time: false,
            log_refs_left: false,
            log_merge_parents: false,
            log_preview: false,
            log_preview_right: false,
            log_details: true,
            log_author: true,
            log_date: true,
            log_hash: false,
            log_issue_delay: 500,
            log_issue_hover: true,
            log_signature: false,
            log_branches: false,
            log_tool_branches: true,
            show_status_bar: true,
            show_toolbars: true,
            locations: Default::default(),
            terminal_directory: String::new(),
            textmate_enabled: true,
            textmate_disabled: Default::default(),
            textmate_bundles: Default::default(),
            languages: Default::default(),
            build_sync: Default::default(),
            reset_modes: Default::default(),
            terminal_enabled: true,
            github_enabled: true,
            gitlab_enabled: true,
            required_plugins: Default::default(),
            terminal_scrollback: 2000,
            terminal_scroll_on_input: true,
            terminal_block_cursor: false,
            terminal_powershell: false,
            notification_badge: true,
            notify_vcs_status: true,
            confirm_stash_drop: true,
            confirm_shelf_delete: true,
            shelf_keep_changes: false,
            shelf_stage: true,
            github_state: ReviewState::All,
            gitlab_state: ReviewState::All,
            github_limit: 50,
            gitlab_limit: 50,
            github_diff: false,
            ignored_names: String::new(),
            search_scope: String::new(),
            new_utf8_bom: false,
            template_enabled: false,
            template_crlf: false,
            template_files: "*.md".into(),
            template_body: r"# ${NAME}\n".into(),
            issue_hash: true,
            issue_mr: true,
            issue_keys: true,
            issue_open: false,
            live_enabled: true,
            live_key: "todo".into(),
            live_body: "TODO: $END$".into(),
            live_files: String::new(),
            emmet_enabled: true,
            emmet_self_close: false,
            emmet_files: "*.html;*.htm;*.xhtml;*.vue".into(),
            inlay_templates: true,
            inlay_types: false,
            intent_case: true,
            intent_quote: true,
            intent_comment: true,
            intent_duplicate: true,
            show_file_colors: true,
        }
    }
}

impl Preferences {
    pub fn indent_unit(&self) -> String {
        if self.hard_tabs {
            "\t".into()
        } else {
            " ".repeat(self.tab_size as usize)
        }
    }

    pub fn default_face(&self) -> Typeface {
        Typeface {
            family: if self.editor_font.is_empty() {
                "JetBrains Mono".into()
            } else {
                self.editor_font.clone()
            },
            size: self.editor_size,
            spacing: self.line_spacing,
            ligatures: self.ligatures,
            monospaced: self.monospaced,
        }
    }

    pub fn effective_face(&self, scheme: &str, target: FontTarget) -> Typeface {
        if let Some(record) = self.scheme_fonts.get(scheme, target).filter(|v| v.enabled) {
            return record.face.clone();
        }
        match target {
            FontTarget::Editor => self.default_face(),
            FontTarget::Console => self.effective_face(scheme, FontTarget::Editor),
        }
    }

    pub fn file_masks(&self) -> crate::file_masks::FileMasks {
        crate::file_masks::FileMasks::new(&self.ignored_names, &self.search_scope)
    }

    fn parse_field(&mut self, key: &str, value: &str) {
        let value = if matches!(key, "template_body" | "live_body") {
            value
        } else {
            value.trim()
        };
        match key {
            "theme_id" if valid_name(value) => self.theme_id = value.to_owned(),
            "color_scheme" if valid_name(value) => self.color_scheme = value.to_owned(),
            "scheme_rgb" => self.scheme_colors.parse(value),
            "scheme_font" => {
                self.scheme_fonts.parse(FontTarget::Editor, value);
            }
            "console_font" => {
                self.scheme_fonts.parse(FontTarget::Console, value);
            }
            "main_menu" => self.main_menu = MainMenu::parse(value).unwrap_or_default(),
            "ui_font" if valid_name(value) => self.ui_font = value.to_owned(),
            "editor_font" if valid_name(value) => self.editor_font = value.to_owned(),
            "ui_size" => self.ui_size = value.parse::<u8>().unwrap_or(self.ui_size).clamp(10, 24),
            "editor_size" => self.editor_size = value.parse::<u8>().unwrap_or(self.editor_size).clamp(8, 36),
            "line_spacing" => self.line_spacing = value.parse::<u8>().unwrap_or(self.line_spacing).clamp(8, 24),
            "tab_size" => self.tab_size = value.parse::<u8>().unwrap_or(self.tab_size).clamp(1, 8),
            "subject_limit" => self.subject_limit = value.parse::<u8>().unwrap_or(self.subject_limit).clamp(20, 160),
            "body_limit" => self.body_limit = value.parse::<u8>().unwrap_or(self.body_limit).clamp(20, 160),
            "custom_font" => self.custom_font = value.parse().unwrap_or(self.custom_font),
            "compact" => self.compact = value.parse().unwrap_or(self.compact),
            "separate_background" => self.separate_background = value.parse().unwrap_or(self.separate_background),
            "full_path" => self.full_path = value.parse().unwrap_or(self.full_path),
            "project_colors" => self.project_colors = value.parse().unwrap_or(self.project_colors),
            "keep_popups" => self.keep_popups = value.parse().unwrap_or(self.keep_popups),
            "alt_drag" => self.alt_drag = value.parse().unwrap_or(self.alt_drag),
            "smooth_scrolling" => self.smooth_scrolling = value.parse().unwrap_or(self.smooth_scrolling),
            "contrast_scrollbars" => self.contrast_scrollbars = value.parse().unwrap_or(self.contrast_scrollbars),
            "red_green_support" => self.red_green_support = value.parse().unwrap_or(self.red_green_support),
            "control_mnemonics" => self.control_mnemonics = value.parse().unwrap_or(self.control_mnemonics),
            "menu_mnemonics" => self.menu_mnemonics = value.parse().unwrap_or(self.menu_mnemonics),
            "shortcut" => {
                if let Some((id, text)) = value.split_once('=') {
                    self.keymap.assign(id, text, true);
                }
            }
            "git_executable" if valid_input(value) => self.git_executable = value.to_owned(),
            "update_method" => {
                if let Some(method) = UpdateMethod::ALL.into_iter().find(|method| method.name() == value) {
                    self.update_method = method;
                }
            }
            "fetch_tags" => {
                if let Some(mode) = FetchTags::ALL.into_iter().find(|mode| mode.name() == value) {
                    self.fetch_tags = mode;
                }
            }
            "quick_name" if valid_input(value) => self.quick_name = value.to_owned(),
            "quick_actions" => {
                let mut actions = Vec::new();
                for id in value.split(',').filter(|id| valid_action(id)) {
                    if !actions.iter().any(|action| action == id) {
                        actions.push(id.to_owned());
                        if actions.len() == 12 {
                            break;
                        }
                    }
                }
                self.quick_actions = actions;
            }
            "presentation" => self.presentation = value.parse().unwrap_or(self.presentation),
            "presentation_seconds" => self.presentation_seconds = value.parse::<u8>().unwrap_or(self.presentation_seconds).clamp(1, 10),
            "presentation_size" => self.presentation_size = value.parse::<u8>().ok().filter(|v| *v < 3).unwrap_or(self.presentation_size),
            "presentation_position" => {
                self.presentation_position = value.parse::<u8>().ok().filter(|v| *v < 6).unwrap_or(self.presentation_position)
            }
            "menu_icons" => self.menu_icons = value.parse().unwrap_or(self.menu_icons),
            "tree_guides" => self.tree_guides = value.parse().unwrap_or(self.tree_guides),
            "single_click" => self.single_click = value.parse().unwrap_or(self.single_click),
            "image_chessboard" => self.image_chessboard = value.parse().unwrap_or(self.image_chessboard),
            "image_grid" => self.image_grid = value.parse().unwrap_or(self.image_grid),
            "show_hidden" => self.show_hidden = value.parse().unwrap_or(self.show_hidden),
            "line_numbers" => self.line_numbers = value.parse().unwrap_or(self.line_numbers),
            "align_changes" => self.align_changes = value.parse().unwrap_or(self.align_changes),
            "diff_next_file" => self.diff_next_file = value.parse().unwrap_or(self.diff_next_file),
            "merge_gutter" => self.merge_gutter = value.parse().unwrap_or(self.merge_gutter),
            "diff_history" => {
                if let Some(mode) = DiffHistory::ALL.into_iter().find(|mode| mode.name() == value) {
                    self.diff_history = mode;
                }
            }
            _ if key.starts_with("change_diff_") => self.change_diff.parse_field(&key["change_diff_".len()..], value),
            _ if key.starts_with("log_diff_") => self.log_diff.parse_field(&key["log_diff_".len()..], value),
            "ligatures" => self.ligatures = value.parse().unwrap_or(self.ligatures),
            "monospaced" => self.monospaced = value.parse().unwrap_or(self.monospaced),
            "soft_wrap" => self.soft_wrap = value.parse().unwrap_or(self.soft_wrap),
            "reader_mode" => self.reader_mode = value.parse().unwrap_or(self.reader_mode),
            "reader_ligatures" => self.reader_ligatures = value.parse().unwrap_or(self.reader_ligatures),
            "reader_line_spacing" => self.reader_line_spacing = value.parse().unwrap_or(self.reader_line_spacing),
            "indent_guides" => self.indent_guides = value.parse().unwrap_or(self.indent_guides),
            "hard_tabs" => self.hard_tabs = value.parse().unwrap_or(self.hard_tabs),
            "auto_close_pairs" => self.auto_close_pairs = value.parse().unwrap_or(self.auto_close_pairs),
            "smart_indent" => self.smart_indent = value.parse().unwrap_or(self.smart_indent),
            "highlight_line" => self.highlight_line = value.parse().unwrap_or(self.highlight_line),
            "whitespace" => self.whitespace = value.parse().unwrap_or(self.whitespace),
            "highlight_syntax" => self.highlight_syntax = value.parse().unwrap_or(self.highlight_syntax),
            "show_unversioned" => self.show_unversioned = value.parse().unwrap_or(self.show_unversioned),
            "group_changes" => self.group_changes = value.parse().unwrap_or(self.group_changes),
            "check_blank" => self.check_blank = value.parse().unwrap_or(self.check_blank),
            "check_subject" => self.check_subject = value.parse().unwrap_or(self.check_subject),
            "check_body" => self.check_body = value.parse().unwrap_or(self.check_body),
            "blank_severity" => self.blank_severity = InspectionLevel::parse(value),
            "subject_severity" => self.subject_severity = InspectionLevel::parse(value),
            "body_severity" => self.body_severity = InspectionLevel::parse(value),
            "clear_initial" => self.clear_initial = value.parse().unwrap_or(self.clear_initial),
            "commit_dialog" => self.commit_dialog = value.parse().unwrap_or(self.commit_dialog),
            "log_refs" => self.log_refs = value.parse().unwrap_or(self.log_refs),
            "log_first_ref" => self.log_first_ref = value.parse().unwrap_or(self.log_first_ref),
            "log_tag_names" => self.log_tag_names = value.parse().unwrap_or(self.log_tag_names),
            "log_committer_time" => self.log_committer_time = value.parse().unwrap_or(self.log_committer_time),
            "log_refs_left" => self.log_refs_left = value.parse().unwrap_or(self.log_refs_left),
            "log_merge_parents" => self.log_merge_parents = value.parse().unwrap_or(self.log_merge_parents),
            "log_preview" => self.log_preview = value.parse().unwrap_or(self.log_preview),
            "log_preview_right" => self.log_preview_right = value.parse().unwrap_or(self.log_preview_right),
            "log_details" => self.log_details = value.parse().unwrap_or(self.log_details),
            "log_author" => self.log_author = value.parse().unwrap_or(self.log_author),
            "log_date" => self.log_date = value.parse().unwrap_or(self.log_date),
            "log_hash" => self.log_hash = value.parse().unwrap_or(self.log_hash),
            "log_issue_delay" => self.log_issue_delay = value.parse::<u16>().unwrap_or(self.log_issue_delay).min(2500),
            "log_issue_hover" => self.log_issue_hover = value.parse().unwrap_or(self.log_issue_hover),
            "log_signature" => self.log_signature = value.parse().unwrap_or(self.log_signature),
            "log_branches" => self.log_branches = value.parse().unwrap_or(self.log_branches),
            "log_tool_branches" => self.log_tool_branches = value.parse().unwrap_or(self.log_tool_branches),
            "show_status_bar" => self.show_status_bar = value.parse().unwrap_or(self.show_status_bar),
            "show_toolbars" => self.show_toolbars = value.parse().unwrap_or(self.show_toolbars),
            "terminal_enabled" => self.terminal_enabled = value.parse().unwrap_or(self.terminal_enabled),
            "github_enabled" => self.github_enabled = value.parse().unwrap_or(self.github_enabled),
            "gitlab_enabled" => self.gitlab_enabled = value.parse().unwrap_or(self.gitlab_enabled),
            "textmate_enabled" => self.textmate_enabled = value.parse().unwrap_or(self.textmate_enabled),
            "textmate_disabled" => {
                self.textmate_disabled = value
                    .split(',')
                    .filter(|id| valid_plugin_id(id))
                    .take(32)
                    .map(str::to_owned)
                    .collect();
            }
            "textmate_bundle" => {
                if let Some((flag, path)) = value.split_once('=') {
                    let path = Path::new(path);
                    if let Ok(enable) = flag.parse::<bool>() {
                        if crate::language::Languages::valid_path(path)
                            && (self.textmate_bundles.len() < MAX_BUNDLES || self.textmate_bundles.contains_key(path))
                        {
                            self.textmate_bundles.insert(path.into(), enable);
                        }
                    }
                }
            }
            "template_language" => {
                if let Some((id, path)) = value.split_once('=') {
                    if let Some(lang) =
                        crate::language::Language::parse(id).filter(|_| crate::language::Languages::valid_path(Path::new(path)))
                    {
                        self.languages.0.insert(path.into(), lang);
                    }
                }
            }
            "reset_mode" => {
                if let Some((name, path)) = value.split_once('=') {
                    if let Some(mode) = crate::write_ops::ResetMode::ALL
                        .into_iter()
                        .find(|mode| mode.name() == name && crate::locations::valid_folder(Path::new(path)))
                    {
                        self.reset_modes.insert(path.into(), mode);
                    }
                }
            }
            "build_sync" => {
                if let Some((name, path)) = value.split_once('=') {
                    if let Some(policy) = BuildSync::parse(name).filter(|_| crate::locations::valid_folder(Path::new(path))) {
                        self.build_sync.insert(path.into(), policy);
                    }
                }
            }
            "required_plugin" => {
                if let Some((id, path)) = value.split_once('=') {
                    if valid_plugin_id(id) && crate::locations::valid_folder(Path::new(path)) {
                        self.required_plugins.entry(path.into()).or_default().insert(id.into());
                    }
                }
            }
            "path_variable" => {
                if let Some((name, path)) = value.split_once('=') {
                    if crate::locations::valid_variable(name) && crate::locations::valid_folder(Path::new(path)) {
                        self.locations.variables.insert(name.to_owned(), path.into());
                    }
                }
            }
            "trusted_location" if crate::locations::valid_folder(Path::new(value)) => {
                self.locations.trusted.insert(value.into());
            }
            "terminal_directory" if valid_input(value) => self.terminal_directory = value.to_owned(),
            "terminal_scrollback" => self.terminal_scrollback = value.parse::<u16>().unwrap_or(self.terminal_scrollback).clamp(100, 10000),
            "terminal_scroll_on_input" => self.terminal_scroll_on_input = value.parse().unwrap_or(self.terminal_scroll_on_input),
            "terminal_block_cursor" => self.terminal_block_cursor = value.parse().unwrap_or(self.terminal_block_cursor),
            "terminal_powershell" => self.terminal_powershell = value.parse().unwrap_or(self.terminal_powershell),
            "notification_badge" => self.notification_badge = value.parse().unwrap_or(self.notification_badge),
            "notify_vcs_status" => self.notify_vcs_status = value.parse().unwrap_or(self.notify_vcs_status),
            "confirm_stash_drop" => self.confirm_stash_drop = value.parse().unwrap_or(self.confirm_stash_drop),
            "confirm_shelf_delete" => self.confirm_shelf_delete = value.parse().unwrap_or(self.confirm_shelf_delete),
            "shelf_keep_changes" => self.shelf_keep_changes = value.parse().unwrap_or(self.shelf_keep_changes),
            "shelf_stage" => self.shelf_stage = value.parse().unwrap_or(self.shelf_stage),
            "github_state" => self.github_state = ReviewState::parse(value).unwrap_or(self.github_state),
            "gitlab_state" => self.gitlab_state = ReviewState::parse(value).unwrap_or(self.gitlab_state),
            "github_limit" => self.github_limit = value.parse::<u8>().unwrap_or(self.github_limit).clamp(1, 100),
            "gitlab_limit" => self.gitlab_limit = value.parse::<u8>().unwrap_or(self.gitlab_limit).clamp(1, 100),
            "github_diff" => self.github_diff = value.parse().unwrap_or(self.github_diff),
            "ignored_names" => {
                self.ignored_names = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.ignored_names.clone()
                }
            }
            "search_scope" => {
                self.search_scope = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.search_scope.clone()
                }
            }
            "new_utf8_bom" => self.new_utf8_bom = value.parse().unwrap_or(self.new_utf8_bom),
            "template_enabled" => self.template_enabled = value.parse().unwrap_or(self.template_enabled),
            "template_crlf" => self.template_crlf = value.parse().unwrap_or(self.template_crlf),
            "template_files" => {
                self.template_files = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.template_files.clone()
                }
            }
            "template_body" => {
                self.template_body = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.template_body.clone()
                }
            }
            "issue_hash" => self.issue_hash = value.parse().unwrap_or(self.issue_hash),
            "issue_mr" => self.issue_mr = value.parse().unwrap_or(self.issue_mr),
            "issue_keys" => self.issue_keys = value.parse().unwrap_or(self.issue_keys),
            "issue_open" => self.issue_open = value.parse().unwrap_or(self.issue_open),
            "live_enabled" => self.live_enabled = value.parse().unwrap_or(self.live_enabled),
            "live_key" => {
                self.live_key = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.live_key.clone()
                }
            }
            "live_body" => {
                self.live_body = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.live_body.clone()
                }
            }
            "live_files" => {
                self.live_files = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.live_files.clone()
                }
            }
            "emmet_enabled" => self.emmet_enabled = value.parse().unwrap_or(self.emmet_enabled),
            "emmet_self_close" => self.emmet_self_close = value.parse().unwrap_or(self.emmet_self_close),
            "emmet_files" => {
                self.emmet_files = if valid_input(value) {
                    value.to_owned()
                } else {
                    self.emmet_files.clone()
                }
            }
            "inlay_templates" => self.inlay_templates = value.parse().unwrap_or(self.inlay_templates),
            "inlay_types" => self.inlay_types = value.parse().unwrap_or(self.inlay_types),
            "intent_case" => self.intent_case = value.parse().unwrap_or(self.intent_case),
            "intent_quote" => self.intent_quote = value.parse().unwrap_or(self.intent_quote),
            "intent_comment" => self.intent_comment = value.parse().unwrap_or(self.intent_comment),
            "intent_duplicate" => self.intent_duplicate = value.parse().unwrap_or(self.intent_duplicate),
            "show_file_colors" => self.show_file_colors = value.parse().unwrap_or(self.show_file_colors),
            _ => {}
        }
    }

    fn render(&self, text: &mut String) {
        use std::fmt::Write;
        let _ = writeln!(text, "theme_id={}", self.theme_id);
        let _ = writeln!(text, "color_scheme={}", self.color_scheme);
        for (key, map) in [
            ("scheme_font", &self.scheme_fonts.editor),
            ("console_font", &self.scheme_fonts.console),
        ] {
            for (scheme, record) in map {
                let f = &record.face;
                let _ = writeln!(
                    text,
                    "{key}={}={}={}={}={}={scheme}={}",
                    record.enabled, f.size, f.spacing, f.ligatures, f.monospaced, f.family
                );
            }
        }
        for (scheme, attributes) in &self.scheme_colors.0 {
            for (key, rgb) in attributes {
                let _ = writeln!(text, "scheme_rgb={key}={rgb:06X}={scheme}");
            }
        }
        let _ = writeln!(text, "main_menu={}", self.main_menu.name());
        let _ = writeln!(text, "ui_font={}", self.ui_font);
        let _ = writeln!(text, "editor_font={}", self.editor_font);
        let _ = writeln!(text, "ui_size={}", self.ui_size);
        let _ = writeln!(text, "editor_size={}", self.editor_size);
        let _ = writeln!(text, "line_spacing={}", self.line_spacing);
        let _ = writeln!(text, "tab_size={}", self.tab_size);
        let _ = writeln!(text, "subject_limit={}", self.subject_limit);
        let _ = writeln!(text, "body_limit={}", self.body_limit);
        let _ = writeln!(text, "custom_font={}", self.custom_font);
        let _ = writeln!(text, "compact={}", self.compact);
        let _ = writeln!(text, "separate_background={}", self.separate_background);
        let _ = writeln!(text, "full_path={}", self.full_path);
        let _ = writeln!(text, "project_colors={}", self.project_colors);
        let _ = writeln!(text, "keep_popups={}", self.keep_popups);
        let _ = writeln!(text, "alt_drag={}", self.alt_drag);
        let _ = writeln!(text, "smooth_scrolling={}", self.smooth_scrolling);
        let _ = writeln!(text, "contrast_scrollbars={}", self.contrast_scrollbars);
        let _ = writeln!(text, "red_green_support={}", self.red_green_support);
        let _ = writeln!(text, "control_mnemonics={}", self.control_mnemonics);
        let _ = writeln!(text, "menu_mnemonics={}", self.menu_mnemonics);
        let _ = writeln!(text, "menu_icons={}", self.menu_icons);
        for (id, shortcut) in self.keymap.overrides() {
            let _ = writeln!(text, "shortcut={id}={shortcut}");
        }
        let _ = writeln!(text, "git_executable={}", self.git_executable);
        let _ = writeln!(text, "update_method={}", self.update_method.name());
        let _ = writeln!(text, "fetch_tags={}", self.fetch_tags.name());
        let _ = writeln!(text, "quick_name={}", self.quick_name);
        let _ = writeln!(text, "quick_actions={}", self.quick_actions.join(","));
        let _ = writeln!(text, "presentation={}", self.presentation);
        let _ = writeln!(text, "presentation_seconds={}", self.presentation_seconds);
        let _ = writeln!(text, "presentation_size={}", self.presentation_size);
        let _ = writeln!(text, "presentation_position={}", self.presentation_position);
        let _ = writeln!(text, "tree_guides={}", self.tree_guides);
        let _ = writeln!(text, "single_click={}", self.single_click);
        let _ = writeln!(text, "image_chessboard={}", self.image_chessboard);
        let _ = writeln!(text, "image_grid={}", self.image_grid);
        let _ = writeln!(text, "show_hidden={}", self.show_hidden);
        let _ = writeln!(text, "line_numbers={}", self.line_numbers);
        self.change_diff.render("change_diff", text);
        self.log_diff.render("log_diff", text);
        let _ = writeln!(text, "align_changes={}", self.align_changes);
        let _ = writeln!(text, "diff_next_file={}", self.diff_next_file);
        let _ = writeln!(text, "diff_history={}", self.diff_history.name());
        let _ = writeln!(text, "merge_gutter={}", self.merge_gutter);
        let _ = writeln!(text, "ligatures={}", self.ligatures);
        let _ = writeln!(text, "monospaced={}", self.monospaced);
        let _ = writeln!(text, "soft_wrap={}", self.soft_wrap);
        let _ = writeln!(text, "reader_mode={}", self.reader_mode);
        let _ = writeln!(text, "reader_ligatures={}", self.reader_ligatures);
        let _ = writeln!(text, "reader_line_spacing={}", self.reader_line_spacing);
        let _ = writeln!(text, "indent_guides={}", self.indent_guides);
        let _ = writeln!(text, "hard_tabs={}", self.hard_tabs);
        let _ = writeln!(text, "auto_close_pairs={}", self.auto_close_pairs);
        let _ = writeln!(text, "smart_indent={}", self.smart_indent);
        let _ = writeln!(text, "highlight_line={}", self.highlight_line);
        let _ = writeln!(text, "whitespace={}", self.whitespace);
        let _ = writeln!(text, "highlight_syntax={}", self.highlight_syntax);
        let _ = writeln!(text, "show_unversioned={}", self.show_unversioned);
        let _ = writeln!(text, "group_changes={}", self.group_changes);
        let _ = writeln!(text, "check_blank={}", self.check_blank);
        let _ = writeln!(text, "check_subject={}", self.check_subject);
        let _ = writeln!(text, "check_body={}", self.check_body);
        let _ = writeln!(text, "blank_severity={}", self.blank_severity.name());
        let _ = writeln!(text, "subject_severity={}", self.subject_severity.name());
        let _ = writeln!(text, "body_severity={}", self.body_severity.name());
        let _ = writeln!(text, "clear_initial={}", self.clear_initial);
        let _ = writeln!(text, "commit_dialog={}", self.commit_dialog);
        let _ = writeln!(text, "log_refs={}", self.log_refs);
        let _ = writeln!(text, "log_first_ref={}", self.log_first_ref);
        let _ = writeln!(text, "log_tag_names={}", self.log_tag_names);
        let _ = writeln!(text, "log_committer_time={}", self.log_committer_time);
        let _ = writeln!(text, "log_refs_left={}", self.log_refs_left);
        let _ = writeln!(text, "log_merge_parents={}", self.log_merge_parents);
        let _ = writeln!(text, "log_preview={}", self.log_preview);
        let _ = writeln!(text, "log_preview_right={}", self.log_preview_right);
        let _ = writeln!(text, "log_details={}", self.log_details);
        let _ = writeln!(text, "log_author={}", self.log_author);
        let _ = writeln!(text, "log_date={}", self.log_date);
        let _ = writeln!(text, "log_hash={}", self.log_hash);
        let _ = writeln!(text, "log_issue_delay={}", self.log_issue_delay);
        let _ = writeln!(text, "log_issue_hover={}", self.log_issue_hover);
        let _ = writeln!(text, "log_signature={}", self.log_signature);
        let _ = writeln!(text, "log_branches={}", self.log_branches);
        let _ = writeln!(text, "log_tool_branches={}", self.log_tool_branches);
        let _ = writeln!(text, "show_status_bar={}", self.show_status_bar);
        let _ = writeln!(text, "show_toolbars={}", self.show_toolbars);
        let _ = writeln!(text, "terminal_enabled={}", self.terminal_enabled);
        let _ = writeln!(text, "github_enabled={}", self.github_enabled);
        let _ = writeln!(text, "gitlab_enabled={}", self.gitlab_enabled);
        let _ = writeln!(text, "textmate_enabled={}", self.textmate_enabled);
        let _ = writeln!(
            text,
            "textmate_disabled={}",
            self.textmate_disabled.iter().map(String::as_str).collect::<Vec<_>>().join(",")
        );
        for (path, enabled) in &self.textmate_bundles {
            let _ = writeln!(text, "textmate_bundle={enabled}={}", path.display());
        }
        for (path, lang) in &self.languages.0 {
            let _ = writeln!(text, "template_language={}={}", lang.id(), path.display());
        }
        for (path, policy) in &self.build_sync {
            let _ = writeln!(text, "build_sync={}={}", policy.name(), path.display());
        }
        for (path, mode) in &self.reset_modes {
            let _ = writeln!(text, "reset_mode={}={}", mode.name(), path.display());
        }
        for (path, ids) in &self.required_plugins {
            for id in ids {
                let _ = writeln!(text, "required_plugin={id}={}", path.display());
            }
        }
        for (key, path) in &self.locations.variables {
            let _ = writeln!(text, "path_variable={key}={}", path.display());
        }
        for path in &self.locations.trusted {
            let _ = writeln!(text, "trusted_location={}", path.display());
        }
        let _ = writeln!(text, "terminal_directory={}", self.terminal_directory);
        let _ = writeln!(text, "terminal_scrollback={}", self.terminal_scrollback);
        let _ = writeln!(text, "terminal_scroll_on_input={}", self.terminal_scroll_on_input);
        let _ = writeln!(text, "terminal_block_cursor={}", self.terminal_block_cursor);
        let _ = writeln!(text, "terminal_powershell={}", self.terminal_powershell);
        let _ = writeln!(text, "notification_badge={}", self.notification_badge);
        let _ = writeln!(text, "notify_vcs_status={}", self.notify_vcs_status);
        let _ = writeln!(text, "confirm_stash_drop={}", self.confirm_stash_drop);
        let _ = writeln!(text, "confirm_shelf_delete={}", self.confirm_shelf_delete);
        let _ = writeln!(text, "shelf_keep_changes={}", self.shelf_keep_changes);
        let _ = writeln!(text, "shelf_stage={}", self.shelf_stage);
        let _ = writeln!(text, "github_state={}", self.github_state.name());
        let _ = writeln!(text, "gitlab_state={}", self.gitlab_state.name());
        let _ = writeln!(text, "github_limit={}", self.github_limit);
        let _ = writeln!(text, "gitlab_limit={}", self.gitlab_limit);
        let _ = writeln!(text, "github_diff={}", self.github_diff);
        let _ = writeln!(text, "ignored_names={}", self.ignored_names);
        let _ = writeln!(text, "search_scope={}", self.search_scope);
        let _ = writeln!(text, "new_utf8_bom={}", self.new_utf8_bom);
        let _ = writeln!(text, "template_enabled={}", self.template_enabled);
        let _ = writeln!(text, "template_crlf={}", self.template_crlf);
        let _ = writeln!(text, "template_files={}", self.template_files);
        let _ = writeln!(text, "template_body={}", self.template_body);
        let _ = writeln!(text, "issue_hash={}", self.issue_hash);
        let _ = writeln!(text, "issue_mr={}", self.issue_mr);
        let _ = writeln!(text, "issue_keys={}", self.issue_keys);
        let _ = writeln!(text, "issue_open={}", self.issue_open);
        let _ = writeln!(text, "live_enabled={}", self.live_enabled);
        let _ = writeln!(text, "live_key={}", self.live_key);
        let _ = writeln!(text, "live_body={}", self.live_body);
        let _ = writeln!(text, "live_files={}", self.live_files);
        let _ = writeln!(text, "emmet_enabled={}", self.emmet_enabled);
        let _ = writeln!(text, "emmet_self_close={}", self.emmet_self_close);
        let _ = writeln!(text, "emmet_files={}", self.emmet_files);
        let _ = writeln!(text, "inlay_templates={}", self.inlay_templates);
        let _ = writeln!(text, "inlay_types={}", self.inlay_types);
        let _ = writeln!(text, "intent_case={}", self.intent_case);
        let _ = writeln!(text, "intent_quote={}", self.intent_quote);
        let _ = writeln!(text, "intent_comment={}", self.intent_comment);
        let _ = writeln!(text, "intent_duplicate={}", self.intent_duplicate);
        let _ = writeln!(text, "show_file_colors={}", self.show_file_colors);
    }

    fn valid(&self) -> bool {
        [&self.theme_id, &self.color_scheme, &self.ui_font, &self.editor_font]
            .iter()
            .all(|s| valid_name(s))
            && [
                &self.ignored_names,
                &self.search_scope,
                &self.template_files,
                &self.terminal_directory,
                &self.quick_name,
                &self.live_key,
                &self.live_body,
                &self.live_files,
                &self.emmet_files,
                &self.template_body,
            ]
            .iter()
            .all(|s| valid_input(s))
            && self.locations.valid()
            && self.textmate_disabled.len() <= 32
            && self.textmate_disabled.iter().all(|id| valid_plugin_id(id))
            && self.textmate_bundles.len() <= MAX_BUNDLES
            && self
                .textmate_bundles
                .keys()
                .all(|folder| crate::language::Languages::valid_path(folder))
            && self
                .languages
                .0
                .iter()
                .all(|(path, lang)| crate::language::Languages::valid_path(path) && crate::language::Language::CHOICES.contains(lang))
            && self.build_sync.keys().all(|path| crate::locations::valid_folder(path))
            && self
                .required_plugins
                .iter()
                .all(|(path, ids)| crate::locations::valid_folder(path) && ids.iter().all(|id| valid_plugin_id(id)))
            && self.quick_actions.len() <= 12
            && self.quick_actions.iter().all(|id| valid_action(id))
    }
}

pub fn valid_plugin_id(id: &str) -> bool {
    (1..=256).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn valid_action(id: &str) -> bool {
    (1..=48).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'.')
}

fn valid_input(value: &str) -> bool {
    value.len() <= 1024 && !value.chars().any(char::is_control)
}

fn valid_name(value: &str) -> bool {
    value.len() <= 128 && !value.chars().any(char::is_control)
}

/// Settings that the MVP exposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Schema version of this file.
    pub schema_version: u32,
    /// Show the commit log in the editor area. False puts it in a tool window.
    pub log_in_editor: bool,
    /// Store project settings in the project root. False uses the config dir.
    pub store_project_settings: bool,
    /// Index project files for search.
    pub enable_indexing: bool,
    /// The colour mode.
    pub theme: ThemeMode,
    pub preferences: Preferences,
    /// Recently opened repositories, most recent first.
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            log_in_editor: true,
            store_project_settings: true,
            enable_indexing: true,
            theme: ThemeMode::System,
            preferences: Preferences::default(),
            recent: Vec::new(),
        }
    }
}

/// The path of the settings file.
///
/// `REBASED_CONFIG` wins. On Windows the file is under `%APPDATA%`, elsewhere
/// under `$XDG_CONFIG_HOME` or `$HOME/.config`.
pub fn default_path() -> PathBuf {
    if let Some(path) = std::env::var_os("REBASED_CONFIG") {
        return PathBuf::from(path);
    }
    if let Some(app_data) = std::env::var_os("APPDATA") {
        return PathBuf::from(app_data).join("Rebased").join("settings.txt");
    }
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(config).join("rebased").join("settings.txt");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("rebased").join("settings.txt");
    }
    std::env::temp_dir().join("rebased_settings.txt")
}

impl Settings {
    /// Read a settings file. A missing file gives the defaults.
    ///
    /// A file without `schema_version` is an unversioned MVP file. It is
    /// copied to `.bak`, migrated, and saved in the current form.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(_) => return Self::default(),
        };
        let settings = Self::parse(&text);
        if !text
            .lines()
            .any(|line| line.split_once('=').is_some_and(|(key, _)| key.trim() == "schema_version"))
        {
            let _ = settings.save(path);
        }
        settings
    }

    /// Read the default settings file.
    pub fn load_default() -> Self {
        Self::load(&default_path())
    }

    /// Parse the text form.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        let mut recent: Vec<PathBuf> = Vec::new();
        for line in text.lines() {
            let line = line.trim_start();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "schema_version" => {
                    settings.schema_version = value.trim().parse().unwrap_or(SCHEMA_VERSION);
                }
                "log_in_editor" => settings.log_in_editor = parse_bool(value),
                "store_project_settings" => settings.store_project_settings = parse_bool(value),
                "enable_indexing" => settings.enable_indexing = parse_bool(value),
                "theme" => settings.theme = ThemeMode::parse(value),
                "recent" => {
                    let path = PathBuf::from(value.trim());
                    if !path.as_os_str().is_empty() && !recent.contains(&path) {
                        recent.push(path);
                    }
                }
                other => settings.preferences.parse_field(other, value),
            }
        }
        settings.recent = recent.into_iter().take(10).collect();
        settings
    }

    /// Render the text form.
    pub fn render(&self) -> String {
        let mut text = String::new();
        text.push_str(&format!("schema_version={}\n", self.schema_version));
        text.push_str(&format!("log_in_editor={}\n", self.log_in_editor));
        text.push_str(&format!("store_project_settings={}\n", self.store_project_settings));
        text.push_str(&format!("enable_indexing={}\n", self.enable_indexing));
        text.push_str(&format!("theme={}\n", self.theme.as_str()));
        self.preferences.render(&mut text);
        for path in &self.recent {
            text.push_str(&format!("recent={}\n", path.display()));
        }
        text
    }

    /// Write a new backup without replacing a previous one.
    pub fn backup_new(&self, path: &Path) -> Result<(), String> {
        write_new(path, &self.render()).map_err(|e| e.to_string())
    }

    /// Replace the file only after the full text is on disk.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION
            || !self.preferences.valid()
            || self
                .recent
                .iter()
                .any(|p| p.to_str().is_none_or(|s| s.contains(['\n', '\r', '\0'])))
        {
            return Err("Unsupported settings version or repository path".into());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        match fs::read_to_string(path) {
            Ok(previous) => {
                let mut versioned = false;
                for (key, value) in previous.lines().filter_map(|line| line.split_once('=')) {
                    if key.trim() == "schema_version" {
                        if value.trim().parse::<u32>() != Ok(SCHEMA_VERSION) {
                            return Err("Cannot replace an unsupported settings file".into());
                        }
                        versioned = true;
                    }
                }
                if !versioned {
                    let backup = path.with_extension("bak");
                    match write_new(&backup, &previous) {
                        Err(e)
                            if e.kind() == std::io::ErrorKind::AlreadyExists
                                && fs::read_to_string(&backup).ok().as_ref() == Some(&previous) => {}
                        Err(e) => return Err(format!("backup {}: {e}", path.display())),
                        Ok(()) => {}
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("read {}: {e}", path.display())),
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        write_new(&tmp, &self.render()).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(tmp);
            return Err(format!("replace {}: {error}", path.display()));
        }
        Ok(())
    }

    /// Add a path to the recent list. Keep the newest ten entries.
    pub fn push_recent(&mut self, path: PathBuf) {
        self.recent.retain(|existing| existing != &path);
        self.recent.insert(0, path);
        self.recent.truncate(10);
    }
}

fn write_new(path: &Path, value: &str) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new().create_new(true).write(true).open(path)?;
    if let Err(error) = file.write_all(value.as_bytes()).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

fn parse_bool(value: &str) -> bool {
    !matches!(value.trim().to_ascii_lowercase().as_str(), "false" | "0" | "off" | "no")
}

/// Resolve the repository to open.
///
/// The order is: the command-line path, `REBASED_REPO`, then the current
/// directory or one of its parents. A candidate must hold a `.git` entry.
pub fn resolve_repository(cli: Option<&str>, env_repo: Option<&str>, cwd: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = cli.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(path);
        if is_repository(&path) {
            return Some(path);
        }
    }
    if let Some(path) = env_repo.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(path);
        if is_repository(&path) {
            return Some(path);
        }
    }
    let mut current = cwd?;
    loop {
        if is_repository(current) {
            return Some(current.to_path_buf());
        }
        current = current.parent()?;
    }
}

/// True when `path` has a `.git` directory or file.
pub fn is_repository(path: &Path) -> bool {
    path.join(".git").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("rebased_settings_{label}_{}_{count}_{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn m5_git_preferences_restore_each_mode_and_leave_unknown_values_at_defaults() {
        let mut s = Settings::default();
        s.preferences.git_executable = r"D:\Programs=工具\Git\cmd\git.exe".into();
        for method in UpdateMethod::ALL {
            for mode in FetchTags::ALL {
                s.preferences.update_method = method;
                s.preferences.fetch_tags = mode;
                assert_eq!(Settings::parse(&s.render()), s);
            }
        }
        let invalid = Settings::parse("git_executable=a\0git\nupdate_method=reset\nfetch_tags=--force\n");
        assert_eq!(invalid, Settings::default());
    }

    #[test]
    fn m5_image_editor_toggles_and_scheme_colors_restore_together() {
        let value = Settings::parse("image_chessboard=true\nimage_grid=true\nscheme_rgb=IMAGES_GRID_LINE_COLOR=13579B=Islands Dark\n");
        assert!(value.preferences.image_chessboard && value.preferences.image_grid);
        assert_eq!(
            value.preferences.scheme_colors.get("Islands Dark", "IMAGES_GRID_LINE_COLOR"),
            Some(0x13579b)
        );
        let restored = Settings::parse(&value.render());
        assert_eq!(restored.preferences, value.preferences);
        let defaults = Settings::parse("image_chessboard=maybe\nimage_grid=3\n");
        assert!(!defaults.preferences.image_chessboard && !defaults.preferences.image_grid);
    }

    #[test]
    fn m5_template_and_mask_settings_preserve_whitespace_and_reject_multiline_data() {
        let mut settings = Settings::default();
        settings.preferences.template_body = "  header = title   ".into();
        settings.preferences.template_files = "*.txt;*.md".into();
        settings.preferences.ignored_names = "*.bak;target".into();
        settings.preferences.search_scope = "src/*;*.md".into();
        assert_eq!(Settings::parse(&settings.render()), settings);
        settings.preferences.template_body = "\nignore=true".into();
        assert!(!settings.preferences.valid());
    }

    #[test]
    fn m5_editor_assist_options_preserve_template_layout_and_language_masks() {
        let mut settings = Settings::default();
        let p = &mut settings.preferences;
        p.live_key = "注".into();
        p.live_files = "*.rs;*.py".into();
        p.live_body = r"  // $FILE_NAME$ = $END$\n//  ".into();
        p.emmet_files = "*.xml".into();
        p.emmet_self_close = true;
        p.inlay_types = true;
        p.inlay_templates = false;
        p.intent_case = false;
        p.intent_quote = false;
        p.intent_duplicate = false;
        p.intent_comment = false;
        assert_eq!(Settings::parse(&settings.render()), settings);
        settings.preferences.live_body = "abc\nother=bad".into();
        assert!(!settings.preferences.valid());
    }

    #[test]
    fn diff_comparison_options_persist_per_view_and_validate_values() {
        for mode in DiffIgnore::ALL {
            for highlight in DiffHighlight::ALL {
                let saved = Settings::parse(&format!(
                    "change_diff_ignore={}\nlog_diff_highlight={}\n",
                    mode.name(),
                    highlight.name()
                ));
                let prefs = &saved.preferences;
                assert_eq!(prefs.change_diff.ignore, mode);
                assert_eq!(prefs.log_diff.ignore, DiffIgnore::None);
                assert_eq!(prefs.change_diff.highlight, DiffHighlight::Words);
                assert_eq!(
                    prefs.log_diff.highlight,
                    if highlight == DiffHighlight::Off {
                        DiffHighlight::Words
                    } else {
                        highlight
                    }
                );
                assert_eq!(Settings::parse(&saved.render()), saved);
            }
        }
        let invalid = Settings::parse("change_diff_ignore=x\nchange_diff_highlight=unknown\n");
        assert_eq!(invalid.preferences.change_diff, DiffOptions::default());
    }

    #[test]
    fn m0_merge_markers_default_to_visible_and_round_trip_without_changing_line_numbers() {
        for raw in ["", "merge_gutter=invalid\n"] {
            assert!(Settings::parse(raw).preferences.merge_gutter);
        }
        for value in [false, true] {
            let mut settings = Settings::default();
            settings.preferences.merge_gutter = value;
            settings.preferences.line_numbers = !value;
            let saved = Settings::parse(&settings.render()).preferences;
            assert_eq!(saved.merge_gutter, value);
            assert_eq!(saved.line_numbers, !value);
        }
    }

    #[test]
    fn diff_history_preserves_the_default_and_round_trips_all_modes() {
        for raw in ["", "diff_history=invalid\n"] {
            assert_eq!(Settings::parse(raw).preferences.diff_history, DiffHistory::OnlyIfOpen);
        }
        for mode in DiffHistory::ALL {
            let mut settings = Settings::default();
            settings.preferences.diff_history = mode;
            assert_eq!(Settings::parse(&settings.render()), settings);
        }
    }

    #[test]
    fn diff_file_navigation_defaults_on_and_round_trips() {
        for raw in ["", "diff_next_file=unknown\n"] {
            assert!(Settings::parse(raw).preferences.diff_next_file);
        }
        let settings = Settings::parse("diff_next_file=false\nchange_diff_context=-1\nlog_diff_context=-2\n");
        assert_eq!(settings.preferences.change_diff.context, None);
        assert_eq!(settings.preferences.log_diff.context, Some(4));
        assert_eq!(Settings::parse(&settings.render()), settings);
        assert!(!settings.preferences.diff_next_file);
        assert!(!Settings::parse(&settings.render()).preferences.diff_next_file);
    }

    #[test]
    fn diff_settings_keep_log_and_changes_independent() {
        let settings = Settings::parse(concat!(
            "change_diff_unified=true\nchange_diff_sync=false\nchange_diff_context=0\n",
            "log_diff_expand=false\nlog_diff_numbers=false\nlog_diff_whitespace=true\n",
            "log_diff_wrap=true\nlog_diff_guides=true\nlog_diff_context=999\nalign_changes=true\n"
        ));
        let p = &settings.preferences;
        assert!(p.change_diff.unified && p.change_diff.expand && !p.change_diff.sync);
        assert!(!p.log_diff.unified && !p.log_diff.expand && p.log_diff.sync);
        assert_eq!((p.change_diff.numbers, p.log_diff.numbers), (None, Some(false)));
        assert_eq!((p.change_diff.context, p.log_diff.context), (Some(0), Some(4)));
        assert!(p.log_diff.whitespace && p.log_diff.wrap && p.log_diff.guides && p.align_changes);
        assert_eq!(Settings::parse(&settings.render()), settings);
    }

    #[test]
    fn m5_workspace_options_round_trip_and_reject_unknown_review_filters() {
        let raw = "terminal_scrollback=5000\nterminal_scroll_on_input=false\nterminal_block_cursor=true\nterminal_powershell=true\nnotification_badge=false\nnotify_vcs_status=false\nconfirm_stash_drop=false\nconfirm_shelf_delete=false\nshelf_keep_changes=true\nshelf_stage=false\ngithub_state=open\ngitlab_state=merged\ngithub_limit=20\ngitlab_limit=100\ngithub_diff=true\n";
        let settings = Settings::parse(raw);
        let rendered = settings.render();
        for line in raw.lines() {
            assert!(rendered.lines().any(|stored| stored == line), "{line}");
        }
        assert_eq!(Settings::parse(&rendered), settings);
        let defaults = Settings::default().preferences;
        assert!(defaults.confirm_stash_drop && defaults.confirm_shelf_delete);
        let invalid =
            Settings::parse("github_state=bad\ngitlab_state=all&extra=true\ngithub_limit=250\ngitlab_limit=0\nterminal_scrollback=60000")
                .preferences;
        assert_eq!(invalid.github_state, ReviewState::All);
        assert_eq!(invalid.gitlab_state, ReviewState::All);
        assert_eq!(
            (invalid.github_limit, invalid.gitlab_limit, invalid.terminal_scrollback),
            (100, 1, 10000)
        );
    }

    #[test]
    fn m5_display_options_round_trip_and_bound_untrusted_values() {
        let prefs = Settings::parse(
            "theme_id=Islands Darcula\ncolor_scheme=Dark\neditor_size=0\nui_size=240\ncompact=true\nlog_refs=false\nline_spacing=15\n",
        );
        assert_eq!(prefs.preferences.editor_size, 8);
        assert_eq!(prefs.preferences.ui_size, 24);
        assert!(prefs.preferences.compact);
        assert!(!prefs.preferences.log_refs);
        assert_eq!(prefs.preferences.line_spacing, 15);
        assert_eq!(prefs.preferences.theme_id, "Islands Darcula");
        assert_eq!(prefs, Settings::parse(&prefs.render()));
        let mut bad = prefs;
        bad.preferences.ui_font = "Font\nrecent=/danger".into();
        assert!(bad.save(&std::env::temp_dir().join("rivet-must-not-exist")).is_err());
    }

    #[test]
    fn m5_textmate_local_bundles_restore_flags_and_limit_paths() {
        let base = std::env::temp_dir().join("语法=包");
        let mut incoming = String::from("textmate_enabled=false\ntextmate_disabled=git,editorconfig\ntextmate_bundle=true=relative\n");
        for i in 0..MAX_BUNDLES + 1 {
            incoming.push_str(&format!("textmate_bundle={}={}\n", i % 2 == 0, base.join(i.to_string()).display()));
        }
        let settings = Settings::parse(&incoming);
        assert!(!settings.preferences.textmate_enabled);
        assert_eq!(settings.preferences.textmate_bundles.len(), MAX_BUNDLES);
        assert!(settings.preferences.textmate_bundles[&base.join("0")]);
        assert!(!settings.preferences.textmate_bundles[&base.join("1")]);
        assert_eq!(Settings::parse(&settings.render()), settings);
    }

    #[test]
    fn m5_template_language_choices_are_persistent_and_bounded_to_valid_paths() {
        let root = std::env::temp_dir().join("files=模板");
        let mut s = Settings::default();
        s.preferences
            .languages
            .assign(root.clone(), Some(crate::language::Language::Html), false);
        assert_eq!(s, Settings::parse(&s.render()));
        let ignored = Settings::parse(&format!(
            "template_language=nope={}\ntemplate_language=html=relative\ntemplate_language=json={}/../demo",
            root.display(),
            root.display()
        ));
        assert!(ignored.preferences.languages.0.is_empty());
    }

    #[test]
    fn m5_reset_keeps_modes_separate_for_each_repository() {
        use crate::write_ops::ResetMode;
        let mut settings = Settings::default();
        let root = std::env::temp_dir().join("项目=sample");
        for mode in ResetMode::ALL {
            settings.preferences.reset_modes.insert(root.join(mode.name()), mode);
        }
        let text = format!(
            "{}reset_mode=invalid={}\nreset_mode=hard=relative\n",
            settings.render(),
            root.display()
        );
        assert_eq!(Settings::parse(&text).preferences.reset_modes, settings.preferences.reset_modes);
        assert_eq!(ResetMode::default(), ResetMode::Mixed);
    }

    #[test]
    fn m5_build_sync_preserves_per_project_selection_while_off() {
        let mut settings = Settings::default();
        let root = std::env::temp_dir().join("测试=a");
        for (name, policy) in [
            ("one", BuildSync::default()),
            ("two", BuildSync { enabled: true, any: true }),
            ("three", BuildSync { enabled: false, any: true }),
            (
                "four",
                BuildSync {
                    enabled: false,
                    any: false,
                },
            ),
        ] {
            settings.preferences.build_sync.insert(root.join(name), policy);
        }
        assert_eq!(settings, Settings::parse(&settings.render()));
        assert!(
            Settings::parse(&format!("build_sync=all=relative\nbuild_sync=unknown={}", root.display()))
                .preferences
                .build_sync
                .is_empty()
        );
    }

    #[test]
    fn m5_plugin_state_is_local_to_each_repository() {
        let mut settings = Settings::default();
        let p = &mut settings.preferences;
        p.github_enabled = false;
        p.gitlab_enabled = false;
        p.terminal_enabled = false;
        let repo = std::env::temp_dir().join("work=项目");
        p.required_plugins.insert(
            repo.clone(),
            ["Git4Idea".into(), "org.jetbrains.plugins.terminal".into()].into_iter().collect(),
        );
        let loaded = Settings::parse(&settings.render());
        assert_eq!(settings, loaded);
        assert!(!loaded.preferences.required_plugins.contains_key(&repo.join("sub")));
        assert!(Settings::parse("required_plugin=bad plugin=folder\nrequired_plugin=Git=relative")
            .preferences
            .required_plugins
            .is_empty());
    }

    #[test]
    fn m5_keymap_round_trips_swaps_disabled_and_unknown_actions() {
        let mut settings = Settings::default();
        let map = &mut settings.preferences.keymap;
        assert!(map.assign("project", "Alt+9", true));
        assert!(map.assign("log", "Alt+1", true));
        assert!(map.assign("settings", "F11", false));
        assert!(map.assign("quick.list", "", false));
        assert!(map.assign("merge.focus", "F8", false));
        assert!(map.assign("merge.left", "F7", true));
        assert_eq!(map.shortcut("diff.next"), Some(""));
        let raw = settings.render() + "shortcut=unknown=F10\nshortcut=project=Alt+F4\nshortcut=log=V\n";
        assert_eq!(Settings::parse(&raw), settings);
    }

    #[test]
    fn m5_quick_actions_and_presentation_round_trip() {
        let s = Settings::parse("quick_name=操作=1\nquick_actions=log,project,log,bad;id,settings\npresentation=true\npresentation_size=2\npresentation_seconds=9\npresentation_position=5\n");
        assert_eq!(s.preferences.quick_actions, ["log", "project", "settings"]);
        assert_eq!(s.preferences.quick_name, "操作=1");
        assert!(s.preferences.presentation);
        assert_eq!(Settings::parse(&s.render()), s);
        let s = Settings::parse("quick_actions=\npresentation_seconds=0\npresentation_position=6\npresentation_size=3\n");
        assert!(s.preferences.quick_actions.is_empty());
        assert_eq!(
            (
                s.preferences.presentation_seconds,
                s.preferences.presentation_position,
                s.preferences.presentation_size
            ),
            (1, 4, 1)
        );
    }

    #[test]
    fn m5_ui_options_preserve_rebased_menu_modes() {
        let mut settings = Settings::default();
        settings.preferences.alt_drag = true;
        settings.preferences.smooth_scrolling = false;
        settings.preferences.control_mnemonics = false;
        settings.preferences.menu_mnemonics = false;
        settings.preferences.menu_icons = false;
        settings.preferences.keep_popups = false;
        for mode in MainMenu::ALL {
            settings.preferences.main_menu = mode;
            assert_eq!(Settings::parse(&settings.render()), settings);
        }
        assert_eq!(Settings::parse("main_menu=nonsense").preferences.main_menu, MainMenu::Hamburger);
    }

    #[test]
    fn m5_scheme_colors_round_trip_by_name_and_restore_without_mutating_other_schemes() {
        let mut settings = Settings::default();
        let colors = &mut settings.preferences.scheme_colors;
        assert!(colors.set("Islands Dark", "DEFAULT_KEYWORD", 0x00000f));
        assert!(colors.set("Islands Dark", "html.tag", 0xff00aa));
        assert!(colors.set("Light", "html.tag", 0));
        assert!(!colors.set("Light", "bad=key", 123));
        assert!(!colors.set("Light", "keyword", 0x1000000));
        assert!(!colors.set("Light\nother", "keyword", 3));
        let raw = settings.render();
        assert!(raw.contains("scheme_rgb=DEFAULT_KEYWORD=00000F=Islands Dark\n"));
        let extra = "scheme_rgb=html.tag=+12345=Light\nscheme_rgb=html.tag=ffff=Light\nscheme_rgb==FFFFFF=Light\nscheme_rgb=a=FFFFFF=\n";
        assert_eq!(Settings::parse(&(raw + extra)), settings);
        let colors = &mut settings.preferences.scheme_colors;
        colors.remove("Islands Dark", "html.tag");
        assert_eq!(colors.get("Light", "html.tag"), Some(0));
        assert!(colors.modified("Islands Dark"));
        colors.clear("Islands Dark");
        assert!(!colors.modified("Islands Dark"));
        colors.remove("Light", "html.tag");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn m5_console_and_scheme_fonts_inherit_without_overwriting_defaults() {
        let mut settings = Settings::default();
        let name = "Islands Dark";
        let p = &mut settings.preferences;
        let base = p.default_face();
        let editor = Typeface {
            family: "Iosevka".into(),
            size: 19,
            spacing: 14,
            ..base.clone()
        };
        let terminal = Typeface {
            family: "Consolas".into(),
            size: 12,
            spacing: 10,
            ligatures: true,
            monospaced: true,
        };
        assert!(p.scheme_fonts.set(
            name,
            FontTarget::Editor,
            Some(FontOverride {
                enabled: true,
                face: editor.clone()
            })
        ));
        assert_eq!(p.effective_face(name, FontTarget::Console), editor);
        assert!(p.scheme_fonts.set(
            name,
            FontTarget::Console,
            Some(FontOverride {
                enabled: true,
                face: terminal.clone()
            })
        ));
        assert_eq!(p.effective_face(name, FontTarget::Console), terminal);
        assert_eq!(p.effective_face(name, FontTarget::Editor), editor);
        assert_eq!(p.effective_face("Light", FontTarget::Console), base);
        assert_eq!(Settings::parse(&settings.render()), settings);
        let p = &mut settings.preferences;
        assert!(p.scheme_fonts.set(
            name,
            FontTarget::Console,
            Some(FontOverride {
                enabled: false,
                face: terminal.clone()
            })
        ));
        assert_eq!(p.effective_face(name, FontTarget::Console), editor);
        assert_eq!(p.scheme_fonts.get(name, FontTarget::Console).unwrap().face, terminal);
        assert_eq!(Settings::parse(&settings.render()), settings);
        for invalid in [
            "console_font=true=0=12=true=false=Dark=Mono",
            "scheme_font=true=13=255=false=false=Dark=Mono",
            "console_font=true=12=12=fake=false=Dark=Mono",
            "scheme_font=true=12=12=true=false==Mono",
        ] {
            assert_eq!(Settings::parse(invalid), Settings::default());
        }
    }

    #[test]
    fn m5_reader_options_survive_disable_and_keep_the_editor_defaults() {
        let mut settings = Settings::parse("reader_mode=true\nreader_ligatures=true\nreader_line_spacing=true\n");
        assert!(settings.preferences.reader_mode);
        assert!(settings.preferences.reader_ligatures);
        assert!(settings.preferences.reader_line_spacing);
        assert_eq!(settings.preferences.default_face(), Settings::default().preferences.default_face());
        settings.preferences.reader_mode = false;
        assert_eq!(Settings::parse(&settings.render()), settings);
        assert_eq!(
            Settings::parse("reader_mode=1\nreader_ligatures=yes\nreader_line_spacing=bad\n"),
            Settings::default()
        );
    }

    #[test]
    fn m5_vision_options_are_independent_and_opt_in() {
        let mut s = Settings::parse("smooth_scrolling=false\n");
        assert!(!s.preferences.contrast_scrollbars && !s.preferences.red_green_support);
        for (contrast, colors) in [(true, false), (false, true), (true, true)] {
            s.preferences.contrast_scrollbars = contrast;
            s.preferences.red_green_support = colors;
            assert_eq!(Settings::parse(&s.render()), s);
        }
    }

    #[test]
    fn m5_commit_severities_survive_disabled_rules_and_legacy_settings() {
        let mut settings = Settings::parse("check_subject=true\nsubject_limit=50\nbody_severity=unknown\n");
        let o = &mut settings.preferences;
        assert_eq!(o.subject_severity, InspectionLevel::Warning);
        assert_eq!(o.body_severity, InspectionLevel::Warning);
        assert_eq!(o.subject_limit, 50);
        o.subject_severity = InspectionLevel::Error;
        o.blank_severity = InspectionLevel::WeakWarning;
        o.check_subject = false;
        assert_eq!(Settings::parse(&settings.render()), settings);
    }

    #[test]
    fn m5_commit_dialog_is_opt_in_and_independent_of_message_retention() {
        for text in ["", "commit_dialog=unknown", "clear_initial=false"] {
            assert!(!Settings::parse(text).preferences.commit_dialog);
        }
        let settings = Settings::parse("commit_dialog=true\nclear_initial=false\n");
        let saved = Settings::parse(&settings.render());
        assert!(saved.preferences.commit_dialog);
        assert!(!saved.preferences.clear_initial);
    }

    #[test]
    fn m5_smart_keys_and_indentation_round_trip_independently() {
        let defaults = Settings::parse("auto_close_pairs=bad\nsmart_indent=invalid\n");
        assert_eq!(defaults, Settings::default());
        assert!(defaults.preferences.auto_close_pairs && defaults.preferences.smart_indent);
        let mut settings = Settings::parse("tab_size=2\nauto_close_pairs=false\n");
        assert_eq!(settings.preferences.indent_unit(), "  ");
        assert!(settings.preferences.smart_indent);
        assert!(!settings.preferences.auto_close_pairs);
        settings.preferences.hard_tabs = true;
        settings.preferences.smart_indent = false;
        settings.preferences.auto_close_pairs = true;
        assert_eq!(settings.preferences.indent_unit(), "\t");
        assert_eq!(Settings::parse(&settings.render()), settings);
    }

    #[test]
    fn m5_editor_settings_restore_independently_of_theme() {
        let mut settings = Settings::default();
        let options = &mut settings.preferences;
        options.ligatures = true;
        options.monospaced = true;
        options.soft_wrap = true;
        options.indent_guides = false;
        options.hard_tabs = true;
        assert_eq!(Settings::parse(&settings.render()), settings);
        assert_eq!(Settings::parse("soft_wrap=unknown\nindent_guides=3\n"), Settings::default());
    }

    #[test]
    fn render_and_parse_round_trip() {
        let mut settings = Settings::default();
        settings.log_in_editor = false;
        settings.store_project_settings = false;
        settings.push_recent(PathBuf::from("/one"));
        settings.push_recent(PathBuf::from("/two"));
        let text = settings.render();
        assert_eq!(Settings::parse(&text), settings);
    }

    #[test]
    fn unversioned_file_is_backed_up_and_migrated() {
        let dir = temp_dir("migrate");
        let path = dir.join("settings.txt");
        fs::write(&path, "log_in_editor=false\nrecent=/one\n").unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.schema_version, SCHEMA_VERSION);
        assert!(!settings.log_in_editor);
        assert_eq!(settings.recent, vec![PathBuf::from("/one")]);
        let backup = fs::read_to_string(path.with_extension("bak")).unwrap();
        assert!(backup.contains("log_in_editor=false"));
        assert!(!backup.contains("schema_version="));
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains(&format!("schema_version={SCHEMA_VERSION}")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn m4_keep_legacy_backups_and_refuse_future_or_unreadable_settings() {
        let dir = temp_dir("preserve");
        let path = dir.join("settings.txt");
        let bak = dir.join("settings.bak");
        fs::write(&bak, "older").unwrap();
        for value in ["theme=light", "schema_version=99\nunknown=active", "schema_version=bad"] {
            fs::write(&path, value).unwrap();
            let loaded = Settings::load(&path);
            assert!(loaded.save(&path).is_err());
            assert!(Settings::default().save(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), value);
            assert_eq!(fs::read_to_string(&bak).unwrap(), "older");
        }
        fs::write(&path, [0xff]).unwrap();
        assert!(Settings::default().save(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), [0xff]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn current_file_is_not_rewritten() {
        let dir = temp_dir("current");
        let path = dir.join("settings.txt");
        fs::write(&path, "schema_version=1\nlog_in_editor=false\n").unwrap();
        let settings = Settings::load(&path);
        assert!(!settings.log_in_editor);
        assert!(!path.with_extension("bak").exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "schema_version=1\nlog_in_editor=false\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_round_trips_and_cycles() {
        let mut settings = Settings::default();
        assert_eq!(settings.theme, ThemeMode::System);
        settings.theme = ThemeMode::Dark;
        let parsed = Settings::parse(&settings.render());
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::System);
        assert_eq!(ThemeMode::parse("light"), ThemeMode::Light);
        assert_eq!(ThemeMode::parse("unknown"), ThemeMode::System);
    }

    #[test]
    fn unknown_keys_and_blank_lines_are_ignored() {
        let parsed = Settings::parse("\n# note\nfuture=1\nenable_indexing=false\n");
        assert!(!parsed.enable_indexing);
        assert!(parsed.log_in_editor);
    }

    #[test]
    fn recent_list_deduplicates_and_keeps_ten() {
        let mut settings = Settings::default();
        for index in 0..12 {
            settings.push_recent(PathBuf::from(format!("/repo{index}")));
        }
        settings.push_recent(PathBuf::from("/repo5"));
        assert_eq!(settings.recent.len(), 10);
        assert_eq!(settings.recent[0], PathBuf::from("/repo5"));
        assert_eq!(settings.recent.iter().filter(|path| *path == Path::new("/repo5")).count(), 1);
    }

    #[test]
    fn save_and_load_a_file() {
        let dir = temp_dir("file");
        let path = dir.join("settings.txt");
        let mut settings = Settings::default();
        settings.enable_indexing = false;
        settings.push_recent(PathBuf::from("/repo"));
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolve_prefers_the_command_line_then_env_then_ancestor() {
        let dir = temp_dir("resolve");
        let repo = dir.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let nested = repo.join("a/b");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            resolve_repository(Some(repo.to_str().unwrap()), None, Some(&nested)),
            Some(repo.clone())
        );
        assert_eq!(
            resolve_repository(None, Some(repo.to_str().unwrap()), Some(&nested)),
            Some(repo.clone())
        );
        assert_eq!(resolve_repository(None, None, Some(&nested)), Some(repo.clone()));
        assert_eq!(resolve_repository(None, None, Some(&dir)), None);
        assert_eq!(
            resolve_repository(Some(dir.join("missing").to_str().unwrap()), None, Some(&nested)),
            Some(repo)
        );
        fs::remove_dir_all(&dir).ok();
    }
}
