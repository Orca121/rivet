//! Shared UI assets, theme palette and primitives for the GPUI surfaces.
//!
//! The fonts and the SVG icons come from the original Rebased runtime and the
//! IntelliJ Community icon set. They are embedded so the release does not
//! depend on the original installation.

mod dropdown;
pub(crate) use dropdown::{ContextMenuExt, DropdownMenu, MenuScope};

use std::borrow::Cow;
use std::sync::{OnceLock, RwLock};

use gpui::component::tooltip::Tooltip;
use gpui::prelude::FluentBuilder;

use gpui::{
    div, px, rgb, svg, App, AppContext, AssetSource, ClickEvent, Context, CursorStyle, Div, DragMoveEvent, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Render, Result, SharedString, StatefulInteractiveElement, Styled, Window,
};

pub(crate) fn popup_open(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("PopupMenu"))
}

pub(crate) fn row_tooltip(text: impl Into<gpui::component::text::Text>, window: &mut Window, cx: &mut App) -> gpui::AnyView {
    if popup_open(window) {
        use gpui::AppContext;
        return cx.new(|_| gpui::EmptyView).into();
    }
    Tooltip::new(text).build(window, cx)
}

/// The UI font used by the original New UI.
#[cfg(windows)]
pub const FONT_UI: &str = "Microsoft YaHei UI";
#[cfg(not(windows))]
pub const FONT_UI: &str = "Inter";
/// The monospace font used for diffs, logs and commit bodies.
pub const FONT_MONO: &str = "JetBrains Mono";

/// Dimensions in logical pixels. The window applies the display scale.
pub mod metrics {
    pub const TOOLBAR: f32 = 40.0;
    pub const STRIPE: f32 = 40.0;
    pub const STATUS: f32 = 30.0;
    pub const HEADER: f32 = 40.0;
    pub const ACTION_BAR: f32 = 38.0;
    pub const CONTROL: f32 = 30.0;
    pub const FIELD: f32 = 28.0;
    pub const FIELD_RADIUS: f32 = 4.0;
    pub const SETTINGS_NAV: f32 = 216.0;
    pub const SETTINGS_ROW: f32 = 25.0;
    pub const SETTINGS_STEP: f32 = 29.0;
    pub const SETTINGS_GAP: f32 = 6.0;
    pub const SETTINGS_WIDTH: f32 = 888.0;
    pub const SETTINGS_HEIGHT: f32 = 695.0;
    pub const SETTINGS_LIFT: f32 = 2.5;
    pub const LOG_ROW: f32 = 26.0;
    pub const TREE_ROW: f32 = 24.0;
    pub const ICON: f32 = 16.0;
    pub const STRIPE_ICON: f32 = 20.0;
    pub const ISLAND: f32 = 10.0;
    pub const GUTTER: f32 = 5.0;
    pub const BODY: f32 = 12.0;
    pub const SMALL: f32 = 11.0;
    pub const RADIUS: f32 = 6.0;
}

const MESSAGES: &str = include_str!("../assets/ui.properties");

pub fn message(key: &'static str) -> &'static str {
    static STRINGS: OnceLock<std::collections::HashMap<&str, &str>> = OnceLock::new();
    STRINGS
        .get_or_init(|| MESSAGES.lines().filter_map(|line| line.split_once('=')).collect())
        .get(key)
        .copied()
        .unwrap_or(key)
}

/// The colours of one theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub log: u32,
    pub graph: u32,
    pub icon: u32,
    pub outline: u32,
    pub inactive: u32,
    pub disabled: u32,
    pub pressed: u32,
    pub accent_hover: u32,
    pub accent_pressed: u32,
    /// Editor and content background.
    pub bg: u32,
    /// Top bar, tool window header and status bar.
    pub chrome: u32,
    /// Tool window and table background.
    pub panel: u32,
    /// Default foreground text.
    pub fg: u32,
    /// Secondary text and inactive icons.
    pub muted: u32,
    /// Separator lines and panel borders.
    pub border: u32,
    /// Selection and focus accent.
    pub accent: u32,
    /// Text on the accent colour.
    pub accent_text: u32,
    /// Selected row or tab background.
    pub selection: u32,
    /// A softer selection background.
    pub selection_dim: u32,
    /// Secondary button background.
    pub button: u32,
    /// Hover background.
    pub hover: u32,
    /// Error and deleted line foreground.
    pub error: u32,
    pub find_error: u32,
    pub find_status: u32,
    /// Success and added line foreground.
    pub success: u32,
    /// Added line background.
    pub add_bg: u32,
    /// Deleted line background.
    pub remove_bg: u32,
}

