# M3 line/hunk stage UI screenshots

Date: 2026-12-08 (Asia/Shanghai). Linux only. Software Vulkan (Mesa lavapipe).

## Setup

- Host: Linux box. `DISPLAY=:6` (Xvfb 1920×1200). No `/dev/dri`.
- `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`.
- Binary: `native/rebased/target/release/rebased-app`, SHA-256
  `a8c3ae117bc19c569702312d8cde29a4e358ed9e530e949a9a4d018150b943d4`.
- Repository: `REBASED_REPO=/tmp/rivet-m3-hunk-ui` with `story.txt` changed in
  two distant hunks (lines 3–4 and line 15). No network remotes.

## Capture

Opened Diff (write) with key `4`, moved onto the first change, pressed
`Space` then `h` to select the first hunk's changed lines, then `s` to
`stage_patch`. Status afterwards showed `MM story.txt` with note
`staged 1 hunk group(s) of story.txt`. `git diff --cached` held only the
first hunk; the work tree still held the second hunk.

## Files

| File | Surface |
|---|---|
| `m3-hunk-diff.png` | Diff (write) before selection |
| `m3-hunk-line-selected.png` | One changed line selected with Space |
| `m3-hunk-selected.png` | First hunk selected (`4 selected`) |
| `m3-hunk-staged.png` | After `s` staged the selection |
| `m3-hunk-status-after.png` | Status `MM story.txt` after partial hunk stage |

## Limits

- Lavapipe only. Not a GPU performance result.
- Unstage of selected staged lines is not shown in this set.
- P7 / P8 stay `blocked_original_baseline`.
- No formal M3 exit is claimed.
