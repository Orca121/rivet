# Rebased native UI reconstruction

Decision recorded on 13 December 2026. This plan orders UI work under the [rewrite guide](../../rewrite-guide.md).
The guide on master defines milestone gates. Keep the [M0 record](M0.md) and subsequent evidence separate.

## Direction

Implement missing features first. Preserve JetBrains visual and interaction conventions across the workspace and Git Log.
Keep the Rust core, indexes, terminal, history adapters and existing tests.
Continue with GPUI 0.3 through the pinned gpui-kit 0.13.0 facade.
Use original Rebased as the reference for defaults, appearance and behavior.
Consult OpenIdea for workspace patterns and gpui-kit for reusable controls, event handling, docking and virtualization.
Use rust-anything where differential tests can verify a port.

Separate shared UI controls, workspace state and feature views as each surface moves out of main.rs.
Keep the native Git CLI for Git operations. Use gitoxide for reference only. Keep Git parsing in core. Keep UI colors, typography, dimensions and interaction states in shared theme definitions.
Review asset licenses before inclusion.

## Work order

| Stage | Deliverable | Acceptance focus |
|---|---|---|
| UI-0 | Theme tokens, fonts, DPI, icons, buttons, checkboxes, inputs, menus, tooltips and a component preview | Measure the original in both themes. Compare normal, hover, pressed, selected, inactive, disabled and focused states. |
| UI-1 | Window controls, main menu, project and branch selectors, side stripes, tool windows, editor tabs, actions, keymap and status bar | Verify focus, drag, resize, hide, maximize, reopen and restart. |
| UI-2 | Dedicated Git Log, graph, branch tree, filters, references, file tree and split commit details | Verify both Log placements, selection, right-click, scrolling, refresh, Diff and return. |
| UI-3 | Changes, changelists, commit message, amendment, line staging, side-by-side and unified diff, three-way merge | Compare edits, keyboard behavior, conflicts and Git results on disposable repositories. |
| UI-4 | Welcome, settings, project, terminal, search, hosting, history and remaining inventory | Reuse verified controls. Close each outstanding feature with evidence under M4 and M5. |

## Initial calibration

Treat these as hypotheses in logical pixels. Replace them with measured values for each supported scale.

| Element | Initial value |
|---|---|
| Toolbar and tool window stripe | 40 |
| Tool window button and standard icon | 32 and 16 |
| Log and tree row heights | 24–26 and 24 |
| UI and editor text | 13 and 13–14 |
| Workspace and control radii | 10 and 4–6 |
| Separator | 1 |

## Implementation and final M5 review

Record Rivet functional checks during implementation. A Rivet-only result cannot establish parity.
Reserve paired desktop runs for the final M5 review. Keep the original and Rust applications on isolated profiles.
Use identical fixture contents and initial settings. Record any prerequisite where the defaults differ.

1. Run the installed Rebased and the tested Rivet build. Apply the same numbered steps to both applications.
2. Record the build, repository manifest, HEAD, Git version, screen, window dimensions, DPI, theme and selected item.
3. Reproduce the same state in Rust. Compare alignment, spacing, colors, graph continuity, text clipping and icons.
4. Repeat mouse and keyboard actions. Check focus, context menus, scrolling, active tab and restored layout.
5. For each step, check font family and size, text alignment, layout, focus, shortcuts, drag, scrolling, and settings after restart.
6. Compare Git CLI results, HEAD, index, working files and refs. Record the expected mutations for write operations.
7. Save paired screenshots, observed differences, commands and test results in native/rebased/evidence.
8. Fix discrepancies and repeat. Keep unmatched, skipped or untested cases open.

Start with [editor Log](../../native/rebased/evidence/screenshots/original-ui/03-log-editor.png),
[tool window Log](../../native/rebased/evidence/screenshots/original-ui/04-log-toolwindow.png)
and [commit detail](../../native/rebased/evidence/screenshots/original-ui/05-commit-detail.png).
The [Windows review](../../native/rebased/evidence/reports/native-review-2026-12-13.md) lists current evidence limits.
Retain the original JVM product as the default until the release gates pass.
