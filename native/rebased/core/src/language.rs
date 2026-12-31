//! File and directory language mappings for a project.
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    Plain,
    Rust,
    Python,
    Javascript,
    Typescript,
    Java,
    Kotlin,
    C,
    Go,
    Html,
    Xml,
    Css,
    Markdown,
    Json,
    Jsonc,
    Ini,
    Properties,
    Toml,
    Yaml,
    Shell,
    Sql,
    Lua,
    Ruby,
    Hash,
    Slash,
    Dash,
}

impl Language {
    pub const CHOICES: &[Language] = &[
        Self::Plain,
        Self::C,
        Self::Css,
        Self::Go,
        Self::Html,
        Self::Ini,
        Self::Java,
        Self::Javascript,
        Self::Json,
        Self::Jsonc,
        Self::Kotlin,
        Self::Lua,
        Self::Markdown,
        Self::Properties,
        Self::Python,
        Self::Ruby,
        Self::Rust,
        Self::Shell,
        Self::Sql,
        Self::Toml,
        Self::Typescript,
        Self::Xml,
        Self::Yaml,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Plain => "plaintext",
            Self::C => "cpp",
            Self::Css => "css",
            Self::Go => "go",
            Self::Html => "html",
            Self::Ini => "ini",
            Self::Properties => "properties",
            Self::Java => "java",
            Self::Javascript => "javascript",
            Self::Json => "json",
            Self::Jsonc => "jsonc",
            Self::Kotlin => "kotlin",
            Self::Lua => "lua",
            Self::Markdown => "markdown",
            Self::Python => "python",
            Self::Ruby => "ruby",
            Self::Rust => "rust",
            Self::Shell => "shellscript",
            Self::Sql => "sql",
            Self::Toml => "toml",
            Self::Typescript => "typescript",
            Self::Xml => "xml",
            Self::Yaml => "yaml",
            Self::Hash => "hash",
            Self::Slash => "slash",
            Self::Dash => "dash",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::CHOICES.iter().copied().find(|lang| lang.id() == name)
    }

