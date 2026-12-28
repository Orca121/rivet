# POST-011 and POST-020. Branches and tags from Git Log

Right-click a single commit in Git Log. Select **New Branch…** or **New Tag…**.
The [dialog](../../app/src/log_reference.rs) displays the repository and short commit ID.
The [Git adapter](../../core/src/write_ops/reference.rs) uses the full ID in the selected repository.

The [original branch action](../../../../plugins/git4idea/backend/src/log/action/GitCreateNewBranchFromCommitAction.kt) uses one selected commit.
The [branch dialog](../../../../plugins/git4idea/backend/src/branch/GitNewBranchDialog.kt) defaults to checkout.
The [original tag action](../../../../plugins/git4idea/backend/src/actions/GitCreateTagAction.java) asks for a tag name.
These sources informed implementation. Paired desktop acceptance remains open.

## Windows procedure

Use the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and three disposable repositories from the [probe](../tools/probe_multi.py).
Each additional repository starts on main with 34 commits. Run from `native/rebased` with a fresh output directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops::tests::reference:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/log-references --repository-refs
```

1. Open all four repositories in Git Log. Right-click revision 33 in beacon and open [New Tag](../screenshots/log-references/cancel-menu.png).
2. Enter a name and press Escape. Check that the refs did not change.
3. Open [New Branch](../screenshots/log-references/branch.png). Enter `feature/review` and clear [Checkout branch](../screenshots/log-references/unchecked.png).
4. Press Enter. Check the [updated containing branches](../screenshots/log-references/branch-created.png) without changing the selection.
5. Create [v1-review](../screenshots/log-references/tag.png) at the same commit. Try that name at revision 32 and check the [duplicate warning](../screenshots/log-references/rejected.png).
6. Create [topic/checkout-from-history](../screenshots/log-references/checkout.png) at revision 32 with checkout enabled.
7. In the [details pane](../screenshots/log-references/switched.png), select [Show all](../screenshots/log-references/expanded.png) and then [Hide](../screenshots/log-references/restored.png).

## Windows results

The [sample](../samples/log-references.json) records a 2880 × 1704 window at 192 DPI.
The two adapter tests passed. The app suite passed 147 tests and skipped four external checks.
Formatting and the release build passed. The desktop shortcut targeted the tested executable.
SHA-256 `11F5A6E1422B110632A0D686D45DBC22962C71E74474192D5B3AE249D8500015`.

The [branch and tag](../screenshots/log-references/tag-created.png) both point to `b2e922ab`. Main stayed at `cf29619f`.
Checkout selected `36b65a23`. The file contained revision 32, and Git reported a clean worktree.
The workspace and the two other repositories retained their original refs, HEAD and status.
After Hide, the branch summary matched its original pixels with the pointer outside the link.

## Coverage

The [adapter tests](../../core/src/write_ops/tests/reference.rs) cover invalid names, stale branch selection, nested directories and conflicting edits.
The UI requires a single selected commit and does not overwrite an existing reference.
The checkout uses one Git switch command without force. Bare repositories do not offer checkout.
The interactive checks cover local repositories on Windows. Linked worktrees, signing prompts and checkout hooks need separate tests.
