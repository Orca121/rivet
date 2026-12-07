# M1 Git surface screenshots

Date: 2026-12-07 (Asia/Shanghai). Linux only. Software Vulkan (Mesa lavapipe).

## Setup

- Host: Linux box. `DISPLAY=:6` (Xvfb 1920×1200) with Xfce and picom. No `/dev/dri`.
- `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`.
- Binary: `native/rebased/target/release/rebased-app`, SHA-256
  `cb991930b26e87b04e3b3a613ed6a5e469ead9bfdf70e6cac05abed25d542226`.
- Repository: temporary fixture from `GitPanel::load` at
  `/tmp/rebased-m1-fixture-250562-1796656460651852735`. The fixture has three
  commits and a dirty work tree. `REBASED_REPO` was not set.
- The app requests a `1920×1080` client window. X placed the client at
  `+10+58`. The client extends 10 px past the 1920 px screen edge, so
  `import -window` captured `1915×1080`. The missing 5 px are empty background.
  This is the actual geometry.

## Capture

```
DISPLAY=:6 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  ./target/release/rebased-app &
DISPLAY=:6 xdotool search --name rebased
DISPLAY=:6 import -window 0x400001 evidence/screenshots/m1-status.png
DISPLAY=:6 xdotool mousemove --window 0x400001 118 20 click 1
DISPLAY=:6 import -window 0x400001 evidence/screenshots/m1-commit-log.png
DISPLAY=:6 xdotool mousemove --window 0x400001 245 20 click 1
DISPLAY=:6 import -window 0x400001 evidence/screenshots/m1-commit-diff.png
```

`xdotool search --name rebased` returned no result, because the GPUI window has
no title. `xwininfo -root -tree` located the client window `0x400001`.

## Files

| File | Surface |
|---|---|
| `m1-status.png` | Status (git): two entries, ` M notes.txt` and `?? scratch.txt` |
| `m1-commit-log.png` | Commit log: three commits, first commit selected, body, parents, paths, patch preview |
| `m1-commit-diff.png` | Commit diff: second commit against its first parent, `+beta` |

## Limits

- Lavapipe is a software renderer. These shots are not a GPU performance result.
- Windows, macOS, input methods, accessibility, and 150/200 percent scaling are
  not captured. Do not infer them from this run.
- The `Open Log OS tool window` surface is unchanged from M0 and not captured
  in this run.