impl Palette {
    /// The IntelliJ New UI dark palette.
    pub const DARK: Self = Self {
        find_error: 0xf57e84,
        find_status: 0xf57e84,
        log: 0x1d2336,
        graph: 0x3d8a99,
        icon: 0xbcbec4,
        outline: 0x40434a,
        inactive: 0x33353b,
        disabled: 0x676b73,
        pressed: 0x384059,
        accent_hover: 0x4b80e6,
        accent_pressed: 0x305db0,
        bg: 0x191a1c,
        chrome: 0x26282c,
        panel: 0x191a1c,
        fg: 0xd1d3d9,
        muted: 0x8c8f95,
        border: 0x26282c,
        accent: 0x3871e1,
        accent_text: 0xffffff,
        selection: 0x2a4371,
        selection_dim: 0x233558,
        button: 0x26282c,
        hover: 0x2d3344,
        error: 0xe55a5a,
        success: 0x62b543,
        add_bg: 0x1f3a29,
        remove_bg: 0x3a2024,
    };

    /// The IntelliJ New UI light palette.
    pub const LIGHT: Self = Self {
        find_error: 0xc54e58,
        find_status: 0xc54e58,
        log: 0xf3f6ff,
        graph: 0x278193,
        icon: 0x6c707e,
        outline: 0xb7bac3,
        inactive: 0xe7e8ed,
        disabled: 0xa0a4af,
        pressed: 0xd2d7e0,
        accent_hover: 0x285cc7,
        accent_pressed: 0x204da9,
        bg: 0xffffff,
        chrome: 0xe9eaee,
        panel: 0xffffff,
        fg: 0x000000,
        muted: 0x6c707e,
        border: 0xd1d3d9,
        accent: 0x3871e1,
        accent_text: 0xffffff,
        selection: 0xd0dffe,
        selection_dim: 0xe3ebfe,
        button: 0xffffff,
        hover: 0xe9ecf0,
        error: 0xd13b3b,
        success: 0x1a7f37,
        add_bg: 0xe6f4ea,
        remove_bg: 0xfdecec,
    };
}

thread_local! {
    static STYLE: std::cell::RefCell<crate::colors::Style> =
        std::cell::RefCell::new(crate::colors::Style::resolve(&rebased_core::Settings::default(),true));
}
pub fn set_style(style: crate::colors::Style) {
    STYLE.with_borrow_mut(|s| *s = style);
}
pub fn font() -> SharedString {
    STYLE.with_borrow(|s| {
        if s.options.custom_font && !s.options.ui_font.is_empty() {
            s.options.ui_font.clone().into()
        } else {
            FONT_UI.into()
        }
    })
}
pub fn body() -> f32 {
    STYLE.with_borrow(|s| {
        if s.options.custom_font {
            s.options.ui_size as f32
        } else {
            metrics::BODY
        }
    })
}
pub fn small() -> f32 {
    body() - metrics::BODY + metrics::SMALL
}
pub fn tree_row() -> f32 {
    STYLE
        .with_borrow(|s| if s.options.compact { 20. } else { metrics::TREE_ROW })
        .max(body() + 6.)
}
pub fn log_row() -> f32 {
    STYLE
        .with_borrow(|s| if s.options.compact { 22. } else { metrics::LOG_ROW })
        .max(body() + 6.)
}
pub fn editor_font() -> SharedString {
    STYLE.with_borrow(|s| s.editor_face.family.clone().into())
}
pub fn editor_text<T: Styled>(element: T) -> T {
    STYLE.with_borrow(|style| text_with_face(element, &style.editor_face, false, false))
}

fn text_with_face<T: Styled>(element: T, face: &rebased_core::settings::Typeface, ligatures: bool, spacious: bool) -> T {
    element
        .font_family(face.family.clone())
        .font_features(font_features(face.ligatures || ligatures))
        .text_size(px(face.size as f32))
        .line_height(px(scaled_height(face, spacious)))
}

pub fn reader_text<T: Styled>(element: T) -> T {
    STYLE.with_borrow(|s| {
        let o = &s.options;
        text_with_face(
            element,
            &s.editor_face,
            o.reader_mode && o.reader_ligatures,
            o.reader_mode && o.reader_line_spacing,
        )
    })
}

