//! Scheme pages share the same attribute list, selection, and color editor.
use super::*;
use rebased_core::language::Language;

type Attribute = (&'static str, &'static str, u32);

#[derive(Default)]
pub(super) struct State {
    selected: usize,
    focus: Option<gpui::FocusHandle>,
    scroll: ScrollHandle,
    wheel: wheel::Wheel,
}

fn attributes(page: &str) -> Vec<Attribute> {
    let e = ui::editor();
    match page {
        "schemeGeneral" => vec![
            ("foreground", "default", e.fg),
            ("background", "backgroundColor", e.bg),
            ("GUTTER_BACKGROUND", "gutter", e.gutter),
            ("LINE_NUMBERS_COLOR", "lineNumberColor", e.numbers),
            ("LINE_NUMBER_ON_CARET_ROW_COLOR", "activeNumberColor", e.active_number),
            ("CARET_ROW_COLOR", "currentLine", e.current),
            ("SELECTION_BACKGROUND", "selected", e.selection),
            ("CARET_COLOR", "caret", e.caret),
            ("ADDED_LINES_COLOR", "gutterAdded", e.lines.added),
            ("MODIFIED_LINES_COLOR", "gutterModified", e.lines.modified),
            ("DELETED_LINES_COLOR", "gutterDeleted", e.lines.deleted),
            ("WHITESPACES_MODIFIED_LINES_COLOR", "gutterWhitespace", e.lines.whitespace),
        ],
        "languageDefaults" => vec![
            ("DEFAULT_KEYWORD", "keyword", e.keyword),
            ("DEFAULT_FUNCTION_DECLARATION", "function", e.function),
            ("DEFAULT_LINE_COMMENT", "comment", e.comment),
            ("DEFAULT_STRING", "string", e.string),
            ("DEFAULT_NUMBER", "number", e.number),
        ],
        "html" => vec![
            ("html.function", "tagName", e.html.function),
            ("html.keyword", "attributeName", e.html.keyword),
            ("html.string", "attributeValue", e.html.string),
            ("html.comment", "markupComment", e.html.comment),
            ("html.number", "number", e.html.number),
        ],
        "xml" => vec![
            ("xml.function", "tagName", e.xml.function),
            ("xml.keyword", "attributeName", e.xml.keyword),
            ("xml.string", "attributeValue", e.xml.string),
            ("xml.comment", "markupComment", e.xml.comment),
            ("xml.number", "number", e.xml.number),
        ],
        "userTypes" => vec![
            ("custom.keyword", "keyword", e.custom.keyword),
            ("custom.function", "function", e.custom.function),
            ("custom.comment", "comment", e.custom.comment),
            ("custom.string", "string", e.custom.string),
            ("custom.number", "number", e.custom.number),
        ],
        "diff" => vec![
            ("DIFF_INSERTED_BG", "added", e.added),
            ("DIFF_DELETED_BG", "removed", e.removed),
            ("DIFF_MODIFIED_BG", "changed", e.changed),
            ("DIFF_CONFLICT_BG", "conflict", e.conflict),
        ],
        "statusColors" | "vcsColors" | "fileColors" => {
            let v = ui::status_colors();
            vec![
                ("vcs.modified", "changed", v.changed),
                ("vcs.added", "added", v.added),
                ("vcs.deleted", "removed", v.removed),
                ("vcs.unversioned", "untracked", v.untracked),
                ("vcs.conflict", "conflict", v.conflict),
            ]
        }
        "consoleColors" => {
            let c = ui::console();
            let mut items = vec![
                ("console.foreground", "default", c.fg),
                ("console.background", "backgroundColor", c.bg),
            ];
            items.extend(colors::ANSI_KEYS.into_iter().zip(c.ansi).map(|(key, color)| (key, key, color)));
            items
        }
        "images" => {
            let c = ui::image_colors();
            vec![
                ("IMAGES_BACKGROUND", "backgroundColor", c.background),
                ("IMAGES_GRID_LINE_COLOR", "imageGrid", c.grid),
                ("IMAGES_WHITE_CELL_COLOR", "imageWhite", c.white),
                ("IMAGES_BLACK_CELL_COLOR", "imageBlack", c.black),
            ]
        }
        "codeReview" => vec![
            ("review.open", "reviewOpen", ui::review_color("open")),
            ("review.closed", "reviewClosed", ui::review_color("closed")),
            ("review.merged", "reviewMerged", ui::review_color("merged")),
        ],
        "regex" => vec![
            ("search.match", "matchText", ui::match_colors().0),
            ("search.background", "matchBackground", ui::match_colors().1),
        ],
        "scope" => vec![
            ("project.file", "scopeFiles", ui::project_color(false, false)),
            ("project.directory", "scopeFolders", ui::project_color(true, false)),
            ("project.scratch", "scopeScratch", ui::project_color(false, true)),
        ],
        _ => vec![],
    }
}

