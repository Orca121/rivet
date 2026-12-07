# M3 staged-line/hunk unstage screenshots

Date: 2026-12-08 (Asia/Shanghai). Linux only. Software Vulkan (Mesa lavapipe).

## Setup

- Host: Linux box. `DISPLAY=:6` (Xvfb 1920×1200). No `/dev/dri`.
- `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`.
- Binary: `native/rebased/target/release/rebased-app`, SHA-256
  `3bc7a931c559944c2deeaa97efaa788076d27d2e08a24c2d571e634d0d76c599`.
- Repository: `REBASED_REPO=/tmp/rivet-m3-unstage-ui` with `story.txt` fully
  staged (two distant hunks). No network remotes.

## Capture

Opened Diff (write), switched to the staged view, selected the first hunk
with `h`, then pressed `u` to reverse-apply that hunk from the index. Status
afterwards showed `MM story.txt` and note `unstaged 1 hunk group(s)`.
`git diff --cached` kept only the second hunk; `git diff` showed the first.

## Files

| File | Surface |
|---|---|
| `m3-unstage-staged-view.png` | Diff (write) staged mode with both hunks |
| `m3-unstage-hunk-selected.png` | First hunk selected (`4 selected`) |
| `m3-unstage-after.png` | After `u` unstaged the selection |
| `m3-unstage-status-after.png` | Status `MM story.txt` after partial unstage |
| `m3-unstage-remaining-staged.png` | Staged view retaining the second hunk |

## Limits

- Lavapipe only. Not a GPU performance result.
- P7 / P8 stay `blocked_original_baseline`.
- No formal M3 exit is claimed.
