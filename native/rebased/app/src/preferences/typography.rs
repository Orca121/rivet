//! Global defaults, editor schemes and terminal fonts use separate settings.
use super::*;
use rebased_core::settings::{FontOverride, FontTarget, Preferences, Typeface};

#[derive(Clone, Copy)]
enum Scope {
    Default,
    Scheme(&'static str, FontTarget),
}

impl Scope {
    fn enabled(self, p: &Preferences) -> bool {
        match self {
            Self::Default => true,
            Self::Scheme(name, target) => p.scheme_fonts.get(name, target).is_some_and(|r| r.enabled),
        }
    }

    fn face(self, p: &Preferences) -> Typeface {
        match self {
            Self::Default => p.default_face(),
            Self::Scheme(name, target) => p.effective_face(name, target),
        }
    }

    fn enable(self, p: &mut Preferences, enabled: bool) {
        let Self::Scheme(name, target) = self else { return };
        let mut face = p
            .scheme_fonts
            .get(name, target)
            .map(|r| r.face.clone())
            .unwrap_or_else(|| self.face(p));
        if target == FontTarget::Console {
            face.monospaced = true;
        }
        p.scheme_fonts.set(name, target, Some(FontOverride { enabled, face }));
    }

    fn update(self, s: &mut Settings, change: impl FnOnce(&mut Typeface)) {
        let p = &mut s.preferences;
        if !self.enabled(p) {
            return;
        }
        let mut face = self.face(p);
        change(&mut face);
        match self {
            Self::Default => {
                p.editor_font = face.family;
                p.editor_size = face.size;
                p.line_spacing = face.spacing;
                p.ligatures = face.ligatures;
                p.monospaced = face.monospaced;
            }
            Self::Scheme(name, target) => {
                p.scheme_fonts.set(name, target, Some(FontOverride { enabled: true, face }));
            }
        }
    }

    fn reset(self, p: &mut Preferences) {
        match self {
            Self::Default => {
                let defaults = Preferences::default();
                p.editor_font = defaults.editor_font;
                p.editor_size = defaults.editor_size;
                p.line_spacing = defaults.line_spacing;
                p.ligatures = defaults.ligatures;
                p.monospaced = defaults.monospaced;
            }
            Self::Scheme(name, target) => {
                p.scheme_fonts.set(name, target, None);
            }
        }
    }
}

impl Dialog {
    pub(super) fn reader_page(&self, body: Div, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let scheme = colors::scheme_name(&self.draft, self.os_dark);
        let font = Scope::Scheme(scheme, FontTarget::Editor);
        let inherited = font.face(o).ligatures;
        let mut options = column()
            .ml(px(24.))
            .gap(px(7.))
            .child(note("readerDescription"))
            .child(heading("readerOptions").mt(px(10.)))
            .child(check_enabled(
                "readerLigatures",
                inherited || o.reader_ligatures,
                o.reader_mode && !inherited,
                |s, v| s.preferences.reader_ligatures = v,
                cx,
            ));
        if inherited {
            let target = if font.enabled(o) { "schemeFont" } else { "font" };
            options = options.child(row().gap_1().child(note("readerInherited")).child(visit(target, target, cx)));
        }
        body.child(check("readerEnabled", o.reader_mode, |s, v| s.preferences.reader_mode = v, cx))
            .child(options.child(check_enabled(
                "readerSpacing",
                o.reader_line_spacing,
                o.reader_mode,
                |s, v| s.preferences.reader_line_spacing = v,
                cx,
            )))
            .child(heading("preview").mt(px(12.)))
            .child(self.preview())
    }

    fn font_scope(&self) -> Scope {
        let name = colors::scheme_name(&self.draft, self.os_dark);
        match self.page {
            "schemeFont" => Scope::Scheme(name, FontTarget::Editor),
            "consoleFont" => Scope::Scheme(name, FontTarget::Console),
            _ => Scope::Default,
        }
    }

    pub(super) fn needs_fixed_fonts(&self) -> bool {
        match self.page {
            "consoleFont" => true,
            "schemeFont" | "font" => self.font_scope().face(&self.draft.preferences).monospaced,
            _ => false,
        }
    }

