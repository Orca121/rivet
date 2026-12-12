//! Shared UI assets and metrics for the GPUI surfaces.
//!
//! The fonts and the SVG icons come from the original Rebased runtime and the
//! IntelliJ Community icon set. They are embedded so the release does not
//! depend on the original installation.

use std::borrow::Cow;

use gpui::{
    div, px, rgb, svg, App, AssetSource, ClickEvent, InteractiveElement, IntoElement, ParentElement, Result, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

/// The UI font used by the original New UI.
pub const FONT_UI: &str = "Inter";
/// The monospace font used for diffs, logs and commit bodies.
pub const FONT_MONO: &str = "JetBrains Mono";

/// Background of the editor area and the tool windows.
pub const BG: u32 = 0x1e1e1e;
/// Background of the top bar, the stripe and the status bar.
pub const CHROME: u32 = 0x26282c;
/// Default foreground text.
pub const FG: u32 = 0xd4d4d4;
/// Secondary text and inactive icons.
pub const MUTED: u32 = 0x8c8f95;
/// Separator lines.
pub const BORDER: u32 = 0x40434a;
/// Selection and focus accent.
pub const ACCENT: u32 = 0x3871e1;

/// Embedded assets for `gpui::svg`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/vcs.svg" => Some(include_bytes!("../assets/icons/vcs.svg")),
            "icons/project.svg" => Some(include_bytes!("../assets/icons/project.svg")),
            "icons/branch.svg" => Some(include_bytes!("../assets/icons/branch.svg")),
            "icons/commit.svg" => Some(include_bytes!("../assets/icons/commit.svg")),
            "icons/search.svg" => Some(include_bytes!("../assets/icons/search.svg")),
            "icons/bookmarks.svg" => Some(include_bytes!("../assets/icons/bookmarks.svg")),
            "icons/settings.svg" => Some(include_bytes!("../assets/icons/settings.svg")),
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

/// A 16 px icon from the embedded IntelliJ New UI set.
pub fn icon(path: &'static str) -> impl IntoElement {
    svg().path(path).w(px(16.0)).h(px(16.0)).text_color(rgb(FG))
}

/// An icon at the given size.
pub fn icon_at(path: &'static str, size: f32) -> impl IntoElement {
    svg().path(path).w(px(size)).h(px(size)).text_color(rgb(FG))
}

/// A 28 px tool-window button that holds an embedded icon.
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
        .bg(if active { rgb(ACCENT) } else { rgb(CHROME) })
        .child(icon(icon_path))
        .on_click(on_click)
}

/// A compact IntelliJ style push button.
///
/// The caller attaches the click handler, so the primitive stays free of view
/// specific state.
pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, primary: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded_sm()
        .text_xs()
        .cursor_pointer()
        .bg(rgb(if primary { ACCENT } else { 0x3a3d41 }))
        .text_color(rgb(0xffffff))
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
        .border_color(rgb(if checked { ACCENT } else { MUTED }))
        .bg(rgb(if checked { ACCENT } else { BG }))
        .text_size(px(10.0))
        .text_color(rgb(0xffffff))
        .child(if checked { "✓" } else { "" })
}

/// A one pixel horizontal or vertical separator.
pub fn separator(horizontal: bool) -> impl IntoElement {
    if horizontal {
        div().h(px(1.0)).w_full().bg(rgb(BORDER))
    } else {
        div().w(px(1.0)).h_full().bg(rgb(BORDER))
    }
}
