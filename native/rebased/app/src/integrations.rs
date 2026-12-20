//! Native integrations and the read-only project requirements declared by IntelliJ.
use super::*;
use rebased_core::settings::{valid_plugin_id, Preferences};
use std::io::Read;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Integration {
    #[default]
    Git,
    Github,
    Gitlab,
    Terminal,
    Emmet,
    TextMate,
}

impl Integration {
    pub const ALL: [Self; 6] = [Self::Git, Self::Github, Self::Gitlab, Self::Terminal, Self::Emmet, Self::TextMate];

    pub fn id(self) -> &'static str {
        match self {
            Self::Git => "Git4Idea",
            Self::Github => "org.jetbrains.plugins.github",
            Self::Gitlab => "org.jetbrains.plugins.gitlab",
            Self::Terminal => "org.jetbrains.plugins.terminal",
            Self::Emmet => "rivet.emmet",
            Self::TextMate => "org.jetbrains.plugins.textmate",
        }
    }
    pub fn page(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Terminal => "terminal",
            Self::Emmet => "emmet",
            Self::TextMate => "textmate",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Git => "integrationGit",
            Self::Github => "integrationHub",
            Self::Gitlab => "integrationLab",
            Self::Terminal => "integrationTerminal",
            Self::Emmet => "integrationEmmet",
            Self::TextMate => "integrationTextMate",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::Git => "icons/vcs.svg",
            Self::Github => "icons/branch.svg",
            Self::Gitlab => "icons/merge.svg",
            Self::Terminal => "icons/terminal.svg",
            Self::Emmet => "icons/ft-html.svg",
            Self::TextMate => "icons/ft-properties.svg",
        }
    }
    pub fn enabled(self, prefs: &Preferences) -> bool {
        match self {
            Self::Git => true,
            Self::Github => prefs.github_enabled,
            Self::Gitlab => prefs.gitlab_enabled,
            Self::Terminal => prefs.terminal_enabled,
            Self::Emmet => prefs.emmet_enabled,
            Self::TextMate => prefs.textmate_enabled,
        }
    }
    pub fn set_enabled(self, prefs: &mut Preferences, enabled: bool) {
        match self {
            Self::Git => {}
            Self::Github => prefs.github_enabled = enabled,
            Self::Gitlab => prefs.gitlab_enabled = enabled,
            Self::Terminal => prefs.terminal_enabled = enabled,
            Self::Emmet => prefs.emmet_enabled = enabled,
            Self::TextMate => prefs.textmate_enabled = enabled,
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.id() == id)
    }
}

pub(super) fn enabled_for(surface: Surface, prefs: &Preferences) -> bool {
    match surface {
        Surface::GitHub => prefs.github_enabled,
        Surface::GitLab => prefs.gitlab_enabled,
        _ => true,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Requirement {
    pub min: Option<String>,
    pub max: Option<String>,
}

#[derive(Default)]
pub(super) struct Requirements {
    pub declared: BTreeMap<String, Requirement>,
    pub invalid: bool,
}

impl Requirements {
    pub fn load(project: &Path) -> Self {
        let folder = project.join(".idea");
        if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Self::default();
        }
        let file = folder.join("externalDependencies.xml");
        let meta = match file.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(_) => {
                return Self {
                    invalid: true,
                    ..Default::default()
                }
            }
        };
        let mut req = Self::default();
        let limit = 256 * 1024;
        let mut xml = String::new();
        if !meta.is_file()
            || meta.len() > limit
            || std::fs::File::open(file)
                .and_then(|f| f.take(limit + 1).read_to_string(&mut xml))
                .is_err()
            || xml.len() as u64 > limit
        {
            req.invalid = true;
            return req;
        }
        Self::parse(&xml).unwrap_or(Self {
            invalid: true,
            ..Default::default()
        })
    }

    fn parse(xml: &str) -> Option<Self> {
        let doc = roxmltree::Document::parse(xml).ok()?;
        let mut req = Self::default();
        for dependency in doc
            .descendants()
            .filter(|n| n.has_tag_name("component") && n.attribute("name") == Some("ExternalDependencies"))
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("plugin"))
        {
            let Some(id) = dependency.attribute("id").filter(|id| valid_plugin_id(id)) else {
                req.invalid = true;
                continue;
            };
            let version = |key: &str| {
                dependency
                    .attribute(key)
                    .filter(|s| s.len() <= 128 && !s.chars().any(char::is_control))
                    .map(str::to_owned)
            };
            if req.declared.len() >= 128 {
                req.invalid = true;
                break;
            }
            req.declared.insert(
                id.to_owned(),
                Requirement {
                    min: version("min-version"),
                    max: version("max-version"),
                },
            );
        }
        Some(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m5_required_plugins_preserve_bounds_and_never_enable_code() {
        let xml = r#"<project><component name="Other"><plugin id="wrong"/></component>
        <component name="ExternalDependencies">
         <plugin id="org.jetbrains.plugins.gitlab" min-version="243" max-version="251.*"/>
         <plugin id="vendor.plugin"/><plugin id="bad id"/>
        </component></project>"#;
        let req = Requirements::parse(xml).unwrap();
        assert_eq!(req.declared.len(), 2);
        assert!(req.invalid);
        let bounds = &req.declared[Integration::Gitlab.id()];
        assert_eq!(bounds.min.as_deref(), Some("243"));
        assert_eq!(bounds.max.as_deref(), Some("251.*"));
        assert!(Integration::from_id("vendor.plugin").is_none());
        assert!(Requirements::parse("<broken>").is_none());
    }

    #[test]
    fn m5_switches_are_independent_and_git_stays_available() {
        let mut o = Preferences::default();
        for item in Integration::ALL {
            assert!(item.enabled(&o));
            item.set_enabled(&mut o, false);
            assert_eq!(item.enabled(&o), item == Integration::Git);
        }
        assert!(!enabled_for(Surface::GitHub, &o));
        assert!(!enabled_for(Surface::GitLab, &o));
        assert!(enabled_for(Surface::CommitLog, &o));
    }
}
