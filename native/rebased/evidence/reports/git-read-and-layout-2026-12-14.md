# Git history and layout review

## References

Use Rebased as the reference for tab order, type, alignment, keyboard focus and drag direction.
OpenIDEA separates UI and secondary font sizes in `src/features/settings/appearanceRuntime.ts`.

GitComet revision [c46854ee](https://github.com/Auto-Explore/GitComet/tree/c46854ee2912de7c22da91310b907a5ad7c1d95c) uses gpui-ce and gix 0.91.
Its workspace declares AGPL-3.0-only. This review copies no source or assets.

- Inspect `crates/gitcomet-ui-gpui/src/view/panes/history/columns.rs` for scaled column bounds and scrollbar width.
  Check left and right text edges at narrow widths. Reserve space for the subject before optional metadata.
- Inspect `crates/gitcomet-git-gix/src/repo/log/walk.rs` for cursor reuse and cancellation between page requests.
  Test stale results after filter, repository or reference changes.
- Inspect `crates/gitcomet-git-gix/src/repo/status/worker_limit.rs` before increasing Windows status concurrency with LFS.

[gitoxide revision 8a1abeedb](https://github.com/GitoxideLabs/gitoxide/tree/8a1abeedb169f73540c0f97a36c049a1d95cfbd1) declares MIT OR Apache-2.0 for gix.
Compare `gix/src/revision/walk.rs` with the two skip paths in `core/src/repo.rs`.
Test a separate read probe before any dependency change. Keep core dependency-free.
Compare IDs, parents, order, dates and subjects with Git on merges, tied dates and shallow histories.
Keep the CLI for writes and unsupported reads. The measurements below do not use gix.

## Adjacent pages

Windows Git 2.56.1.windows.1, D:/m0-baseline/fixtures/s2.manifest.json, 1,000,000 commits.
Use the manifest HEAD 1e2186f69a67c80419ad5eabbe1959896693d7ed.
Run from the fixture with GIT_OPTIONAL_LOCKS=0.

~~~powershell
git log -z '--date=format-local:%Y/%m/%d %H:%M' '--format=%H%x00%h%x00%s%x00%an%x00%ae%x00%aI%x00%ad%x00%P' --no-show-signature --skip=$skip --max-count=$count $head
~~~

Python perf_counter measured one subprocess.check_output call per cell, from left to right.

| Skip | 128 rows | Next 128 rows | Combined 256 rows |
| --- | --- | --- | --- |
| 0 | 0.283 s | 0.226 s | 0.252 s |
| 900000 | 9.040 s | 8.878 s | 9.118 s |

Both concatenated pairs matched the combined output byte for byte (44,544 bytes).
Test bounded adjacent page reuse before replacing the adapter. These single observations establish no release gate.

## Divider checks

Use the frame helper from [the workspace report](ui-workspace-2026-12-13.md) and p4-repo.manifest.json.
HEAD was 0266c6362185c4194418884c9a9361a82fccf2ab. The client measured 2880 by 1704 at 192 DPI.

~~~powershell
python -B evidence/tools/probe_ui.py --exe target/verify/release/rivet.exe --repo D:/m0-baseline/fixtures/p4-repo --out target/pane-check --maximize --scenarios log --pane-actions --themes dark
~~~

Repeat with light and a separate output folder.
Both runs passed seven position checks for Log details, summary, untracked files and message height.
An earlier dark run missed the expected untracked divider. The cause remains unknown.
Branch width, smaller windows, other display scales and persistence of internal dividers remain unverified.
