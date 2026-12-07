# M3 Diff/Merge write UI screenshots

Date: 2026-12-08 (Asia/Shanghai). Linux only. Software Vulkan (Mesa lavapipe).

## Setup

- Host: Linux box. `DISPLAY=:6` (Xvfb 1920×1200). No `/dev/dri`.
- `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`.
- Binary: `native/rebased/target/release/rebased-app`, SHA-256
  `f1dc3bb21e091553d69b504a105633487b2403e591f99814b5c32cd31ae3275e`.
- Repository: `REBASED_REPO=/tmp/rivet-m3-write-ui` with local branches
  `main` and `feature`, a modified `notes.txt`, and untracked
  `scratch.txt`. No network remotes were contacted.

## Capture

```
REBASED_REPO=/tmp/rivet-m3-write-ui DISPLAY=:6 \
  VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  ./target/release/rebased-app &
DISPLAY=:6 xdotool windowactivate --sync <app-window>
DISPLAY=:6 xdotool key --window <app-window> 1
DISPLAY=:6 import -window <app-window> evidence/screenshots/m3-status-write.png
DISPLAY=:6 xdotool key --window <app-window> 4
DISPLAY=:6 import -window <app-window> evidence/screenshots/m3-diff-write.png
DISPLAY=:6 xdotool key --window <app-window> 5
DISPLAY=:6 import -window <app-window> evidence/screenshots/m3-merge-git.png
DISPLAY=:6 xdotool key --window <app-window> Return
DISPLAY=:6 import -window <app-window> evidence/screenshots/m3-merge-conflict.png
DISPLAY=:6 xdotool key --window <app-window> a
DISPLAY=:6 import -window <app-window> evidence/screenshots/m3-merge-aborted.png
```

The client window was `0x1600001` for this process. Geometry was `1915×1080`
as with earlier M1 captures.

## Files

| File | Surface |
|---|---|
| `m3-status-write.png` | Status (git): modified `notes.txt`, untracked `scratch.txt`, stage/unstage/commit hints |
| `m3-diff-write.png` | Diff (write): HEAD to work tree for `notes.txt`, two rows (`- notes`, `+ notes-changed`) |
| `m3-merge-git.png` | Merge (git): local branches listed before merge |
| `m3-merge-conflict.png` | Merge of `feature` reports `shared.txt` conflicted |
| `m3-merge-aborted.png` | Abort clears unmerged paths |

## Limits

- Lavapipe is a software renderer. These shots are not a GPU performance result.
- P7 / P8 vs original stay `blocked_original_baseline`.
- No formal M3 exit is claimed.