pub fn reader_height() -> f32 {
    STYLE.with_borrow(|s| scaled_height(&s.editor_face, s.options.reader_mode && s.options.reader_line_spacing))
}
pub fn fixed_font(name: &str, cx: &gpui::App) -> bool {
    let system = cx.text_system();
    let id = system.resolve_font(&gpui::font(name.to_owned()));
    let width = |ch| system.layout_width(id, px(16.), ch);
    let narrow = width('i');
    narrow > px(0.) && ['W', '0', ' '].into_iter().all(|ch| f32::from(width(ch) - narrow).abs() < 0.05)
}
pub fn console_face(cx: &gpui::App) -> rebased_core::settings::Typeface {
    let mut face = STYLE.with_borrow(|s| s.console_face.clone());
    if !fixed_font(&face.family, cx) {
        face.family = FONT_MONO.into();
    }
    face
}
pub fn font_features(ligatures: bool) -> gpui::FontFeatures {
    use std::sync::{Arc, LazyLock};
    static FEATURES: LazyLock<[gpui::FontFeatures; 2]> =
        LazyLock::new(|| [0, 1].map(|v| gpui::FontFeatures(Arc::new(vec![("calt".into(), v), ("liga".into(), v)]))));
    FEATURES[usize::from(ligatures)].clone()
}
pub fn editor_size() -> f32 {
    STYLE.with_borrow(|s| s.editor_face.size as f32)
}
pub fn tab_advance(column: usize, size: usize) -> usize {
    let size = size.max(1);
    size - column % size
}

pub fn editor_height() -> f32 {
    STYLE.with_borrow(|s| line_height(&s.editor_face))
}
pub fn line_height(face: &rebased_core::settings::Typeface) -> f32 {
    scaled_height(face, false)
}
fn scaled_height(face: &rebased_core::settings::Typeface, spacious: bool) -> f32 {
    let scale = if spacious { 1.2 } else { 1.0 };
    (face.size as f32 * 1.35 * face.spacing as f32 / 10. * scale).round()
}
pub fn editor() -> crate::colors::Editor {
    STYLE.with_borrow(|s| s.editor)
}
pub fn diff() -> crate::colors::Editor {
    STYLE.with_borrow(|s| s.diff)
}
pub fn diff_syntax(text: &str, language: &crate::colors::Syntax) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    STYLE.with_borrow(|s| {
        if s.options.highlight_syntax && text.len() <= 16384 {
            language.spans(text, s.diff)
        } else {
            Vec::new()
        }
    })
}

fn outside_selection(
    range: std::ops::Range<usize>,
    selected: Option<&std::ops::Range<usize>>,
) -> impl Iterator<Item = std::ops::Range<usize>> {
    let parts = if let Some(s) = selected {
        [range.start..range.end.min(s.start), range.start.max(s.end)..range.end]
    } else {
        [range, 0..0]
    };
    parts.into_iter().filter(|range| !range.is_empty())
}

fn diff_highlights(
    syntax: impl Iterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)>,
    emphasis: Vec<std::ops::Range<usize>>,
    selected: Option<std::ops::Range<usize>>,
    editor: crate::colors::Editor,
) -> impl Iterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)> {
    let background = |color| gpui::HighlightStyle {
        background_color: Some(rgb(color).into()),
        ..Default::default()
    };
    let highlight = background(editor.changed);
    let selection = selected.clone().map(|r| (r, background(editor.selection)));
    let changes = emphasis
        .into_iter()
        .flat_map(move |range| outside_selection(range, selected.as_ref()))
        .map(move |range| (range, highlight));
    gpui::combine_highlights(syntax, changes.chain(selection))
}

fn with_find_matches(
    styles: impl Iterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)>,
    matches: Vec<std::ops::Range<usize>>,
    selected: Option<&std::ops::Range<usize>>,
    colors: crate::colors::FindColors,
) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    let mut styles = styles.peekable();
    let mut runs = Vec::new();
    let highlight = |mut style: gpui::HighlightStyle| {
        if let Some(fg) = colors.fg {
            style.color = Some(rgb(fg).into());
        }
        style.background_color = Some(rgb(colors.bg).into());
        style
    };
    for mut hit in matches.into_iter().flat_map(|r| outside_selection(r, selected)) {
        while let Some((span, style)) = styles.peek_mut() {
            if span.start >= hit.end {
                break;
            }
            if span.end <= hit.start {
                runs.push(styles.next().unwrap());
                continue;
            }
            if span.start < hit.start {
                runs.push((span.start..hit.start, *style));
            } else if hit.start < span.start {
                runs.push((hit.start..span.start, highlight(Default::default())));
            }
            let end = hit.end.min(span.end);
            runs.push((hit.start.max(span.start)..end, highlight(*style)));
            span.start = end;
            hit.start = end;
            if span.start >= span.end {
                styles.next();
            }
            if hit.is_empty() {
                break;
            }
        }
        if !hit.is_empty() {
            runs.push((hit, highlight(Default::default())));
        }
    }
    runs.extend(styles);
    runs
}

