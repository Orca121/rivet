//! Maps the IntelliJ New UI palette onto the GPUI Kit component theme.
//!
//! The application keeps its own tokens for the hand-built surfaces. This
//! module is the bridge for components taken from `gpui-kit`, so a table,
//! menu or dialog uses the same background, text and accent as the shell.

use gpui::component::{Theme, ThemeMode};
use gpui::{px, rgb, App};

use crate::ui;

/// Install the IntelliJ palette for the given colour mode.
pub fn install(cx: &mut App, dark: bool) {
    apply(cx, dark, if dark { ui::Palette::DARK } else { ui::Palette::LIGHT }, false);
}

pub fn apply(cx: &mut App, dark: bool, palette: ui::Palette, contrast_scrollbars: bool) {
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    ui::set_palette(palette);
    Theme::update(cx, |theme| {
        theme.colors.background = rgb(palette.bg).into();
        theme.colors.foreground = rgb(palette.fg).into();
        theme.colors.border = rgb(palette.border).into();
        theme.colors.muted = rgb(palette.panel).into();
        theme.colors.muted_foreground = rgb(palette.muted).into();
        theme.colors.secondary = rgb(palette.panel).into();
        theme.colors.secondary_hover = rgb(palette.hover).into();
        theme.colors.secondary_active = rgb(palette.selection).into();
        theme.colors.secondary_foreground = rgb(palette.fg).into();
        theme.colors.primary = rgb(palette.accent).into();
        theme.colors.primary_hover = rgb(palette.accent_hover).into();
        theme.colors.primary_active = rgb(palette.accent_pressed).into();
        theme.colors.primary_foreground = rgb(palette.accent_text).into();
        theme.colors.accent = rgb(palette.accent).into();
        theme.colors.accent_foreground = rgb(palette.accent_text).into();
        let editor = ui::editor();
        theme.colors.selection = rgb(editor.selection).into();
        theme.colors.caret = rgb(editor.caret).into();
        theme.colors.ring = rgb(palette.accent).into();
        theme.colors.input = rgb(palette.outline).into();
        theme.colors.popover = rgb(palette.button).into();
        theme.colors.popover_foreground = rgb(palette.fg).into();
        theme.colors.scrollbar = gpui::transparent_black().into();
        theme.colors.scrollbar_thumb = rgb(if contrast_scrollbars { palette.fg } else { palette.outline }).into();
        theme.colors.scrollbar_thumb_hover = rgb(if contrast_scrollbars {
            if dark {
                0xffffff
            } else {
                0
            }
        } else {
            palette.muted
        })
        .into();
        theme.colors.list = rgb(palette.panel).into();
        theme.colors.list_hover = rgb(palette.hover).into();
        theme.colors.list_active = rgb(palette.selection).into();
        theme.colors.list_head = rgb(palette.chrome).into();
        theme.colors.table = rgb(palette.panel).into();
        theme.colors.table_head = rgb(palette.chrome).into();
        theme.colors.table_head_foreground = rgb(palette.muted).into();
        theme.colors.table_hover = rgb(palette.hover).into();
        theme.colors.table_active = rgb(palette.selection).into();
        theme.colors.table_row_border = rgb(palette.border).into();
        theme.colors.tab_bar = rgb(palette.panel).into();
        theme.colors.tab = rgb(palette.panel).into();
        theme.colors.tab_active = rgb(palette.selection_dim).into();
        theme.colors.tab_active_foreground = rgb(palette.fg).into();
        theme.colors.tab_foreground = rgb(palette.muted).into();
        theme.colors.title_bar = rgb(palette.chrome).into();
        theme.colors.title_bar_border = rgb(palette.border).into();
        theme.colors.status_bar = rgb(palette.chrome).into();
        theme.colors.status_bar_border = rgb(palette.border).into();
        theme.colors.sidebar = rgb(palette.chrome).into();
        theme.colors.sidebar_foreground = rgb(palette.fg).into();
        theme.colors.sidebar_border = rgb(palette.border).into();
        theme.colors.danger = rgb(palette.error).into();
        theme.colors.success = rgb(palette.success).into();
        theme.font_family = ui::font();
        theme.font_size = px(ui::body());
        theme.mono_font_family = ui::editor_font();
        theme.mono_font_size = px(ui::editor_size());
        let style = &mut std::sync::Arc::make_mut(&mut theme.highlight_theme).style;
        style.editor_background = Some(rgb(editor.bg).into());
        style.editor_foreground = Some(rgb(editor.fg).into());
        style.editor_gutter_background = Some(rgb(editor.gutter).into());
        style.editor_active_line = Some(rgb(if ui::highlight_line() { editor.current } else { editor.bg }).into());
        theme.radius = px(ui::metrics::RADIUS);
        theme.radius_lg = px(ui::metrics::ISLAND);
    });
}
