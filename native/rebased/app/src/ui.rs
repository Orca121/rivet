//! Shared UI assets, theme palette and primitives for the GPUI surfaces.
//!
//! The fonts and the SVG icons come from the original Rebased runtime and the
//! IntelliJ Community icon set. They are embedded so the release does not
//! depend on the original installation.

use std::borrow::Cow;
use std::sync::RwLock;

use gpui::{
    div, px, rgb, svg, App, AppContext, AssetSource, ClickEvent, Context, CursorStyle, Div, DragMoveEvent, FontWeight, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, ParentElement, Render, Result, SharedString, StatefulInteractiveElement, Styled, Window,
};

/// The UI font used by the original New UI.
pub const FONT_UI: &str = "Inter";
/// The monospace font used for diffs, logs and commit bodies.
pub const FONT_MONO: &str = "JetBrains Mono";

/// The colours of one theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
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
        bg: 0x1e1f22,
        chrome: 0x2b2d30,
        panel: 0x1e1f22,
        fg: 0xdfe1e5,
        muted: 0x868a91,
        border: 0x393b40,
        accent: 0x3574f0,
        accent_text: 0xffffff,
        selection: 0x2e436e,
        selection_dim: 0x253a5e,
        button: 0x393b40,
        hover: 0x2e3035,
        error: 0xe55a5a,
        success: 0x62b543,
        add_bg: 0x1f3a29,
        remove_bg: 0x3a2024,
    };

    /// The IntelliJ New UI light palette.
    pub const LIGHT: Self = Self {
        bg: 0xffffff,
        chrome: 0xf2f3f5,
        panel: 0xf7f8fa,
        fg: 0x1e1f22,
        muted: 0x6c707e,
        border: 0xd1d3d9,
        accent: 0x3574f0,
        accent_text: 0xffffff,
        selection: 0xd4e2ff,
        selection_dim: 0xbcd7ff,
        button: 0xe8eaed,
        hover: 0xe9ecf0,
        error: 0xd13b3b,
        success: 0x1a7f37,
        add_bg: 0xe6f4ea,
        remove_bg: 0xfdecec,
    };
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

/// The current added line background.
pub fn add_bg() -> u32 {
    palette().add_bg
}

/// The current deleted line background.
pub fn remove_bg() -> u32 {
    palette().remove_bg
}

/// Embedded assets for `gpui::svg` and `gpui::img`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "logo.svg" => Some(include_bytes!("../assets/logo.svg")),
            "icons/logo-mark.svg" => Some(include_bytes!("../assets/icons/logo-mark.svg")),
            "icons/vcs.svg" => Some(include_bytes!("../assets/icons/vcs.svg")),
            "icons/project.svg" => Some(include_bytes!("../assets/icons/project.svg")),
            "icons/branch.svg" => Some(include_bytes!("../assets/icons/branch.svg")),
            "icons/commit.svg" => Some(include_bytes!("../assets/icons/commit.svg")),
            "icons/search.svg" => Some(include_bytes!("../assets/icons/search.svg")),
            "icons/bookmarks.svg" => Some(include_bytes!("../assets/icons/bookmarks.svg")),
            "icons/settings.svg" => Some(include_bytes!("../assets/icons/settings.svg")),
            "icons/theme.svg" => Some(include_bytes!("../assets/icons/theme.svg")),
            "icons/refresh.svg" => Some(include_bytes!("../assets/icons/refresh.svg")),
            "icons/more.svg" => Some(include_bytes!("../assets/icons/more.svg")),
            "icons/close.svg" => Some(include_bytes!("../assets/icons/close.svg")),
            "icons/file.svg" => Some(include_bytes!("../assets/icons/file.svg")),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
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

/// The product mark: an accent square with the branch glyph.
pub fn logo(size: f32) -> impl IntoElement {
    div()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size * 0.22))
        .bg(rgb(accent()))
        .child(
            svg()
                .path("icons/logo-mark.svg")
                .w(px(size * 0.62))
                .h(px(size * 0.62))
                .text_color(rgb(0xffffff)),
        )
}

/// A 16 px icon from the embedded IntelliJ New UI set.
pub fn icon(path: &'static str) -> impl IntoElement {
    svg().path(path).w(px(16.0)).h(px(16.0)).text_color(rgb(fg()))
}

