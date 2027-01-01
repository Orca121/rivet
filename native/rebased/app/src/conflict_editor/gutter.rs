//! Mark edits to the result in the center pane.
use super::*;
use colors::LineColors;
use gpui::component::input::{GutterDecoration, GutterDecorationCollection};
use rebased_core::line_changes::line_changes;

#[derive(Default)]
pub(super) struct Gutter {
    strip: Option<(LineColors, GutterDecorationCollection)>,
    dirty: bool,
}

impl Gutter {
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
    }

    pub(super) fn sync(&mut self, initial: &str, result: &Entity<EditorState>, enabled: bool, cx: &mut App) {
        if !enabled {
            if let Some((_, marks)) = self.strip.take() {
                marks.dispose(cx);
            }
            return;
        }
        let colors = ui::diff().lines;
        if !self.dirty && self.strip.as_ref().is_some_and(|(style, _)| *style == colors) {
            return;
        }
        self.dirty = false;
        let value = result.read(cx).value();
        let items = decorations(initial, &value, colors);
        if let Some((style, marks)) = &mut self.strip {
            *style = colors;
            marks.set(items, cx);
        } else {
            let marks = result.update(cx, |field, cx| field.create_gutter_decorations_collection(items, cx));
            self.strip = Some((colors, marks));
        }
    }
}

fn decorations(initial: &str, value: &str, colors: LineColors) -> Vec<GutterDecoration> {
    line_changes(initial, value)
        .into_iter()
        .map(|change| {
            let before = &initial[change.before];
            let after = &value[change.after.clone()];
            let color = if before.is_empty() {
                colors.added
            } else if after.is_empty() {
                colors.deleted
            } else if before.lines().map(str::trim).eq(after.lines().map(str::trim)) {
                colors.whitespace
            } else {
                colors.modified
            };
            GutterDecoration::new(change.after).with_color(rgb(color).into())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m0_result_markers_distinguish_insertions_deletions_whitespace_and_replacements() {
        let initial = "one\nremove\ntwo\nname\nthree\nold\n";
        let value = "猫\none\ntwo\n  name\nthree\nnew\n";
        for name in ["Light", "Dark", "High contrast"] {
            let colors = colors::Editor::from_name(name).lines;
            let items = decorations(initial, value, colors);
            assert_eq!(items.len(), 4);
            for (item, (text, color)) in items.iter().zip([
                ("猫\n", colors.added),
                ("", colors.deleted),
                ("  name\n", colors.whitespace),
                ("new\n", colors.modified),
            ]) {
                assert_eq!(&value[item.range().clone()], text);
                assert_eq!(item.color(), Some(rgb(color).into()));
            }
            assert_eq!(items[1].range().start, value.find("two").unwrap());
        }
    }

    #[test]
    fn m0_resolving_one_conflict_marks_only_that_block_and_restore_erases_the_mark() {
        let block = "<<<<<<< ours\nlocal\n=======\nincoming\n>>>>>>> topic\n";
        let start = format!("head\n{block}mid\n{block}end\n");
        let resolved = ConflictFile::choose(&start, 1, true).unwrap();
        let colors = colors::Editor::from_name("Dark").lines;
        let items = decorations(&start, &resolved, colors);
        assert!(!items.is_empty());
        assert!(items.iter().all(|mark| mark.range().start > resolved.find("mid").unwrap()));
        assert!(decorations(&start, &start, colors).is_empty());
    }
}
