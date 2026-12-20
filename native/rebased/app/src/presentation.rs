//! A timed description of the last workspace action.
use super::*;
use gpui::{AnyElement, Div, FontWeight};

pub(super) struct Notice {
    key: &'static str,
    shortcut: String,
    _expiry: gpui::Task<()>,
}

impl RootView {
    pub(super) fn present(&mut self, key: &'static str, shortcut: &'static str, cx: &mut Context<Self>) {
        let prefs = &self.settings.preferences;
        if !prefs.presentation {
            return;
        }
        let shortcut = prefs.keymap.shortcut(key).unwrap_or(shortcut).to_owned();
        let delay = std::time::Duration::from_secs(prefs.presentation_seconds.into());
        let expiry = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                view.presentation = None;
                cx.notify();
            });
        });
        self.presentation = Some(Notice {
            key,
            shortcut,
            _expiry: expiry,
        });
        cx.notify();
    }

    pub(super) fn presentation_overlay(&self) -> Option<AnyElement> {
        let action = self.presentation.as_ref()?;
        let prefs = &self.settings.preferences;
        if !prefs.presentation {
            return None;
        }
        let pos = prefs.presentation_position;
        let row = div()
            .absolute()
            .left_0()
            .w_full()
            .flex()
            .px(px(24.))
            .when(pos < 3, |d| d.top(px(60.)))
            .when(pos >= 3, |d| d.bottom(px(46.)))
            .when(pos % 3 == 1, |d| d.justify_center())
            .when(pos % 3 == 2, |d| d.justify_end());
        Some(
            row.child(badge(action.key, &action.shortcut, prefs.presentation_size))
                .into_any_element(),
        )
    }
}

pub(super) fn badge(key: &'static str, shortcut: &str, size: u8) -> Div {
    let p = ui::palette();
    let font = [14., 18., 24.][size.min(2) as usize];
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(18.))
        .py(px(10.))
        .bg(rgb(p.button))
        .border_1()
        .border_color(rgb(p.outline))
        .rounded(px(9.))
        .shadow_lg()
        .text_color(rgb(p.fg))
        .font_family(ui::font())
        .text_size(px(font))
        .line_height(px(font + 6.))
        .child(ui::message(key))
        .when(!shortcut.is_empty(), |d| {
            d.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(ui::link()))
                    .child(shortcut.to_owned()),
            )
        })
}
