# Template data languages

Run `python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/language-check --languages` in a new output directory.
Set REBASED_FRAME to the capture executable. The [Windows results](../samples/languages-windows.json) include the fixture and executable hash.
The [screenshots](../screenshots/native-ui/languages/) use 192 DPI.

The reference is TemplateDataLanguageConfigurable and its per-file mapping tree.
The native settings store path choices independently of project files.
A file can use an explicit language, the nearest parent rule, or an automatic choice based on its name.
A parent change asks whether to keep existing rules. Enter keeps them. Escape cancels the change.

The Windows probe assigned Rust to sample.txt and plain text to the project.
It kept the file rule, restarted, cancelled an override and reopened settings from the editor status bar.
It then replaced child rules and checked the existing editor.
Exact Islands Dark token colors covered 343 pixels before the change and zero after it.
The file bytes and Git state stayed unchanged.

Run `cargo test --offline --locked --workspace`. The Windows run passed 354 tests and skipped six.
The run stripped application test debug information.
Tests include quoted Git paths, deletions and partial diffs. The UI probe did not inspect diff colors.

These are line-based highlighters. They do not parse nested template languages or replace a language server.
This report does not verify .idea/templateLanguages.xml import, Linux or macOS.