fn is_background(key: &str) -> bool {
    matches!(
        key,
        "background" | "GUTTER_BACKGROUND" | "CARET_ROW_COLOR" | "SELECTION_BACKGROUND" | "console.background" | "search.background"
    ) || key.starts_with("DIFF_")
        || key.starts_with("IMAGES_")
}

impl RootView {
    pub(super) fn color_list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = &mut self.preferences else { return false };
        if !d.attributes.focus.as_ref().is_some_and(|f| f.is_focused(window)) {
            return false;
        }
        let items = attributes(d.page);
        let index = d.attributes.selected;
        let Some(&(key, title, value)) = items.get(index) else {
            return false;
        };
        let next = match event.keystroke.key.as_str() {
            "up" => index.saturating_sub(1),
            "down" => (index + 1).min(items.len() - 1),
            "home" => 0,
            "end" => items.len() - 1,
            "enter" | "space" => {
                self.choose_color(key, title, value, window, cx);
                return true;
            }
            "delete" | "backspace" => {
                let scheme = colors::scheme_name(&d.draft, d.os_dark);
                d.draft.preferences.scheme_colors.remove(scheme, key);
                cx.notify();
                return true;
            }
            _ => return false,
        };
        d.attributes.selected = next;
        d.attributes.scroll.scroll_to_item(next);
        cx.notify();
        true
    }
}

impl State {
    pub(super) fn sync(&mut self, cx: &mut Context<RootView>) {
        self.focus.get_or_insert_with(|| cx.focus_handle());
    }

    pub(super) fn focus_list(&self, window: &mut Window, cx: &mut Context<RootView>) {
        if let Some(f) = &self.focus {
            window.focus(f, cx);
        }
    }
}

