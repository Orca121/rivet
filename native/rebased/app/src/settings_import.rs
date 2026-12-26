use super::*;
use std::fs;

pub(super) fn text(key: &'static str) -> &'static str {
    include_str!("../assets/settings.properties")
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(name, value)| (name == key).then_some(value))
        .unwrap_or(key)
}

fn options_dir() -> Option<PathBuf> {
    std::env::var_os("REBASED_IDEA_OPTIONS")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|path| PathBuf::from(path).join("detachhead/IdeaIC1.1/options")))
}

fn recent_path(raw: &str, vars: &rebased_core::locations::Locations) -> Option<PathBuf> {
    if raw.contains(['\r', '\n', '\0']) || raw.starts_with("//") || raw.starts_with(r"\\") {
        return None;
    }
    let path = vars.expand(raw, None)?;
    if path.to_str()?.starts_with("//") || path.to_str()?.starts_with(r"\\") {
        return None;
    }
    (path.is_absolute() && rebased_core::settings::is_repository(&path)).then_some(path)
}

fn editor_options(node: roxmltree::Node<'_, '_>, next: &mut Settings) -> Result<usize, &'static str> {
    let option = |name| {
        node.children()
            .find(|n| n.has_tag_name("option") && n.attribute("name") == Some(name))
            .and_then(|n| n.attribute("value"))
    };
    let prefs = &mut next.preferences;
    let mut changed = 0;
    if node.attribute("name") == Some("DefaultFont") {
        let number = |raw: &str| {
            raw.parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.)
                .ok_or_else(|| text("invalid"))
        };
        if let Some(name) = option("FONT_FAMILY") {
            if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
                return Err(text("invalid"));
            }
            prefs.editor_font = name.trim().into();
            changed += 1;
        }
        if let Some(raw) = option("FONT_SIZE_2D").or_else(|| option("FONT_SIZE")) {
            let scale = option("FONT_SCALE").map(number).transpose()?.unwrap_or(1.);
            prefs.editor_size = (number(raw)? / scale).round().clamp(8., 36.) as u8;
            changed += 1;
        }
        if let Some(raw) = option("LINE_SPACING") {
            prefs.line_spacing = (number(raw)? * 10.).round().clamp(8., 24.) as u8;
            changed += 1;
        }
        if let Some(raw) = option("USE_LIGATURES") {
            prefs.ligatures = raw.parse().map_err(|_| text("invalid"))?;
            changed += 1;
        }
    } else {
        if let Some(wrap) = option("USE_SOFT_WRAPS") {
            prefs.soft_wrap = wrap.split(':').any(|s| s == "MAIN_EDITOR");
            changed += 1;
        }
        for (name, target) in [
            ("ARE_LINE_NUMBERS_SHOWN", &mut prefs.line_numbers),
            ("IS_WHITESPACES_SHOWN", &mut prefs.whitespace),
            ("IS_INDENT_GUIDES_SHOWN", &mut prefs.indent_guides),
        ] {
            if let Some(raw) = option(name) {
                *target = raw.parse().map_err(|_| text("invalid"))?;
                changed += 1;
            }
        }
    }
    Ok(changed)
}

