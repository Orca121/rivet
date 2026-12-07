# Log layout screenshots

Status: NOT CAPTURED on this machine. This machine uses a virtual display.

The app has two Log layouts. `app/src/main.rs` renders both:

- Editor area: the Log fills the main content area. Click "Log: editor area".
- Tool window: the Log sits in a docked bottom panel while the diff shows
  above. Click "Log: tool window".
- A separate OS window with `WindowKind::PopUp` shows the Log too. Click
  "Open Log OS tool window".

## Reproduce

1. Build and start the release app.
2. Set the display to 1920x1080 at 100%.
3. Capture the editor-area layout to
   `evidence/screenshots/log-editor-area.png`.
4. Capture the tool-window layout to
   `evidence/screenshots/log-tool-window.png`.
5. Repeat at 2560x1440 at 150% and 1920x1080 at 200%.

## Platforms

Windows: not captured. macOS and Linux: untested.
