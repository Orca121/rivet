# Resume note — 2026-12-07 evening Linux session

Branch `rivet/m0` tip should be after the Linux commits listed in
`/workspace/rivet-m0-progress/2026-12-07-evening.md`. Not pushed.

## Done here
- Linux deps installed; `cargo test -p rebased-core` passes (29 tests).
- Vendored `xattr` patch; `cargo build --release -p rebased-app` passes.
- App runs with lavapipe; screenshots under `evidence/screenshots/`.
- Linux probe sampler + self-test samples.
- `cargo deny` / `cargo about` rerun earlier; advisories then failed on serde_json.
- Targeted `cargo update -p serde_json` (1.0.154 → 1.0.157) authorized and
  applied; `cargo deny check` now passes. The gpui pin is unchanged.

## Next
1. On a machine with a real GPU (or Windows with SDK/`fxc.exe`), run S0 at
   1920×1080@100% and P0; do not treat lavapipe as the S0 pass.
2. Windows IME / UIA (item 12) still need Patrick's Windows interactive session.
3. Original P0/P4 baselines, runtime export, and matrices (items 1–7, 14, 16)
   remain open; sparse checkout does not include the original IntelliJ tree.

Do not start M1.