pub fn diff_source(
    text: String,
    syntax: impl Iterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)>,
    emphasis: Vec<std::ops::Range<usize>>,
    selected: Option<std::ops::Range<usize>>,
    matches: Vec<std::ops::Range<usize>>,
) -> gpui::StyledText {
    let styled = gpui::StyledText::new(text);
    let editor = diff();
    let runs = diff_highlights(syntax, emphasis, selected.clone(), editor);
    if matches.is_empty() {
        styled.with_highlights(runs)
    } else {
        styled.with_highlights(with_find_matches(runs, matches, selected.as_ref(), editor.find))
    }
}

pub fn source(text: String, language: &crate::colors::Syntax) -> gpui::StyledText {
    STYLE.with_borrow(|s| crate::colors::source(text, s.editor, &s.options, language))
}
pub fn smooth_scrolling() -> bool {
    STYLE.with_borrow(|s| s.options.smooth_scrolling)
}
pub fn show_numbers() -> bool {
    STYLE.with_borrow(|s| s.options.line_numbers)
}
pub fn highlight_line() -> bool {
    STYLE.with_borrow(|s| s.options.highlight_line)
}
pub fn use_status_colors() -> bool {
    STYLE.with_borrow(|s| s.options.show_file_colors)
}

static PALETTE: RwLock<Palette> = RwLock::new(Palette::DARK);

/// Switch the process palette. The next render uses it.
pub fn set_palette(palette: Palette) {
    if let Ok(mut current) = PALETTE.write() {
        *current = palette;
    }
}

/// The current palette.
pub fn palette() -> Palette {
    PALETTE.read().map(|palette| *palette).unwrap_or(Palette::DARK)
}

/// The current content background.
pub fn bg() -> u32 {
    palette().bg
}

/// The current chrome background.
pub fn chrome() -> u32 {
    palette().chrome
}

/// The current panel background.
pub fn panel() -> u32 {
    palette().panel
}

/// The current foreground text.
pub fn fg() -> u32 {
    palette().fg
}

/// The current secondary text.
pub fn muted() -> u32 {
    palette().muted
}

/// The current border colour.
pub fn border() -> u32 {
    palette().border
}

/// The current accent colour.
pub fn accent() -> u32 {
    palette().accent
}

/// The current selected row background.
pub fn selection() -> u32 {
    palette().selection
}

/// The current softer selection background.
pub fn selection_dim() -> u32 {
    palette().selection_dim
}

/// The current hover background.
pub fn hover() -> u32 {
    palette().hover
}

/// The current secondary button background.
pub fn button_bg() -> u32 {
    palette().button
}

/// The current error foreground.
pub fn error() -> u32 {
    palette().error
}

/// The current success foreground.
pub fn success() -> u32 {
    palette().success
}

/// Embedded assets for `gpui::svg` and `gpui::img`.
pub struct Assets;

gpui::assets::icon_assets!(MenuAssets, [Check, ChevronLeft, ChevronRight, ExternalLink]);

type EmbeddedIcon = (&'static str, &'static [u8]);
const ICONS: &[EmbeddedIcon] = include!(concat!(env!("OUT_DIR"), "/assets.rs"));

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "logo.svg" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/logo.svg"))));
        }
        if let Ok(i) = ICONS.binary_search_by_key(&path, |(name, _)| *name) {
            return Ok(Some(Cow::Borrowed(ICONS[i].1)));
        }
        MenuAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| (*name).into())
            .chain(MenuAssets.list(path)?)
            .collect())
    }
}

/// Register the embedded Inter and JetBrains Mono faces.
///
/// This must run before the first window is created. The DirectWrite backend
/// adds the faces from memory, so the host does not need the fonts installed.
pub fn load_fonts(cx: &mut App) {
    let _ = cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.otf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.otf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf")),
    ]);
}

/// The Rebased application icon.
pub fn logo(size: f32) -> impl IntoElement {
    gpui::img("logo.svg").w(px(size)).h(px(size)).flex_none()
}

pub fn tinted_icon(path: &'static str, size: f32, color: u32) -> impl IntoElement {
    svg().path(path).size(px(size)).flex_none().text_color(rgb(color))
}

pub fn icon(path: &'static str) -> impl IntoElement {
    tinted_icon(path, metrics::ICON, palette().icon)
}

pub fn interactive(id: impl Into<gpui::ElementId>) -> gpui::Stateful<Div> {
    interactive_style(id, false)
}

fn interactive_style(id: impl Into<gpui::ElementId>, accent: bool) -> gpui::Stateful<Div> {
    let p = palette();
    let (hover, pressed, focus) = if accent {
        (p.accent_hover, p.accent_pressed, p.accent_text)
    } else {
        (p.hover, p.pressed, p.accent)
    };
    div()
        .id(id.into())
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .rounded(px(metrics::RADIUS))
        .cursor_pointer()
        .text_size(px(body()))
        .border_1()
        .border_color(gpui::transparent_black())
        .hover(move |s| s.bg(rgb(hover)))
        .active(move |s| s.bg(rgb(pressed)))
        .focus_visible(move |s| s.border_color(rgb(focus)))
}

