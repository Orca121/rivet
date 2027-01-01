use super::*;
use gpui::base::{
    slider::{SliderEvent, SliderState},
    Slider, SliderIndicator, SliderThumb, SliderTrack,
};
use rebased_core::settings::DiffHistory;

const MODES: [Option<u8>; 5] = [Some(1), Some(2), Some(4), Some(8), None];

pub(super) struct ContextSlider {
    state: Entity<SliderState>,
    focus: FocusHandle,
    _subscription: Subscription,
    log: bool,
}

fn history_label(mode: DiffHistory) -> &'static str {
    tr(match mode {
        DiffHistory::Always => "diffHistoryAlways",
        DiffHistory::OnlyIfOpen => "diffHistoryOpen",
        DiffHistory::Never => "diffHistoryNever",
    })
}

fn position(value: Option<u8>) -> usize {
    MODES.iter().position(|&item| item == value).unwrap_or_else(|| {
        let lines = value.unwrap_or_default();
        (0..4)
            .min_by_key(|&i| MODES[i].unwrap_or_default().abs_diff(lines))
            .unwrap_or_default()
    })
}

fn change_context(draft: &mut Settings, index: usize) {
    if let Some(&lines) = MODES.get(index) {
        draft.preferences.change_diff.context = lines;
        draft.preferences.log_diff.context = lines;
    }
}

impl Dialog {
    pub(super) fn sync_diff_context(&mut self, log: bool, cx: &mut Context<RootView>) {
        if self.page != "diffBehavior" || self.diff_context.is_some() {
            return;
        }
        let options = &self.draft.preferences;
        let current = if log { options.log_diff } else { options.change_diff };
        let state = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(4.)
                .step(1.)
                .default_value(position(current.context) as f32)
        });
        let subscription = cx.subscribe(&state, |root, _, event: &SliderEvent, cx| {
            if let Some(dialog) = root.preferences.as_mut().filter(|d| d.page == "diffBehavior") {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                change_context(&mut dialog.draft, value.end() as usize);
                cx.notify();
            }
        });
        self.diff_context = Some(ContextSlider {
            state,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            _subscription: subscription,
            log,
        });
    }

    pub(super) fn diff_behavior(&self, body: Div, cx: &Context<RootView>) -> Div {
        let options = &self.draft.preferences;
        let mut section = column().pl(px(24.)).gap(px(6.));
        if let Some(slider) = &self.diff_context {
            let context = if slider.log { options.log_diff } else { options.change_diff }.context;
            section = section.child(
                row()
                    .items_start()
                    .gap(px(26.))
                    .child(label("diffContext").pt(px(3.)))
                    .child(slider.render(cx)),
            );
            if !MODES.contains(&context) {
                section = section.child(
                    row()
                        .gap_1()
                        .child(note("diffContextCustom"))
                        .child(context.unwrap_or_default().to_string()),
                );
            }
            if options.change_diff.context != options.log_diff.context {
                section = section.child(note("diffContextMixed"));
            }
        }
        let history = Choice::new(
            "diffHistory",
            history_label(options.diff_history),
            170.,
            DiffHistory::ALL.map(history_label),
            |s, v| {
                if let Some(mode) = DiffHistory::ALL.into_iter().find(|&mode| history_label(mode) == v) {
                    s.preferences.diff_history = mode;
                }
            },
        );
        body.child(heading("diffSection"))
            .child(
                section
                    .child(check(
                        "diffNext",
                        options.diff_next_file,
                        |s, v| s.preferences.diff_next_file = v,
                        cx,
                    ))
                    .child(row().gap(px(16.)).child(label("diffHistory")).child(history.render(cx))),
            )
            .child(heading("mergeSection"))
            .child(column().pl(px(24.)).gap(px(6.)).child(check(
                "mergeGutter",
                options.merge_gutter,
                |s, v| s.preferences.merge_gutter = v,
                cx,
            )))
    }
}

