//! Project tree and template data language mappings.
use super::*;
use rebased_core::language::Language;
use rebased_core::project::{DirectoryCache, ProjectTree};
use std::collections::BTreeSet;

pub(crate) fn language_name(language: Language) -> &'static str {
    use Language::*;
    let key = match language {
        Plain => "lang.plaintext",
        C => "lang.cpp",
        Css => "lang.css",
        Go => "lang.go",
        Html => "lang.html",
        Ini => "lang.ini",
        Properties => "lang.properties",
        Java => "lang.java",
        Javascript => "lang.javascript",
        Json => "lang.json",
        Jsonc => "lang.jsonc",
        Kotlin => "lang.kotlin",
        Lua => "lang.lua",
        Markdown => "lang.markdown",
        Python => "lang.python",
        Ruby => "lang.ruby",
        Rust => "lang.rust",
        Shell => "lang.shellscript",
        Sql => "lang.sql",
        Toml => "lang.toml",
        Typescript => "lang.typescript",
        Xml => "lang.xml",
        Yaml => "lang.yaml",
        Hash => "lang.hash",
        Slash => "lang.slash",
        Dash => "lang.dash",
    };
    tr(key)
}

#[derive(Default)]
pub(super) struct Browser {
    root: PathBuf,
    tree: ProjectTree,
    open: BTreeSet<PathBuf>,
    scan: Option<gpui::Task<()>>,
    refresh: bool,
    selected: PathBuf,
    scroll: UniformListScrollHandle,
    wheel: wheel::Wheel,
    pending: Option<(PathBuf, Option<Language>)>,
}

impl Browser {
    pub(super) fn override_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn finish(&mut self, settings: &mut Settings, replace: Option<bool>) {
        if let (Some((path, language)), Some(replace)) = (self.pending.take(), replace) {
            settings.preferences.languages.assign(path, language, replace);
        }
    }

    fn choose(&mut self, settings: &mut Settings, file: PathBuf, language: Option<Language>) {
        self.selected = file;
        let path = self.root.join(&self.selected);
        let map = &mut settings.preferences.languages;
        if map.has_children(&path) {
            self.pending = Some((path, language));
        } else {
            map.assign(path, language, false);
        }
    }

    pub(super) fn confirm(&self, cx: &Context<RootView>) -> Div {
        let p = ui::palette();
        let mut buttons = row().justify_end().gap_2();
        for (key, mode) in [("languageKeep", Some(false)), ("languageOverride", Some(true)), ("cancel", None)] {
            buttons = buttons.child(
                ui::button(key, tr(key), mode == Some(false)).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(d) = &mut this.preferences {
                        d.language_browser.finish(&mut d.draft, mode);
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }
                })),
            );
        }
        let form = column()
            .w(px(490.))
            .max_w(gpui::relative(0.95))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.outline))
            .rounded(px(8.))
            .p(px(16.))
            .gap(px(12.))
            .shadow_lg()
            .child(label("languageOverrideTitle").font_weight(FontWeight::SEMIBOLD))
            .child(div().child(tr("languageOverrideText")))
            .child(buttons);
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
            .child(form)
    }
}

impl RootView {
    pub(super) fn load_language_tree(&mut self, cx: &mut Context<Self>) {
        if !self
            .preferences
            .as_ref()
            .is_some_and(|d| matches!(d.page, "templateLanguages" | "languages"))
        {
            return;
        }
        let Some(root) = self.settings_project() else {
            return;
        };
        let Some(d) = &mut self.preferences else { return };
        let view = &mut d.language_browser;
        let first = view.root != root;
        if first {
            *view = Browser::default();
            view.root = root.clone();
            view.open.insert(PathBuf::new());
            if let Some(path) = self.project.active.file.as_deref().filter(|p| !p.is_absolute()) {
                view.selected = path.to_path_buf();
                view.open.extend(path.ancestors().skip(1).map(Path::to_path_buf));
            }
        } else if !view.refresh {
            return;
        }
        let opened = view.open.clone();
        let hidden = d.draft.preferences.show_hidden;
        let masks = d.draft.preferences.file_masks();
        let cache = if first {
            DirectoryCache::default()
        } else {
            view.tree.cache.clone()
        };
        view.refresh = false;
        view.scan = Some(cx.spawn(async move |owner, cx| {
            let tree = cx
                .background_executor()
                .spawn(async move { ProjectTree::read_filtered(&root, &opened, cache, hidden, false, &masks) })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if let Some(d) = &mut this.preferences {
                    let view = &mut d.language_browser;
                    if first && !view.selected.as_os_str().is_empty() {
                        view.scroll.scroll_to_item(tree.nearest(&view.selected), ScrollStrategy::Center);
                    }
                    view.tree = tree;
                    view.scan = None;
                    cx.notify();
                }
            });
        }));
    }
}

