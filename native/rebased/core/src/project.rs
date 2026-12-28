//! On-demand work tree directories, previews and text documents.

mod build_scripts;
mod document;
mod raster;
pub use build_scripts::{BuildScripts, ScriptStamp};
pub use raster::{Raster, RasterFormat};
mod templates;
pub use document::{Document, SaveError};
pub use templates::initial_bytes;

use crate::LargeFile;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub const PREVIEW_LIMIT: usize = 1024 * 1024;
const READER_LIMIT: usize = 16 * PREVIEW_LIMIT;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum EntryKind {
    Directory,
    File,
    Link,
    Other,
}

#[derive(Debug)]
pub struct ProjectEntry {
    pub path: PathBuf,
    pub kind: EntryKind,
}

impl ProjectEntry {
    pub fn directory(&self) -> bool {
        self.kind == EntryKind::Directory
    }
}

pub enum Preview {
    Text { file: LargeFile, truncated: bool },
    Binary { bytes: u64 },
    Image(Raster),
    Link,
    Other,
}

#[cfg(windows)]
fn is_link(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

fn kind(meta: &fs::Metadata) -> EntryKind {
    if is_link(meta) {
        EntryKind::Link
    } else if meta.is_dir() {
        EntryKind::Directory
    } else if meta.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

fn invalid_path() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Expected a work tree path")
}

fn checked(root: &Path, path: &Path) -> io::Result<(PathBuf, fs::Metadata)> {
    let mut full = root.to_path_buf();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(invalid_path());
        };
        if name.eq_ignore_ascii_case(std::ffi::OsStr::new(".git")) {
            return Err(invalid_path());
        }
        #[cfg(windows)]
        {
            let part = name.to_string_lossy();
            if part.contains(':') || part.ends_with(['.', ' ']) || part.eq_ignore_ascii_case("git~1") {
                return Err(invalid_path());
            }
        }
        full.push(name);
        let meta = fs::symlink_metadata(&full)?;
        if parts.peek().is_none() {
            return Ok((full, meta));
        }
        if kind(&meta) != EntryKind::Directory {
            return Err(invalid_path());
        }
    }
    Ok((full, fs::metadata(root)?))
}

pub(crate) fn regular_file(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let (full, meta) = checked(root, path)?;
    if kind(&meta) != EntryKind::File {
        return Err(invalid_path());
    }
    Ok(full)
}

/// Create one new entry in an existing work tree directory. Never replace a file.
pub fn create_entry(root: &Path, parent: &Path, name: &str, folder: bool) -> io::Result<PathBuf> {
    create_with_content(root, parent, name, folder, &[])
}

/// Create a file or directory with the same path checks as an empty entry.
pub fn create_with_content(root: &Path, parent: &Path, name: &str, folder: bool, initial: &[u8]) -> io::Result<PathBuf> {
    let name = name.trim();
    if name.is_empty()
        || name.contains(['/', '\\', ':', '\0', '\n', '\r'])
        || name.ends_with('.')
        || name.eq_ignore_ascii_case(".git")
        || !matches!(Path::new(name).components().next(), Some(Component::Normal(_)))
    {
        return Err(invalid_path());
    }
    #[cfg(windows)]
    {
        let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || (stem.starts_with("COM") || stem.starts_with("LPT")) && stem[3..].len() == 1 && stem.as_bytes()[3].is_ascii_digit()
            || name.contains(['*', '?', '"', '<', '>', '|'])
        {
            return Err(invalid_path());
        }
    }
    let (dir, metadata) = checked(root, parent)?;
    if kind(&metadata) != EntryKind::Directory {
        return Err(invalid_path());
    }
    let file = dir.join(name);
    if folder {
        fs::create_dir(&file)?;
    } else {
        let mut created = fs::File::create_new(&file)?;
        if !initial.is_empty() {
            created.write_all(initial)?;
            created.sync_all()?;
        }
    }
    Ok(parent.join(name))
}

pub fn preview(root: &Path, path: &Path) -> io::Result<Preview> {
    read_preview(root, path, PREVIEW_LIMIT)
}

/// Explicit file opens can use the virtual reader above the editable document limit.
pub fn preview_for_tab(root: &Path, path: &Path) -> io::Result<Preview> {
    read_preview(root, path, READER_LIMIT)
}