pub fn action(id: impl Into<gpui::ElementId>, path: &'static str, tip: impl Into<SharedString>, active: bool) -> gpui::Stateful<Div> {
    let tip = tip.into();
    interactive(id)
        .size(px(metrics::LOG_ROW))
        .when(active, |el| el.bg(rgb(selection_dim())))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(icon(path))
}

pub fn stripe_button(path: &'static str, tip: &'static str, active: bool) -> gpui::Stateful<Div> {
    let p = palette();
    interactive_style(path, active)
        .size(px(metrics::CONTROL))
        .when(active, |el| el.bg(rgb(p.accent)))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
        .child(tinted_icon(path, metrics::STRIPE_ICON, if active { p.accent_text } else { p.icon }))
}

pub fn icon_button(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip = icon_path.trim_start_matches("icons/").trim_end_matches(".svg");
    action(id.into(), icon_path, message(tip), active).on_click(on_click)
}

pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, primary: bool) -> gpui::Stateful<Div> {
    let p = palette();
    interactive_style(id.into(), primary)
        .h(px(metrics::CONTROL))
        .px(px(13.0))
        .border_color(rgb(if primary { p.accent } else { p.outline }))
        .bg(rgb(if primary { p.accent } else { p.button }))
        .text_color(rgb(if primary { p.accent_text } else { p.fg }))
        .child(label.into())
}

pub fn disabled_button(label: impl Into<SharedString>) -> Div {
    let p = palette();
    div()
        .flex()
        .items_center()
        .h(px(metrics::CONTROL))
        .px(px(13.0))
        .rounded(px(metrics::RADIUS))
        .border_1()
        .border_color(rgb(p.outline))
        .bg(rgb(p.button))
        .text_color(rgb(p.disabled))
        .child(label.into())
}

pub fn field(input: gpui::component::input::Input, height: f32) -> gpui::component::input::Input {
    let height = px(height.max(body() + 10.));
    input
        .min_h(height)
        .max_h(height)
        .rounded(px(metrics::FIELD_RADIUS))
        .text_size(px(body()))
        .bg(rgb(palette().bg))
}

pub fn settings_row() -> f32 {
    metrics::SETTINGS_ROW.max(body() + 10.)
}

pub fn form_row() -> f32 {
    (metrics::SETTINGS_STEP - metrics::SETTINGS_GAP).max(body() + 6.)
}

pub fn radio(selected: bool) -> Div {
    let p = palette();
    div()
        .size(px(16.))
        .rounded_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgb(if selected { p.accent } else { secondary() }))
        .when(selected, |d| {
            d.bg(rgb(p.accent)).child(div().size(px(6.)).rounded_full().bg(rgb(0xffffff)))
        })
}

pub fn checkbox(checked: bool) -> impl IntoElement {
    check_state(checked, false)
}
pub fn check_state(checked: bool, partial: bool) -> gpui::Div {
    let active = checked || partial;
    let dark = is_dark();
    let edge = if dark { 0x56595e } else { 0x818594 };
    let accent = if palette().panel == 0 { palette().accent } else { 0x3574f0 };
    div()
        .size(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(if active { accent } else { edge }))
        .bg(rgb(if active {
            accent
        } else if dark {
            0x2b2d30
        } else {
            0xffffff
        }))
        .when(checked, |el| el.child(tinted_icon("icons/checked.svg", 14., 0xffffff)))
        .when(partial, |el| el.child(div().w(px(9.)).h(px(2.)).bg(rgb(0xffffff))))
}
pub fn is_dark() -> bool {
    (palette().panel >> 16) < 128
}
pub fn link() -> u32 {
    if is_dark() {
        0x548af7
    } else {
        0x175ecc
    }
}
pub fn secondary() -> u32 {
    if palette().bg == Palette::DARK.bg {
        0x6f737a
    } else {
        muted()
    }
}
fn scheme_color(key: &str, fallback: u32) -> u32 {
    STYLE.with_borrow(|s| s.options.scheme_colors.get(s.scheme, key).unwrap_or(fallback))
}
#[derive(Clone, Copy)]
pub struct ImageColors {
    pub background: u32,
    pub grid: u32,
    pub white: u32,
    pub black: u32,
}

pub fn image_colors() -> ImageColors {
    ImageColors {
        background: scheme_color("IMAGES_BACKGROUND", panel()),
        grid: scheme_color("IMAGES_GRID_LINE_COLOR", if is_dark() { 0xb0b0b0 } else { 0x404040 }),
        white: scheme_color("IMAGES_WHITE_CELL_COLOR", 0xffffff),
        black: scheme_color("IMAGES_BLACK_CELL_COLOR", 0xc0c0c0),
    }
}

