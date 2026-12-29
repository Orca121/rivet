use super::*;
use gpui::base::FocusTrapElement;

pub(crate) enum Leave {
    Visit(Surface),
    Repository(PathBuf),
    Exit,
    Restore,
}

pub(super) struct Confirmation {
    action: Leave,
    container: FocusHandle,
    keep: FocusHandle,
    discard: FocusHandle,
}

impl Confirmation {
    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        if !self.discard.is_focused(window) && !self.keep.is_focused(window) {
            window.focus(&self.keep, cx);
        }
    }
}

impl RootView {
    pub(crate) fn protect_merge(&mut self, action: Leave, cx: &mut Context<Self>) -> bool {
        let Some(editor) = &mut self.conflict_editor else { return false };
        if editor.confirmation.is_some() {
            return true;
        }
        if editor.result.read(cx).value().as_ref() == editor.initial_text().as_ref() {
            return false;
        }
        editor.confirmation = Some(Confirmation {
            action,
            container: cx.focus_handle(),
            keep: cx.focus_handle().tab_stop(true),
            discard: cx.focus_handle().tab_stop(true),
        });
        self.menu = None;
        cx.notify();
        true
    }

    fn finish_merge_prompt(&mut self, discard: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.conflict_editor.as_mut().and_then(|editor| editor.confirmation.take()) else {
            return;
        };
        cx.notify();
        if !discard {
            self.focus_merge_result(window, cx);
            return;
        }
        if !matches!(prompt.action, Leave::Restore) {
            self.conflict_editor = None;
            self.git.merge_path = None;
            window.focus(&self.focus_handle, cx);
        }
        match prompt.action {
            Leave::Visit(surface) => self.set_surface(surface, cx),
            Leave::Repository(path) => {
                self.set_surface(self.merge_return, cx);
                self.open_repository(path, cx);
            }
            Leave::Exit => {
                self.set_surface(self.merge_return, cx);
                if !self.protect_editor(project_editor::Leave::Exit, cx) {
                    window.remove_window();
                }
            }
            Leave::Restore => self.resolve_current(None, window, cx),
        }
    }

    pub(crate) fn merge_prompt_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(prompt) = self.conflict_editor.as_ref().and_then(|editor| editor.confirmation.as_ref()) else {
            return false;
        };
        let discard = prompt.discard.is_focused(window);
        let mods = event.keystroke.modifiers;
        if !event.is_held && !mods.control && !mods.alt && !mods.platform {
            match event.keystroke.key.as_str() {
                "escape" => self.finish_merge_prompt(false, window, cx),
                "enter" | "space" => self.finish_merge_prompt(discard, window, cx),
                "left" | "right" => window.focus(if discard { &prompt.keep } else { &prompt.discard }, cx),
                _ => {}
            }
        }
        cx.stop_propagation();
        window.prevent_default();
        true
    }

    pub(crate) fn merge_prompt(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let editor = self.conflict_editor.as_ref()?;
        let prompt = editor.confirmation.as_ref()?;
        let p = ui::palette();
        let discard = if matches!(prompt.action, Leave::Restore) {
            "merge.restore"
        } else {
            "merge.discard"
        };
        let dialog = div()
            .w(px(436.))
            .max_w(gpui::relative(0.95))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(p.bg))
            .text_color(rgb(p.fg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(8.))
            .shadow_xl()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("merge.discard.title")))
            .child(div().truncate().text_color(rgb(p.muted)).child(editor.file.path().to_owned()))
            .child(div().whitespace_normal().child(tr("merge.discard.detail")))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        ui::button(discard, tr(discard), false)
                            .track_focus(&prompt.discard)
                            .on_click(cx.listener(|this, _, window, cx| this.finish_merge_prompt(true, window, cx))),
                    )
                    .child(
                        ui::button("merge.keep", tr("merge.keep"), true)
                            .track_focus(&prompt.keep)
                            .on_click(cx.listener(|this, _, window, cx| this.finish_merge_prompt(false, window, cx))),
                    ),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .bg(gpui::rgba(0x00000044))
                .flex()
                .items_center()
                .justify_center()
                .child(dialog.focus_trap("merge-confirmation", &prompt.container))
                .into_any_element(),
        )
    }
}