impl ContextSlider {
    fn render(&self, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let index = self.state.read(cx).value().end() as usize;
        let width = (ui::body() * 12.).max(160.);
        let focus = self.focus.clone();
        let handle = self.focus.clone();
        let thumb = SliderThumb::new(&self.state)
            .absolute()
            .left(gpui::relative(index as f32 / 4.))
            .ml(px(-7.5))
            .top(px(-6.))
            .w(px(15.))
            .h(px(17.))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let origin = bounds.origin;
                        let at = |x, y| origin + point(px(x), px(y));
                        let mut outline = PathBuilder::fill();
                        outline.move_to(at(2., 0.));
                        outline.line_to(at(13., 0.));
                        outline.cubic_bezier_to(at(15., 2.), at(14., 0.), at(15., 1.));
                        outline.line_to(at(15., 10.));
                        outline.line_to(at(7.5, 17.));
                        outline.line_to(at(0., 10.));
                        outline.line_to(at(0., 2.));
                        outline.cubic_bezier_to(at(2., 0.), at(0., 1.), at(1., 0.));
                        outline.close();
                        if let Ok(path) = outline.build() {
                            window.paint_path(path, rgb(if handle.is_focused(window) { p.accent } else { p.icon }));
                        }
                    },
                )
                .size_full(),
            );
        let track = SliderTrack::new(&self.state)
            .flex()
            .items_center()
            .h(px(24.))
            .w_full()
            .capture_any_mouse_down(move |event, window, cx| {
                if event.button == MouseButton::Left {
                    window.focus(&focus, cx);
                }
            })
            .child(
                SliderIndicator::new(&self.state)
                    .relative()
                    .w_full()
                    .h(px(3.))
                    .bg(rgb(p.outline))
                    .child(thumb),
            );
        let slider = Slider::new(&self.state)
            .track_focus(&self.focus)
            .accessibility_label(tr("diffContext"))
            .flex()
            .w_full()
            .child(track);
        let mut ticks = div().relative().h(px(ui::body() + 10.)).w_full();
        for (i, mode) in MODES.into_iter().enumerate() {
            let name = mode.map_or_else(|| tr("diffContextOff").to_owned(), |n| n.to_string());
            let state = self.state.clone();
            let focus = self.focus.clone();
            ticks = ticks.child(
                column()
                    .id(("context-tick", i))
                    .absolute()
                    .left(gpui::relative(i as f32 / 4.))
                    .ml(px(-width / 8.))
                    .top(px(-5.))
                    .w(px(width / 4.))
                    .items_center()
                    .cursor_pointer()
                    .child(div().w(px(1.)).h(px(7.)).bg(rgb(p.icon)))
                    .child(div().flex_none().whitespace_nowrap().child(name))
                    .on_click(cx.listener(move |root, _, window, cx| {
                        window.focus(&focus, cx);
                        if let Some(dialog) = &mut root.preferences {
                            change_context(&mut dialog.draft, i);
                            state.update(cx, |s, cx| s.set_value(i as f32, window, cx));
                            cx.notify();
                        }
                    })),
            );
        }
        column().w(px(width)).flex_none().child(slider).child(ticks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_diff_settings_distinguish_behavior_from_scheme_colors() {
        let settings = Settings::default();
        let mut dialog = Dialog::new(&settings, "diffBehavior");
        assert_eq!(parent("diff"), Some("scheme"));
        assert_eq!(parent("diffBehavior"), Some("tools"));
        assert_eq!(tr("diffBehavior"), tr("diff"));
        assert!(dialog.rows().contains(&("diffBehavior", 1)));
        dialog.filter("next file".into());
        assert!(dialog.rows().contains(&("diffBehavior", 1)));
        assert!(!dialog.rows().iter().any(|(page, _)| *page == "diff"));
    }

    #[test]
    fn m0_context_slider_edits_only_draft_folding_ranges() {
        let settings = Settings::parse("change_diff_context=0\nlog_diff_context=10\nlog_diff_unified=true\n");
        let mut draft = settings.clone();
        assert_eq!((position(Some(0)), position(Some(10))), (0, 3));
        for (i, lines) in MODES.into_iter().enumerate() {
            assert_eq!(position(lines), i);
            change_context(&mut draft, i);
            let p = &draft.preferences;
            assert_eq!((p.log_diff.context, p.change_diff.context), (lines, lines));
            assert!(p.log_diff.unified && !p.change_diff.unified);
            assert_eq!(Settings::parse(&draft.render()), draft);
        }
        assert_eq!(settings.preferences.change_diff.context, Some(0));
        assert_eq!(settings.preferences.log_diff.context, Some(10));
    }
}
