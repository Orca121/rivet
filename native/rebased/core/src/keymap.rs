//! Native single-stroke shortcuts with explicit conflict resolution.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub id: &'static str,
    pub shortcut: &'static str,
}

const fn binding(id: &'static str, shortcut: &'static str) -> Binding {
    Binding { id, shortcut }
}

pub const BINDINGS: &[Binding] = &[
    binding("settings", "Ctrl+Alt+S"),
    binding("quick.list", "Ctrl+Shift+Q"),
    binding("menu.find.action", "Ctrl+Shift+A"),
    binding("search.files", "Ctrl+Shift+N"),
    binding("project", "Alt+1"),
    binding("commit", "Alt+0"),
    binding("log", "Alt+9"),
    binding("terminal", "Alt+F12"),
    binding("project.save", "Ctrl+S"),
    binding("menu.close", "Ctrl+F4"),
    binding("menu.reload", "Ctrl+F5"),
    binding("nav.back", "Ctrl+Alt+Left"),
    binding("nav.forward", "Ctrl+Alt+Right"),
    binding("nav.goto", "Ctrl+G"),
    binding("changes.diff", "Ctrl+D"),
    binding("commit.editor", "Ctrl+K"),
    binding("commit.amend", "Alt+M"),
    binding("push", "Ctrl+Shift+K"),
    binding("menu.update", "Ctrl+T"),
    binding("log.filter", "Ctrl+L"),
    binding("diff.find", "Ctrl+F"),
    binding("diff.find.next", "F3"),
    binding("diff.find.previous", "Shift+F3"),
    binding("diff.next", "F7"),
    binding("diff.previous", "Shift+F7"),
    binding("diff.file.previous", "Alt+Shift+Left"),
    binding("diff.file.next", "Alt+Shift+Right"),
    binding("diff.settings", "Ctrl+Shift+D"),
    binding("diff.edit", "F4"),
    binding("diff.toggle", ""),
    binding("merge.left", "Ctrl+Alt+R"),
    binding("merge.right", "Ctrl+Alt+A"),
    binding("merge.focus", "Ctrl+Shift+Tab"),
];

pub fn lookup(id: &str) -> Option<Binding> {
    BINDINGS.iter().copied().find(|b| b.id == id)
}

/// Return the canonical display form for a key supported by the native workspace.
pub fn chord(control: bool, alt: bool, shift: bool, key: &str) -> Option<String> {
    if control && !alt && shift && key.eq_ignore_ascii_case("tab") {
        return Some("Ctrl+Shift+Tab".into());
    }
    if alt && control != shift {
        let modifiers = if control { "Ctrl+Alt" } else { "Alt+Shift" };
        if key.eq_ignore_ascii_case("left") {
            return Some(format!("{modifiers}+Left"));
        }
        if key.eq_ignore_ascii_case("right") {
            return Some(format!("{modifiers}+Right"));
        }
    }
    if key.len() > 3 || (!control && !alt && !(key.starts_with('f') || key.starts_with('F'))) {
        return None;
    }
    let key = key.to_ascii_uppercase();
    let function = key.strip_prefix('F').is_some_and(|digits| {
        !digits.starts_with('0') && digits.bytes().all(|v| v.is_ascii_digit()) && digits.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n))
    });
    if !function && (!(control || alt) || key.len() != 1 || !key.as_bytes()[0].is_ascii_alphanumeric()) {
        return None;
    }
    let mut out = String::new();
    for (on, modifier) in [(control, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")] {
        if on {
            out.push_str(modifier);
        }
    }
    out.push_str(&key);
    match out.as_str() {
        "Alt+F4" | "Alt+F" | "Alt+E" | "Alt+V" | "Alt+G" | "Alt+T" | "Alt+F3" | "F2" | "Ctrl+A" | "Ctrl+C" | "Ctrl+V" | "Ctrl+X"
        | "Ctrl+Z" | "Ctrl+Y" | "Ctrl+Shift+Z" | "Ctrl+Shift+V" | "Ctrl+Shift+C" => None,
        _ => Some(out),
    }
}

/// The active editor and Log handle Ctrl+F in their own focus scopes.
pub fn allowed(id: &str, text: &str) -> bool {
    text != "Ctrl+F" || id == "diff.find"
}

