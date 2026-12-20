//! File identities for build scripts in the project root.
use super::{kind, EntryKind};
use std::{collections::BTreeMap, fs, io, path::Path, time::SystemTime};

const SCRIPTS: &[&str] = &[
    "BUILD.bazel",
    "CMakeLists.txt",
    "Cargo.lock",
    "Cargo.toml",
    "MODULE.bazel",
    "Makefile",
    "WORKSPACE",
    "WORKSPACE.bazel",
    "build.gradle",
    "build.gradle.kts",
    "build.sbt",
    "go.mod",
    "go.sum",
    "gradle.properties",
    "package-lock.json",
    "package.json",
    "pnpm-lock.yaml",
    "pom.xml",
    "pyproject.toml",
    "requirements.txt",
    "settings.gradle",
    "settings.gradle.kts",
    "yarn.lock",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptStamp {
    edited: SystemTime,
    bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildScripts(BTreeMap<&'static str, ScriptStamp>);

impl BuildScripts {
    pub fn name(path: &Path) -> Option<&'static str> {
        SCRIPTS.iter().copied().find(|name| path == Path::new(name))
    }

    pub fn stamp(root: &Path, name: &'static str) -> io::Result<Option<ScriptStamp>> {
        if !SCRIPTS.contains(&name) {
            return Err(super::invalid_path());
        }
        let metadata = match fs::symlink_metadata(root.join(name)) {
            Ok(meta) if kind(&meta) == EntryKind::File => meta,
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(Some(ScriptStamp {
            edited: metadata.modified()?,
            bytes: metadata.len(),
        }))
    }

    pub fn read(root: &Path) -> io::Result<Self> {
        if kind(&fs::symlink_metadata(root)?) != EntryKind::Directory {
            return Err(super::invalid_path());
        }
        let mut snapshot = Self::default();
        for &name in SCRIPTS {
            snapshot.record(name, Self::stamp(root, name)?);
        }
        Ok(snapshot)
    }

    pub fn files(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.keys().copied()
    }

    pub fn record(&mut self, name: &'static str, stamp: Option<ScriptStamp>) {
        if let Some(stamp) = stamp {
            self.0.insert(name, stamp);
        } else {
            self.0.remove(name);
        }
    }

    pub fn changes(&self, next: &Self) -> Vec<&'static str> {
        SCRIPTS
            .iter()
            .copied()
            .filter(|name| self.0.get(name) != next.0.get(name))
            .collect()
    }
}
