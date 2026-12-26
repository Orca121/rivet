# Editor settings on Windows

General, Code Editing and Code Style now have separate pages and search terms.
The smart key settings default to the existing GPUI behavior.
Restoring the default font preserves the tab width and indentation type.

## Window checks

The [probe](../tools/probe_settings.py) used the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and a private configuration.
It added two untracked files. Each initially contained a single line feed.
The [record](../samples/settings-smart-keys.json) includes the saved text, fixture commit and window dimensions.

| Page | Observed result |
| --- | --- |
| [General](../screenshots/settings-smart-keys/general-checked.png) | Soft wrap was on and indent guides were off. |
| [Code Style](../screenshots/settings-smart-keys/style-tabs.png) | The arrow keys and Enter selected a tab width of two. The preview showed tab markers. |
| [Font after restart](../screenshots/settings-smart-keys/font-restart.png) | The tab width changed from four to two. |
| [Code Editing](../screenshots/settings-smart-keys/editing.png) | Apply saved the draft. Cancel discarded a later change to bracket pairing. |
| [Code Editing after restart](../screenshots/settings-smart-keys/editing-off.png) | Both smart keys were disabled before the second edit. |

The probe typed an opening brace, Enter, a double quote and the letter v. It saved each file and compared the bytes.
With [both settings enabled](../screenshots/settings-smart-keys/saved-0.png), the editor inserted a tab, a closing quote and a closing brace.
With [both settings disabled](../screenshots/settings-smart-keys/saved-1.png), it inserted none of these.
Only the contents of the two untracked samples changed. HEAD, index entries, Git status and the tracked diff stayed unchanged.

The native window test used the dark theme at 192 DPI. Separate mixed toggle states have settings tests only.
The paired Rebased review remains open.

## Reproduction

Run from `native/rebased` with a new capture directory.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib settings::tests:: -j 2
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/smart-keys --editor
```

Formatting and the release build passed. The settings suite passed 27 tests. The application suite passed 130 tests and ignored four.
The test build emitted a linker warning about a corrupt .drectve at the end of a definition file.