fn ui_options(node: roxmltree::Node<'_, '_>, next: &mut Settings) -> Result<usize, &'static str> {
    let mut changed = 0;
    let o = &mut next.preferences;
    for entry in node.children().filter(|n| n.has_tag_name("option")) {
        let (Some(key), Some(value)) = (entry.attribute("name"), entry.attribute("value")) else {
            continue;
        };
        let boolean = || value.parse::<bool>().map_err(|_| text("invalid"));
        match key {
            "SHOW_MAIN_MENU_MODE" => {
                let Some(mode) = rebased_core::settings::MainMenu::parse(value) else {
                    continue;
                };
                o.main_menu = mode;
            }
            "DIFFERENT_TOOLWINDOW_BACKGROUND" => o.separate_background = boolean()?,
            "DIFFERENTIATE_PROJECTS" => o.project_colors = boolean()?,
            "FULL_PATHS_IN_TITLE_BAR" => o.full_path = boolean()?,
            "SHOW_ICONS_IN_MENUS" => o.menu_icons = boolean()?,
            "KEEP_POPUPS_FOR_TOGGLES" => o.keep_popups = boolean()?,
            "DISABLE_MNEMONICS" => o.menu_mnemonics = !boolean()?,
            "DISABLE_MNEMONICS_IN_CONTROLS" => o.control_mnemonics = !boolean()?,
            "DND_WITH_PRESSED_ALT_ONLY" => o.alt_drag = boolean()?,
            "SHOW_STATUS_BAR" => o.show_status_bar = boolean()?,
            "smoothScrolling" => o.smooth_scrolling = boolean()?,
            "CONTRAST_SCROLLBARS" => o.contrast_scrollbars = boolean()?,
            "COLOR_BLINDNESS" if matches!(value, "deuteranopia" | "protanopia") => o.red_green_support = true,
            "showTreeIndentGuides" => o.tree_guides = boolean()?,
            "showNewMainToolbar" => o.show_toolbars = boolean()?,
            _ => continue,
        }
        changed += 1;
    }
    Ok(changed)
}

fn log_options(node: roxmltree::Node<'_, '_>, next: &mut Settings) -> Result<usize, &'static str> {
    let o = &mut next.preferences;
    let mut changed = 0;
    for entry in node.children().filter(|n| n.has_tag_name("option")) {
        if entry.attribute("name") == Some("COLUMN_ID_VISIBILITY") {
            for item in entry.descendants().filter(|n| n.has_tag_name("entry")) {
                let Some(key) = item.attribute("key") else { continue };
                let column = match key {
                    "Table.Default.Author.ColumnIdVisibility" => &mut o.log_author,
                    "Table.Default.Hash.ColumnIdVisibility" => &mut o.log_hash,
                    "Table.Default.Date.ColumnIdVisibility" => &mut o.log_date,
                    "Table.Git.CommitSignature.ColumnIdVisibility" => &mut o.log_signature,
                    _ => continue,
                };
                *column = item
                    .attribute("value")
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| text("invalid"))?;
                changed += 1;
            }
            continue;
        }
        let (Some(key), Some(value)) = (entry.attribute("name"), entry.attribute("value")) else {
            continue;
        };
        let boolean = || value.parse::<bool>().map_err(|_| text("invalid"));
        match key {
            "SHOW_IN_EDITOR" => next.log_in_editor = boolean()?,
            "COMPACT_REFERENCES_VIEW" => o.log_first_ref = boolean()?,
            "SHOW_TAG_NAMES" => o.log_tag_names = boolean()?,
            "LABELS_LEFT_ALIGNED" => o.log_refs_left = boolean()?,
            "SHOW_ISSUE_PREVIEW_ON_HOVER" => o.log_issue_hover = boolean()?,
            "SHOW_ISSUE_PREVIEW_ON_HOVER_DELAY" => {
                o.log_issue_delay = value.parse::<u16>().ok().filter(|&n| n <= 2500).ok_or_else(|| text("invalid"))?
            }
            "SHOW_CHANGES_FROM_PARENTS" => o.log_merge_parents = boolean()?,
            "SHOW_DIFF_PREVIEW" => o.log_preview = boolean()?,
            "DIFF_PREVIEW_VERTICAL_SPLIT" => o.log_preview_right = !boolean()?,
            "PREFER_COMMIT_DATE" => o.log_committer_time = boolean()?,
            _ => continue,
        }
        changed += 1;
    }
    Ok(changed)
}

