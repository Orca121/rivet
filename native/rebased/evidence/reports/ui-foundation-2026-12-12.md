# UI foundation, 2026-12-12

The first parity slice replaces text glyphs with the original assets and adds
reusable GPUI primitives. It does not make the pages visually complete.

## Fonts

The app embeds the faces that the original runtime ships in
`jbr/lib/fonts`.

| Role | Family | Source |
|---|---|---|
| UI | Inter | `Inter-Regular.otf`, `Inter-SemiBold.otf`, SIL Open Font License 1.1 |
| Code and diffs | JetBrains Mono | `JetBrainsMono-Regular.ttf`, `JetBrainsMono-Medium.ttf`, SIL Open Font License 1.1 |

`ui::load_fonts` registers them with `TextSystem::add_fonts` before the first
window. The host does not need the fonts installed. The root view uses Inter;
the diff, merge and console surfaces use JetBrains Mono.

## Icons

The app embeds seven 16 px SVG files from the IntelliJ Community New UI set.
The files keep their Apache-2.0 header.

| Asset | Original path |
|---|---|
| `icons/vcs.svg` | `platform/icons/src/expui/toolwindows/vcs_dark.svg` |
| `icons/project.svg` | `platform/icons/src/expui/toolwindows/project_dark.svg` |
| `icons/branch.svg` | `platform/icons/src/vcs/branch_dark.svg` |
| `icons/commit.svg` | `platform/icons/src/expui/toolwindows/commit_dark.svg` |
| `icons/search.svg` | `platform/icons/src/expui/general/search_dark.svg` |
| `icons/bookmarks.svg` | `platform/icons/src/expui/bookmarks/bookmarksList_dark.svg` |
| `icons/settings.svg` | `platform/icons/src/expui/general/settings_dark.svg` |

`ui::Assets` serves the files to `gpui::svg`. The shell stripe, the top bar and
the status bar use them. A `gpui::svg` element paints only when it has a text
colour, so `ui::icon` sets one.

## Primitives

`app/src/ui.rs` now holds the shared tokens and these primitives:

- `icon_button`: 32 px tool-window button with an embedded icon and active state.
- `button`: compact primary or secondary push button.
- `checkbox`: 14 px check box with the accent fill.
- `separator`: horizontal or vertical one pixel line.

The commit actions, the merge conflict actions, the shell icons, the change
check boxes and the chrome separators use these primitives.

## Remaining gaps

The table, tree, tool-window header and tabs, splitter, popup menu and the
scrollbar are still local implementations. They are the next layer of the
component kit. The window is also 80 percent of the display, so the interface
scale is larger than the original 1440x900 capture.

Screenshot: `evidence/screenshots/rust-ui-foundation-2026-12-12.png`.
