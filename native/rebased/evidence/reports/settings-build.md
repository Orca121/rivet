# Build Tools and project refresh

The reference controls are in ExternalSystemGroupConfigurable.kt. AutoImportProjectTrackerSettings defaults to external changes.
Rivet saves the mode per project, including the radio selection while automatic sync is off.
Sync refreshes the Project tree, the Git status and an enabled search index.
A later Git refresh takes priority over a background read. Editor drafts stay open.

Run `python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/build-check --build` on Windows.
Use a new output folder. Set REBASED_FRAME to the capture executable.
[Results and fixture](../samples/build-windows.json) include the executable hash.
[Captures](../screenshots/native-ui/build-tools/) use 192 DPI.

The probe adds unrelated files, changes Cargo.toml externally and saves it from the editor.
It compares the tree region before and after each change.
The external mode ignored editor saves. The all-changes mode refreshed the tree after a save.
An untracked entry gained the Git color. A restart preserved the disabled mode and its selection.
A manual sync worked with automatic sync off. The tracked files, index and HEAD stayed unchanged.

The Windows workspace suite passed 348 tests and skipped six.
Run `cargo test --locked --offline --workspace`. The application test binary had debug information stripped.
The UI test disabled indexing. It did not time the scanner or benchmark search.

The background scan checks modification times and lengths of 23 root file names every two seconds.
Writes with the same length and timestamp may need a manual sync.
The scanner ignores directories and links. It does not import an external build model or execute scripts.
Nested builds, macOS and Linux remain unverified.
