//! Plain-text settings and repository discovery for the Rebased app.
//!
//! The module uses the standard library only. A settings file holds one
//! `key=value` pair per line. Unknown keys are ignored, so a newer file does
//! not break an older build.

use std::fs;
use std::path::{Path, PathBuf};

/// Current settings schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// The colour mode of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Follow the operating system appearance.
    #[default]
    System,
    /// Always use the light palette.
    Light,
    /// Always use the dark palette.
    Dark,
}

impl ThemeMode {
    /// The value stored in the settings file.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Parse a stored value. Unknown values fall back to the system mode.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    /// The next mode in the System, Light, Dark cycle.
    pub const fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

/// Settings that the MVP exposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Schema version of this file.
    pub schema_version: u32,
    /// Show the commit log in the editor area. False puts it in a tool window.
    pub log_in_editor: bool,
    /// Store project settings in the project root. False uses the config dir.
    pub store_project_settings: bool,
    /// Index project files for search.
    pub enable_indexing: bool,
    /// The colour mode.
    pub theme: ThemeMode,
    /// Recently opened repositories, most recent first.
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            log_in_editor: true,
            store_project_settings: true,
            enable_indexing: true,
            theme: ThemeMode::System,
            recent: Vec::new(),
        }
    }
}

/// The path of the settings file.
///
/// `REBASED_CONFIG` wins. On Windows the file is under `%APPDATA%`, elsewhere
/// under `$XDG_CONFIG_HOME` or `$HOME/.config`.
pub fn default_path() -> PathBuf {
    if let Some(path) = std::env::var_os("REBASED_CONFIG") {
        return PathBuf::from(path);
    }
    if let Some(app_data) = std::env::var_os("APPDATA") {
        return PathBuf::from(app_data).join("Rebased").join("settings.txt");
    }
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(config).join("rebased").join("settings.txt");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("rebased").join("settings.txt");
    }
    std::env::temp_dir().join("rebased_settings.txt")
}

impl Settings {
    /// Read a settings file. A missing file gives the defaults.
    ///
    /// A file without `schema_version` is an unversioned MVP file. It is
    /// copied to `.bak`, migrated, and saved in the current form.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(_) => return Self::default(),
        };
        let unversioned = !text.lines().any(|line| line.trim_start().starts_with("schema_version="));
        let mut settings = Self::parse(&text);
        if unversioned {
            let _ = fs::copy(path, path.with_extension("bak"));
            settings.schema_version = SCHEMA_VERSION;
            let _ = settings.save(path);
        }
        settings
    }

    /// Read the default settings file.
    pub fn load_default() -> Self {
        Self::load(&default_path())
    }

    /// Parse the text form.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        let mut recent: Vec<PathBuf> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "schema_version" => {
                    settings.schema_version = value.trim().parse().unwrap_or(SCHEMA_VERSION);
                }
                "log_in_editor" => settings.log_in_editor = parse_bool(value),
                "store_project_settings" => settings.store_project_settings = parse_bool(value),
                "enable_indexing" => settings.enable_indexing = parse_bool(value),
                "theme" => settings.theme = ThemeMode::parse(value),
                "recent" => {
                    let path = PathBuf::from(value.trim());
                    if !path.as_os_str().is_empty() && !recent.contains(&path) {
                        recent.push(path);
                    }
                }
                _ => {}
            }
        }
        settings.recent = recent.into_iter().take(10).collect();
        settings
    }

    /// Render the text form.
    pub fn render(&self) -> String {
        let mut text = String::new();
        text.push_str(&format!("schema_version={}\n", self.schema_version));
        text.push_str(&format!("log_in_editor={}\n", self.log_in_editor));
        text.push_str(&format!("store_project_settings={}\n", self.store_project_settings));
        text.push_str(&format!("enable_indexing={}\n", self.enable_indexing));
        text.push_str(&format!("theme={}\n", self.theme.as_str()));
        for path in &self.recent {
            text.push_str(&format!("recent={}\n", path.display()));
        }
        text
    }

    /// Write the file and create its directory.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
        fs::write(path, self.render()).map_err(|error| format!("write {}: {error}", path.display()))
    }

    /// Add a path to the recent list. Keep the newest ten entries.
    pub fn push_recent(&mut self, path: PathBuf) {
        self.recent.retain(|existing| existing != &path);
        self.recent.insert(0, path);
        self.recent.truncate(10);
    }
}

fn parse_bool(value: &str) -> bool {
    !matches!(value.trim().to_ascii_lowercase().as_str(), "false" | "0" | "off" | "no")
}

