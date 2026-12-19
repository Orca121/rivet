//! Shared directory input for project and settings dialogs.
use super::*;
use gpui::component::input::{Input, InputState};
use gpui::{Div, Entity, PathPromptOptions};

pub(super) fn directory_input(field: &Entity<InputState>, label: &'static str, cx: &Context<RootView>) -> Div {
    let input = field.clone();
    let tip = ui::message("folder.browse");
    div()
        .flex()
        .items_center()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(ui::field(Input::new(field).aria_label(label), ui::metrics::FIELD)),
        )
        .child(
            ui::action("choose-folder", "icons/folder.svg", tip, false).on_click(cx.listener(move |_, _, window, cx| {
                let field = input.downgrade();
                let pick = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(tip.into()),
                });
                cx.spawn_in(window, async move |_, cx| {
                    if let Ok(Ok(Some(paths))) = pick.await {
                        if let Some(path) = paths.first().and_then(|path| path.to_str()) {
                            let _ = field.update_in(cx, |input, window, cx| {
                                input.set_value(path.to_owned(), window, cx);
                                input.focus(window, cx);
                            });
                        }
                    }
                })
                .detach();
            })),
        )
}
