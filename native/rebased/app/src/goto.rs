//! Go to a logical line and column in the active editor.
use super::*;
use gpui::{
    component::input::{Input, InputEvent, InputState},
    AnyElement, Entity, Subscription,
};
use ui::message as tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Address {
    Absolute { line: Option<usize>, column: usize },
    Relative(isize),
}

impl Address {
    fn parse(text: &str) -> Option<Self> {
        let input = text.trim();
        if input.starts_with(['+', '-']) {
            return input.parse::<i32>().ok().map(|n| Self::Relative(n as isize));
        }
        let end = input.bytes().take_while(u8::is_ascii_digit).count();
        let line = if end == 0 {
            None
        } else {
            Some(input[..end].parse::<usize>().ok()?.checked_sub(1)?)
        };
        let rest = input[end..].trim_start();
        let digits = rest.strip_prefix([':', ',']).unwrap_or(rest).trim_start();
        let column = if digits.is_empty() {
            0
        } else {
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            digits.parse::<usize>().ok()?.saturating_sub(1)
        };
        Some(Self::Absolute { line, column })
    }

    pub(super) fn resolve(self, current: usize, count: usize) -> (usize, usize) {
        let (row, column) = match self {
            Self::Absolute { line, column } => (line.unwrap_or(current), column),
            Self::Relative(delta) => (current.saturating_add_signed(delta), 0),
        };
        (row.min(count.saturating_sub(1)), column)
    }
}

fn next(column: usize, ch: char, tabs: usize) -> usize {
    if ch == '\t' {
        column + ui::tab_advance(column, tabs)
    } else {
        column + 1
    }
}

pub(super) fn column(chars: impl Iterator<Item = char>, tabs: usize) -> usize {
    chars.fold(0, |pos, ch| next(pos, ch, tabs))
}

pub(super) fn character(chars: impl Iterator<Item = char>, target: usize, tabs: usize) -> usize {
    let mut pos = 0;
    chars
        .take_while(|&ch| {
            pos = next(pos, ch, tabs);
            pos <= target
        })
        .count()
}

pub(super) struct Prompt {
    input: Entity<InputState>,
    previous: Option<FocusHandle>,
    focus: bool,
    _subscription: Subscription,
}

impl RootView {
    fn editor_coordinates(&self, cx: &App) -> Option<(usize, usize)> {
        if let Some(view) = self.active_diff() {
            return view.coordinates();
        }
        if self.surface != Surface::ProjectFile {
            return None;
        }
        self.project.active.editor.as_ref().map(|editor| editor.coordinates(cx))
    }

    pub(super) fn can_go_to_line(&self, cx: &App) -> bool {
        self.editor_coordinates(cx).is_some()
    }

    pub(super) fn open_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, column)) = self.editor_coordinates(cx) else {
            return;
        };
        let initial = format!("{}:{}", line + 1, column + 1);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.confirm_goto(window, cx);
            }
        });
        self.goto = Some(Prompt {
            input,
            previous: window.focused(cx),
            focus: true,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(super) fn sync_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = &mut self.goto {
            if std::mem::take(&mut prompt.focus) {
                prompt.input.update(cx, |state, cx| {
                    state.focus(window, cx);
                    state.select_all(window, cx);
                });
            }
        }
    }

    fn confirm_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = &self.goto else { return };
        let Some(address) = Address::parse(&prompt.input.read(cx).value()) else {
            prompt.input.update(cx, |v, cx| v.focus(window, cx));
            return;
        };
        self.sync_navigation();
        if self.active_diff().is_some() {
            if !self.goto_diff_line(address, window, cx) {
                return;
            }
        } else if let Some(editor) = &mut self.project.active.editor {
            editor.go_to(address, window, cx);
        } else {
            self.cancel_goto(window, cx);
            return;
        }
        self.goto = None;
        self.record_editor_jump();
        cx.notify();
    }

    pub(super) fn cancel_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = self.goto.take() {
            window.focus(prompt.previous.as_ref().unwrap_or(&self.focus_handle), cx);
            cx.notify();
        }
    }

    pub(super) fn goto_dialog(&self, prompt: &Prompt, cx: &Context<Self>) -> AnyElement {
        let p = ui::palette();
        let dialog = div()
            .flex()
            .flex_col()
            .w(px(364.))
            .max_w(gpui::relative(0.96))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.outline))
            .shadow_xl()
            .bg(rgb(p.panel))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .pl(px(14.))
                    .pr(px(6.))
                    .child(div().flex_1().child(tr("goto.title")))
                    .child(
                        ui::action("goto-dismiss", "icons/close.svg", tr("cancel"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel_goto(window, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .px(px(18.))
                    .pt(px(8.))
                    .pb(px(24.))
                    .child(div().flex_none().child(tr("goto.label")))
                    .child(div().w(px(200.)).min_w_0().child(ui::field(
                        Input::new(&prompt.input).aria_label(tr("goto.label")),
                        ui::metrics::FIELD,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .px(px(14.))
                    .pb(px(14.))
                    .child(
                        ui::button("goto-ok", tr("goto.ok"), true)
                            .min_w(px(72.))
                            .on_click(cx.listener(|this, _, window, cx| this.confirm_goto(window, cx))),
                    )
                    .child(
                        ui::button("goto-cancel", tr("cancel"), false)
                            .min_w(px(72.))
                            .on_click(cx.listener(|this, _, window, cx| this.cancel_goto(window, cx))),
                    ),
            );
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
            .child(dialog)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_parse_line_column_and_signed_line_distances() {
        for (input, expected) in [
            ("42", (41, 0)),
            ("42:7", (41, 6)),
            (" 42  , 7 ", (41, 6)),
            ("42  7", (41, 6)),
            (":3", (9, 2)),
            ("  ", (9, 0)),
            ("123:0", (49, 0)),
            ("42:", (41, 0)),
            ("-9", (0, 0)),
            ("+3", (12, 0)),
            ("-300", (0, 0)),
            ("+200", (49, 0)),
        ] {
            assert_eq!(Address::parse(input).unwrap().resolve(9, 50), expected, "{input}");
        }
        for input in [
            "0",
            "0:3",
            "1:-3",
            "2:+9",
            "foo",
            "42:1:4",
            "+",
            "-1:2",
            "9999999999999999999999",
            "2.4",
        ] {
            assert_eq!(Address::parse(input), None, "{input}");
        }
    }

    #[test]
    fn m0_logical_columns_use_tab_stops_and_preserve_unicode_boundaries() {
        let line = "a\t猫🙂\tZ";
        for (offset, position) in [0, 1, 4, 5, 6, 8, 9].into_iter().enumerate() {
            assert_eq!(column(line.chars().take(offset), 4), position);
            assert_eq!(character(line.chars(), position, 4), offset);
        }
        assert_eq!(character(line.chars(), 2, 4), 1);
        assert_eq!(character(line.chars(), 1000, 4), 6);
    }
}