pub fn review_color(state: &str) -> u32 {
    if state.eq_ignore_ascii_case("merged") {
        scheme_color("review.merged", if is_dark() { 0xb99bf8 } else { 0x8250df })
    } else if state.eq_ignore_ascii_case("closed") {
        scheme_color("review.closed", error())
    } else {
        scheme_color("review.open", success())
    }
}
pub fn project_color(folder: bool, scratch: bool) -> u32 {
    scheme_color(
        if scratch {
            "project.scratch"
        } else if folder {
            "project.directory"
        } else {
            "project.file"
        },
        fg(),
    )
}
pub fn match_colors() -> (u32, u32) {
    (scheme_color("search.match", 0x202020), scheme_color("search.background", 0xe8b85b))
}
pub fn status_colors() -> crate::colors::Status {
    STYLE.with_borrow(|s| s.status)
}
pub fn console() -> crate::colors::Console {
    STYLE.with_borrow(|s| s.console)
}
pub fn status_color(entry: &rebased_core::StatusEntry) -> u32 {
    if !use_status_colors() {
        return fg();
    }
    let colors = status_colors();
    if entry.is_unmerged() {
        return colors.conflict;
    }
    match entry.code() {
        ['?', _] | [_, '?'] => colors.untracked,
        ['D', _] | [_, 'D'] => colors.removed,
        ['A', _] | [_, 'A'] => colors.added,
        _ => colors.changed,
    }
}
pub fn folder() -> gpui::AnyElement {
    gpui::img(if is_dark() { "icons/folder_dark.svg" } else { "icons/folder.svg" })
        .size(px(16.))
        .flex_none()
        .into_any_element()
}

pub fn file_type(name: &str) -> gpui::AnyElement {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let asset = match ext.as_str() {
        "md" | "markdown" => "markdown",
        "xml" | "xsd" | "svg" => "xml",
        "iml" => "ideaModule",
        "json" | "jsonc" => "json",
        "gitignore" => "gitignore",
        "toml" => "toml",
        "yml" | "yaml" => "yaml",
        "properties" => "properties",
        "html" | "htm" => "html",
        "js" | "jsx" => "javaScript",
        "ts" | "tsx" => "typeScript",
        "java" => "java",
        "sh" | "bash" | "ps1" => "shell",
        "png" | "jpg" | "gif" | "webp" => "image",
        "zip" | "7z" | "jar" => "archive",
        "scratches" => "scratches",
        _ => return icon("icons/file.svg").into_any_element(),
    };
    let name = format!("icons/ft-{}{}.svg", asset, if is_dark() { "_dark" } else { "" });
    gpui::img(SharedString::from(name)).size(px(16.)).flex_none().into_any_element()
}

/// One column of a table header.
#[derive(Clone, Copy)]
pub struct TableColumn {
    /// Header text.
    pub title: &'static str,
    /// Fixed width in logical pixels.
    pub width: f32,
}

/// A selectable tool window tab.
pub fn tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    interactive(id.into())
        .h(px(28.0))
        .px(px(10.0))
        .when(active, |el| el.bg(rgb(selection_dim())))
        .text_color(rgb(fg()))
        .child(label.into())
        .on_click(on_click)
}

/// A small filter or toolbar chip.
pub fn chip(label: impl Into<SharedString>, active: bool) -> gpui::Stateful<Div> {
    let label = label.into();
    interactive(label.clone())
        .h(px(metrics::TREE_ROW))
        .px(px(6.0))
        .when(active, |el| el.bg(rgb(selection_dim())))
        .text_color(rgb(if active { fg() } else { muted() }))
        .child(label)
}

/// A table header row with fixed column widths.
pub fn table_header(columns: &[TableColumn]) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .h(px(metrics::TREE_ROW))
        .px_2()
        .gap_2()
        .bg(rgb(chrome()))
        .text_size(px(metrics::SMALL))
        .text_color(rgb(muted()));
    for column in columns {
        row = row.child(div().w(px(column.width)).flex_none().overflow_hidden().child(column.title));
    }
    row
}

/// A table row with the shared 24 pixel height, selection and hover colours.
pub fn table_row(
    id: impl Into<gpui::ElementId>,
    selected: bool,
    hovered: bool,
    cells: impl IntoIterator<Item = Div>,
) -> gpui::Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .h(px(metrics::TREE_ROW))
        .px_2()
        .gap_2()
        .text_size(px(metrics::SMALL))
        .cursor_pointer()
        .bg(if selected {
            rgb(selection())
        } else if hovered {
            rgb(hover())
        } else {
            rgb(panel())
        })
        .children(cells)
}

