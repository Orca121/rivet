# Source editor viewport history on Windows

1 January 2027. A regression after adding Go to Line changed the scroll position when returning from a Diff.
F4 opened a source file with line 1 at the top. Forward moved line 9 to the top and kept the same caret.
The [history probe](../tools/probe_diff_history.py) detected 35,234 changed pixels in the source region on Light.

## Correction

Go to Line requests a centered caret. A history entry now stores both scroll offsets and the source position.
A matching live editor can regain focus without resetting its selection. Scrolling updates only the active history entry.
The [Go to Line probe](../tools/probe_diff_goto.py) includes a focused viewport run.

## Checks

```powershell
cargo fmt --check
cargo check --offline --locked --tests -p rebased-app -j 3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
$exe='target/verify/release/rivet.exe'
python -B evidence/tools/probe_diff_history.py $exe target/viewport-history light
python -B evidence/tools/probe_diff_goto.py $exe target/viewport-source dark --viewport
```

Format, check and release build passed. The application passed 207 tests and skipped four.
The test linker showed its existing `.drectve` warning.
Each probe ran against a disposable Git fixture at 192 DPI. HEAD, index and file contents stayed unchanged.

- [Light](../samples/m0-source-viewport-light.json) recorded 49 frames. Compare [F4](../screenshots/m0-source-viewport/light-source.png) and [Forward](../screenshots/m0-source-viewport/light-forward.png).
  The keyboard and mouse checks each found zero changed pixels in the source and status regions.
- [Dark](../samples/m0-source-viewport-dark.json) recorded 22 frames and checked six line and column values.
  Scroll from line 3201, then jump to line 4 and pan across a long line.
  [Back](../screenshots/m0-source-viewport/dark-restore-scroll.png) and [Forward](../screenshots/m0-source-viewport/dark-restore-pan.png) restored both viewports with zero changed pixels in the sampled regions.

Native 96 DPI, other platforms and paired M5 acceptance remain open.