fn read_options(dir: &Path, current: &Settings) -> Result<(Settings, usize), &'static str> {
    let mut next = current.clone();
    let mut changed = 0;
    for (file, component) in [
        ("vcs.xml", "Vcs.Log.App.Settings"),
        ("laf.xml", "LafManager"),
        ("colors.scheme.xml", "EditorColorsManager"),
        ("editor-font.xml", "DefaultFont"),
        ("editor.xml", "EditorSettings"),
        ("ui.lnf.xml", "UISettings"),
        ("path.macros.xml", "PathMacrosImpl"),
        ("recentProjects.xml", "RecentProjectsManager"),
    ] {
        let xml = match fs::read_to_string(dir.join(file)) {
            Ok(xml) => xml,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(text("invalid")),
        };
        let doc = roxmltree::Document::parse(&xml).map_err(|_| text("invalid"))?;
        let Some(node) = doc
            .root_element()
            .children()
            .find(|n| n.has_tag_name("component") && n.attribute("name") == Some(component))
        else {
            continue;
        };
        match file {
            "path.macros.xml" => {
                use rebased_core::locations::{valid_folder, valid_variable};
                for entry in node.children().filter(|n| n.has_tag_name("macro")) {
                    let (Some(name), Some(value)) = (entry.attribute("name"), entry.attribute("value")) else {
                        continue;
                    };
                    let locations = &mut next.preferences.locations;
                    let Some(path) = locations.expand(value, None) else { continue };
                    if valid_variable(name) && valid_folder(&path) && !value.starts_with(r"\\") && !value.starts_with("//") {
                        locations.variables.insert(name.into(), path);
                        changed += 1;
                    }
                }
            }
            "vcs.xml" => changed += log_options(node, &mut next)?,
            "laf.xml" => {
                let laf = node.children().find(|n| n.has_tag_name("laf"));
                let theme = laf
                    .and_then(|n| n.attribute("themeId").or_else(|| n.attribute("class-name")))
                    .unwrap_or_default();
                let theme = match theme {
                    "com.intellij.ide.ui.laf.darcula.DarculaLaf" => "Darcula",
                    "IntelliJ Light" | "com.intellij.ide.ui.laf.IntelliJLaf" => "Light",
                    other => other,
                };
                if colors::lookup(theme).is_some() {
                    colors::select(&mut next, theme);
                } else if node.attribute("autodetect") != Some("true") {
                    continue;
                }
                if node.attribute("autodetect") == Some("true") {
                    next.theme = ThemeMode::System;
                }
                changed += 1;
            }
            "ui.lnf.xml" => changed += ui_options(node, &mut next)?,
            "editor-font.xml" | "editor.xml" => changed += editor_options(node, &mut next)?,
            "colors.scheme.xml" => {
                if let Some(name) = node
                    .children()
                    .find(|n| n.has_tag_name("global_color_scheme"))
                    .and_then(|n| n.attribute("name"))
                {
                    let name = name.strip_prefix("_@user_").unwrap_or(name);
                    if colors::schemes().any(|known| known == name) {
                        next.preferences.color_scheme = name.into();
                        changed += 1;
                    }
                }
            }
            _ => {
                let Some(info) = node
                    .children()
                    .find(|n| n.has_tag_name("option") && n.attribute("name") == Some("additionalInfo"))
                else {
                    continue;
                };
                let mut recent = Vec::new();
                for entry in info
                    .children()
                    .filter(|n| n.has_tag_name("map"))
                    .flat_map(|n| n.children())
                    .filter(|n| n.has_tag_name("entry"))
                {
                    let Some(path) = entry.attribute("key").and_then(|s| recent_path(s, &next.preferences.locations)) else {
                        continue;
                    };
                    let time = entry
                        .descendants()
                        .find(|n| n.attribute("name") == Some("activationTimestamp"))
                        .and_then(|n| n.attribute("value")?.parse::<u64>().ok())
                        .unwrap_or_default();
                    recent.push((time, path));
                }
                recent.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
                for (_, path) in recent.into_iter().take(10).rev() {
                    next.push_recent(path);
                    changed += 1;
                }
            }
        }
    }
    if changed == 0 {
        return Err(text("absent"));
    }
    Ok((next, changed))
}

fn backup(path: &Path) -> PathBuf {
    path.with_extension("before-import.txt")
}

