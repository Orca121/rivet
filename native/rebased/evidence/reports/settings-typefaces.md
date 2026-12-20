# Editor and console fonts

Set REBASED_FRAME to the capture executable. Use a new output folder for each probe.
Run `python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/typefaces-check --typography`.
Run the same command with separate folders and --font-scroll, --editor and --workspace.
The [Windows results](../samples/typefaces-windows.json) include the fixture manifest and executable hash.
See the [screenshots](../screenshots/native-ui/typefaces/) at 192 DPI.

The editor uses the global font unless the scheme overrides it. The console inherits the selected editor font.
The terminal requires a fixed character width. A proportional font falls back to JetBrains Mono.
Turning off an override retains its values. Restore Defaults removes the override for the current target.

The Windows probe kept the global size at 13. It set the Islands Dark editor to 18 and its console to 15.
It measured keyword spacing of 29 logical pixels and terminal text spacing of about 24 pixels.
The probe used the Terminal tool button and repeated a local echo command.
It disabled and restored the console override after restart. The file content and Git state stayed unchanged.
The scroll probe moved the font preview in both axes. It kept the controls fixed and restored the original view.
The editor and workspace probes also passed. They cover wrapping, indentation, notifications and review filters.

Run `cargo test --offline --locked --workspace`. The full Windows run passed 370 tests and skipped six before the preview scroll change.
The final run added the `m5_` filter. It passed 97 tests and skipped one.
The application tests stripped debug information. The release build and window probes include the scroll change.
Input method geometry has a unit test. Physical input methods, other display scales, Linux and macOS remain untested.
