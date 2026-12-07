# M0 engineering-host gate review

Date: 2026-12-07 (Asia/Shanghai).
Branch: `m0`.
Reviewer track: John (engineering close-out).
Oracle for original sources: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

## Verdict

**M0 CLOSED on the engineering host** under the 2026-12-07 rewrite-guide change.

This is not a claim that Windows IME/UIA, real-GPU S0/P0, or macOS signing passed. Those wait for M6. Do not start M1 until Patrick accepts this close-out.

## Kill gates

| Gate | Evidence | Result |
|---|---|---|
| Release build on this host | `cargo build --release -p rebased-app` on Linux after `xattr` vendor patch; `build-status.md` | PASS |
| GPUI vertical slice at functional evidence level | Screenshots: `evidence/screenshots/log-editor-area.png`, `log-tool-window.png`, `editor-10mb.png`, `diff.png`, `merge.png`; host display 1920×1200, lavapipe; client window ~1180×760; `screenshots.md` | PASS (functional / software Vulkan) |
| Licence | `cargo deny check` pass after `serde_json` 1.0.157; `licence-scan.md`, `cargo-deny-linux.txt`; `gpui = "=0.2.2"` | PASS |
| Git subprocess stress conclusion | `git-subprocess-stress.md` (240 MB / 64 MB budget write-up) | PASS |
| Inventory + Git/settings/asset matrices in place; original P0/P4 if recordable | `FEATURE_INVENTORY.json` (static), Git/settings/asset sections in `M0.md`, local-history review | PASS for “in place” |
| Original P0/P4 baselines | Cannot run original IDE here | **Not recordable** — documented in `original-runtime-blocker.md`; does not fail the host gate |

## Explicitly out of M0

- Windows release / `fxc.exe`
- CJK / dead-key IME, UIA, keyboard-only (item 12 → `deferred_m6`)
- Real-GPU S0 memory and P0 frame times (item 14 functional-only)
- macOS signing (item 9 → `deferred_m6`)
- Original-vs-Rust Git behavioural differentials (M1+)
- Remaining GC rows labeled `matrix_present_open_m1/m3`
- Uncleared assets AS-003c / AS-005 (not embedded in current slice)

## Interaction / input methods

Windows interaction and IME checks are M6. This review does not claim them.

## Follow-ups (non-blocking for M0 host close)

1. Clear or replace AS-003c / AS-005 before any UI chrome that embeds them.
2. M1: original-vs-Rust Git differentials; finish open GC adapters.
3. When an original IDE runtime exists: items 1–4/7 baselines and live inventory export.
4. M6: real GPU S0/P0 and Windows accessibility/IME.
