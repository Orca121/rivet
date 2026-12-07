# Resume note — 2026-12-07 evening Linux session

Branch `m0` tip should include the git-compat and matrix/licence commits.

## Done here
- Linux deps installed; `cargo test -p rebased-core` passes (25 core + 9 probe after git_compat).
- Vendored `xattr` patch; `cargo build --release -p rebased-app` passes.
- App runs with lavapipe; screenshots under `evidence/screenshots/`.
- Linux probe sampler + self-test samples.
- Targeted `cargo update -p serde_json` (1.0.154 → 1.0.157); `cargo deny check` passes.
- `git-cli` detection adapter (`core::git_compat`) for GC-001–004 with CLI self-tests.
- Local history format/licence risk review; SM-001/SM-009/SM-019 and AS-001/AS-002 source-reviewed.
- Work item 8 marked complete for the current pin. M0 overall remains PARTIAL.

## Explicitly skipped (Patrick)
1. Real-GPU S0/P0 at 1920×1080@100% — lavapipe is not a formal pass.
2. Windows SDK/`fxc.exe`, CJK/dead-key IME, UIA, keyboard-only navigation.

## Next
1. Continue GC-005+ original-support verification and read/write adapters as source allows.
2. Finish remaining settings/asset rows; locate Rebased non-binary versioning filter source.
3. Runtime export / original baselines still need the original IDE (items 1–4, 7).
4. Do not start M1. Do not claim kill-gate pass.
