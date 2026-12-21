# Diff colors after a live theme change

The failure used Islands Light with the editor explicitly set to Darcula.
The previous Windows build kept the dark editor background, gutter and inserted lines in the light interface.
The [old capture](../screenshots/native-ui/diff-theme/regression.png) shows that configuration.

Rivet uses the editor colors in Diff when their background matches the interface brightness.
Otherwise it uses the interface theme's default scheme. Matching scheme overrides still apply.
The editor scheme, fonts and saved overrides remain intact.

## Reproduce

```powershell
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/integrations-drop/release/rivet.exe target/theme-final --diff-theme
```

Use the [Project fixture](../samples/project-tabs/project-sample.manifest.json) at 192 DPI.
The [Windows sample](../samples/diff-theme-windows.json) records the release and pixel counts.
The [captures](../screenshots/native-ui/diff-theme/) show both themes and the Git views.

- Start on Islands Dark with Darcula and open the local change in src/main.rs.
- Preview Islands Light and cancel. The dark colors return.
- Apply Islands Light with the same file open. Check split and unified views.
- Select the commit in Log. Inspect the preview, then open the separate Diff tab.
- Restart. The shell stays light and the saved editor selection remains Darcula.

The test checks source text, line numbers, inserted lines and the content background.
It compares HEAD, index, status and tracked changes before and after.
The Rust test covers all eight UI themes with all eight editor schemes, system appearance changes and custom colors.
These are native Rivet checks. They do not count as a paired comparison with Rebased.

## Opening a repository with the Log tab in the editor

Repeat the same probe with target/theme-lazy-start as the output directory.
The [follow-up sample](../samples/log-open-windows.json) contains counts from Git Trace2 events in each isolated application process.
The probe counts diff commands that name the fixture commit. The raw event files are removed with the temporary directory.

No commit diff ran before selection on the first launch or restart.
Clicking the first commit requested its diff. The window checks still cover split, unified, preview and standalone views.
The test measures requests only. It does not compare elapsed time with Rebased.

The [recovery probe](git-recovery.md) also ran on this build with output directory target/recovery-lazy-02.
The session and restart both used a responsive 2880 by 1704 client area at 192 DPI.
The capture helper retried three timeouts. Git results matched the reference run.
An earlier attempt did not reach the requested window state within the startup timeout.
Its cause remains unconfirmed.