/// A 32 px tool-window button that holds an embedded icon.
pub fn icon_button(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .w(px(32.0))
        .h(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .bg(if active { rgb(accent()) } else { rgb(chrome()) })
        .child(icon(icon_path))
        .on_click(on_click)
}

/// A compact IntelliJ style push button.
///
/// The caller attaches the click handler, so the primitive stays free of view
/// specific state.
pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, primary: bool) -> gpui::Stateful<Div> {
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded_sm()
        .text_xs()
        .cursor_pointer()
        .bg(rgb(if primary { accent() } else { button_bg() }))
        .text_color(rgb(if primary { palette().accent_text } else { fg() }))
        .child(label.into())
}

/// A 14 px checkbox that the caller makes interactive.
pub fn checkbox(checked: bool) -> impl IntoElement {
    div()
        .w(px(14.0))
        .h(px(14.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.0))
        .border_1()
        .border_color(rgb(if checked { accent() } else { muted() }))
        .bg(rgb(if checked { accent() } else { bg() }))
        .text_size(px(10.0))
        .text_color(rgb(0xffffff))
        .child(if checked { "✓" } else { "" })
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
    div()
        .id(id.into())
        .flex()
        .items_center()
        .h(px(28.0))
        .px_3()
        .rounded_sm()
        .cursor_pointer()
        .bg(rgb(if active { panel() } else { chrome() }))
        .text_sm()
        .text_color(rgb(if active { fg() } else { muted() }))
        .child(label.into())
        .on_click(on_click)
}

/// A small filter or toolbar chip.
pub fn chip(label: impl Into<SharedString>, active: bool) -> gpui::Stateful<Div> {
    let label = label.into();
    div()
        .id(label.clone())
        .flex()
        .items_center()
        .h(px(24.0))
        .px_2()
        .rounded_sm()
        .text_xs()
        .cursor_pointer()
        .bg(rgb(if active { selection() } else { button_bg() }))
        .text_color(rgb(if active { fg() } else { muted() }))
        .child(label)
}

/// A table header row with fixed column widths.
pub fn table_header(columns: &[TableColumn]) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .h(px(24.0))
        .px_2()
        .gap_2()
        .bg(rgb(chrome()))
        .text_xs()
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
        .h(px(24.0))
        .px_2()
        .gap_2()
        .text_xs()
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

/// A tool window tab bar. The caller adds the trailing actions.
pub fn tool_window_tabs(tabs: &[(&'static str, bool)], icon_path: &'static str, height: f32) -> Div {
    let mut bar = div().flex().items_center().h(px(height)).px_1().gap_1().bg(rgb(chrome()));
    for (label, active) in tabs {
        bar = bar.child(
            div()
                .flex()
                .items_center()
                .h(px(height - 4.0))
                .px_3()
                .gap_1()
                .rounded_sm()
                .cursor_pointer()
                .bg(if *active { rgb(panel()) } else { rgb(chrome()) })
                .text_sm()
                .text_color(rgb(if *active { fg() } else { muted() }))
                .child(icon(icon_path))
                .child(*label),
        );
    }
    bar.child(div().flex_1())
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
#[derive(Clone, Copy)]
pub struct SplitHandle;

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
) -> impl IntoElement {
    div()
        .id(id.into())
        .w(px(8.0))
        .h_full()
        .flex_none()
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .child(div().w(px(1.0)).h_full().bg(rgb(border())))
        .on_mouse_down(MouseButton::Left, on_drag_start)
        .on_drag(drag_value, |_, _, _, cx| cx.new(|_| SplitPreview))
        .on_drag_move(on_drag_move)
}

/// A full-height, eight pixel column divider that starts a drag.
///
/// The parent cell must be positioned. The strip is invisible until the pointer
/// changes to the resize cursor.
pub fn column_handle<T: Clone + 'static>(
    id: impl Into<SharedString>,
    drag_value: T,
    on_drag_start: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_drag_move: impl Fn(&DragMoveEvent<T>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .absolute()
        .left(px(-4.0))
        .top_0()
        .h_full()
        .w(px(8.0))
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(MouseButton::Left, on_drag_start)
        .on_drag(drag_value, |_, _, _, cx| cx.new(|_| SplitPreview))
        .on_drag_move(on_drag_move)
}

/// The header of a tool window: icon, title and room for actions.
pub fn tool_window_header(title: impl Into<SharedString>, icon_path: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(34.0))
        .px_2()
        .gap_2()
        .bg(rgb(chrome()))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(icon_path))
        .child(title.into())
        .child(div().flex_1())
}
