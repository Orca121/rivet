# Asset matrix source review (partial)

## Windows review on dev, 2026-12-28

The [Git Log preview](log-preview.md) later imported four files from the AS-003f family.
The earlier matrix incorrectly listed Apache headers for those upstream files.
The native app now uses four Rivet drawings at the same resource paths.
See AS-003g through AS-003j in the [asset matrix](../../../../docs/rust-migration/M0.md#asset-matrix).
The light and dark pairs share geometry and retain the previous status colors.
The original files remain outside the native asset directory.

## Initial review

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

## M1 deeper sampling, second pass, 2026-12-07

Additional sparse paths: `plugins/git4idea/resources/licenses`,
`libraries/joni`, `plugins/textmate/lib/bundles/hcl`, and
`plugins/textmate/lib/bundles/terraform`. No full unsparse.

| ID | Path | Finding | State |
|---|---|---|---|
| AS-005b | `platform/platform-resources/src/fonts/Roboto-Light.ttf` | The font name table contains "Font data copyright Google 2012" and "Licensed under the Apache License, Version 2.0". `git ls-files` finds no `LICENSE`, `COPYING`, `NOTICE`, or `OFL` file for Roboto in the tracked tree. The root `LICENSE.txt` only links to the Apache text; it does not include the text. | **Not cleared** for embedding. The notice is evidence of the intended licence, not a complete licence file. Do not embed. |
| AS-004d | `plugins/textmate/lib/bundles/hcl/{package.json,LICENSE}` | Bundle `hcl` 0.6.0. `license` is `MPL-2.0`. The `LICENSE` file has an IBM copyright line and the full Mozilla Public License 2.0 text. | **Not cleared**. MPL-2.0 is a file-level copyleft. An embedding decision needs the source-availability plan first. Do not embed. |
| AS-004e | `plugins/textmate/lib/bundles/terraform/{package.json,LICENSE}` | Bundle `terraform` 2.39.2. `license` is `MPL-2.0`. The `LICENSE` file has an IBM copyright line and the full Mozilla Public License 2.0 text. | **Not cleared**. Same MPL-2.0 rule as AS-004d. Do not embed. |
| AS-004f | `plugins/textmate/lib/bundles/{jsp,vue}` | Both have no `license` field. `jsp/LICENSE` is MIT. `vue` is `volar` 3.2.6, and `vue/LICENSE` is MIT with a Johnson Chu copyright line. | **Cleared** as MIT with the notice. |
| AS-004g | `plugins/textmate/core` | Kotlin source under `org.jetbrains.plugins.textmate`. The sampled files have no per-file header. `OWNERSHIP` says `IJPL`. | **Cleared** under AS-001 as project source. Not third-party bundle content. Not embedded. |
| AS-004h | `plugins/textmate/joni/src` | Two Kotlin bridge files that import `org.joni`. No per-file header. | **Cleared** under AS-001 as project source. Not embedded. |
| AS-004i | `libraries/joni` | The module imports Maven `org.jruby.joni:joni:2.2.7` and `org.jruby.jcodings:jcodings:1.0.64`. The sparse tree has no licence or notice file for these jars. The jar files are not in the tree. | **Not cleared**. The local tree does not carry the licence text. Do not embed. |
| AS-003f | `plugins/git4idea/backend/resources/icons/{signed,verified,signed_dark,verified_dark,signed@2x,signed@2x_dark}.svg` | Full read of `signed.svg` and `verified.svg`: no comment, SPDX line, or copyright line. The other four files of the family have no header in the earlier sample. `plugins/git4idea/resources/licenses/NOTICE` lists only `git-revise` under MIT. No notice covers these icons. | **Still not cleared**. Do not embed. |
| AS-003g | `community-resources/resources/rebased.svg`, `rebased_16.svg`, `rebased_16@2x.svg` | Three product-mark sizes. Each starts with `<svg`; none has a comment or licence line. `git ls-files` finds no `LICENSE` or `NOTICE` under `community-resources`. | **Still not cleared**. Do not embed. |
| AS-004j | TextMate bundle licence count | 65 bundle directories. 14 ship a licence file. 63 have a `license` field: 58 MIT, 3 Apache-2.0, 2 MPL-2.0. `jsp` and `vue` have no field but ship MIT text. | The MIT and Apache-2.0 set is **cleared** for reference with the notice. The MPL-2.0 set stays **not cleared**. |
| AS-007c | Language packs | The sparse Rebased layout has no language-pack module or bundle. `git ls-files` matches only project localization classes and TextMate `language-configuration.json` files. | `source_gap`. No language-pack licence was reviewed. Do not claim coverage. |

Open points:

- Roboto needs a retained Apache-2.0 licence file and a notice before an
  embedding decision. The font data alone is not enough.
- The MPL-2.0 bundles need a written decision because the GPUI prototype is not
  a source distribution channel.
- The `joni` and `jcodings` jars need their upstream licence files before any
  JVM path can use them. The GPUI slice does not use them.
- The six signed and verified icons and the three product marks stay outside
  the UI.

## M1 embedding rule

The GPUI app in `native/rebased/app` embeds no font, icon, theme, or
TextMate bundle from the Rebased tree. It draws text with the GPUI default
font and draws no image. The Status, Commit log, and Commit diff labels are
original strings. `GitBundle.properties` is a review reference only.

## M1 remaining licence files and language-pack check, 2026-12-07

No new sparse path was added. The existing `plugins/textmate` and sparse
`platform` paths supplied the files. Whole-tree checks use
`git ls-tree -r HEAD` only, so they do not check out the tree.

| ID | Path | Finding | State |
|---|---|---|---|
| AS-004k | `plugins/textmate/lib/bundles/{adoc,bazel,bicep,cmake,erlang,kconfig,kotlin,mdx,twig,viml}` licence files | The ten remaining bundle licence files match their `package.json` field: `adoc` MIT, `bazel` Apache-2.0, `bicep` MIT, `cmake` MIT, `erlang` Apache-2.0, `kconfig` MIT, `kotlin` Apache-2.0, `mdx` MIT, `twig` MIT, `viml` MIT. Each file carries the full licence text and a copyright line. | **Cleared** for reference with the notice. Not embedded. |
| AS-004l | TextMate bundle licence count | `git ls-tree` finds 14 licence files under 65 bundle directories. The count matches the earlier AS-004a finding. Ten are at bundle root plus `erlang/LICENSE.md`, `mdx/license`, `twig/LICENSE.md`, `viml/LICENSE.txt`. | **Consistent**. The two MPL-2.0 bundles remain not cleared. |
| AS-007d | Language packs | `git ls-tree -r HEAD` finds no language-pack module or bundle. The only locale-suffixed property files outside test data are `platform/platform-impl/resources/messages/AgreementsBundle_zh_CN.properties` and `updater/resources/messages/UpdaterBundle_zh_CN.properties`. Both are project string bundles with no third-party header. | Project files under AS-001. **Cleared** as copy references. Not embedded. The language-pack review stays `source_gap`. |

The two `zh_CN` bundles are read with `git show HEAD:<path>`. No sparse add was
needed because neither path has a licence file. The GPUI app embeds no
language-pack asset and shows only original English labels.

## M1 third pass, 2026-12-08

Whole-tree checks use `git ls-tree` and `git show` only. No sparse path was
added.

| ID | Path | Finding | State |
|---|---|---|---|
| AS-004m | `plugins/textmate/lib/bundles/hcl/LICENSE` and `bundles/terraform/LICENSE` | Both files start with `Copyright IBM Corp. 2022, 2025` and then the full Mozilla Public License 2.0 text. The two files differ, so each bundle keeps its own notice. | **Not cleared**. MPL-2.0 file-level copyleft needs the source-availability decision first. Not embedded. |
| AS-005c | `platform/platform-resources/src/fonts/Roboto-Light.ttf` | `git ls-tree -r HEAD` finds the font and no `LICENSE`, `NOTICE`, `COPYING` or `OFL` file under `platform/platform-resources`. The root `LICENSE.txt` is the JetBrains open-source build terms, not the Apache-2.0 text. | **Not cleared**. The Apache-2.0 notice in the font name table is not a licence file. Not embedded. |
| AS-007e | Language packs | `git ls-tree -r HEAD` again finds no language-pack module or bundle. The matches for `Bundle.properties` are build-script test data. | `source_gap` stays. |

Embedding check for the GPUI app: `grep` for `include_bytes`, `include_str`,
`font(`, `.png`, `.svg`, `.ttf` and `.otf` in `app/src` and `core/src` finds no
match. The app loads no asset and no property bundle.

Open points stay as before. The MPL-2.0 bundles, the Roboto font, the `joni`
and `jcodings` jars, and the signed icons and marks stay outside the UI.

## Native UI assets reviewed on 2026-12-13

The following files keep their original headers. Paths in the first column are relative to `native/rebased/app/assets/icons`.

| Asset | Source | License |
|---|---|---|
| `commit_dark.svg` | `platform/icons/src/expui/toolwindows/commit_dark.svg` | Apache-2.0 header |
| `commit@20x20.svg` | `platform/icons/src/expui/toolwindows/commit@20x20.svg` | Apache-2.0 header |
| `commit@20x20_dark.svg` | `platform/icons/src/expui/toolwindows/commit@20x20_dark.svg` | Apache-2.0 header |
| `project_dark.svg` | `platform/icons/src/expui/toolwindows/project_dark.svg` | Apache-2.0 header |
| `project@20x20.svg` | `platform/icons/src/expui/toolwindows/project@20x20.svg` | Apache-2.0 header |
| `project@20x20_dark.svg` | `platform/icons/src/expui/toolwindows/project@20x20_dark.svg` | Apache-2.0 header |
| `vcs_dark.svg` | `platform/icons/src/expui/toolwindows/vcs_dark.svg` | Apache-2.0 header |
| `vcs@20x20.svg` | `platform/icons/src/expui/toolwindows/vcs@20x20.svg` | Apache-2.0 header |
| `vcs@20x20_dark.svg` | `platform/icons/src/expui/toolwindows/vcs@20x20_dark.svg` | Apache-2.0 header |
| `notifications.svg` | `platform/icons/src/expui/toolwindows/notifications.svg` | Apache-2.0 header |
| `notifications_dark.svg` | `platform/icons/src/expui/toolwindows/notifications_dark.svg` | Apache-2.0 header |
| `notifications@20x20.svg` | `platform/icons/src/expui/toolwindows/notifications@20x20.svg` | Apache-2.0 header |
| `notifications@20x20_dark.svg` | `platform/icons/src/expui/toolwindows/notifications@20x20_dark.svg` | Apache-2.0 header |
| `chevronRight.svg` | `platform/icons/src/expui/general/chevronRight.svg` | Apache-2.0 header |
| `chevronRight_dark.svg` | `platform/icons/src/expui/general/chevronRight_dark.svg` | Apache-2.0 header |
| `chevronLeft.svg` | `platform/icons/src/expui/general/chevronLeft.svg` | Apache-2.0 header |
| `chevronLeft_dark.svg` | `platform/icons/src/expui/general/chevronLeft_dark.svg` | Apache-2.0 header |
| `chevronDown.svg` | `platform/icons/src/expui/general/chevronDown.svg` | Apache-2.0 header |
| `chevronDown_dark.svg` | `platform/icons/src/expui/general/chevronDown_dark.svg` | Apache-2.0 header |
| `chevronUp.svg` | `platform/icons/src/expui/general/chevronUp.svg` | Apache-2.0 header |
| `chevronUp_dark.svg` | `platform/icons/src/expui/general/chevronUp_dark.svg` | Apache-2.0 header |
| `hide.svg` | `platform/icons/src/expui/general/hide.svg` | Apache-2.0 header |
| `hide_dark.svg` | `platform/icons/src/expui/general/hide_dark.svg` | Apache-2.0 header |
| `collapseAll.svg` | `platform/icons/src/expui/general/collapseAll.svg` | Apache-2.0 header |
| `collapseAll_dark.svg` | `platform/icons/src/expui/general/collapseAll_dark.svg` | Apache-2.0 header |
| `expandAll.svg` | `platform/icons/src/expui/general/expandAll.svg` | Apache-2.0 header |
| `expandAll_dark.svg` | `platform/icons/src/expui/general/expandAll_dark.svg` | Apache-2.0 header |
| `moreVertical.svg` | `platform/icons/src/expui/general/moreVertical.svg` | Apache-2.0 header |
| `moreVertical_dark.svg` | `platform/icons/src/expui/general/moreVertical_dark.svg` | Apache-2.0 header |
| `moreHorizontal.svg` | `platform/icons/src/expui/general/moreHorizontal.svg` | Apache-2.0 header |
| `moreHorizontal_dark.svg` | `platform/icons/src/expui/general/moreHorizontal_dark.svg` | Apache-2.0 header |
| `menu.svg` | `platform/icons/src/expui/general/menu.svg` | Apache-2.0 header |
| `menu_dark.svg` | `platform/icons/src/expui/general/menu_dark.svg` | Apache-2.0 header |
| `sortBy.svg` | `platform/icons/src/expui/general/sortBy.svg` | Apache-2.0 header |
| `sortBy_dark.svg` | `platform/icons/src/expui/general/sortBy_dark.svg` | Apache-2.0 header |
| `filter.svg` | `platform/icons/src/expui/general/filter.svg` | Apache-2.0 header |
| `filter_dark.svg` | `platform/icons/src/expui/general/filter_dark.svg` | Apache-2.0 header |
| `history.svg` | `platform/icons/src/expui/general/history.svg` | Apache-2.0 header |
| `history_dark.svg` | `platform/icons/src/expui/general/history_dark.svg` | Apache-2.0 header |
| `showAsTree.svg` | `platform/icons/src/expui/general/showAsTree.svg` | Apache-2.0 header |
| `showAsTree_dark.svg` | `platform/icons/src/expui/general/showAsTree_dark.svg` | Apache-2.0 header |
| `push.svg` | `platform/icons/src/expui/vcs/push.svg` | Apache-2.0 header |
| `push_dark.svg` | `platform/icons/src/expui/vcs/push_dark.svg` | Apache-2.0 header |
| `update.svg` | `platform/icons/src/expui/vcs/update.svg` | Apache-2.0 header |
| `update_dark.svg` | `platform/icons/src/expui/vcs/update_dark.svg` | Apache-2.0 header |
| `checked.svg` | `platform/icons/src/expui/actions/checked.svg` | Apache-2.0 header |
| `checked_dark.svg` | `platform/icons/src/expui/actions/checked_dark.svg` | Apache-2.0 header |
| `folder.svg` | `platform/icons/src/expui/nodes/folder.svg` | Apache-2.0 header |
| `folder_dark.svg` | `platform/icons/src/expui/nodes/folder_dark.svg` | Apache-2.0 header |
| `tag.svg` | `platform/icons/src/expui/nodes/tag.svg` | Apache-2.0 header |
| `tag_dark.svg` | `platform/icons/src/expui/nodes/tag_dark.svg` | Apache-2.0 header |
| `terminal.svg` | `plugins/terminal/resources/icons/expui/toolwindow/terminal.svg` | Apache-2.0 header |
| `terminal_dark.svg` | `plugins/terminal/resources/icons/expui/toolwindow/terminal_dark.svg` | Apache-2.0 header |
| `terminal@20x20.svg` | `plugins/terminal/resources/icons/expui/toolwindow/terminal@20x20.svg` | Apache-2.0 header |
| `terminal@20x20_dark.svg` | `plugins/terminal/resources/icons/expui/toolwindow/terminal@20x20_dark.svg` | Apache-2.0 header |
| `diff.svg` | `platform/icons/src/expui/vcs/diff.svg` | Apache-2.0 header |
| `diff_dark.svg` | `platform/icons/src/expui/vcs/diff_dark.svg` | Apache-2.0 header |
| `fetch.svg` | `platform/icons/src/expui/vcs/fetch.svg` | Apache-2.0 header |
| `fetch_dark.svg` | `platform/icons/src/expui/vcs/fetch_dark.svg` | Apache-2.0 header |
| `changes.svg` | `platform/icons/src/expui/vcs/changes.svg` | Apache-2.0 header |
| `changes_dark.svg` | `platform/icons/src/expui/vcs/changes_dark.svg` | Apache-2.0 header |
| `merge.svg` | `platform/icons/src/expui/vcs/merge.svg` | Apache-2.0 header |
| `merge_dark.svg` | `platform/icons/src/expui/vcs/merge_dark.svg` | Apache-2.0 header |
| `revert.svg` | `platform/icons/src/expui/vcs/revert.svg` | Apache-2.0 header |
| `revert_dark.svg` | `platform/icons/src/expui/vcs/revert_dark.svg` | Apache-2.0 header |
| `shelve.svg` | `platform/icons/src/expui/vcs/shelve.svg` | Apache-2.0 header |
| `shelve_dark.svg` | `platform/icons/src/expui/vcs/shelve_dark.svg` | Apache-2.0 header |
| `unshelve.svg` | `platform/icons/src/expui/vcs/unshelve.svg` | Apache-2.0 header |
| `unshelve_dark.svg` | `platform/icons/src/expui/vcs/unshelve_dark.svg` | Apache-2.0 header |
| `showUnversionedFiles.svg` | `platform/icons/src/expui/vcs/showUnversionedFiles.svg` | Apache-2.0 header |
| `showUnversionedFiles_dark.svg` | `platform/icons/src/expui/vcs/showUnversionedFiles_dark.svg` | Apache-2.0 header |
| `arrowLeft.svg` | `platform/icons/src/expui/vcs/arrowLeft.svg` | Apache-2.0 header |
| `arrowLeft_dark.svg` | `platform/icons/src/expui/vcs/arrowLeft_dark.svg` | Apache-2.0 header |
| `arrowRight.svg` | `platform/icons/src/expui/vcs/arrowRight.svg` | Apache-2.0 header |
| `arrowRight_dark.svg` | `platform/icons/src/expui/vcs/arrowRight_dark.svg` | Apache-2.0 header |
| `add.svg` | `platform/icons/src/expui/general/add.svg` | Apache-2.0 header |
| `add_dark.svg` | `platform/icons/src/expui/general/add_dark.svg` | Apache-2.0 header |
| `copy.svg` | `platform/icons/src/expui/general/copy.svg` | Apache-2.0 header |
| `copy_dark.svg` | `platform/icons/src/expui/general/copy_dark.svg` | Apache-2.0 header |
| `delete.svg` | `platform/icons/src/expui/general/delete.svg` | Apache-2.0 header |
| `delete_dark.svg` | `platform/icons/src/expui/general/delete_dark.svg` | Apache-2.0 header |
| `locate.svg` | `platform/icons/src/expui/general/locate.svg` | Apache-2.0 header |
| `locate_dark.svg` | `platform/icons/src/expui/general/locate_dark.svg` | Apache-2.0 header |
| `show.svg` | `platform/icons/src/expui/general/show.svg` | Apache-2.0 header |
| `show_dark.svg` | `platform/icons/src/expui/general/show_dark.svg` | Apache-2.0 header |
| `softWrap.svg` | `platform/icons/src/expui/general/softWrap.svg` | Apache-2.0 header |
| `softWrap_dark.svg` | `platform/icons/src/expui/general/softWrap_dark.svg` | Apache-2.0 header |
| `undo.svg` | `platform/icons/src/expui/general/undo.svg` | Apache-2.0 header |
| `undo_dark.svg` | `platform/icons/src/expui/general/undo_dark.svg` | Apache-2.0 header |
| `redo.svg` | `platform/icons/src/expui/general/redo.svg` | Apache-2.0 header |
| `redo_dark.svg` | `platform/icons/src/expui/general/redo_dark.svg` | Apache-2.0 header |
| `tree.svg` | `platform/icons/src/expui/general/tree.svg` | Apache-2.0 header |
| `tree_dark.svg` | `platform/icons/src/expui/general/tree_dark.svg` | Apache-2.0 header |
| `pin.svg` | `platform/icons/src/expui/general/pin.svg` | Apache-2.0 header |
| `pin_dark.svg` | `platform/icons/src/expui/general/pin_dark.svg` | Apache-2.0 header |

The native `refMarker.svg` is a new outline for a Git reference.
The vertical Branches caption uses outlines from the embedded Inter Regular under the SIL Open Font License 1.1.
The outline conversion used ttf-parser 0.25.1 under MIT or Apache-2.0. No runtime crate was added.

## File type icons, 2026-12-14

The Windows Project and Commit trees use these unmodified IntelliJ icons under the repository Apache-2.0 terms.
Each row maps the embedded file to its source under platform/icons/src/expui/fileTypes.

| Asset in app/assets/icons | Source |
|---|---|
| ft-archive.svg | archive.svg |
| ft-archive_dark.svg | archive_dark.svg |
| ft-gitignore.svg | gitignore.svg |
| ft-gitignore_dark.svg | gitignore.svg |
| ft-html.svg | html.svg |
| ft-html_dark.svg | html_dark.svg |
| ft-ideaModule.svg | ideaModule.svg |
| ft-ideaModule_dark.svg | ideaModule_dark.svg |
| ft-image.svg | image.svg |
| ft-image_dark.svg | image_dark.svg |
| ft-java.svg | java.svg |
| ft-java_dark.svg | java_dark.svg |
| ft-javaScript.svg | javaScript.svg |
| ft-javaScript_dark.svg | javaScript_dark.svg |
| ft-json.svg | json.svg |
| ft-json_dark.svg | json_dark.svg |
| ft-markdown.svg | markdown.svg |
| ft-markdown_dark.svg | markdown_dark.svg |
| ft-properties.svg | properties.svg |
| ft-properties_dark.svg | properties_dark.svg |
| ft-scratches.svg | scratches.svg |
| ft-scratches_dark.svg | scratches_dark.svg |
| ft-shell.svg | shell.svg |
| ft-shell_dark.svg | shell_dark.svg |
| ft-toml.svg | toml.svg |
| ft-toml_dark.svg | toml_dark.svg |
| ft-typeScript.svg | typeScript.svg |
| ft-typeScript_dark.svg | typeScript_dark.svg |
| ft-xml.svg | xml.svg |
| ft-xml_dark.svg | xml_dark.svg |
| ft-yaml.svg | yaml.svg |
| ft-yaml_dark.svg | yaml_dark.svg |
