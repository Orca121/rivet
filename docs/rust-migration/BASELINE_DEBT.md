# Original baseline debt

This file records the missing original measurements and their deadline.
The guide requires the original and Rust numbers on the same machine. The
installed oracle is 1.1.24; the 1.1.25 asset is a separate download and does
not match the recorded P4 build.

## Status

| Item | State |
|---|---|
| Original P0 frame time | not measured |
| Original P4 cold start and first screen | **measured 2026-12-11: median 10,442.0 ms**; see `native/rebased/evidence/reports/original-p4-2026-12-11.md` |
| Original P1 to P3 | not measured; M2 needs them |
| Fixture and probe | committed |
| Product build | Rebased 1.1.25 downloaded and checksum verified |

M1 P4 now has an original number. P6 still needs its differential. Do not mark
M1 P6 as passed. Do not mark M2 P1, P2 or P3 as passed.
These rows stay `blocked_original_baseline` until the original numbers exist.

## Frozen inputs

| Item | Value |
|---|---|
| Product | Rebased **1.1.24**, build `263.7307.SNAPSHOT` (installed oracle) |
| Executable SHA-256 | `1b308fae4b2f2a83677666facb9a2071f88ca31144960cba25d360965c048fea` |
| 1.1.25 asset | `rebased.win.zip`, SHA-256 `da3001b104e28c3a6282763a015ee1a0e6ffecfa02ea3606b59e22c2a6622a82`; not the measured build |
| Oracle commit | `578a2c695f5f8696fbc2da4754474493e6e918eb` |
| Fixture | `D:/m0-baseline/fixtures/p4-repo`, 2,000 commits; manifest matches the 2026-12-11 run |
| Fixture manifest | `p4-repo.manifest.json`, work tree SHA-256 `24e614bf66f906494dde7871868eddba79d533f452fcb08fddfec2be96f82636` |
| Probe | `native/rebased/evidence/tools/probe_original.py` |
| Builder | `native/rebased/evidence/tools/build_fixture.py` |

## Deadline

Record the original numbers before the M2 exit review.
Record P0 and P4 before any claim that M1 or M2 passed.
The later a baseline is recorded, the more the original and Rust builds drift.

## Constraints

- Use one machine for the original and the Rust build.
- Use one repository copy and one Git version.
- Report cold and warm file cache separately. A new process is not a cold cache.
- Name the product build hash and the oracle commit in the report.

## Blocker

On this Windows host, the original product shows the `Trust and Open Project`
modal prompt and does not reach the main frame. The probe records the prompt
and stops. A real mouse click closed the prompt once, but that run did not
reach the main frame.

See `native/rebased/evidence/reports/original-baseline-2026-12-08.md`.
