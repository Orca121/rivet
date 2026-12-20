//! Native TextMate and VS Code language data. Executable extension entry points are ignored.
mod files;
mod grammar;
mod snippets;

use files::Reader;
use rebased_core::settings::Preferences;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

type Result<T> = std::result::Result<T, Failure>;
pub(super) type Loaded = Result<Arc<Bundle>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Folder,
    Path,
    Read,
    Format,
    Limit,
    Empty,
}

impl Failure {
    pub fn message(self) -> &'static str {
        crate::preferences::tr(match self {
            Self::Folder => "tmFolder",
            Self::Path => "tmPath",
            Self::Read => "tmRead",
            Self::Format => "tmFormat",
            Self::Limit => "tmLimit",
            Self::Empty => "tmEmpty",
        })
    }
}

fn word(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 128 && !v.chars().any(char::is_control))
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    word(value)
        .into_iter()
        .chain(value.as_array().into_iter().flatten().filter_map(word))
}

#[derive(Default)]
pub(crate) struct Profile {
    pub id: String,
    pub name: String,
    scope: String,
    extensions: Vec<String>,
    filenames: Vec<String>,
    pub line_comment: Option<String>,
    rules: Vec<grammar::Rule>,
    snippets: BTreeMap<String, Arc<str>>,
}

impl Profile {
    fn add_extension(&mut self, suffix: &str) {
        let suffix = suffix.trim_start_matches('.');
        if suffix.is_empty() || suffix.contains(['*', '?', '/', '\\']) || suffix.len() > 72 || self.extensions.len() >= 128 {
            return;
        }
        let value = format!(".{}", suffix.to_lowercase());
        if !self.extensions.contains(&value) {
            self.extensions.push(value);
        }
    }

    pub fn has_rules(&self) -> bool {
        !self.rules.is_empty()
    }

    fn match_length(&self, name: &str) -> Option<usize> {
        if self.filenames.iter().any(|f| f == name) {
            return Some(usize::MAX);
        }
        self.extensions.iter().filter(|s| name.ends_with(s.as_str())).map(|s| s.len()).max()
    }

    fn usable(&self) -> bool {
        (!self.extensions.is_empty() || !self.filenames.is_empty())
            && (!self.rules.is_empty() || !self.snippets.is_empty() || self.line_comment.is_some())
    }
}

pub(crate) struct Bundle {
    pub name: String,
    profiles: Vec<Arc<Profile>>,
    pub skipped: usize,
}

impl Bundle {
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut rules = 0;
        let mut snippets = 0;
        for profile in &self.profiles {
            rules += profile.rules.len();
            snippets += profile.snippets.len();
        }
        (self.profiles.len(), rules, snippets)
    }

    pub fn read(folder: &Path) -> Loaded {
        let mut files = Reader::new(folder)?;
        let mut loader = Loader {
            profiles: Vec::new(),
            skipped: 0,
            remaining: 96,
            snippets: 256,
        };
        let title = if files.contains("package.json") {
            let package = files.load("package.json")?;
            loader.package(&mut files, &package["contributes"])?;
            word(&package["displayName"])
                .filter(|s| !s.starts_with('%'))
                .or_else(|| word(&package["name"]))
                .map(str::to_owned)
        } else {
            loader.classic(&mut files)?;
            if files.contains("info.plist") {
                word(&files.load("info.plist")?["name"]).map(str::to_owned)
            } else {
                None
            }
        };
        let name = title.unwrap_or_else(|| folder.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let profiles: Vec<_> = loader.profiles.into_iter().filter(Profile::usable).map(Arc::new).collect();
        if profiles.is_empty() {
            return Err(Failure::Empty);
        }
        Ok(Arc::new(Self {
            name,
            profiles,
            skipped: loader.skipped,
        }))
    }
}

struct Loader {
    profiles: Vec<Profile>,
    skipped: usize,
    remaining: usize,
    snippets: usize,
}

fn entries(value: &Value) -> Result<&[Value]> {
    if value.is_null() {
        return Ok(&[]);
    }
    let list = value.as_array().ok_or(Failure::Format)?;
    if list.len() > 64 {
        return Err(Failure::Limit);
    }
    Ok(list)
}

