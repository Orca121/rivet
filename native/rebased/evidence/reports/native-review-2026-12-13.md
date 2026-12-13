# Rebased Windows audit

Branch m1 on 13 December 2026. The master guide section 9 defines acceptance.
These results cover individual checks. No milestone is newly closed.

## M0 and M1

See the [runtime check](m0-reaudit-2026-12-13.md) and [workspace review](m1-reentry-2026-12-13.md).
The original P4 report covers build 1.1.24. No paired P0 sample was collected.
The [Windows registry export](runtime-inventory.md) adds 4,258 pending runtime records to the 93-row matrix.
The original Linux engineering decision remains scoped to that host.

The Log branch action uses full refs. The all-branches query includes local and remote branches, tags and detached HEAD.
`cargo test -p rebased-core --lib m1_all_branches` passed on a divergent repository with a stash.
The table now reports global row indices. A scroll request retains one pending target per table revision.
Manual checks still include wheel input across page boundaries, resizing, dragging, keyboard focus and restart screenshots.
Ctrl+A and range extensions use global row numbers. Compare both themes with the original before accepting M1.

## M2

Used Git 2.56.1.windows.1 and `D:/m0-baseline/fixtures/s2.manifest.json`.
The manifest specifies 1,000,000 commits, 100,000 files and 5,000 refs.
The checkout HEAD matched `1e2186f69a67c80419ad5eabbe1959896693d7ed`.
Set `REBASED_S2` to that repository.
`cargo test -p rebased-app m2_s2_check_viewport -- --ignored` passed.
The test compared a boundary window, the final 20 rows and the initial 20 rows against separate Git reads.
The HEAD query returned the expected five selected commit IDs across rows 1998 through 2002.
Selecting all million rows retained 2,000 table rows and displayed the first 50 details.
`cargo test --locked --offline -p rebased-app` passed 47 tests with four ignored. The separate S2 test passed.
The refresh test covers a prepend with an anchor outside the page. Arbitrary history rewrites can invalidate the estimated row shift.
These checks did not measure frame time or memory.
The paired P1 to P3 comparisons and S2 to S4 memory checks remain open.

## M3

`cargo test -p rebased-core --lib write_ops::tests::` passed 35 cases with one ignored before the hosting branch test.
`cargo test -p rebased-app commit::tests::` passed both tests.
Tests used disposable local repositories. They verified amendment, parent identity, stale tips and push confirmation.
Changing the configured remote before confirmation stopped the operation. No external push occurred.
Exercise real credential helpers, SSH, conflicts and P7 and P8 against the original before accepting M3.

### Interactive conflict resolution

Run `python -B evidence/tools/probe_conflict.py target/verify/release/rivet.exe target/merge-dark dark`.
Repeat with a fresh output directory and light theme. Use REBASED_FRAME from the [workspace setup](ui-workspace-2026-12-13.md).
The local binary name override was rivet.exe. The test used a separate output directory while another application instance was open.
The [dark](../screenshots/native-ui/merge/manifest-dark.json) and [light](../screenshots/native-ui/merge/manifest-light.json) runs passed on the same generated diff3 fixture.
The Commit row opened the [three columns](../screenshots/native-ui/merge/conflict-dark.png).
The probe verified a changed result after accepting left, then canceled with Escape.
The file and unmerged index entries matched their original bytes. Reopening and [accepting right](../screenshots/native-ui/merge/right-light.png) changed the result again.
Apply and Stage wrote the incoming text to the work tree and index. HEAD stayed unchanged.
The probe rejects a run that remains in Log speed search.

The first workspace run passed 266 tests with six ignored before the final Commit row and focus changes.
`cargo test --locked --offline -p rebased-core --lib m3_apply_conflict` passed after adding stale index and binary checks.
The editor supports regular UTF-8 files with both index sides. Binary, delete/modify and symlink resolution remain open.
The work tree replacement and Git add are separate operations. A staging failure leaves the saved result in the work tree.

## M4

`cargo test -p rebased-app settings_import::tests:: -- --include-ignored --nocapture` passed all three cases.
The host test read five supported entries. It did not save personal settings.
Synthetic XML covered SHOW_IN_EDITOR, a dark theme, Unicode repository paths, backup, undo and malformed input.
The VCS Log index setting and native text indexing control different features. The importer leaves text indexing unchanged.
The migration matrix, OS integration and S5 and S7 acceptance remain open.

## M5

- The terminal groups adjacent cells by style. Tests cover ANSI attributes, RGB, indexed colors and wide characters.
  Interactive IME, full-screen programs and P9 remain open.
- `cargo test -p rebased-app lists_public_merge_requests -- --ignored` passed without a token.
  No hosted writes were attempted. GitLab and GitHub write acceptance needs authorized test projects.
- Set `REBASED_INTELLIJ_HISTORY` and `REBASED_INTELLIJ_VFS` to paired original stores.
  `cargo test -p rebased-app m5_validate_paired_store -- --ignored --nocapture` passed.
  The reader saw 121 change sets, 11 file revisions and eight unique content IDs.
  A temporary store used anonymous paths and labels. It retained timestamps and bytes after disabling and reopening the import.
  The test left the temporary work tree empty. Historical rename chains and unresolved deleted child names still need fixtures.
- See the [earlier scope report](m5-native-2026-12-13.md) for indexing and other surfaces.
  Full inventory parity and P11 and P12 remain open.

## Build checks

The workspace run passed 204 core, 38 app and five probe tests before the final branch and terminal changes.
The later app run passed 39 tests with four ignored. Individual fixture results appear above.
The final `cargo test --locked --offline -p rebased-core --lib repo::tests::` run passed all 42 cases.
This run checked graph reachability using the resolved HEAD object ID.
Both direct dependencies serde_json 1.0.157 and roxmltree 0.21.2 were already locked and offer MIT or Apache-2.0.
`cargo deny --locked check` passed advisories, bans, licenses and sources.
The Windows GNU linker emitted a corrupt .drectve warning while linking tests. The test binaries ran successfully.
Other platforms were untested in this audit.

## Final Windows executable

Source commit 39206978a2fe. Used the x64 shader compiler from SDK 10.0.26100.0.
`cargo fmt --check` and `cargo build --release --locked --offline -p rebased-app -j 4` succeeded.
The executable SHA256 was `949B9262AC68590266C8022E1C811C81BF428B64DECDA5F6E0FD2E3878C5ECE1`.
The smoke check used the [P4 fixture and manifest](original-p4-2026-12-11.md), dark theme, indexing off and Log in the bottom dock.
The window responded after ten seconds. No Java, JVM, JBR, JNI or JNA name appeared among 68 loaded modules.
CloseMainWindow completed within five seconds. This is a functional sample only.
