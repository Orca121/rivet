# Editable color schemes

Set REBASED_FRAME to the capture executable. Select a new output directory.
Run `python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/colors-check --colors`.
The [Windows results](../samples/colors-windows.json) include the fixture manifest and build hash.
See the [screenshots](../screenshots/native-ui/colors/) at 192 DPI.

Double-click a row or open the swatch. Enter accepts a valid six-digit hex value. Escape cancels the picker.
Use the hue strip and the saturation and brightness field to choose an RGB color.
The arrow keys, Home and End move through the attribute list. Delete removes the selected override.
Restore Defaults clears color overrides in the selected scheme. Other schemes retain their settings.
Apply writes the draft. Cancel discards changes since the last Apply.

The probe used Islands Dark. It dragged both color controls, rejected an invalid code and edited three attributes.
The keyword preview showed 416 exact color matches. The editor showed 329 after Apply.
The Project tree showed 388 matches for the unversioned file color.
The probe reached the last console color with the keyboard and checked the console background preview.
It restarted Rivet, removed one override, cancelled, then restored the scheme. No project file or Git state changed.
The appearance and template language probes also passed.

Run `cargo test --locked --offline --workspace`. Windows passed 367 tests and skipped six.
The run stripped debug information from application tests.
Tests include numeric color conversion, independent schemes, HTML and XML inheritance, diff rows and ANSI inverse display.
The window probe did not inspect every attribute, font, theme or review provider.
The native client does not yet have a debugger or a complete IDE image editor.
Search uses the match colors on the RegExp page. This test does not verify regex syntax highlighting.
Linux and macOS remain untested.
