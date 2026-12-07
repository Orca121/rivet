# Log layout screenshots

M1 Git surfaces: see `m1-screenshots.md`.

Status: CAPTURED on Linux with Mesa lavapipe (CPU Vulkan). Windows and macOS remain uncaptured. 150% and 200% scaling wait for M6.

The app has two Log layouts. `app/src/main.rs` renders both:

- Editor area: the Log fills the main content area. Click "Log: editor area".
- Tool window: the Log sits in a docked bottom panel while the diff shows
  above. Click "Log: tool window".
- A separate OS window with `WindowKind::PopUp` shows the Log too. Click
  "Open Log OS tool window". That separate window was not captured in this
  Linux run.

## Linux capture, 2026-12-07 Asia/Shanghai

- Machine: Linux box, `DISPLAY=:6`, XFCE, 1920×1200. No `/dev/dri`. GPUI
  needs Vulkan; Mesa `lavapipe` (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`)
  was installed so the release binary can create a GPU context.
- Binary: `native/rebased/target/release/rebased-app` (SHA-256
  `1b7a6134ba0fe87242407e618919526203c5b2b3c331d703525c87b151ed36e2`).
- Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.
- Window client size in the shots: 1180×760 (the app's centered bounds).

Files under `evidence/screenshots/`:

| File | Surface |
|---|---|
| `log-editor-area.png` | Log, editor-area layout, 1,000,000 virtual lines |
| `log-tool-window.png` | Log, docked tool-window layout with diff above |
| `editor-10mb.png` | 10 MB file editor (10,485,787 bytes, 143,773 lines) |
| `diff.png` | Plain text diff including a CJK line |
| `merge.png` | Three-way merge with one unresolved conflict |

Without lavapipe the process panics with `Unable to init GPU context /
NoSupportedDeviceFound`. That limitation is recorded; do not treat a
software-Vulkan session as a Windows IME or UIA pass.

## Reproduce

1. Install `mesa-vulkan-drivers` if `/dev/dri` is absent.
2. `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json cargo run --release -p rebased-app`
   from `native/rebased/`, or run the release binary the same way.
3. Capture the editor-area and tool-window layouts.
4. Capture Diff, Merge and the 10 MB editor.

## Platforms

Windows: not captured (release build blocked on `fxc.exe`). macOS: untested.
Linux: captured above with lavapipe.