fn migrate(dir: &Path, path: &Path, current: &Settings, undo: bool) -> Result<(Settings, String), &'static str> {
    let previous = backup(path);
    let (next, note) = if undo {
        let data = fs::read_to_string(&previous).map_err(|_| text("failed"))?;
        let restored = Settings::parse(&data);
        if restored.schema_version != rebased_core::settings::SCHEMA_VERSION
            || ![
                "schema_version",
                "theme",
                "log_in_editor",
                "enable_indexing",
                "store_project_settings",
            ]
            .iter()
            .all(|key| data.lines().any(|l| l.split_once('=').is_some_and(|(k, _)| k == *key)))
        {
            return Err(text("invalid"));
        }
        (restored, text("restored").to_owned())
    } else {
        let (next, count) = read_options(dir, current)?;
        if previous.exists() {
            return Err(text("failed"));
        }
        current.backup_new(&previous).map_err(|_| text("failed"))?;
        (next, format!("{} ({count})", text("imported")))
    };
    if next.save(path).is_err() {
        if !undo {
            let _ = fs::remove_file(&previous);
        }
        return Err(text("failed"));
    }
    if undo {
        fs::remove_file(&previous).map_err(|_| text("failed"))?;
    }
    Ok((next, note))
}

impl RootView {
    pub(super) fn settings_import_label(&self) -> &'static str {
        text(if self.import_backup { "undo" } else { "import" })
    }

    pub(super) fn import_settings(&mut self, cx: &mut Context<Self>) {
        let source = options_dir();
        let result = if self.import_backup || source.is_some() {
            migrate(&source.unwrap_or_default(), &self.settings_path, &self.settings, self.import_backup)
        } else {
            Err(text("absent"))
        };
        self.settings_note = Some(match result {
            Ok((settings, note)) => {
                self.accept_settings(settings, cx);
                if let Some(dialog) = &mut self.preferences {
                    dialog.draft = self.settings.clone();
                    dialog.issue_delay = None;
                    dialog.fields.clear();
                }
                note
            }
            Err(note) => note.to_owned(),
        });
        self.import_backup = backup(&self.settings_path).exists();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rebased-options-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn m5_import_path_variables_before_recent_projects_without_importing_trust() {
        let dir = fixture();
        let path = dir.join("工作 space");
        fs::create_dir_all(path.join(".git")).unwrap();
        let base = dir.display().to_string().replace('&', "&amp;");
        let macros = format!(
            r#"<application><component name="PathMacrosImpl"><macro name="WORK" value="{base}"/><macro name="USER_HOME" value="{base}"/></component></application>"#
        );
        fs::write(dir.join("path.macros.xml"), &macros).unwrap();
        fs::write(
            dir.join("trusted-paths.xml"),
            r#"<application><component name="Trusted.Paths.Settings"/></application>"#,
        )
        .unwrap();
        fs::write(dir.join("recentProjects.xml"),r#"<application><component name="RecentProjectsManager"><option name="additionalInfo"><map><entry key="$WORK$/工作 space"/></map></option></component></application>"#).unwrap();
        let (settings, count) = read_options(&dir, &Settings::default()).unwrap();
        assert_eq!(count, 2);
        assert_eq!(settings.recent, [path]);
        assert!(settings.preferences.locations.trusted.is_empty());
        assert_eq!(fs::read_to_string(dir.join("path.macros.xml")).unwrap(), macros);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m5_import_log_display_options_preserves_unrelated_preferences() {
        let dir = fixture();
        let xml = r#"<application><component name="Vcs.Log.App.Settings">
            <option name="COLUMN_ID_VISIBILITY"><map>
                <entry key="Table.Git.CommitSignature.ColumnIdVisibility" value="true"/>
                <entry key="Table.Default.Author.ColumnIdVisibility" value="false"/>
                <entry key="Table.Default.Hash.ColumnIdVisibility" value="true"/>
                <entry key="Table.Default.Date.ColumnIdVisibility" value="false"/>
                <entry key="Table.Plugin.ColumnIdVisibility" value="other"/>
            </map></option>
            <option name="COMPACT_REFERENCES_VIEW" value="false"/>
            <option name="SHOW_TAG_NAMES" value="true"/>
            <option name="LABELS_LEFT_ALIGNED" value="true"/>
            <option name="SHOW_ISSUE_PREVIEW_ON_HOVER" value="false"/>
            <option name="SHOW_ISSUE_PREVIEW_ON_HOVER_DELAY" value="1250"/>
            <option name="SHOW_CHANGES_FROM_PARENTS" value="true"/>
            <option name="SHOW_DIFF_PREVIEW" value="true"/>
            <option name="DIFF_PREVIEW_VERTICAL_SPLIT" value="false"/>
            <option name="PREFER_COMMIT_DATE" value="true"/>
        </component></application>"#;
        fs::write(dir.join("vcs.xml"), xml).unwrap();
        let mut current = Settings::default();
        current.preferences.log_refs = false;
        let (next, n) = read_options(&dir, &current).unwrap();
        assert_eq!(n, 13);
        let o = &next.preferences;
        assert!(!o.log_issue_hover);
        assert_eq!(o.log_issue_delay, 1250);
        assert!(o.log_signature && o.log_hash && !o.log_author && !o.log_date);
        assert!(o.log_merge_parents && o.log_preview && o.log_preview_right);
        assert!(!o.log_refs && !o.log_first_ref);
        assert!(o.log_tag_names && o.log_refs_left && o.log_committer_time);
        let path = dir.join("rivet.ini");
        next.save(&path).unwrap();
        assert_eq!(Settings::parse(&fs::read_to_string(path).unwrap()), next);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m5_import_main_menu_and_inverted_mnemonic_flags() {
        let dir = fixture();
        let xml = r#"<application><component name="UISettings">
            <option name="SHOW_MAIN_MENU_MODE" value="SEPARATE_TOOLBAR"/>
            <option name="KEEP_POPUPS_FOR_TOGGLES" value="false"/>
            <option name="DISABLE_MNEMONICS" value="true"/>
            <option name="DISABLE_MNEMONICS_IN_CONTROLS" value="false"/>
            <option name="DND_WITH_PRESSED_ALT_ONLY" value="true"/>
            <option name="SHOW_ICONS_IN_MENUS" value="false"/>
            <option name="CONTRAST_SCROLLBARS" value="true"/>
            <option name="COLOR_BLINDNESS" value="deuteranopia"/>
            <option name="UNKNOWN" value="ignore"/>
        </component></application>"#;
        fs::write(dir.join("ui.lnf.xml"), xml).unwrap();
        let (settings, n) = read_options(&dir, &Settings::default()).unwrap();
        assert_eq!(n, 8);
        let o = settings.preferences;
        assert!(o.contrast_scrollbars && o.red_green_support);
        assert_eq!(o.main_menu, rebased_core::settings::MainMenu::Separate);
        assert!(o.alt_drag && o.control_mnemonics);
        assert!(!o.menu_mnemonics && !o.menu_icons && !o.keep_popups);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn m5_import_font_and_editor_options_and_undo() {
        let dir = fixture();
        let font = r#"<application><component name="DefaultFont">
            <option name="FONT_FAMILY" value="Consolas"/><option name="FONT_SIZE" value="10"/>
            <option name="FONT_SIZE_2D" value="21.0"/><option name="FONT_SCALE" value="1.5"/>
            <option name="LINE_SPACING" value="1.6"/><option name="USE_LIGATURES" value="true"/>
            </component></application>"#;
        fs::write(dir.join("editor-font.xml"), font).unwrap();
        fs::write(
            dir.join("editor.xml"),
            r#"<application><component name="EditorSettings">
            <option name="USE_SOFT_WRAPS" value="MAIN_EDITOR:CONSOLE"/>
            <option name="IS_INDENT_GUIDES_SHOWN" value="false"/>
            <option name="ARE_LINE_NUMBERS_SHOWN" value="false"/>
            <option name="IS_WHITESPACES_SHOWN" value="true"/>
            </component></application>"#,
        )
        .unwrap();
        let path = dir.join("settings.txt");
        let current = Settings::default();
        let (s, _) = migrate(&dir, &path, &current, false).unwrap();
        let o = &s.preferences;
        assert_eq!(o.editor_font, "Consolas");
        assert_eq!((o.editor_size, o.line_spacing), (14, 16));
        assert!(o.ligatures && o.soft_wrap && o.whitespace);
        assert!(!o.line_numbers && !o.indent_guides);
        assert_eq!(Settings::load(&path), s);
        let (undo, _) = migrate(&dir, &path, &s, true).unwrap();
        assert_eq!(undo, current);
        assert_eq!(fs::read_to_string(dir.join("editor-font.xml")).unwrap(), font);
        fs::write(dir.join("editor-font.xml"), font.replace("21.0", "NaN")).unwrap();
        assert!(migrate(&dir, &path, &current, false).is_err());
        assert_eq!(Settings::load(&path), current);
        assert!(!backup(&path).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn m5_import_theme_id_and_explicit_editor_scheme() {
        let dir = fixture();
        fs::write(
            dir.join("laf.xml"),
            r#"<application><component name="LafManager"><laf themeId="Islands Darcula"/></component></application>"#,
        )
        .unwrap();
        fs::write(
            dir.join("colors.scheme.xml"),
            r#"<application><component name="EditorColorsManager"><global_color_scheme name="_@user_Light"/></component></application>"#,
        )
        .unwrap();
        let (s, n) = read_options(&dir, &Settings::default()).unwrap();
        assert_eq!(n, 2);
        assert_eq!(s.preferences.theme_id, "Islands Darcula");
        assert_eq!(s.preferences.color_scheme, "Light");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m4_import_log_theme_and_recent_then_undo_without_touching_source() {
        let dir = fixture();
        let repo = dir.join("项目 & sample");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let native = dir.join("native.txt");
        let xml = r#"<application><component name="Vcs.Log.App.Settings"><option name="SHOW_IN_EDITOR" value="false"/></component><component name="Vcs.Log.Settings" index="false"/></application>"#;
        fs::write(dir.join("vcs.xml"), xml).unwrap();
        fs::write(
            dir.join("laf.xml"),
            r#"<application><component name="LafManager"><laf themeId="Darcula"/></component></application>"#,
        )
        .unwrap();
        fs::write(dir.join("recentProjects.xml"), format!(r#"<application><component name="RecentProjectsManager"><option name="additionalInfo"><map><entry key="{}"/></map></option></component></application>"#,repo.display().to_string().replace('&',"&amp;"))).unwrap();
        let current = Settings::default();
        let (next, _) = migrate(&dir, &native, &current, false).unwrap();
        assert_eq!(next.theme, ThemeMode::Dark);
        assert!(!next.log_in_editor);
        assert_eq!(next.enable_indexing, current.enable_indexing);
        assert_eq!(next.recent, [repo]);
        assert_eq!(Settings::load(&native), next);
        assert!(migrate(&dir, &native, &next, false).is_err());
        migrate(&dir, &native, &next, true).unwrap();
        assert_eq!(Settings::load(&native), current);
        assert_eq!(fs::read_to_string(dir.join("vcs.xml")).unwrap(), xml);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn m4_malformed_xml_leaves_native_file_intact() {
        let dir = fixture();
        let native = dir.join("native.txt");
        fs::write(&native, "original").unwrap();
        fs::write(dir.join("vcs.xml"), "<application>").unwrap();
        assert!(migrate(&dir, &native, &Settings::default(), false).is_err());
        assert!(!backup(&native).exists());
        assert_eq!(fs::read_to_string(&native).unwrap(), "original");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires original Rebased options"]
    fn m4_original_options_read_only() {
        let (_, count) = read_options(&options_dir().unwrap(), &Settings::default()).unwrap();
        assert!(count > 0);
        println!("Supported entries: {count}");
    }
}