/// A one pixel horizontal or vertical separator.
pub fn separator(horizontal: bool) -> impl IntoElement {
    if horizontal {
        div().h(px(1.0)).w_full().bg(rgb(border()))
    } else {
        div().w(px(1.0)).h_full().bg(rgb(border()))
    }
}

/// The empty payload that GPUI carries while a splitter is dragged.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplitHandle {
    PreviewBottom,
    PreviewRight,
    Summary,
    Details,
    Branches,
    Message,
}

struct SplitPreview;

impl Render for SplitPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A vertical splitter handle.
///
/// `on_drag_start` records the pointer and the current width. `on_drag_move`
/// receives every move until the button is released, including moves outside
/// the eight pixel handle.
pub fn splitter<T: Clone + 'static>(
    id: impl Into<SharedString>,
    drag_value: T,
    on_drag_start: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_drag_move: impl Fn(&DragMoveEvent<T>, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id.into())
        .w(px(8.0))
        .h_full()
        .flex_none()
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(|s| s.bg(rgb(selection_dim())))
        .child(div().w(px(1.0)).h_full().bg(rgb(border())))
        .on_mouse_down(MouseButton::Left, on_drag_start)
        .on_drag(drag_value, |_, _, _, cx| cx.new(|_| SplitPreview))
        .on_drag_move(on_drag_move)
}

