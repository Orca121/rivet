# Windows Diff comparison options

31 December 2026. This report covers the native Windows viewer only. Keep matched acceptance with Rebased for the end of M5.

## Reference

[HighlightPolicy](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/base/HighlightPolicy.java) defines the five highlight choices.
[IgnorePolicy](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/base/IgnorePolicy.java) defines the whitespace rules.
[TextDiffSettingsHolder](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/base/TextDiffSettingsHolder.kt) keeps settings for each place and excludes disabled highlights from saved defaults.
[TwosideTextDiffProviderBase](../../../../platform/diff-impl/src/com/intellij/diff/tools/util/text/TwosideTextDiffProviderBase.java) controls fragment comparison and grouping.

## Reproduce

Use the [Windows capture helper](m0-merge-navigation.md). Start in `native/rebased` and select the local executable name.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib -j 3 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_comparison.py $exe target/comparison-dark dark
python -B evidence/tools/probe_diff_comparison.py $exe target/comparison-light light
python -B evidence/tools/probe_diff_workspace.py $exe target/comparison-workspace dark
```

The [test](../tools/probe_diff_comparison.py) starts each profile with a new repository. It waits for the toolbar and source text.
The [Dark](../samples/m0-diff-comparison-dark.json) and [Light](../samples/m0-diff-comparison-light.json) manifests record the fixture, binary, Git results and frame hashes.
Both checks used 2880 × 1704 client pixels at 192 DPI. Each profile captured 27 frames.

## Results

1. Open [Ignore Differences](../screenshots/m0-diff-comparison/dark-ignore-menu.png). The original seven changes include leading spaces, internal spaces and an inserted blank line.
2. Trim removed the leading and trailing whitespace highlights. Ignore whitespaces also removed the internal whitespace highlight.
3. [Ignore whitespaces and empty lines](../screenshots/m0-diff-comparison/light-empty_lines.png) left four visible changes and three ignored changes.
4. Open [Highlighting Differences](../screenshots/m0-diff-comparison/dark-highlight-menu.png). Change `visible` to `visibly`.
   Lines showed no inline highlight. Words highlighted 109 pixels. [Characters](../screenshots/m0-diff-comparison/dark-characters.png) highlighted 15 pixels.
5. [Split changes](../screenshots/m0-diff-comparison/dark-split.png) produced six navigation positions. Git retained seven groups for inclusion.
   F7 visited `column_17` and `column_18`. The mapped previous shortcut returned to `column_17`. The focused source pixels matched each original row.
6. Select and clear the whitespace group. Then select and clear the [mixed group](../screenshots/m0-diff-comparison/light-mixed-included.png).
   Each index version matched the expected bytes from `git show :display.ini`. The mixed group included its hidden trailing space.
7. Disable highlighting. F7 kept the viewport unchanged. Check Unified with highlighting off and on.
8. Set the history viewer to Trim and Lines. Close Rivet with worktree highlighting disabled.
   [Restart](../screenshots/m0-diff-comparison/light-restart.png) restored Characters and the whitespace choice. History settings stayed independent.

The test returned the index to its initial contents. HEAD, the other file, working files and the unstaged patch matched their initial state.
Formatting and the release build passed. The application suite passed 164 tests and skipped four. The core suite passed 292 tests and skipped two.

The dark workspace check also passed resizing, independent scrolling, folding, file changes and restart.

## Limits

The native viewer compares lines inside Git groups. It keeps the full source and the original Git group for inclusion.
Split changes separates replacement pairs and contiguous additions or removals. Word matching uses a bounded table and Unicode character boundaries.
Very long lines can use a single highlight. This check does not establish identical tokenization or grouping with the IntelliJ comparison engine.
The viewer omits language-specific formatting policies. Screen readers and other platforms remain untested.