/// Resolve the repository to open.
///
/// The order is: the command-line path, `REBASED_REPO`, then the current
/// directory or one of its parents. A candidate must hold a `.git` entry.
pub fn resolve_repository(cli: Option<&str>, env_repo: Option<&str>, cwd: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = cli.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(path);
        if is_repository(&path) {
            return Some(path);
        }
    }
    if let Some(path) = env_repo.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(path);
        if is_repository(&path) {
            return Some(path);
        }
    }
    let mut current = cwd?;
    loop {
        if is_repository(current) {
            return Some(current.to_path_buf());
        }
        current = current.parent()?;
    }
}

/// True when `path` has a `.git` directory or file.
pub fn is_repository(path: &Path) -> bool {
    path.join(".git").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("rebased_settings_{label}_{}_{count}_{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn render_and_parse_round_trip() {
        let mut settings = Settings::default();
        settings.log_in_editor = false;
        settings.store_project_settings = false;
        settings.push_recent(PathBuf::from("/one"));
        settings.push_recent(PathBuf::from("/two"));
        let text = settings.render();
        assert_eq!(Settings::parse(&text), settings);
    }

    #[test]
    fn unversioned_file_is_backed_up_and_migrated() {
        let dir = temp_dir("migrate");
        let path = dir.join("settings.txt");
        fs::write(&path, "log_in_editor=false\nrecent=/one\n").unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.schema_version, SCHEMA_VERSION);
        assert!(!settings.log_in_editor);
        assert_eq!(settings.recent, vec![PathBuf::from("/one")]);
        let backup = fs::read_to_string(path.with_extension("bak")).unwrap();
        assert!(backup.contains("log_in_editor=false"));
        assert!(!backup.contains("schema_version="));
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains(&format!("schema_version={SCHEMA_VERSION}")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn current_file_is_not_rewritten() {
        let dir = temp_dir("current");
        let path = dir.join("settings.txt");
        fs::write(&path, "schema_version=1\nlog_in_editor=false\n").unwrap();
        let settings = Settings::load(&path);
        assert!(!settings.log_in_editor);
        assert!(!path.with_extension("bak").exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "schema_version=1\nlog_in_editor=false\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_round_trips_and_cycles() {
        let mut settings = Settings::default();
        assert_eq!(settings.theme, ThemeMode::System);
        settings.theme = ThemeMode::Dark;
        let parsed = Settings::parse(&settings.render());
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::System);
        assert_eq!(ThemeMode::parse("light"), ThemeMode::Light);
        assert_eq!(ThemeMode::parse("unknown"), ThemeMode::System);
    }

    #[test]
    fn unknown_keys_and_blank_lines_are_ignored() {
        let parsed = Settings::parse("\n# note\nfuture=1\nenable_indexing=false\n");
        assert!(!parsed.enable_indexing);
        assert!(parsed.log_in_editor);
    }

    #[test]
    fn recent_list_deduplicates_and_keeps_ten() {
        let mut settings = Settings::default();
        for index in 0..12 {
            settings.push_recent(PathBuf::from(format!("/repo{index}")));
        }
        settings.push_recent(PathBuf::from("/repo5"));
        assert_eq!(settings.recent.len(), 10);
        assert_eq!(settings.recent[0], PathBuf::from("/repo5"));
        assert_eq!(settings.recent.iter().filter(|path| *path == Path::new("/repo5")).count(), 1);
    }

    #[test]
    fn save_and_load_a_file() {
        let dir = temp_dir("file");
        let path = dir.join("settings.txt");
        let mut settings = Settings::default();
        settings.enable_indexing = false;
        settings.push_recent(PathBuf::from("/repo"));
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolve_prefers_the_command_line_then_env_then_ancestor() {
        let dir = temp_dir("resolve");
        let repo = dir.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let nested = repo.join("a/b");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            resolve_repository(Some(repo.to_str().unwrap()), None, Some(&nested)),
            Some(repo.clone())
        );
        assert_eq!(
            resolve_repository(None, Some(repo.to_str().unwrap()), Some(&nested)),
            Some(repo.clone())
        );
        assert_eq!(resolve_repository(None, None, Some(&nested)), Some(repo.clone()));
        assert_eq!(resolve_repository(None, None, Some(&dir)), None);
        assert_eq!(
            resolve_repository(Some(dir.join("missing").to_str().unwrap()), None, Some(&nested)),
            Some(repo)
        );
        fs::remove_dir_all(&dir).ok();
    }
}
