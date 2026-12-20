# Installed integrations and required plugins

Run `python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/integration-check --integrations` on Windows.
Use a new output folder. Set REBASED_FRAME to the capture executable.
[Results and fixture](../samples/integrations-windows.json) include the native executable hash.
[Captures](../screenshots/native-ui/integrations/) use 192 DPI.

The probe filters the list, clears the filter with Esc and toggles two integrations.
It adds a local requirement and reads two declarations from .idea/externalDependencies.xml.
It checks that the draft did not write settings before OK.
A second launch enables GitHub from Required Plugins, removes the local entry and restores Terminal through Plugins.
The tool stripe, saved switches, Git state and project XML are checked.

The Windows workspace suite passed 345 tests and skipped six. Run `cargo test --offline --locked --workspace`.
The test used three worker threads and stripped debug information for the application test binary.

The native list exposes built-in features. Git is permanent.
Project declarations are read when a project opens. Unknown IDs stay visible.
The native client cannot load JVM extensions or verify their version ranges.
This test does not cover a marketplace, network access, macOS or Linux.
