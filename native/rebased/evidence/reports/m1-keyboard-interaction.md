# M1 keyboard interaction for the read-only surfaces

Date: 2026-12-07 (Asia/Shanghai).

Host: Linux engineering box, `DISPLAY=:6` (Xvfb 1920×1200), Mesa lavapipe.
The app binary is
`native/rebased/target/release/rebased-app`, SHA-256
`0a2d7b6fc516841fb68b2fcec24f744ed5c0b5522847b64adf64b6d0b9dec908`.
The repository is `/tmp/rivet-m1-s1` with 1000 commits.

## Focus

`RootView` implements `Focusable`. The window build callback calls
`window.focus(&view.read(cx).focus_handle)` before the first frame. The root
element calls `track_focus` and `on_key_down`. The toolbar buttons do not take
focus, so focus cannot stick on a button.

## Bindings

| Key | Surface | Action |
|---|---|---|
| `1` | any | Show Status |
| `2` | any | Show Commit log |
| `3` | any | Show Commit diff |
| Tab | any | Cycle Status → Commit log → Commit diff → Status |
| Up / `k` | Status | Move the status selection up |
| Down / `j` | Status | Move the status selection down |
| Up / `k` | Commit log | Move the commit selection up and load its detail |
| Down / `j` | Commit log | Move the commit selection down and load its detail |
| Home / End | Commit log | Select the first or last loaded commit |
| PageUp / PageDown | Commit log | Move the selection by 20 rows |
| Enter | Commit log | Load the selected commit and switch to Commit diff |
| Up / Down | Commit diff | Scroll the diff by one row |
| PageUp / PageDown | Commit diff | Scroll the diff by 40 rows |
| Escape | Commit diff | Return to Commit log |

The chrome bar and each read surface show a short key hint.

## Exact `xdotool` sequence

```
DISPLAY=:6 xdotool windowfocus 0x400001
DISPLAY=:6 xdotool key --window 0x400001 2
DISPLAY=:6 xdotool key --window 0x400001 End
DISPLAY=:6 xdotool key --window 0x400001 Home
DISPLAY=:6 xdotool key --window 0x400001 Down
DISPLAY=:6 xdotool key --window 0x400001 Down
DISPLAY=:6 xdotool key --window 0x400001 Down
DISPLAY=:6 xdotool key --window 0x400001 Return
DISPLAY=:6 xdotool key --window 0x400001 Next
DISPLAY=:6 xdotool key --window 0x400001 Escape
DISPLAY=:6 xdotool key --window 0x400001 1
DISPLAY=:6 xdotool key --window 0x400001 Down
```

## Screenshots

| File | State |
|---|---|
| `evidence/screenshots/m1s4-status-keyboard.png` | Key `1`, then Down: the second status row is selected |
| `evidence/screenshots/m1s4-commit-log-keyboard.png` | Key `2`: Commit log shows `1000 commits`, first row selected |
| `evidence/screenshots/m1s4-commit-log-end.png` | Key `End`: the oldest commit (1) is selected and the list is at the end |
| `evidence/screenshots/m1s4-commit-diff-enter.png` | Home, Down ×3, Enter: Commit diff shows commit 997 |
| `evidence/screenshots/m1s4-commit-diff-top.png` | Commit diff of commit 1000 at the first line |
| `evidence/screenshots/m1s4-commit-diff-pagedown.png` | PageDown: the diff starts at `medium line 131` |
| `evidence/screenshots/m1s4-escape-back.png` | Escape returned from Commit diff to Commit log |

All screenshots come from the same final binary. Lavapipe is a software
renderer. These images show function, not GPU performance.
