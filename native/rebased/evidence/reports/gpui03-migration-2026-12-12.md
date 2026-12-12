# GPUI 0.3 migration, 2026-12-12

## Result

The native app now builds and runs on GPUI 0.3 through the GPUI Kit 0.13
facade.

| Item | Before | After |
|---|---|---|
| Crate | `gpui =0.2.2` | `gpui = gpui-kit =0.13.0` |
| Backend | GPUI platform in the main crate | GPUI 0.3 platform crates |
| Entry | `Application::new()` | `gpui::application()` |
| Window open | synchronous `WindowHandle` | `Task<Result<WindowHandle>>` |
| Kit | none | `component`, `assets`, `gpui-pre` |
| Vendor patch | `xattr 0.2.3` | removed; the patch is unused |

The migration changed ten API call sites:

- `Application::new` to `gpui::application`
- the window build closure became `move`
- `Window::focus` now takes `&mut App`
- `open_window` now returns a task; the app uses `detach_and_log_err`
- `on_window_closed` takes `(App, WindowId)`
- six `uniform_list::track_scroll` calls now pass `&handle`
- `gpui::init(cx)` initializes the Kit layers

## Verification

```text
cargo build -p rebased-app                         ok (11m cold, 2m warm)
cargo test -p rebased-app                          15 passed, 1 ignored
cargo deny check advisories                        ok
cargo deny check (bans, licenses, sources)         ok
```

The screenshot `gpui03-migration-2026-12-12.png` shows the existing Log
surface on GPUI 0.3 with the same fonts, icons, palette and layout.

## Branch state

- `m0` is the new GPUI 0.3 baseline at `9dae5d2714bc`.
- The previous milestone heads are tagged `legacy/m0` through `legacy/m5`.
- The abandoned GPUI 0.2 Log WIP is archived on `wip/gpui-0.2`.
- `m1` to `m5` still point at the old chain and must be rebuilt on this base.
- The M0 performance, memory and licence evidence is now invalid and must be
  re-recorded.

## Next

1. Rebuild `m1` on `m0` and migrate the read surfaces onto GPUI Kit behavior.
2. Replace the hand-written table with a GPUI Kit table or a thin IntelliJ
   skin over its state.
3. Replace the splitters/tabs with the GPUI Base dock renderer seam.
4. Add the IntelliJ theme mapping for GPUI Kit components.
5. Re-run M0/P0-P8 evidence and the licence report.