fn valid(text: &str) -> bool {
    let mut rest = text;
    let mut modifier = |name: &str| {
        if let Some(tail) = rest.strip_prefix(name) {
            rest = tail;
            true
        } else {
            false
        }
    };
    let control = modifier("Ctrl+");
    let alt = modifier("Alt+");
    let shift = modifier("Shift+");
    chord(control, alt, shift, rest).as_deref() == Some(text)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Keymap(BTreeMap<&'static str, String>);

impl Keymap {
    pub fn modified(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn shortcut(&self, id: &str) -> Option<&str> {
        let binding = lookup(id)?;
        Some(self.0.get(binding.id).map_or(binding.shortcut, String::as_str))
    }

    pub fn action(&self, text: &str) -> Option<&'static str> {
        if text.is_empty() {
            return None;
        }
        BINDINGS
            .iter()
            .find(|b| self.0.get(b.id).map_or(b.shortcut, String::as_str) == text)
            .map(|b| b.id)
    }

    pub fn conflict(&self, id: &str, text: &str) -> Option<&'static str> {
        self.action(text).filter(|other| *other != id)
    }

    /// An empty string removes the binding. A conflicting shortcut requires reassignment.
    pub fn assign(&mut self, id: &str, text: &str, reassign: bool) -> bool {
        let Some(binding) = lookup(id) else { return false };
        if !text.is_empty() && (!valid(text) || !allowed(id, text)) {
            return false;
        }
        if let Some(other) = self.conflict(id, text) {
            if !reassign {
                return false;
            }
            self.0.insert(other, String::new());
        }
        if text == binding.shortcut {
            self.0.remove(binding.id);
        } else {
            self.0.insert(binding.id, text.to_owned());
        }
        true
    }

    pub(crate) fn overrides(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.0.iter().map(|(&id, text)| (id, text.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_keymap_builtins_are_unambiguous_and_invalid_input_keeps_text_shortcuts() {
        let mut map = Keymap::default();
        for binding in BINDINGS {
            if binding.shortcut.is_empty() {
                assert_eq!(map.shortcut(binding.id), Some(""));
                assert_eq!(map.action(""), None);
                assert!(map.assign(binding.id, "F20", false));
                assert_eq!(map.action("F20"), Some(binding.id));
                assert!(map.assign(binding.id, "", false));
                continue;
            }
            assert!(valid(binding.shortcut), "{}", binding.shortcut);
            assert_eq!(map.action(binding.shortcut), Some(binding.id));
            assert!(map.assign(binding.id, binding.shortcut, false));
        }
        for invalid in [
            "a",
            "A",
            "Ctrl+V",
            "Ctrl+F",
            "Ctrl+Shift+V",
            "Ctrl+Shift+C",
            "Alt+Left",
            "Ctrl+Ctrl+A",
            "Ctrl+F0",
            "Alt+F4",
            "Shift+X",
            "Ctrl+F25",
            "F01",
            "F+1",
            "Ctrl+Alt+",
            "Ctrl+x",
            "Ctrl+1\nx",
        ] {
            assert!(!map.assign("project", invalid, true), "{invalid}");
        }
        assert!(!map.assign("unknown", "F6", true));
        assert!(!map.modified());
        assert_eq!(chord(true, true, true, "f6").as_deref(), Some("Ctrl+Alt+Shift+F6"));
        assert_eq!(chord(false, false, false, "f11").as_deref(), Some("F11"));
    }

    #[test]
    fn m0_history_shortcuts_leave_tab_and_diff_file_navigation_independent() {
        let mut map = Keymap::default();
        for (key, action, file) in [
            ("left", "nav.back", "diff.file.previous"),
            ("right", "nav.forward", "diff.file.next"),
        ] {
            let key_combo = chord(true, true, false, key).unwrap();
            assert_eq!(map.action(&key_combo), Some(action));
            assert_eq!(map.action(&chord(false, true, true, key).unwrap()), Some(file));
            assert!(chord(false, true, false, key).is_none());
            assert!(chord(true, true, true, key).is_none());
            assert!(map.assign(action, "", false));
            assert!(map.action(&key_combo).is_none());
        }
    }

    #[test]
    fn m0_diff_and_merge_use_the_active_keymap() {
        let mut map = Keymap::default();
        for (control, alt, shift, key, action) in [
            (true, false, false, "f", "diff.find"),
            (true, false, false, "g", "nav.goto"),
            (false, false, false, "f3", "diff.find.next"),
            (false, false, true, "f3", "diff.find.previous"),
            (false, false, false, "f7", "diff.next"),
            (false, false, true, "f7", "diff.previous"),
            (false, true, true, "left", "diff.file.previous"),
            (false, true, true, "right", "diff.file.next"),
            (true, false, true, "d", "diff.settings"),
            (false, false, false, "f4", "diff.edit"),
            (true, true, false, "r", "merge.left"),
            (true, true, false, "a", "merge.right"),
            (true, false, true, "tab", "merge.focus"),
        ] {
            let shortcut = chord(control, alt, shift, key).unwrap();
            assert_eq!(map.action(&shortcut), Some(action));
            assert!(map.assign(action, "", false));
            assert_eq!(map.action(&shortcut), None);
        }
        assert_eq!(chord(false, false, false, "tab"), None);
        assert_eq!(chord(true, false, false, "tab"), None);
        assert!(map.assign("diff.previous", "F7", false));
        assert_eq!(map.action("F7"), Some("diff.previous"));
    }

    #[test]
    fn m0_find_respects_existing_diff_shortcuts_and_reserved_text_input() {
        let mut map = Keymap::default();
        assert!(map.assign("diff.toggle", "F3", true));
        assert_eq!(map.action("F3"), Some("diff.toggle"));
        assert_eq!(map.shortcut("diff.find.next"), Some(""));
        assert!(map.assign("diff.find", "F10", false));
        assert!(!map.assign("settings", "Ctrl+F", true));
        assert!(map.assign("diff.find", "Ctrl+F", false));
        assert_eq!(map.action("Ctrl+F"), Some("diff.find"));
    }

    #[test]
    fn m5_keymap_conflict_only_moves_after_explicit_confirmation() {
        let mut map = Keymap::default();
        assert_eq!(map.conflict("project", "Alt+9"), Some("log"));
        assert!(!map.assign("project", "Alt+9", false));
        assert!(!map.modified());
        assert!(map.assign("project", "Alt+9", true));
        assert_eq!(map.shortcut("log"), Some(""));
        assert_eq!(map.action("Alt+1"), None);
        assert_eq!(map.action("Alt+9"), Some("project"));
        assert_eq!(map.action(""), None);
        assert!(map.assign("project", "Alt+1", false));
        assert!(map.assign("log", "Alt+9", false));
        assert_eq!(map, Keymap::default());
    }
}