pub fn horizontal_splitter(
    id: &'static str,
    handle: SplitHandle,
    on_start: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_move: impl Fn(&DragMoveEvent<SplitHandle>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(6.0))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .cursor(CursorStyle::ResizeUpDown)
        .hover(|s| s.bg(rgb(selection_dim())))
        .child(div().h(px(1.0)).w_full().bg(rgb(border())))
        .on_mouse_down(MouseButton::Left, on_start)
        .on_drag(handle, |_, _, _, cx| cx.new(|_| SplitPreview))
        .on_drag_move(on_move)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_icons_load_alongside_the_workbench_icons() {
        let icons = MenuAssets.list("icons/").unwrap();
        assert_eq!(icons.len(), 4);
        for path in icons {
            assert!(Assets.load(&path).unwrap().is_some());
        }
        assert!(Assets.load("icons/unified.svg").unwrap().is_some());
        assert!(Assets.load("icons/absent.svg").unwrap().is_none());
    }

    #[test]
    fn m0_editor_text_uses_the_editor_face_independently_of_the_shell() {
        let mut settings = rebased_core::Settings::default();
        let options = &mut settings.preferences;
        options.custom_font = true;
        options.ui_size = 12;
        options.editor_font = "Consolas".into();
        options.editor_size = 18;
        options.line_spacing = 15;
        options.ligatures = false;
        let previous = STYLE.with(|style| style.replace(crate::colors::Style::resolve(&settings, false)));
        let mut sample = editor_text(div());
        let shell = body();
        set_style(previous);
        let text = sample.text_style();
        assert_eq!(shell, 12.);
        assert_eq!(text.font_family.as_deref(), Some("Consolas"));
        assert_eq!(text.font_size, Some(px(18.).into()));
        assert_eq!(text.line_height, Some(px(36.).into()));
        assert_eq!(text.font_features, Some(font_features(false)));
    }

    #[test]
    fn m5_reader_options_only_change_read_only_text() {
        let mut settings = rebased_core::Settings::default();
        settings.preferences.editor_size = 18;
        settings.preferences.line_spacing = 15;
        settings.preferences.reader_ligatures = true;
        settings.preferences.reader_line_spacing = true;
        let previous = STYLE.with(|style| style.replace(crate::colors::Style::resolve(&settings, false)));
        let disabled = reader_text(div());
        settings.preferences.reader_mode = true;
        set_style(crate::colors::Style::resolve(&settings, false));
        let mut reader = reader_text(div());
        let editor = editor_text(div());
        let height = reader_height();
        settings.preferences.ligatures = true;
        settings.preferences.reader_ligatures = false;
        set_style(crate::colors::Style::resolve(&settings, false));
        let mut inherited = reader_text(div());
        set_style(previous);
        assert_eq!(height, 44.);
        assert_eq!(reader.text_style().line_height, Some(px(height).into()));
        assert_eq!(reader.text_style().font_features, Some(font_features(true)));
        assert_eq!(inherited.text_style().font_features, Some(font_features(true)));
        for mut normal in [disabled, editor] {
            assert_eq!(normal.text_style().line_height, Some(px(36.).into()));
            assert_eq!(normal.text_style().font_features, Some(font_features(false)));
        }
    }

    #[test]
    fn m5_native_metrics_match_the_windows_design() {
        let tokens: serde_json::Value = serde_json::from_str(include_str!("../../../../design/tokens.json")).unwrap();
        for (key, value) in [
            ("navRow", metrics::SETTINGS_ROW),
            ("railWidth", metrics::SETTINGS_NAV),
            ("formStep", metrics::SETTINGS_STEP),
            ("buttonHeight", metrics::FIELD),
            ("treeRow", metrics::TREE_ROW),
            ("logRow", metrics::LOG_ROW),
        ] {
            assert_eq!(tokens[key].as_f64(), Some(f64::from(value)), "{key}");
        }
        let dark = Palette::DARK;
        for (key, value) in [
            ("accent", dark.accent),
            ("active", dark.selection),
            ("ink", dark.fg),
            ("chrome", dark.chrome),
            ("log", dark.log),
            ("branch", dark.graph),
            ("surface", dark.panel),
        ] {
            assert_eq!(tokens[key], format!("#{value:06X}"), "{key}");
        }
    }

    #[test]
    fn m0_find_highlights_leave_the_selection_and_unmatched_syntax_intact() {
        for name in ["Islands Dark", "Light"] {
            let e = crate::colors::Editor::from_name(name);
            let syntax = gpui::HighlightStyle {
                color: Some(rgb(e.keyword).into()),
                ..Default::default()
            };
            let runs = diff_highlights([(0..5, syntax), (7..15, syntax)].into_iter(), vec![2..9], Some(4..6), e);
            let result = with_find_matches(runs, vec![1..3, 3..8, 12..14], Some(&(4..6)), e.find);
            assert!(result.windows(2).all(|w| w[0].0.end <= w[1].0.start));
            for i in 0..15 {
                let style = result.iter().find(|(r, _)| r.contains(&i)).unwrap().1;
                let expected = match i {
                    4..6 => Some(e.selection),
                    1..8 | 12..14 => Some(e.find.bg),
                    8 => Some(e.changed),
                    _ => None,
                };
                assert_eq!(style.background_color, expected.map(|c| rgb(c).into()), "{name} byte {i}");
                if matches!(i, 1 | 2 | 3 | 7 | 12 | 13) {
                    assert_eq!(style.color, e.find.fg.map(|c| rgb(c).into()).or(syntax.color));
                }
                if matches!(i, 0 | 4 | 8 | 14) {
                    assert_eq!(style.color, syntax.color);
                }
            }
        }
    }

    #[test]
    fn m0_diff_selection_owns_the_background_even_when_word_ranges_match() {
        for name in ["Islands Dark", "Light"] {
            let e = crate::colors::Editor::from_name(name);
            let keyword = gpui::HighlightStyle {
                color: Some(rgb(e.keyword).into()),
                ..Default::default()
            };
            for selected in [2..7, 3..5, 0..3, 4..10, 0..15, 12..15] {
                let runs = diff_highlights(
                    [(0..2, keyword), (3..6, keyword), (9..14, keyword)].into_iter(),
                    vec![2..7, 9..12],
                    Some(selected.clone()),
                    e,
                )
                .collect::<Vec<_>>();
                for i in 0..15 {
                    let style = runs.iter().find(|(r, _)| r.contains(&i)).map(|(_, s)| *s).unwrap_or_default();
                    let expected = if selected.contains(&i) {
                        Some(e.selection)
                    } else if (2..7).contains(&i) || (9..12).contains(&i) {
                        Some(e.changed)
                    } else {
                        None
                    };
                    assert_eq!(
                        style.background_color,
                        expected.map(|c| rgb(c).into()),
                        "{name} byte {i}, {selected:?}"
                    );
                    if (3..6).contains(&i) {
                        assert_eq!(style.color, keyword.color);
                    }
                }
            }
        }
    }

    #[test]
    fn m0_buttons_install_one_set_of_interaction_styles() {
        for active in [false, true] {
            let _ = stripe_button("icons/settings.svg", "Settings", active);
            let _ = button("m0-test-button", "Apply", active);
        }
    }

    #[test]
    fn m1_icons_are_resolvable_and_sorted() {
        assert!(ICONS.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for name in ["project", "commit", "terminal", "vcs", "notifications"] {
            for variant in ["", "_dark", "@20x20", "@20x20_dark"] {
                let path = format!("icons/{name}{variant}.svg");
                assert!(Assets.load(&path).unwrap().is_some(), "{path}");
            }
        }
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }

    #[test]
    fn m1_messages_are_unambiguous() {
        let mut keys = std::collections::HashSet::new();
        for line in MESSAGES.lines().filter(|s| !s.is_empty()) {
            let (key, text) = line.split_once('=').unwrap();
            assert!(keys.insert(key) && !text.is_empty(), "{line}");
        }
    }
}
