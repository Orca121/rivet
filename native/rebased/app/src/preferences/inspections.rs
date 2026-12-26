use super::*;
use crate::commit::Inspection;
use rebased_core::settings::{InspectionLevel, Preferences};

impl Inspection {
    fn caption(self) -> &'static str {
        match self {
            Self::Blank => "checkBlank",
            Self::Body => "checkBody",
            Self::Subject => "checkSubject",
        }
    }

    fn enable(self, o: &mut Preferences, enabled: bool) {
        match self {
            Self::Blank => o.check_blank = enabled,
            Self::Body => o.check_body = enabled,
            Self::Subject => o.check_subject = enabled,
        }
    }

    fn set_level(self, o: &mut Preferences, level: InspectionLevel) {
        match self {
            Self::Blank => o.blank_severity = level,
            Self::Body => o.body_severity = level,
            Self::Subject => o.subject_severity = level,
        }
    }
}

fn level_name(level: InspectionLevel) -> &'static str {
    tr(match level {
        InspectionLevel::Error => "inspectionError",
        InspectionLevel::Warning => "warning",
        InspectionLevel::WeakWarning => "weakWarning",
    })
}

impl RootView {
    pub(crate) fn configure_inspection(&mut self, rule: Inspection, cx: &mut Context<Self>) {
        self.open_settings("inspections", cx);
        if let Some(d) = &mut self.preferences {
            d.inspection = rule;
        }
    }

    pub(crate) fn inspection_notice(&self, rule: Inspection, cx: &Context<Self>) -> impl IntoElement + use<> {
        let level = rule.level(&self.settings.preferences);
        let color = match level {
            InspectionLevel::Error => ui::error(),
            InspectionLevel::Warning if ui::is_dark() => 0xe4b668,
            InspectionLevel::Warning => 0x996700,
            InspectionLevel::WeakWarning => ui::secondary(),
        };
        let text = format!("{} · {}", level_name(level), rule.message());
        let tip = format!("{}\n{}", text, tr("inspectionSettings"));
        div()
            .id("commit-inspection")
            .tab_index(0)
            .mx(px(12.))
            .mb(px(6.))
            .text_size(px(ui::small()))
            .text_color(rgb(color))
            .cursor_pointer()
            .hover(|s| s.underline())
            .truncate()
            .child(text)
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.configure_inspection(rule, cx)))
    }
}

impl Dialog {
    pub(super) fn inspection_page(&self, mut body: Div, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let p = ui::palette();
        let editor = self.page == "inspections";
        if editor {
            let count = Inspection::ALL.into_iter().filter(|rule| rule.enabled(o)).count();
            let all = count == Inspection::ALL.len();
            body = body.child(
                row()
                    .id("commit-inspections-group")
                    .gap(px(8.))
                    .h(px(ui::form_row()))
                    .tab_index(0)
                    .cursor_pointer()
                    .child(ui::check_state(all, count != 0 && !all))
                    .child(label("commitInspections"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            for rule in Inspection::ALL {
                                rule.enable(&mut d.draft.preferences, !all);
                            }
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    })),
            );
        } else {
            body = body
                .child(check("clear", o.clear_initial, |s, v| s.preferences.clear_initial = v, cx))
                .child(label("inspect").mt(px(21.)));
        }

        let mut list = column()
            .w(px(308.))
            .min_w_0()
            .min_h(px(120.))
            .border_1()
            .border_color(rgb(p.border))
            .p(px(4.));
        for rule in Inspection::ALL {
            let enabled = rule.enabled(o);
            let toggle = div()
                .id(SharedString::from(format!("inspection-box-{}", rule.caption())))
                .tab_index(0)
                .cursor_pointer()
                .child(ui::checkbox(enabled))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(d) = &mut this.preferences {
                        d.inspection = rule;
                        rule.enable(&mut d.draft.preferences, !enabled);
                    }
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }));
            let title = row()
                .id(rule.caption())
                .flex_1()
                .h_full()
                .px(px(6.))
                .rounded(px(4.))
                .when(rule == self.inspection, |el| el.bg(rgb(p.inactive)))
                .child(div().truncate().child(tr(rule.caption())))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(d) = &mut this.preferences {
                        d.inspection = rule;
                    }
                    cx.notify();
                }));
            let entry = row().h(px(ui::tree_row())).gap(px(6.));
            list = list.child(if editor {
                entry.child(toggle).child(title)
            } else {
                entry.child(title).child(toggle)
            });
        }
        let selected = self.inspection;
        let disabled = !selected.enabled(o);
        let mut details = column().flex_1().gap(px(8.)).pt(px(4.)).child(
            row().gap_2().child(label("severity")).child(
                Choice::new(
                    "severity",
                    level_name(selected.level(o)),
                    134.,
                    InspectionLevel::ALL.map(level_name),
                    move |s, value| {
                        if let Some(level) = InspectionLevel::ALL.into_iter().find(|&level| level_name(level) == value) {
                            selected.set_level(&mut s.preferences, level);
                        }
                    },
                )
                .disabled(disabled)
                .render(cx),
            ),
        );
        let margin = match selected {
            Inspection::Blank => None,
            Inspection::Body => Some(o.body_limit),
            Inspection::Subject => Some(o.subject_limit),
        };
        if let Some(limit) = margin {
            details = details.child(
                row().gap_2().child(label("limit")).child(
                    Choice::new("limit", limit, 67., [40, 50, 60, 70, 72, 80, 88, 100, 120, 140], move |s, v| {
                        if let Ok(limit) = v.parse() {
                            match selected {
                                Inspection::Body => s.preferences.body_limit = limit,
                                Inspection::Subject => s.preferences.subject_limit = limit,
                                Inspection::Blank => {}
                            }
                        }
                    })
                    .disabled(disabled)
                    .render(cx),
                ),
            );
        }
        if editor {
            details = details.child(div().text_color(rgb(ui::secondary())).whitespace_normal().child(selected.message()));
        }
        body.child(div().flex().items_start().gap(px(12.)).flex_wrap().child(list).child(details))
            .child(note("inspectionBehavior").whitespace_normal())
            .when(!editor, |body| {
                body.child(check("commitDialog", o.commit_dialog, |s, v| s.preferences.commit_dialog = v, cx))
            })
            .child(if editor {
                visit("commit", "commit", cx)
            } else {
                visit("inspections", "inspections", cx)
            })
    }
}
