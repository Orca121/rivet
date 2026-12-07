# Static inventory note

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

This is a **static/seed** update, **not** a runtime export of actions/pages from a live original IDE.

## Host limitation

The sparse Linux engineering checkout cannot build or run the original Rebased/IntelliJ application. Therefore:

- No live action/group/page export (work items 2/4 runtime portion).
- No original UI baseline screenshots from the Swing app (item 3).
- No original P0/P4 performance baselines (item 7) — marked `blocked`.

## Static work done

- Recounted/added plugin XML sources under `plugins/git4idea/**/resources` into `FEATURE_INVENTORY.json`.
- Matrices in `M0.md` filled from source for Git/settings/assets where paths were sparse-checked out.

`coverage.complete` remains false until a runtime export exists or is explicitly waived.
