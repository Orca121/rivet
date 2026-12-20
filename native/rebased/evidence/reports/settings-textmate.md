# TextMate bundles in the Project editor

Set REBASED_FRAME to the capture executable. Use a new output directory.
Run `python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/textmate-check --textmate`.
The [Windows record](../samples/textmate-windows.json) includes the fixture manifest and executable hash.
See the [screenshots](../screenshots/native-ui/textmate/) at 192 DPI.

The probe rejected a relative path outside the bundle directory.
It added a local grammar, repeated the import, and disabled a built-in grammar.
Settings kept a single entry. The editor highlighted 1,067 matching pixels.
Tab expanded the snippet and placed the caret inside its parentheses.
A restart preserved the saved choices. Disabling the bundle cleared the highlights in the open editor.
Escape cancelled removal. Confirmation removed the registration and preserved all bundle files.
The test repository stayed unchanged.

Rivet includes original rules for Git, EditorConfig and Dockerfile files.
It accepts local TextMate property lists and JSON language data, including supported VS Code contributions.
Each bundle can read 64 files, up to 1 MiB each and 4 MiB in total.
Highlighting skips lines over 4 KiB. Extensions cannot run code through this importer.
Single-line matching omits unsupported Oniguruma syntax, nested multiline scopes, and backreferences.
The snippet expander does not implement linked tab stops. These tests cover Windows only.

Run `cargo test --locked --offline --workspace`. The Windows run passed 362 tests and skipped six.
It stripped debug information from application tests.
The manifest pins regex 1.13.2, already present in the lockfile, under MIT or Apache-2.0.
Run `cargo deny --locked --offline check --hide-inclusion-graph`.
Advisories, bans, licenses and sources passed. Existing duplicate dependency warnings remain.
