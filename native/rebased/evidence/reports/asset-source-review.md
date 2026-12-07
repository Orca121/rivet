# Asset matrix source review (partial)

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

| ID | Path | Finding |
|---|---|---|
| AS-001 | `LICENSE.txt` | JetBrains Open-Source Build Terms v1.3 over Apache-2.0 |
| AS-002 | `NOTICE.txt` | IntelliJ IDEA / JetBrains notice |
| AS-003 / a / b | `plugins/git4idea/backend/resources/icons/*.svg` | Apache-2.0 headers on sampled SVGs |
| AS-003c | `community-resources/resources/rebased.svg` | Product mark; no SPDX header; **not cleared** for UI use |
| AS-004 | `plugins/textmate/` | Category; per-bundle clearance still required |
| AS-005 | `platform/platform-resources/src/fonts/Roboto-Light.ttf` | Present; no adjacent LICENSE in sparse tree; **not cleared** |
| AS-006 / AS-007 | — | Still open |

Category rule: AS-003–AS-007 must become one row per asset before clearance into a UI prototype.

| AS-006 | `platform/platform-resources/src/themes/*Scheme*.xml` | Editor schemes sourced; not font clearance |
| AS-007 | — | **source gap**: no language-pack tree in sparse Rebased layout |

## Close-out note 2026-12-07

- AS-007 closed for `GitBundle.properties` (Apache-2.0 module messages).
- Full IDE language packs remain `source_gap_not_m0_gate`.
- AS-003c / AS-005 remain not cleared and are not embedded by the current GPUI slice.