fn read_preview(root: &Path, path: &Path, limit: usize) -> io::Result<Preview> {
    let (full, meta) = checked(root, path)?;
    match kind(&meta) {
        EntryKind::Link => return Ok(Preview::Link),
        EntryKind::Other | EntryKind::Directory => return Ok(Preview::Other),
        EntryKind::File => {}
    }
    let mut bytes = Vec::new();
    let mut input = fs::File::open(full)?;
    (&mut input).take(PREVIEW_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if let Some(image) = raster::complete(&mut bytes, &mut input, meta.len())? {
        return Ok(Preview::Image(image));
    }
    if limit > PREVIEW_LIMIT && meta.len() <= limit as u64 && bytes.len() > PREVIEW_LIMIT && !bytes.contains(&0) {
        input.take((limit + 1 - bytes.len()) as u64).read_to_end(&mut bytes)?;
    }
    let truncated = bytes.len() > limit || meta.len() > limit as u64;
    bytes.truncate(if truncated { PREVIEW_LIMIT } else { limit });
    if bytes.contains(&0) {
        return Ok(Preview::Binary { bytes: meta.len() });
    }
    if truncated {
        if let Err(error) = std::str::from_utf8(&bytes) {
            if error.error_len().is_none() {
                bytes.truncate(error.valid_up_to());
            }
        }
    }
    Ok(Preview::Text {
        file: LargeFile::from_bytes(bytes),
        truncated,
    })
}

type Children = Arc<Vec<Arc<ProjectEntry>>>;

fn directory(root: &Path, path: &Path) -> io::Result<Children> {
    let (parent, meta) = checked(root, path)?;
    if kind(&meta) != EntryKind::Directory {
        return Err(invalid_path());
    }
    let mut children = Vec::new();
    for item in fs::read_dir(parent)? {
        let item = item?;
        let name = item.file_name();
        if name.eq_ignore_ascii_case(std::ffi::OsStr::new(".git")) {
            continue;
        }
        let meta = match fs::symlink_metadata(item.path()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        children.push(Arc::new(ProjectEntry {
            path: path.join(name),
            kind: kind(&meta),
        }));
    }
    children.sort_by_cached_key(|entry| {
        let name = entry.path.file_name().unwrap_or_default();
        (!entry.directory(), name.to_string_lossy().to_lowercase(), name.to_owned())
    });
    Ok(Arc::new(children))
}

#[derive(Default, Clone)]
pub struct DirectoryCache {
    root: PathBuf,
    children: BTreeMap<PathBuf, Children>,
}

#[derive(Default)]
pub struct ProjectTree {
    pub rows: Vec<Arc<ProjectEntry>>,
    pub cache: DirectoryCache,
    pub errors: BTreeMap<PathBuf, String>,
}

impl ProjectTree {
    /// Keep a cache only for directories that are still visible and expanded.
    pub fn load(root: &Path, expanded: &BTreeSet<PathBuf>, cache: DirectoryCache) -> Self {
        Self::read(root, expanded, cache, false, false)
    }

    pub fn read(root: &Path, expanded: &BTreeSet<PathBuf>, cache: DirectoryCache, show_hidden: bool, expand_all: bool) -> Self {
        Self::read_filtered(root, expanded, cache, show_hidden, expand_all, &Default::default())
    }

    pub fn read_filtered(
        root: &Path,
        expanded: &BTreeSet<PathBuf>,
        mut cache: DirectoryCache,
        show_hidden: bool,
        expand_all: bool,
        masks: &crate::file_masks::FileMasks,
    ) -> Self {
        let mut tree = Self::default();
        tree.cache.root = root.to_path_buf();
        let mut pending = vec![Arc::new(ProjectEntry {
            path: PathBuf::new(),
            kind: EntryKind::Directory,
        })];
        while let Some(entry) = pending.pop() {
            let path = &entry.path;
            if path.file_name().is_some_and(|name| masks.ignores_name(&name.to_string_lossy())) {
                continue;
            }
            if !show_hidden
                && path
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(std::ffi::OsStr::new(".idea")))
            {
                continue;
            }
            if entry.directory() && (expanded.contains(path) || expand_all && tree.cache.children.len() < 4096 && tree.rows.len() < 50000) {
                let cached = if cache.root == root { cache.children.remove(path) } else { None };
                match cached.map(Ok).unwrap_or_else(|| directory(root, path)) {
                    Ok(children) => {
                        pending.extend(children.iter().rev().cloned());
                        tree.cache.children.insert(path.clone(), children);
                    }
                    Err(error) => {
                        tree.errors.insert(path.clone(), error.to_string());
                    }
                }
            }
            tree.rows.push(entry);
        }
        tree
    }

    pub fn loaded_directories(&self) -> BTreeSet<PathBuf> {
        self.cache.children.keys().cloned().collect()
    }

    pub fn nearest(&self, path: &Path) -> usize {
        path.ancestors()
            .find_map(|p| self.rows.iter().position(|row| row.path == p))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "rivet-tree-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn m5_build_script_scans_ignore_folders_and_track_root_changes() {
        let root = TempDir::new();
        let file = root.0.join("Cargo.toml");
        fs::create_dir(root.0.join("build.gradle")).unwrap();
        fs::write(root.0.join("notes.txt"), "other").unwrap();
        fs::write(root.0.join("build.gradle/package.json"), "{}").unwrap();
        let empty = BuildScripts::read(&root.0).unwrap();
        assert_eq!(empty.files().count(), 0);
        assert!(BuildScripts::name(Path::new("src/Cargo.toml")).is_none());
        fs::write(&file, "first").unwrap();
        let mut initial = BuildScripts::read(&root.0).unwrap();
        assert_eq!(empty.changes(&initial), ["Cargo.toml"]);
        fs::write(&file, "second").unwrap();
        let modified = BuildScripts::read(&root.0).unwrap();
        assert_eq!(initial.changes(&modified), ["Cargo.toml"]);
        let name = BuildScripts::name(Path::new("Cargo.toml")).unwrap();
        initial.record(name, BuildScripts::stamp(&root.0, name).unwrap());
        assert_eq!(initial, modified);
        fs::remove_file(&file).unwrap();
        fs::write(root.0.join("settings.gradle.kts"), "").unwrap();
        assert_eq!(
            modified.changes(&BuildScripts::read(&root.0).unwrap()),
            ["Cargo.toml", "settings.gradle.kts"]
        );
    }

    fn open_text(root: &TempDir, data: &[u8]) -> Option<Document> {
        let path = Path::new("示例.txt");
        fs::write(root.0.join(path), data).unwrap();
        Document::from_preview(&root.0, path, &preview(&root.0, path).unwrap())
    }

    #[test]
    fn m5_tree_filter_keeps_cached_children_and_does_not_modify_files() {
        let root = TempDir::new();
        fs::create_dir(root.0.join("out")).unwrap();
        fs::write(root.0.join("out/build.rs"), b"").unwrap();
        fs::write(root.0.join("readme.md"), b"ok").unwrap();
        fs::write(root.0.join("backup.bak"), b"secret").unwrap();
        let masks = crate::file_masks::FileMasks::new("out;*.bak", "");
        let hidden = ProjectTree::read_filtered(&root.0, &Default::default(), Default::default(), true, true, &masks);
        assert_eq!(hidden.rows.len(), 2);
        assert_eq!(hidden.rows[1].path, Path::new("readme.md"));
        let full = ProjectTree::read(&root.0, &Default::default(), hidden.cache, true, true);
        assert_eq!(full.rows.len(), 5);
        assert_eq!(fs::read(root.0.join("backup.bak")).unwrap(), b"secret");
    }

    #[test]
    fn m5_project_document_preserves_bom_line_endings_and_final_newlines() {
        let root = TempDir::new();
        let file = root.0.join("示例.txt");
        for (raw, text, suffix, crlf) in [
            ("\u{feff}A\r\nB\r\n", "A\nB\n", "中\r\n", true),
            ("A\r\nB", "A\nB", "中\r\n", true),
            ("", "", "中\n", false),
            ("\u{feff}\u{feff}字\n", "\u{feff}字\n", "中\n", false),
            ("A\n", "A\n", "中\n", false),
        ] {
            let doc = open_text(&root, raw.as_bytes()).unwrap();
            assert_eq!(doc.text(), text);
            assert_eq!(doc.crlf(), crlf);
            assert_eq!(doc.bom(), raw.starts_with('\u{feff}'));
            let doc = doc.save(&format!("{text}中\n")).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), format!("{raw}{suffix}"));
            doc.save(text).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), raw);
        }
    }

    #[test]
    fn m5_project_document_rejects_changed_removed_and_read_only_files() {
        let root = TempDir::new();
        let file = root.0.join("示例.txt");
        let doc = open_text(&root, b"first").unwrap();
        fs::write(&file, "other").unwrap();
        assert!(matches!(doc.save("mine"), Err(SaveError::Changed)));
        assert_eq!(fs::read_to_string(&file).unwrap(), "other");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
        fs::remove_file(&file).unwrap();
        assert!(doc.save("mine").is_err());
        assert!(!file.exists());
        fs::write(&file, "first").unwrap();
        let original = fs::metadata(&file).unwrap().permissions();
        let mut permissions = original.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        let result = doc.save("mine");
        fs::set_permissions(&file, original).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "first");
    }

    #[test]
    fn m5_project_document_does_not_edit_lossy_or_partial_previews() {
        let root = TempDir::new();
        for data in [
            b"one\r\ntwo\n".as_slice(),
            b"a\rb",
            b"\xff",
            b"a\0b",
            &vec![b'a'; PREVIEW_LIMIT + 1],
        ] {
            assert!(open_text(&root, data).is_none());
        }
        let doc = open_text(&root, b"one\r\n").unwrap();
        assert!(matches!(doc.save("a\0b"), Err(SaveError::InvalidText)));
        assert!(matches!(doc.save(&"\n".repeat(PREVIEW_LIMIT)), Err(SaveError::TooLarge)));
        assert_eq!(fs::read(root.0.join("示例.txt")).unwrap(), b"one\r\n");
    }

    #[cfg(unix)]
    #[test]
    fn m5_project_document_preserves_mode_and_refuses_links() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = TempDir::new();
        let file = root.0.join("示例.txt");
        let doc = open_text(&root, b"one").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
        let doc = doc.save("two").unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o750);
        let other = root.0.join("other");
        fs::hard_link(&file, &other).unwrap();
        assert!(doc.save("three").is_err());
        fs::remove_file(&file).unwrap();
        symlink(&other, &file).unwrap();
        assert!(doc.save("three").is_err());
        assert_eq!(fs::read(&other).unwrap(), b"two");
    }

    #[test]
    fn m5_new_project_entries_cannot_replace_files_or_escape_the_selected_directory() {
        let root = TempDir::new();
        let base = Path::new("");
        let dir = create_entry(&root.0, base, "sample", true).unwrap();
        let child = create_entry(&root.0, &dir, "sample.rs", false).unwrap();
        fs::write(root.0.join(&child), "text").unwrap();
        assert!(create_entry(&root.0, &dir, "sample.rs", false).is_err());
        assert_eq!(fs::read_to_string(root.0.join(&child)).unwrap(), "text");
        for name in ["../outside", ".git", "..", ".", "a/b", r"a\b", "C:example", "bad\nentry"] {
            assert!(create_entry(&root.0, base, name, false).is_err());
        }
        assert!(create_entry(&root.0, Path::new("../"), "escape", true).is_err());
        #[cfg(windows)]
        for name in ["COM1.txt", "con", "NUL.", "lpt1"] {
            assert!(create_entry(&root.0, base, name, false).is_err());
        }
    }

    #[test]
    fn m5_expand_all_omits_metadata_unless_requested() {
        let root = TempDir::new();
        for name in [".git", ".idea", "src", "src/core"] {
            fs::create_dir(root.0.join(name)).unwrap();
        }
        let expanded = BTreeSet::default();
        let tree = ProjectTree::read(&root.0, &expanded, DirectoryCache::default(), false, true);
        assert_eq!(tree.rows.len(), 3);
        assert_eq!(tree.loaded_directories().len(), 3);
        let tree = ProjectTree::read(&root.0, &expanded, tree.cache, true, true);
        assert_eq!(tree.rows.len(), 4);
    }

    #[test]
    fn m5_directories_first_and_only_open_subtrees_are_loaded() {
        let repo = TempDir::new();
        let root = &repo.0;
        for path in [".git", "src", "src/tests", "Assets", "empty"] {
            fs::create_dir(root.join(path)).unwrap();
        }
        for path in ["src/主.rs", "src/tests/test.rs", "README", ".gitignore", "a.txt"] {
            fs::write(root.join(path), "hello").unwrap();
        }
        let mut expanded = BTreeSet::from([PathBuf::new()]);
        let first = ProjectTree::load(root, &expanded, DirectoryCache::default());
        let paths: Vec<_> = first.rows.iter().map(|entry| entry.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["", "Assets", "empty", "src", ".gitignore", "a.txt", "README"]);
        expanded.insert("src".into());
        let next = ProjectTree::load(root, &expanded, first.cache);
        assert_eq!(next.rows[4].path, Path::new("src/tests"));
        assert_eq!(next.rows[5].path, Path::new("src/主.rs"));
        assert_eq!(next.nearest(Path::new("src/tests/test.rs")), 4);
        fs::remove_file(root.join("src/主.rs")).unwrap();
        let refreshed = ProjectTree::load(root, &expanded, DirectoryCache::default());
        assert_eq!(refreshed.nearest(Path::new("src/主.rs")), 3);
        expanded.clear();
        let collapsed = ProjectTree::load(root, &expanded, refreshed.cache);
        assert_eq!(collapsed.rows.len(), 1);
        assert!(collapsed.cache.children.is_empty());
    }

    #[test]
    fn m0_large_project_tab_reaches_the_last_line_without_enabling_save() {
        let repo = TempDir::new();
        let path = Path::new("history.log");
        let full = repo.0.join(path);
        let mut data = "0123456789 abcdefgh\n".repeat(524_288);
        data.push_str("最后一行\n");
        fs::write(&full, &data).unwrap();
        let text = preview_for_tab(&repo.0, path).unwrap();
        let Preview::Text { file, truncated: false } = &text else {
            panic!()
        };
        assert_eq!(file.byte_len(), data.len());
        assert_eq!(file.line_count(), 524_289);
        assert_eq!(file.line(file.line_count() - 1), "最后一行");
        assert!(Document::from_preview(&repo.0, path, &text).is_none());
        assert!(matches!(preview(&repo.0, path), Ok(Preview::Text { truncated: true, .. })));
        fs::File::options()
            .write(true)
            .open(&full)
            .unwrap()
            .set_len(READER_LIMIT as u64 + 1)
            .unwrap();
        let Preview::Text { file, truncated: true } = preview_for_tab(&repo.0, path).unwrap() else {
            panic!()
        };
        assert_eq!(file.byte_len(), PREVIEW_LIMIT);
    }

    #[test]
    fn m5_preview_is_bounded_and_does_not_replace_binary_or_special_paths() {
        let repo = TempDir::new();
        let root = &repo.0;
        let path = Path::new(" file");
        let mut data = vec![b'a'; PREVIEW_LIMIT - 1];
        data.extend("中".as_bytes());
        fs::write(root.join(path), data).unwrap();
        let Preview::Text { file, truncated } = preview(root, path).unwrap() else {
            panic!()
        };
        assert!(truncated);
        assert_eq!(file.byte_len(), PREVIEW_LIMIT - 1);
        fs::write(root.join(path), b"one\0two").unwrap();
        assert!(matches!(preview(root, path), Ok(Preview::Binary { bytes: 7 })));
        assert!(preview(root, Path::new("../outside")).is_err());
        assert!(preview(root, Path::new(".git/config")).is_err());
        assert!(preview(root, root).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn m5_symlink_directories_are_leaves() {
        let repo = TempDir::new();
        let outside = TempDir::new();
        fs::write(outside.0.join("data"), b"other").unwrap();
        std::os::unix::fs::symlink(&outside.0, repo.0.join("link")).unwrap();
        assert!(matches!(preview(&repo.0, Path::new("link")), Ok(Preview::Link)));
        assert!(preview(&repo.0, Path::new("link/data")).is_err());
        let tree = ProjectTree::load(&repo.0, &BTreeSet::from([PathBuf::new(), "link".into()]), DirectoryCache::default());
        assert_eq!(tree.rows.len(), 2);
        assert_eq!(tree.rows[1].kind, EntryKind::Link);
    }
}