impl Dialog {
    fn attribute_list(&self, items: &[Attribute], cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let name = colors::scheme_name(&self.draft, self.os_dark);
        let mut list = column()
            .id("scheme-attributes")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.attributes.scroll)
            .when_some(self.attributes.focus.as_ref(), |el, f| el.track_focus(f).tab_index(0));
        for (index, &(key, title, color)) in items.iter().enumerate() {
            let edited = self.draft.preferences.scheme_colors.get(name, key).is_some();
            let selected = index == self.attributes.selected;
            list = list.child(
                row()
                    .id(("color-attribute", index))
                    .h(px(ui::settings_row()))
                    .pl(px(11.))
                    .pr(px(12.))
                    .gap(px(10.))
                    .when(selected, |el| el.bg(rgb(p.selection)))
                    .when(!selected, |el| el.hover(|s| s.bg(rgb(p.hover))))
                    .child(
                        div()
                            .size(px(13.))
                            .flex_none()
                            .bg(rgb(color))
                            .border_1()
                            .border_color(rgb(p.outline))
                            .rounded(px(2.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .when(edited, |el| el.font_weight(FontWeight::SEMIBOLD))
                            .child(tr(title)),
                    )
                    .when(edited, |el| el.child(div().size(px(5.)).rounded_full().bg(rgb(ui::link()))))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        if let Some(d) = &mut this.preferences {
                            d.attributes.selected = index;
                            d.attributes.focus_list(window, cx);
                        }
                        if ev.click_count() == 2 {
                            this.choose_color(key, title, color, window, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        div()
            .relative()
            .h_full()
            .w(px(244.))
            .flex_none()
            .border_r_1()
            .border_color(rgb(p.border))
            .child(list)
            .child(self.attributes.wheel.layer(&self.attributes.scroll))
            .child(Scrollbar::vertical(&self.attributes.scroll))
    }

    fn attribute_controls(&self, item: Attribute, cx: &Context<RootView>) -> Div {
        let (key, title, color) = item;
        let p = ui::palette();
        let scheme = colors::scheme_name(&self.draft, self.os_dark);
        let edited = self.draft.preferences.scheme_colors.get(scheme, key).is_some();
        let language = matches!(self.page, "xml" | "html" | "userTypes");
        let mut controls = column()
            .flex_1()
            .gap(px(10.))
            .p(px(14.))
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(tr(title)))
            .child(
                row()
                    .gap(px(10.))
                    .child(label(if is_background(key) { "backgroundColor" } else { "foreground" }))
                    .child(
                        row()
                            .id("edit-scheme-color")
                            .h(px(28.))
                            .w(px(126.))
                            .px(px(8.))
                            .gap(px(8.))
                            .border_1()
                            .border_color(rgb(p.outline))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.border_color(rgb(p.accent)))
                            .tab_index(0)
                            .child(
                                div()
                                    .w(px(29.))
                                    .h(px(16.))
                                    .bg(rgb(color))
                                    .rounded(px(2.))
                                    .border_1()
                                    .border_color(rgb(p.border)),
                            )
                            .child(div().font_family(ui::FONT_MONO).child(format!("#{color:06X}")))
                            .on_click(cx.listener(move |this, _, window, cx| this.choose_color(key, title, color, window, cx))),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .child(note(if edited {
                        "customizedColor"
                    } else if language {
                        "inheritedColor"
                    } else {
                        "schemeValue"
                    }))
                    .when(edited, |el| {
                        el.child(
                            row()
                                .id("reset-scheme-color")
                                .cursor_pointer()
                                .text_color(rgb(ui::link()))
                                .child(tr("reset"))
                                .hover(|s| s.underline())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(d) = &mut this.preferences {
                                        d.draft.preferences.scheme_colors.remove(scheme, key);
                                        d.attributes.focus_list(window, cx);
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            );
        if language {
            controls = controls.child(row().child(visit("languageDefaults", "languageDefaults", cx)));
        }
        match self.page {
            "vcsColors" | "fileColors" | "statusColors" => controls.child(check(
                "fileStatusColors",
                self.draft.preferences.show_file_colors,
                |s, v| s.preferences.show_file_colors = v,
                cx,
            )),
            "consoleColors" => controls.child(row().child(visit("consoleFont", "consoleFont", cx))),
            "userTypes" => controls.child(row().child(visit("textmate", "textmate", cx))),
            "scope" => controls.child(row().child(visit("vcsColors", "vcsColors", cx))),
            "regex" => controls.child(note("matchInfo").whitespace_normal()),
            _ => controls,
        }
    }

    pub(super) fn scheme_header(&self, cx: &Context<RootView>) -> Div {
        let name = colors::scheme_name(&self.draft, self.os_dark);
        let modified = self.draft.preferences.scheme_colors.modified(name);
        row()
            .h(px(28.))
            .gap(px(12.))
            .child(label("schemeLabel"))
            .child(self.scheme_dropdown(cx))
            .child(self.scheme_menu(cx))
            .child(visit("appearance", "changeTheme", cx))
            .child(spacer())
            .when(modified, |el| {
                el.child(
                    row()
                        .id("scheme-reset-all")
                        .text_color(rgb(ui::link()))
                        .cursor_pointer()
                        .child(tr("restore"))
                        .hover(|s| s.underline())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.draft.preferences.scheme_colors.clear(name);
                            }
                            cx.notify();
                        })),
                )
            })
    }

    pub(super) fn scheme(&self, cx: &Context<RootView>) -> Div {
        let mut page = column()
            .px(px(16.))
            .pt(px(13.))
            .pb_4()
            .flex_none()
            .child(self.scheme_header(cx))
            .child(line().mt(px(4.)).mb(px(12.)));
        if self.page == "scheme" {
            page = page.child(label("configure")).child(div().h(px(10.)));
            for &key in children("scheme") {
                page = page.child(row().ml(px(25.)).child(visit(key, key, cx)));
            }
            return page;
        }
        let items = attributes(self.page);
        let Some(&item) = items.get(self.attributes.selected) else {
            return page
                .child(row().child(visit("schemeGeneral", "schemeGeneral", cx)))
                .child(self.preview());
        };
        page.child(
            row()
                .items_start()
                .w_full()
                .h(px(244.))
                .border_1()
                .border_color(rgb(ui::border()))
                .child(self.attribute_list(&items, cx))
                .child(self.attribute_controls(item, cx)),
        )
        .child(heading("preview").mt(px(12.)).mb(px(6.)))
        .child(self.attribute_preview(&items, cx))
    }

    fn attribute_preview(&self, items: &[Attribute], cx: &App) -> Div {
        let e = ui::editor();
        let mut preview = ui::editor_text(column())
            .w_full()
            .border_1()
            .border_color(rgb(ui::border()))
            .py(px(7.))
            .overflow_hidden()
            .bg(rgb(e.bg))
            .text_color(rgb(e.fg));
        match self.page {
            "images" => preview.bg(rgb(ui::image_colors().background)).child(project::image_view::sample()),
            "consoleColors" => {
                let c = ui::console();
                let face = ui::console_face(cx);
                preview = preview
                    .font_family(face.family.clone())
                    .text_size(px(face.size as f32))
                    .line_height(px(ui::line_height(&face)))
                    .font_features(ui::font_features(face.ligatures))
                    .bg(rgb(c.bg))
                    .text_color(rgb(c.fg))
                    .px(px(12.))
                    .gap(px(6.))
                    .child(tr("consoleSample"));
                for colors in c.ansi.chunks(8) {
                    let mut stripe = row().gap(px(10.));
                    for &color in colors {
                        stripe = stripe.child(
                            div()
                                .w(px(36.))
                                .text_color(rgb(color))
                                .border_b_2()
                                .border_color(rgb(color))
                                .child("Aa"),
                        );
                    }
                    preview = preview.child(stripe);
                }
                preview.child(
                    row()
                        .gap_2()
                        .child(div().text_color(rgb(c.ansi[2])).child("main"))
                        .child("→")
                        .child("origin/main"),
                )
            }
            "fileColors" | "statusColors" | "vcsColors" | "scope" | "codeReview" => {
                let names = match self.page {
                    "scope" => ["README.md", "src", "scratch.rs", "", ""],
                    "codeReview" => ["#42", "#41", "#40", "", ""],
                    _ => ["src/main.rs", "assets/logo.svg", "notes.txt", "project.toml", "README.md"],
                };
                preview = preview.font_family(ui::font()).text_size(px(ui::body())).bg(rgb(ui::panel()));
                for ((_, title, color), filename) in items.iter().zip(names) {
                    preview = preview.child(
                        row()
                            .h(px(ui::settings_row()))
                            .pl(px(12.))
                            .child(div().w(px(174.)).text_color(rgb(*color)).child(filename))
                            .child(note(title)),
                    );
                }
                preview
            }
            "diff" => {
                for ((_, _, color), sample) in items.iter().zip(tr("diffColorSample").split('|')) {
                    preview = preview.child(row().w_full().h(px(ui::editor_height())).px(px(12.)).bg(rgb(*color)).child(sample));
                }
                preview
            }
            "regex" => {
                let (fg, bg) = ui::match_colors();
                preview.child(
                    row()
                        .px(px(10.))
                        .child("src/")
                        .child(div().bg(rgb(bg)).text_color(rgb(fg)).child("main"))
                        .child(".rs"),
                )
            }
            _ => {
                let (file, lang, theme) = match self.page {
                    "html" => (tr("htmlColorSample"), Language::Html, e),
                    "xml" => (tr("xmlColorSample"), Language::Xml, e),
                    "userTypes" => (tr("languageColorSample"), Language::Rust, e.with_tokens(e.custom)),
                    _ => (tr("languageColorSample"), Language::Rust, e),
                };
                let opts = &self.draft.preferences;
                for (i, text) in file.split('|').enumerate() {
                    let caret = i == 2 && self.page == "schemeGeneral";
                    preview = preview.child(
                        row()
                            .h(px(ui::editor_height()))
                            .w_full()
                            .when(i == 2 && opts.highlight_line, |r| r.bg(rgb(e.current)))
                            .when(opts.line_numbers, |r| {
                                r.child(
                                    div()
                                        .w(px(42.))
                                        .h_full()
                                        .pr(px(10.))
                                        .text_right()
                                        .bg(rgb(e.gutter))
                                        .text_color(rgb(if i == 2 { e.active_number } else { e.numbers }))
                                        .child((i + 1).to_string()),
                                )
                            })
                            .child(div().px(px(8.)).when(caret, |v| v.bg(rgb(e.selection))).child(colors::source(
                                text.into(),
                                theme,
                                opts,
                                &colors::Syntax::native(lang),
                            )))
                            .when(caret, |r| r.child(div().h_full().w(px(2.)).bg(rgb(e.caret)))),
                    );
                }
                preview
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_color_scheme_attributes_are_unique_named_and_writeable() {
        let mut colors = rebased_core::settings::SchemeColors::default();
        let mut all = HashSet::new();
        for page in [
            "schemeGeneral",
            "languageDefaults",
            "consoleColors",
            "vcsColors",
            "html",
            "xml",
            "userTypes",
            "diff",
            "scope",
            "codeReview",
            "images",
            "regex",
        ] {
            let entries = attributes(page);
            assert!(!entries.is_empty());
            for (key, title, value) in entries {
                assert!(!tr(title).is_empty() && tr(title) != title, "{title}");
                assert!(all.insert(key), "{key}");
                assert!(colors.set("Light", key, value), "{key}");
                assert_eq!(colors.get("Light", key), Some(value));
            }
        }
    }
}