    pub fn detect(path: &Path) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if matches!(name.as_str(), "makefile" | "dockerfile" | ".env" | ".gitignore" | ".gitattributes") {
            return Self::Hash;
        }
        if name == "cargo.lock" {
            return Self::Toml;
        }
        match name.rsplit_once('.').map_or("", |(_, ext)| ext) {
            "rs" => Self::Rust,
            "py" | "pyw" | "pyi" => Self::Python,
            "js" | "jsx" | "mjs" | "cjs" => Self::Javascript,
            "ts" | "tsx" | "mts" | "cts" => Self::Typescript,
            "java" => Self::Java,
            "kt" | "kts" => Self::Kotlin,
            "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" => Self::C,
            "go" => Self::Go,
            "html" | "htm" | "xhtml" | "vue" | "svelte" | "jsp" => Self::Html,
            "xml" | "xsd" | "svg" | "iml" => Self::Xml,
            "css" => Self::Css,
            "md" | "mdx" | "markdown" => Self::Markdown,
            "json" | "ipynb" => Self::Json,
            "jsonc" | "code-workspace" => Self::Jsonc,
            "toml" => Self::Toml,
            "yml" | "yaml" => Self::Yaml,
            "sh" | "bash" | "zsh" => Self::Shell,
            "sql" => Self::Sql,
            "lua" => Self::Lua,
            "rb" => Self::Ruby,
            "hs" => Self::Dash,
            "ini" => Self::Ini,
            "properties" => Self::Properties,
            "ps1" | "pl" | "r" | "conf" | "bzl" | "bazel" => Self::Hash,
            "cs" | "swift" | "dart" | "scala" | "php" | "gradle" | "groovy" | "zig" | "scss" | "less" => Self::Slash,
            _ => Self::Plain,
        }
    }

    pub fn comment(self) -> Option<&'static str> {
        match self {
            Self::Rust
            | Self::Javascript
            | Self::Typescript
            | Self::Java
            | Self::Kotlin
            | Self::C
            | Self::Go
            | Self::Jsonc
            | Self::Slash => Some("//"),
            Self::Python | Self::Ini | Self::Properties | Self::Toml | Self::Yaml | Self::Shell | Self::Ruby | Self::Hash => Some("#"),
            Self::Sql | Self::Lua | Self::Dash => Some("--"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Languages(pub BTreeMap<PathBuf, Language>);

impl Languages {
    pub fn configured(&self, root: &Path, relative: &Path) -> Option<Language> {
        if self.0.is_empty() || relative.components().any(|part| !matches!(part, Component::Normal(_))) {
            return None;
        }
        relative.ancestors().find_map(|path| self.0.get(&root.join(path)).copied())
    }

    pub fn resolve(&self, root: &Path, relative: &Path) -> Language {
        self.configured(root, relative).unwrap_or_else(|| Language::detect(relative))
    }

    pub fn has_children(&self, folder: &Path) -> bool {
        self.0.keys().any(|path| path != folder && path.starts_with(folder))
    }

    pub fn assign(&mut self, path: PathBuf, language: Option<Language>, clear_children: bool) {
        if clear_children {
            self.0.retain(|key, _| !key.starts_with(&path));
        }
        if let Some(lang) = language {
            self.0.insert(path, lang);
        } else {
            self.0.remove(&path);
        }
    }

    pub fn valid_path(path: &Path) -> bool {
        crate::locations::valid_folder(path) && !path.components().any(|p| p == Component::ParentDir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_template_language_inherits_the_closest_override_and_stops_at_the_project() {
        let root = std::env::temp_dir().join("work=项目");
        let mut map = Languages::default();
        let file = Path::new("src/widget.html");
        map.assign(root.clone(), Some(Language::Xml), false);
        map.assign(root.join("src"), Some(Language::Javascript), false);
        map.assign(root.join(file), Some(Language::Plain), false);
        assert_eq!(map.resolve(&root, file), Language::Plain);
        assert_eq!(map.resolve(&root, Path::new("src/sub/view")), Language::Javascript);
        assert_eq!(map.resolve(&root, Path::new("view")), Language::Xml);
        assert_eq!(map.resolve(&root.join("other"), file), Language::Html);
        assert_eq!(map.resolve(&root, Path::new("../view.rs")), Language::Rust);
        assert!(map.has_children(&root.join("src")));
        map.assign(root.join("src"), Some(Language::Python), true);
        assert_eq!(map.resolve(&root, file), Language::Python);
        map.assign(root.join("src"), None, false);
        assert_eq!(map.resolve(&root, file), Language::Xml);
        map.assign(root, None, true);
        assert!(map.0.is_empty());
    }

    #[test]
    fn m0_configuration_files_respect_explicit_language_overrides() {
        let root = Path::new("sample");
        for (name, detected) in [
            ("Display.INI", Language::Ini),
            ("labels.properties", Language::Properties),
            ("build.ps1", Language::Hash),
        ] {
            let file = Path::new(name);
            let mut map = Languages::default();
            assert_eq!(map.resolve(root, file), detected);
            map.assign(root.join(file), Some(Language::Plain), false);
            assert_eq!(map.resolve(root, file), Language::Plain);
        }
    }

    #[test]
    fn m5_detects_common_extensions_and_comment_styles() {
        for (file, expected) in [
            ("a.RS", Some("//")),
            ("pkg.mjs", Some("//")),
            ("data.json", None),
            ("test.py", Some("#")),
            ("a.tsx", Some("//")),
            ("script.sql", Some("--")),
            ("notes.txt", None),
            ("Cargo.lock", Some("#")),
            ("example.yaml", Some("#")),
        ] {
            assert_eq!(Language::detect(Path::new(file)).comment(), expected, "{file}");
        }
        for lang in Language::CHOICES {
            assert_eq!(Language::parse(lang.id()), Some(*lang));
        }
    }
}