    pub(super) fn font_page(&self, cx: &Context<RootView>) -> Div {
        let o = &self.draft.preferences;
        let scope = self.font_scope();
        let active = scope.enabled(o);
        let console = matches!(scope, Scope::Scheme(_, FontTarget::Console));
        let global = matches!(scope, Scope::Default);
        let face = if console { ui::console_face(cx) } else { scope.face(o) };
        let fonts = if face.monospaced || console {
            self.fixed_fonts.as_ref().unwrap_or(&self.fonts)
        } else {
            &self.fonts
        };
        let mut settings = column()
            .w(px(354.))
            .flex_none()
            .px(px(10.))
            .pt(px(11.))
            .gap(px(12.))
            .child(
                row().gap(px(6.)).child(label("fontLabel")).child(
                    Choice::new("fontLabel", &face.family, 296., fonts, move |s, v| {
                        scope.update(s, |f| f.family = v.into())
                    })
                    .disabled(!active)
                    .render(cx),
                ),
            )
            .child(
                row()
                    .gap(px(7.))
                    .child(label("size"))
                    .child(
                        Choice::new(
                            "editor-size",
                            format!("{}.0", face.size),
                            80.,
                            (8..=36).map(|v| format!("{v}.0")),
                            move |s, v| scope.update(s, |f| f.size = v.trim_end_matches(".0").parse().unwrap_or(f.size)),
                        )
                        .disabled(!active)
                        .render(cx),
                    )
                    .child(label("spacing").ml(px(9.)))
                    .child(
                        Choice::new(
                            "spacing",
                            format!("{:.1}", face.spacing as f32 / 10.),
                            74.,
                            (8..=24).map(|v| format!("{:.1}", v as f32 / 10.)),
                            move |s, v| scope.update(s, |f| f.spacing = (v.parse::<f32>().unwrap_or(1.2) * 10.).round() as u8),
                        )
                        .disabled(!active)
                        .render(cx),
                    ),
            );
        if active {
            if console {
                settings = settings.child(note("consoleFixed").whitespace_normal());
            } else {
                settings = settings.child(check(
                    "monospaced",
                    face.monospaced,
                    move |s, v| scope.update(s, |f| f.monospaced = v),
                    cx,
                ));
            }
            settings = settings.child(check(
                "ligatures",
                face.ligatures,
                move |s, v| scope.update(s, |f| f.ligatures = v),
                cx,
            ));
        } else {
            let parent = if console { "schemeFont" } else { "font" };
            settings = settings.child(row().gap_1().child(note("inheritsFont")).child(visit(parent, parent, cx)));
        }
        if global {
            settings = settings
                .child(row().gap_1().child(note("readerHint")).child(visit("reader", "reader", cx)))
                .child(heading("typography").mt(px(40.)))
                .child(self.tab_size_row(cx).child(visit("style", "style", cx)));
        }
        let edited = match scope {
            Scope::Default => true,
            Scope::Scheme(name, target) => o.scheme_fonts.get(name, target).is_some(),
        };
        if edited {
            settings = settings.child(row().child(ui::button("restore-font", tr("restore"), false).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(d) = &mut this.preferences {
                        scope.reset(&mut d.draft.preferences);
                    }
                    cx.notify();
                },
            ))));
        }
        let e = ui::editor();
        let (bg, fg) = if console {
            (ui::console().bg, ui::console().fg)
        } else {
            (e.bg, e.fg)
        };
        let font = cx.text_system().resolve_font(&gpui::font(face.family.clone()));
        let width = tr("fontSample")
            .split('|')
            .map(|line| {
                line.chars()
                    .map(|c| f32::from(cx.text_system().layout_width(font, px(face.size as f32), c)))
                    .sum::<f32>()
            })
            .fold(0., f32::max)
            + 28.;
        let mut preview = column()
            .id("font-preview")
            .size_full()
            .track_scroll(&self.font_scroll)
            .overflow_scroll()
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .font_family(face.family.clone())
            .font_features(ui::font_features(face.ligatures))
            .text_size(px(face.size as f32))
            .line_height(px(ui::line_height(&face)))
            .border_l_1()
            .border_color(rgb(ui::border()))
            .pb_3();
        for (i, text) in tr("fontSample").split('|').enumerate() {
            preview = preview.child(
                row()
                    .w(px(width))
                    .min_w(gpui::relative(1.))
                    .pl(px(12.))
                    .h(px(ui::line_height(&face)))
                    .when(i == 0 && !console, |el| el.bg(rgb(e.current)))
                    .when((16..=20).contains(&i), |el| el.font_weight(FontWeight::BOLD))
                    .child(text),
            );
        }
        let content = row()
            .items_start()
            .border_t_1()
            .border_color(rgb(ui::border()))
            .child(settings)
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .flex_1()
                    .h(px(if global { 546. } else { 456. }))
                    .child(preview)
                    .child(self.font_wheel.layer(&self.font_scroll))
                    .child(Scrollbar::horizontal(&self.font_scroll).viewport_from_layout())
                    .child(Scrollbar::vertical(&self.font_scroll).viewport_from_layout()),
            );
        if global {
            return content;
        }
        column()
            .px(px(16.))
            .pt(px(13.))
            .pb_4()
            .flex_none()
            .child(self.scheme_header(cx))
            .child(line().mt(px(4.)).mb(px(7.)))
            .child(check(
                if console { "overrideConsoleFont" } else { "overrideSchemeFont" },
                active,
                move |s, v| scope.enable(&mut s.preferences, v),
                cx,
            ))
            .child(content.mt(px(7.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_restoring_fonts_preserves_code_style() {
        let mut p = Preferences {
            tab_size: 2,
            hard_tabs: true,
            editor_size: 20,
            ..Default::default()
        };
        Scope::Default.reset(&mut p);
        assert_eq!(p.editor_size, Preferences::default().editor_size);
        assert_eq!(p.tab_size, 2);
        assert!(p.hard_tabs);
    }

    #[test]
    fn m5_scope_switch_keeps_inactive_faces_and_resets_only_one_target() {
        let mut settings = Settings::default();
        let default = Scope::Default;
        let scheme = Scope::Scheme("Light", FontTarget::Editor);
        let terminal = Scope::Scheme("Light", FontTarget::Console);
        scheme.enable(&mut settings.preferences, true);
        scheme.update(&mut settings, |f| f.size = 19);
        terminal.enable(&mut settings.preferences, true);
        terminal.update(&mut settings, |f| f.size = 15);
        default.update(&mut settings, |f| f.size = 10);
        assert_eq!(scheme.face(&settings.preferences).size, 19);
        terminal.enable(&mut settings.preferences, false);
        assert_eq!(terminal.face(&settings.preferences).size, 19);
        terminal.enable(&mut settings.preferences, true);
        assert_eq!(terminal.face(&settings.preferences).size, 15);
        scheme.reset(&mut settings.preferences);
        assert_eq!(scheme.face(&settings.preferences).size, 10);
        assert_eq!(terminal.face(&settings.preferences).size, 15);
        terminal.reset(&mut settings.preferences);
        assert_eq!(terminal.face(&settings.preferences).size, 10);
    }
}