impl Loader {
    fn index(&mut self, id: &str) -> Result<usize> {
        if let Some(index) = self.profiles.iter().position(|p| p.id == id) {
            return Ok(index);
        }
        if self.profiles.len() >= 24 {
            return Err(Failure::Limit);
        }
        self.profiles.push(Profile {
            id: id.to_owned(),
            name: id.to_owned(),
            ..Default::default()
        });
        Ok(self.profiles.len() - 1)
    }

    fn package(&mut self, files: &mut Reader<'_>, contributions: &Value) -> Result<()> {
        for data in entries(&contributions["languages"])? {
            let Some(id) = word(&data["id"]) else { continue };
            let index = self.index(id)?;
            let p = &mut self.profiles[index];
            if let Some(name) = strings(&data["aliases"]).next() {
                p.name = name.to_owned();
            }
            for ext in strings(&data["extensions"]).take(64) {
                p.add_extension(ext);
            }
            p.filenames.extend(strings(&data["filenames"]).take(64).map(str::to_lowercase));
            if let Some(path) = word(&data["configuration"]) {
                let config = files.load(path)?;
                let marker = &config["comments"]["lineComment"];
                p.line_comment = word(marker)
                    .or_else(|| word(&marker["comment"]))
                    .filter(|s| s.len() <= 12 && !s.trim().is_empty())
                    .map(str::to_owned);
            }
        }
        for item in entries(&contributions["grammars"])? {
            let Some(path) = word(&item["path"]) else {
                self.skipped += 1;
                continue;
            };
            let source = files.load(path)?;
            let Some(id) = word(&item["language"]).or_else(|| word(&source["scopeName"])) else {
                self.skipped += 1;
                continue;
            };
            let index = self.index(id)?;
            self.profiles[index].grammar(&source, &mut self.remaining, &mut self.skipped);
        }
        for item in entries(&contributions["snippets"])? {
            let Some(path) = word(&item["path"]) else {
                self.skipped += 1;
                continue;
            };
            let source = files.load(path)?;
            let snippets = source.as_object().ok_or(Failure::Format)?;
            for (i, snippet) in snippets.values().enumerate() {
                if i >= 512 {
                    self.skipped += 1;
                    break;
                }
                let Some(content) = snippets::body(&snippet["body"]) else {
                    self.skipped += 1;
                    continue;
                };
                let scope = word(&snippet["scope"]).or_else(|| word(&item["language"]));
                for p in &mut self.profiles {
                    if scope.is_some_and(|s| s.split(',').any(|name| name.trim() == p.id)) {
                        for key in strings(&snippet["prefix"]).take(16) {
                            p.add_snippet(key, content.clone(), &mut self.snippets, &mut self.skipped);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn classic(&mut self, files: &mut Reader<'_>) -> Result<()> {
        for path in files.list("Syntaxes", &[".tmlanguage", ".tmlanguage.json", ".plist"])? {
            let source = files.load(path)?;
            let id = word(&source["scopeName"]).ok_or(Failure::Format)?;
            let index = self.index(id)?;
            let profile = &mut self.profiles[index];
            profile.name = word(&source["name"]).unwrap_or(id).to_owned();
            profile.grammar(&source, &mut self.remaining, &mut self.skipped);
        }
        for path in files.list("Snippets", &[".tmsnippet", ".plist"])? {
            let item = files.load(path)?;
            let (Some(key), Some(body)) = (word(&item["tabTrigger"]), snippets::body(&item["content"])) else {
                self.skipped += 1;
                continue;
            };
            let scope = word(&item["scope"]);
            for p in &mut self.profiles {
                if scope.is_none_or(|s| s.split(',').any(|v| v.trim() == p.scope)) {
                    p.add_snippet(key, body.clone(), &mut self.snippets, &mut self.skipped);
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Registry {
    pub entries: BTreeMap<PathBuf, Loaded>,
    pub task: Option<gpui::Task<()>>,
}

pub(crate) fn builtins() -> &'static [Arc<Profile>] {
    static DEFINITIONS: std::sync::OnceLock<Vec<Arc<Profile>>> = std::sync::OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        [
            ("git", include_str!("../assets/textmate/git.tmLanguage.json")),
            ("editorconfig", include_str!("../assets/textmate/editorconfig.tmLanguage.json")),
            ("dockerfile", include_str!("../assets/textmate/dockerfile.tmLanguage.json")),
        ]
        .into_iter()
        .map(|(id, source)| {
            let value: Value = serde_json::from_str(source).expect("bundled language data");
            let mut profile = Profile {
                id: id.to_owned(),
                name: value["name"].as_str().unwrap_or(id).to_string(),
                line_comment: Some("#".into()),
                ..Default::default()
            };
            profile.filenames.extend(strings(&value["filenames"]).map(str::to_lowercase));
            let mut limit = 48;
            let mut skipped = 0;
            profile.grammar(&value, &mut limit, &mut skipped);
            Arc::new(profile)
        })
        .collect()
    })
}

impl Registry {
    pub fn profile(&self, path: &Path, prefs: &Preferences) -> Option<Arc<Profile>> {
        if !prefs.textmate_enabled {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let user = self
            .entries
            .iter()
            .filter(|(folder, _)| prefs.textmate_bundles.get(*folder) == Some(&true))
            .filter_map(|(_, item)| item.as_ref().ok())
            .flat_map(|bundle| bundle.profiles.iter());
        builtins()
            .iter()
            .filter(|p| !prefs.textmate_disabled.contains(&p.id))
            .chain(user)
            .filter_map(|p| p.match_length(&name).map(|n| (n, p)))
            .max_by_key(|(len, _)| *len)
            .map(|(_, p)| p.clone())
    }
}

impl crate::RootView {
    pub(super) fn load_textmate(&mut self, cx: &mut gpui::Context<Self>) {
        self.textmate.task = None;
        self.textmate.entries.clear();
        let prefs = &self.settings.preferences;
        if !prefs.textmate_enabled || prefs.textmate_bundles.is_empty() {
            return;
        }
        let folders = prefs.textmate_bundles.clone();
        self.textmate.task = Some(cx.spawn(async move |owner, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move {
                    folders
                        .into_iter()
                        .filter(|(_, enable)| *enable)
                        .map(|(path, _)| {
                            let result = Bundle::read(&path);
                            (path, result)
                        })
                        .collect()
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                this.textmate.entries = entries;
                this.textmate.task = None;
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colors::Syntax;
    use rebased_core::language::Language;
    use std::fs;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let id = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rivet-tm-{}-{id}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn m5_textmate_custom_profiles_dispatch_by_file_and_respect_disabled_rules() {
        let dir = TempDir::new();
        dir.write("package.json",r#"{
            "displayName":"Cedar","main":"unused.js",
            "contributes":{
                "languages":[{"id":"cedar","extensions":[".cdx"],"filenames":["Cedarfile"],"configuration":"./config.json","aliases":["Cedar"]}],
                "grammars":[{"language":"cedar","path":"./syntaxes/cedar.tmLanguage.json"}],
                "snippets":[{"language":"cedar","path":"./snippets/cedar.json"}]
            }}"#);
        dir.write("config.json", r#"{"comments":{"lineComment":";;"}}"#);
        dir.write(
            "syntaxes/cedar.tmLanguage.json",
            r#"{"scopeName":"source.cedar","patterns":[{"name":"keyword.control","match":"leaf"}]}"#,
        );
        dir.write(
            "snippets/cedar.json",
            r#"{"test":{"prefix":["abc","cd"],"body":["hello $TM_FILENAME","$0"]}}"#,
        );
        let mut registry = Registry::default();
        let bundle = Bundle::read(&dir.0).unwrap();
        assert_eq!(bundle.counts(), (1, 1, 2));
        registry.entries.insert(dir.0.clone(), Ok(bundle));
        let mut p = Preferences::default();
        p.textmate_bundles.insert(dir.0.clone(), true);
        let file = Path::new("a.CDX");
        let syntax = Syntax::resolve(Some(file), &dir.0, &p, &registry);
        assert_eq!(syntax.comment(), Some(";;"));
        assert_eq!(syntax.name(), "Cedar");
        let profile = syntax.profile.unwrap();
        assert_eq!(profile.snippet("abc", file), Some((3, "hello a.CDX\n".to_owned(), 12)));
        assert!(registry.profile(Path::new("Cedarfile"), &p).is_some());
        assert!(registry.profile(Path::new("wrong.txt"), &p).is_none());
        p.languages.assign(dir.0.join(file), Some(Language::Plain), false);
        assert!(Syntax::resolve(Some(file), &dir.0, &p, &registry).profile.is_none());
        p.textmate_bundles.insert(dir.0.clone(), false);
        assert!(registry.profile(file, &p).is_none());
    }

    #[test]
    fn m5_textmate_loads_classic_grammar_and_scoped_snippets_without_executing_commands() {
        let dir = TempDir::new();
        dir.write("info.plist", "<plist><dict><key>name</key><string>Maple</string></dict></plist>");
        dir.write(
            "Syntaxes/main.tmLanguage",
            r#"<plist><dict>
          <key>scopeName</key><string>source.maple</string>
          <key>fileTypes</key><array><string>maple</string></array>
          <key>patterns</key><array><dict><key>match</key><string>##.*$</string>
            <key>name</key><string>comment.line.maple</string></dict></array></dict></plist>"#,
        );
        dir.write(
            "Snippets/main.tmSnippet",
            r#"<plist><dict><key>scope</key><string>source.maple</string>
            <key>tabTrigger</key><string>map</string><key>content</key><string>leaf $0</string></dict></plist>"#,
        );
        dir.write("Commands/ignored.tmCommand", "not a script");
        let bundle = Bundle::read(&dir.0).unwrap();
        assert_eq!(bundle.name, "Maple");
        assert_eq!(bundle.counts(), (1, 1, 1));
        assert_eq!(
            bundle.profiles[0].snippet("map", Path::new("demo.maple")),
            Some((3, "leaf ".into(), 5))
        );
    }

    #[test]
    fn m5_textmate_stops_at_file_limits_and_bundle_boundaries() {
        let dir = TempDir::new();
        dir.write(
            "package.json",
            r#"{"contributes":{"grammars":[{"language":"private","path":"../data.json"}]}}"#,
        );
        assert_eq!(Bundle::read(&dir.0).err(), Some(Failure::Path));
        dir.write("package.json", vec![b' '; 1024 * 1024 + 1]);
        assert_eq!(Bundle::read(&dir.0).err(), Some(Failure::Limit));
        dir.write("package.json", "{ incomplete");
        assert_eq!(Bundle::read(&dir.0).err(), Some(Failure::Format));
        dir.write("package.json", "{}");
        assert_eq!(Bundle::read(&dir.0).err(), Some(Failure::Empty));
        let mut files = Reader::new(&dir.0).unwrap();
        assert_eq!(files.load(dir.0.join("private")).err(), Some(Failure::Path));
        assert_eq!(files.load("data.json:stream").err(), Some(Failure::Path));
    }

    #[cfg(unix)]
    #[test]
    fn m5_textmate_rejects_symlinked_data() {
        let dir = TempDir::new();
        dir.write("outside.json", "{}");
        std::os::unix::fs::symlink(dir.0.join("outside.json"), dir.0.join("package.json")).unwrap();
        assert_eq!(Bundle::read(&dir.0).err(), Some(Failure::Path));
    }

    #[test]
    fn m5_textmate_builtins_have_rules_and_per_bundle_switches() {
        let registry = Registry::default();
        let mut p = Preferences::default();
        for (file, id) in [
            (".gitignore", "git"),
            ("Dockerfile", "dockerfile"),
            (".editorconfig", "editorconfig"),
        ] {
            let profile = registry.profile(Path::new(file), &p).unwrap();
            assert!(profile.has_rules());
            assert_eq!(profile.id, id);
            p.textmate_disabled.insert(id.to_string());
            assert!(registry.profile(Path::new(file), &p).is_none());
        }
        p.textmate_disabled.clear();
        p.textmate_enabled = false;
        assert!(registry.profile(Path::new(".gitignore"), &p).is_none());
    }
}
