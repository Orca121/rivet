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

## M1 concrete sampling, 2026-12-07

Review paths added with `git sparse-checkout add` (cone mode, no full
unsparse): `plugins/textmate`, `platform/platform-resources/src/fonts`,
`platform/platform-resources/src/themes`,
`plugins/git4idea/backend/resources/icons`,
`plugins/git4idea/shared/resources/messages`,
`plugins/git4idea/frontend/resources/messages`, and
`community-resources/resources`.

| ID | Path | Finding | State |
|---|---|---|---|
| AS-004a | `plugins/textmate/lib/bundles/*/package.json` | 65 bundles. `license` field: 58 MIT, 3 Apache-2.0 (`bazel`, `erlang`, `kotlin`), 2 MPL-2.0 (`hcl`, `terraform`). `jsp` has no field, but its `LICENSE` says MIT. 14 bundles ship a `LICENSE` file. | MIT and Apache-2.0 sampled bundles **cleared** for vendored use with the copyright notice. MPL-2.0 bundles **not cleared**. |
| AS-004b | `plugins/textmate/core`, `plugins/textmate/joni` | JVM TextMate engine and the Joni regexp port. No `LICENSE` at these roots in the sparse tree. | **Not cleared**. The GPUI app does not embed them. |
| AS-004c | `plugins/textmate/lib/bundles/{bat,clojure,cmake}` | `package.json` says MIT for each. Grammar files are JSON/text. | **Cleared** with notice. |
| AS-005a | `platform/platform-resources/src/fonts/Roboto-Light.ttf` | 140276 bytes, TrueType. The name table says "Font data copyright Google 2012". No `LICENSE`, `COPYING`, or `NOTICE` file in the fonts directory or within three levels of `platform-resources`. | **Not cleared**. Do not embed. |
| AS-003d | `plugins/git4idea/backend/resources/icons/worktree.svg`, `worktree_dark.svg` | Apache-2.0 copyright header in each file. | **Cleared** with notice. |
| AS-003e | `plugins/git4idea/backend/resources/icons/{signed,verified,signed_dark,verified_dark,signed@2x,signed@2x_dark}.svg` | Six files have no SPDX or copyright header in the file. | **Not cleared**. Do not embed. |
| AS-006a | `platform/platform-resources/src/themes/Light.xml`, `highContrastScheme.xml`, `*.theme.json` | No per-file licence header. The files are JetBrains module resources under the root AS-001 terms. | **Cleared** for review under AS-001; not embedded. |
| AS-007a | `plugins/git4idea/shared/resources/messages/GitBundle.properties` | Project string bundle, no third-party header. | **Cleared** under AS-001 as a copy reference. Not embedded. |
| AS-007b | `plugins/git4idea/frontend/resources/messages/GitFrontendBundle.properties`, `plugins/git4idea/terminal/resources/messages/GitTerminalBundle.properties` | Project string bundles. | **Cleared** under AS-001 as a copy reference. Not embedded. |
| AS-003c | `community-resources/resources/rebased.svg` | 64×64 product mark. No copyright or SPDX header. | **Not cleared**. Do not embed. |

## M1 embedding rule

The GPUI app in `native/rebased/app` embeds no font, icon, theme, or
TextMate bundle from the Rebased tree. It draws text with the GPUI default
font and draws no image. The Status, Commit log, and Commit diff labels are
original strings. `GitBundle.properties` is a review reference only.
