# Workspace and Git Log comparison on Windows

13 December 2026, m1. The reference is [the original Log](../screenshots/original-ui/03-log-editor.png).
The native application uses the pinned GPUI Kit facade and the existing Git CLI adapter.
This report covers the native UI. It does not close a milestone.

## Setup

Use `D:/m0-baseline/fixtures/p4-repo.manifest.json` with the 2,000 commit fixture.
The test HEAD was `0266c6362185c4194418884c9a9361a82fccf2ab`.
Git was 2.56.1.windows.1. The maximized client measured 2880 × 1704 at 192 DPI.
The original and native captures use the same dark theme and client dimensions.
Each native run uses a separate configuration with indexing off.
The test executable had a local output name override to `rivet.exe`. Use the executable from your build.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo build --release --locked --offline -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path 'target/frame/debug/rebased-frame.exe').Path
$client='target/release/rebased-app.exe'
$repo='D:/m0-baseline/fixtures/p4-repo'
python -B evidence/tools/probe_ui.py --exe $client --repo $repo --out target/check-layout --maximize --scenarios log status tool
python -B evidence/tools/probe_ui.py --exe $client --repo $repo --out target/check-dock --maximize --scenarios log --dock-actions
python -B evidence/tools/probe_ui.py --exe $client --repo $repo --out target/check-log --maximize --scenarios log --log-actions
```

## Workspace and interaction checks

The [dock report](../screenshots/native-ui/workspace/capture.json) records the executable hash and the changed pixels.
The [event samples](../screenshots/native-ui/workspace/events.json) record the layout after each step.
The helper sends mouse and keyboard messages to the test HWND. It captures that window through Windows Graphics Capture.
The input path does not measure physical keyboard, IME or accessibility behavior.

- The Commit button opened the left dock. A horizontal drag changed its size from 365 to 427 logical pixels.
- Double-clicking the tab maximized the pane. A second double-click restored it. The persisted width stayed at 427.
- Clicking the Commit and Git buttons hid each tool window. The stored open flags changed as expected.
- The Diff shortcut opened the editor. Escape returned to the Log.
- The main, project and branch menus opened. Escape dismissed each popup.
- The last dock run exited in 0.099 seconds. An earlier run exceeded six seconds during concurrent builds.
  The probe now records exit time and waits up to 15 seconds. These samples do not establish a latency budget.

## Editor Log workflow

The [Log run](../screenshots/native-ui/log/capture.json) used the same fixture.
The [initial editor](../screenshots/native-ui/log/log-dark.png) opens with a single Log tab.
The left rail opens the [branch list](../screenshots/native-ui/log/tree.png).
The [row menu](../screenshots/native-ui/log/context.png) offers Diff, copying and parent or child navigation.
Double-click opened Diff. Escape [returned to row five](../screenshots/native-ui/log/back.png).
The row color at x 355 was `#2A4371` before and after Diff.
Typing the first eight characters of HEAD and pressing Enter produced [one matching row](../screenshots/native-ui/log/hash.png).
The containing-branch lookup runs after the selection changes. Its result was still pending in the filter capture.
The prior layout build also displayed the [bottom Log](../screenshots/native-ui/workspace/tool-dark.png).
The layout metadata records a different executable hash from the final Log workflow.

## Differences and limits

The editor uses continuous lanes with a circular HEAD marker and 26 pixel rows.
Git provides both ISO timestamps and host-local display times. The fixture tip now displays 2023/11/16 15:32.
The log supports branch, author, date and path menus, text and hash filtering, and a separate details split.
The reference has more toolbar commands and a different window mark.
The default Commit layout and the Diff editor still need work.
A pixel change alone cannot establish correct behavior. Check selections and Git results with the matching workflow.
Manual cross-page selection, additional display scales, other operating systems and formal M1 acceptance remain open.

## Log navigation recheck

Used the P4 fixture and configuration above. Run the log workflow twice with separate output folders and `--themes dark` or `--themes light`.
The [dark result](../screenshots/native-ui/log/navigation-dark.json) and [light result](../screenshots/native-ui/log/navigation-light.json) passed.
See the [dark popup](../screenshots/native-ui/log/jump-dark.png) and [light popup](../screenshots/native-ui/log/jump-light.png).
Right moved from row five to its parent. Left selected the child again.
The toolbar jump selected the first row and retained history. Filtering the same hash left only the tip.
The probes used the toolbar. Ctrl+F, Alt+F3, Ctrl+L and Ctrl+F5 still need direct keyboard verification.
The [runtime registry](runtime-inventory.md) supplied the original Windows bindings.

The first jump stalled on Windows. Closing the output reader before waiting for Git fixed the blocked pipe.
The corrected release passed both window runs. The S2 command in the [audit](native-review-2026-12-13.md) passed in 48.96 seconds.
The test verified global row 2002 and child row 2001. This duration includes the other S2 checks.
`cargo test --locked --offline -p rebased-core --lib m2_jump` passed the filtered, ambiguous and qualified reference cases.
The full workspace ran before the pipe correction. It passed 261 tests with six ignored.

## Commit message editor

The dock now uses the GPUI Kit multiline field. Shortcut 6 opens the same dock as Ctrl+K.
The keymap assigns Alt+0 to Commit and Alt+M to Amend. Plain Enter inserts a newline.
The editor submits through the secondary Enter event. The probe never requests a commit.

Run the same P4 workflow with `--commit-actions` in place of `--log-actions`. Use separate dark and light output directories.
The [dark](../screenshots/native-ui/commit/dark.json) and [light](../screenshots/native-ui/commit/light.json) probes passed.
Each probe opened Commit with 6, typed a title, pressed Enter, entered a body and toggled Amend twice.
Both drafts returned within 112 changed pixels in the sampled area. The caret can blink.
HEAD, index entries and porcelain status matched before and after.
See the [dark draft](../screenshots/native-ui/commit/draft-dark.png) and [light draft](../screenshots/native-ui/commit/draft-light.png).
These checks exclude exact text comparison, IME, modifier shortcuts and real submission through the field.
The subsequent Windows `cargo test --workspace --offline --locked` run passed 261 tests with six ignored.
The Windows GNU linker still warned about a corrupt .drectve section.

## Commit Diff

The P4 log workflow opened the fifth row. Git showed a replacement of line 1955 by line 1995 in file-35.txt.
The [dark](../screenshots/native-ui/diff/capture-dark.json) and [light](../screenshots/native-ui/diff/capture-light.json) runs passed at 192 DPI.
The probe compared both change colors in [split](../screenshots/native-ui/diff/split-dark.png) and [unified](../screenshots/native-ui/diff/unified-dark.png) views.
It returned to split mode and pressed Escape. The original selection and parent and child navigation passed.
The probe now waits for selection paint. Returning to Log explicitly restores keyboard focus.

`cargo test --workspace --offline --locked` passed 264 tests with six ignored before the final Escape focus change.
A separate fixture added a one-line file and a 4,500-line file. Page two of the selected file began at source line 2,000.
The third page had 501 rows. Moving back kept the selected path.
The parser retains one page of display rows. Git output still occupies memory during parsing.
Changes that cross a page boundary can appear as separate removal and addition blocks.