impl Dialog {
    fn language_row(&self, index: usize, cx: &Context<RootView>) -> AnyElement {
        let view = &self.language_browser;
        let Some(entry) = view.tree.rows.get(index) else {
            return div().into_any_element();
        };
        let p = ui::palette();
        let file = &entry.path;
        let name = file
            .file_name()
            .or_else(|| view.root.file_name())
            .unwrap_or(view.root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let map = &self.draft.preferences.languages;
        let direct = map.0.get(&view.root.join(file)).copied();
        let inherited = map.configured(&view.root, file);
        let folder = entry.directory();
        let selected = view.selected == *file;
        let choice = inherited.or_else(|| (!folder).then(|| Language::detect(file)));
        let value = choice.map(language_name).unwrap_or(tr("languageInherit"));
        let open = view.open.contains(file);
        let path = file.clone();
        let tree = row()
            .id(("mapping-file", index))
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(6. + file.components().count() as f32 * 18.))
            .overflow_hidden()
            .gap(px(4.))
            .cursor_pointer()
            .child(div().size(px(16.)).flex_none().when(folder, |d| {
                d.child(ui::icon(if open { "icons/chevronDown.svg" } else { "icons/chevronRight.svg" }))
            }))
            .child(if folder { ui::folder() } else { ui::file_type(&name) })
            .child(
                div()
                    .truncate()
                    .when(file.as_os_str().is_empty(), |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(view.tree.errors.contains_key(file), |d| d.text_color(rgb(p.error)))
                    .child(name),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(d) = &mut this.preferences {
                    let view = &mut d.language_browser;
                    view.selected = path.clone();
                    if folder {
                        if !view.open.remove(&path) {
                            view.open.insert(path.clone());
                        }
                        view.refresh = true;
                    }
                }
                window.focus(&this.focus_handle, cx);
                cx.notify();
            }));
        let owner = cx.weak_entity();
        let path = file.clone();
        let mut cell = row()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(div().truncate().when(direct.is_none(), |el| el.italic()).child(value));
        if direct.is_none() && inherited.is_some() {
            cell = cell.child(note("languageFollow").truncate());
        }
        let select = shell::trigger(SharedString::from(format!("language-choice-{index}")), tr("languageColumn"))
            .px(px(8.))
            .w(px(211.))
            .h(px(ui::tree_row()))
            .border_l_1()
            .border_color(rgb(p.outline))
            .rounded_none()
            .when(direct.is_none() && !selected, |d| d.text_color(rgb(ui::secondary())))
            .child(cell)
            .child(ui::tinted_icon("icons/chevronDown.svg", 12., p.icon))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.min_w(px(200.)).scrollable(true).max_h(px(310.));
                for lang in std::iter::once(None).chain(Language::CHOICES.iter().copied().map(Some)) {
                    let title = lang.map(language_name).unwrap_or(tr("languageInherit"));
                    let owner = owner.clone();
                    let target = path.clone();
                    menu = menu.item(Item::new(title).checked(lang == direct).on_click(move |_, window, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            if let Some(d) = &mut this.preferences {
                                d.language_browser.choose(&mut d.draft, target.clone(), lang);
                            }
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        });
                    }));
                }
                menu
            });
        row()
            .h(px(ui::tree_row()))
            .w_full()
            .id(("mapping-row", index))
            .when(selected, |d| d.bg(rgb(p.selection)))
            .when(!selected, |d| d.hover(move |d| d.bg(rgb(p.hover))))
            .child(tree)
            .child(select)
            .into_any_element()
    }

    pub(super) fn languages_page(&self, mut body: Div, root: &RootView, cx: &Context<RootView>) -> Div {
        let view = &self.language_browser;
        if root.settings_project().is_none() {
            return body.child(note("languageOpen"));
        }
        let p = ui::palette();
        let rows = uniform_list(
            "template-languages",
            view.tree.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| this.preferences.as_ref().map(|d| d.language_row(i, cx)))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&view.scroll)
        .size_full();
        let header = row()
            .bg(rgb(p.button))
            .h(px(27.))
            .flex_none()
            .pl(px(9.))
            .child(label("languageFiles"))
            .child(spacer())
            .child(
                label("languageColumn")
                    .w(px(211.))
                    .pl(px(8.))
                    .border_l_1()
                    .border_color(rgb(p.outline)),
            );
        let list = column()
            .w_full()
            .h(px(372.))
            .flex_none()
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(p.outline))
            .child(header)
            .child(line())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows)
                    .child(view.wheel.list(&view.scroll))
                    .child(Scrollbar::vertical(&view.scroll))
                    .when(view.tree.rows.is_empty() && view.scan.is_some(), |el| {
                        el.child(note("languageLoading").p_2())
                    }),
            );
        if self.page == "languages" {
            body = body.child(row().child(visit("templateLanguages", "templateLanguages", cx)));
        }
        body.child(div().child(tr("languageDescription")))
            .child(list)
            .child(note("languageEffects"))
            .child(
                row()
                    .gap_2()
                    .child(
                        ui::action("reload-languages", "icons/refresh.svg", tr("languageRefresh"), false).on_click(cx.listener(
                            |this, _, _, cx| {
                                if let Some(d) = &mut this.preferences {
                                    d.language_browser.tree.cache = DirectoryCache::default();
                                    d.language_browser.refresh = true;
                                    cx.notify();
                                }
                            },
                        )),
                    )
                    .child(visit("fileTypes", "fileTypes", cx))
                    .child(spacer())
                    .child(visit("textmate", "textmate", cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_language_settings_confirm_changes_before_replacing_child_rules() {
        let mut settings = Settings::default();
        let root = std::env::temp_dir().join("rivet-language-choice");
        let mut browser = Browser {
            root: root.clone(),
            ..Default::default()
        };
        let child = PathBuf::from("pages/index.txt");
        browser.choose(&mut settings, child.clone(), Some(Language::Html));
        browser.choose(&mut settings, PathBuf::from("pages"), Some(Language::Xml));
        assert!(browser.override_pending());
        browser.finish(&mut settings, None);
        assert_eq!(settings.preferences.languages.0.len(), 1);
        browser.choose(&mut settings, PathBuf::from("pages"), Some(Language::Xml));
        browser.finish(&mut settings, Some(false));
        assert_eq!(settings.preferences.languages.resolve(&root, &child), Language::Html);
        browser.choose(&mut settings, PathBuf::from("pages"), Some(Language::Python));
        browser.finish(&mut settings, Some(true));
        assert_eq!(settings.preferences.languages.resolve(&root, &child), Language::Python);
    }
}
