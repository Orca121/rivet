//! Read local JSON and XML property lists without loading extension code.
use super::{Failure, Result};
use serde_json::{Map, Value};
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const FILE_LIMIT: u64 = 1024 * 1024;
const TOTAL_LIMIT: u64 = 4 * FILE_LIMIT;

#[cfg(windows)]
fn linked(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn linked(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

pub(super) struct Reader<'a> {
    root: &'a Path,
    remaining: u64,
    count: u32,
}

impl<'a> Reader<'a> {
    pub fn new(root: &'a Path) -> Result<Self> {
        if !root.is_absolute() || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !linked(&m)) {
            return Err(Failure::Folder);
        }
        Ok(Self {
            root,
            remaining: TOTAL_LIMIT,
            count: 64,
        })
    }

    fn checked(&self, relative: &Path, directory: bool) -> Result<PathBuf> {
        let mut path = self.root.to_owned();
        let mut components = relative.components().filter(|part| *part != Component::CurDir).peekable();
        if components.peek().is_none() {
            return Err(Failure::Path);
        }
        while let Some(part) = components.next() {
            let Component::Normal(name) = part else { return Err(Failure::Path) };
            let text = name.to_str().ok_or(Failure::Path)?;
            if text.contains([':', '\\']) || text.eq_ignore_ascii_case(".git") || text.ends_with(['.', ' ']) {
                return Err(Failure::Path);
            }
            path.push(name);
            let meta = fs::symlink_metadata(&path).map_err(|_| Failure::Read)?;
            let want_folder = directory || components.peek().is_some();
            if linked(&meta) || if want_folder { !meta.is_dir() } else { !meta.is_file() } {
                return Err(Failure::Path);
            }
        }
        Ok(path)
    }

    pub fn contains(&self, relative: &str) -> bool {
        fs::symlink_metadata(self.root.join(relative)).is_ok()
    }

    pub fn list(&self, folder: &str, suffixes: &[&str]) -> Result<Vec<PathBuf>> {
        if !self.contains(folder) {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let dir = self.checked(Path::new(folder), true)?;
        for (i, item) in fs::read_dir(dir).map_err(|_| Failure::Read)?.enumerate() {
            if i >= 512 {
                return Err(Failure::Limit);
            }
            let name = item.map_err(|_| Failure::Read)?.file_name();
            if suffixes
                .iter()
                .any(|suffix| name.to_string_lossy().to_ascii_lowercase().ends_with(suffix))
            {
                out.push(Path::new(folder).join(name));
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn load(&mut self, relative: impl AsRef<Path>) -> Result<Value> {
        self.count = self.count.checked_sub(1).ok_or(Failure::Limit)?;
        let path = self.checked(relative.as_ref(), false)?;
        let file = fs::File::open(path).map_err(|_| Failure::Read)?;
        let limit = self.remaining.min(FILE_LIMIT);
        let mut raw = String::new();
        file.take(limit + 1).read_to_string(&mut raw).map_err(|_| Failure::Read)?;
        if raw.len() as u64 > limit {
            return Err(Failure::Limit);
        }
        self.remaining -= raw.len() as u64;
        let text = raw.trim_start_matches('\u{feff}').trim_start();
        if text.starts_with('<') {
            plist(text)
        } else {
            serde_json::from_str(text).map_err(|_| Failure::Format)
        }
    }
}

fn plist(text: &str) -> Result<Value> {
    if text.contains("<!ENTITY") {
        return Err(Failure::Format);
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: 65_536,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options).map_err(|_| Failure::Format)?;
    let root = doc.root_element();
    let item = if root.has_tag_name("plist") {
        root.first_element_child().ok_or(Failure::Format)?
    } else {
        root
    };
    convert(item, 0)
}

fn convert(node: roxmltree::Node<'_, '_>, depth: usize) -> Result<Value> {
    if depth > 48 {
        return Err(Failure::Limit);
    }
    let mut children = node.children().filter(|n| n.is_element());
    match node.tag_name().name() {
        "dict" => {
            let mut object = Map::new();
            while let Some(key) = children.next() {
                if !key.has_tag_name("key") {
                    return Err(Failure::Format);
                }
                let field = key.text().ok_or(Failure::Format)?;
                let value = children.next().ok_or(Failure::Format)?;
                object.insert(field.to_owned(), convert(value, depth + 1)?);
            }
            Ok(Value::Object(object))
        }
        "array" => Ok(Value::Array(children.map(|n| convert(n, depth + 1)).collect::<Result<_>>()?)),
        "string" | "integer" | "real" | "date" | "data" => Ok(Value::String(node.text().unwrap_or_default().to_owned())),
        "true" => Ok(Value::Bool(true)),
        "false" => Ok(Value::Bool(false)),
        _ => Err(Failure::Format),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_textmate_plist_rejects_entities_and_incomplete_pairs() {
        assert!(plist("<!DOCTYPE plist [<!ENTITY x 'hi'>]><string>&x;</string>").is_err());
        assert!(plist("<dict><key>dangling</key></dict>").is_err());
        let data=plist(r#"<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist><dict><key>content</key><string><![CDATA[hi <x>]]></string></dict></plist>"#).unwrap();
        assert_eq!(data["content"], "hi <x>");
    }
}
