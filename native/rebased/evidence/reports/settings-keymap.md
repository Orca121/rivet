# Rivet Keymap on Windows

The native Keymap page edits one shortcut for each of 17 workspace actions.
Search matches action names, groups and current shortcuts. Use Enter or double-click to edit.
Delete clears the selected action. Reset restores one binding. Restore Defaults clears all overrides.
A conflicting key requires Reassign or Ctrl+Enter. Enter alone keeps the conflict prompt open.

## Checks

Use the fixture manifest at `../samples/project-tabs/project-sample.manifest.json`.
Set REBASED_FRAME to the Windows frame helper. Use a fresh output directory for each run.

```text
python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/keymap-check --keymap
python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/shortcuts-check --shortcuts
python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/menus-check --menus
```

- The native window rejected a bare letter and kept the conflict prompt open after Enter.
- Escape cancelled the conflict. Apply saved F7 for Settings and F8 for Project.
- Cancel discarded a later deletion. F8 toggled the Project dock. F7 opened Settings.
- A second process restored both bindings. Escape restored the full list after filtering for F8.
- Reassign moved F7 to Project and cleared Settings. Restore Defaults removed all overrides.
- Quick List editing, presentation timeout, menu placement, drag restrictions and resize checks passed.
- All three runs left the fixture Git state unchanged. See `../samples/keymap-windows.json` for the build and screen.
- `cargo fmt --check` and the locked offline release build passed.
- `cargo test --offline --locked --workspace m5_` passed 101 tests and skipped one. The test binary omitted debug symbols.

## Limits

These are Rivet-only checks. Original Rebased comparison remains open for the last M5 review.
The probe used the Reassign button. Ctrl+Enter, other operating systems and other keyboard layouts remain untested.
Multiple shortcuts per action, multi-stroke sequences and imported keymap profiles remain open.
