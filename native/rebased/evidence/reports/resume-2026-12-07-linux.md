# Resume note — 2026-12-07 late evening

Branch `m0` under the new engineering-host M0 gates (guide synced at `5b5773f54`).

## Done
- `git-cli` detection/write scaffolding expanded (15 `git_compat` tests).
- Settings/asset/local-history reviews advanced; SM-014/AS-007 are source gaps.
- Items 10/11 marked complete for host release build + lavapipe functional slice.
- Item 7 blocked (no original IDE runtime). Item 12 deferred_m6.
- Item 8/15 already complete. M0 overall still PARTIAL (matrices/inventory not fully closed; no real-GPU S0/P0).

## Still open for M0 host gates
- Remaining GC rows without adapters/source.
- SM-014 / AS-007 gaps; uncleared AS-003c/AS-005.
- Static inventory not a runtime export (`coverage.complete=false`).
- Item 14 real-GPU metrics wait for M6; lavapipe is functional evidence only.

## Do not
- Start M1.
- Invent original P0/P4 or real-GPU frame times.
- Blanket `cargo update` or bump `gpui`.
