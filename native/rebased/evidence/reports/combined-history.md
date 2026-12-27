# POST-020 Combined history

This record covers the retired standalone view. See [Git Log roots](log-roots.md) for the current workflow.

Open Repositories. Select recent repositories with clicks or the arrow keys and Space.
Choose Show Log or press Enter. The rows show the repository, short hash, subject, author and local date.
Load More reads up to 100 additional commits. Refresh starts at the current revisions.
The name appears before the parent path. For equal names, Rivet includes enough of the parent path to distinguish them.
The list uses the existing ten recent paths. The S7 performance scenario still uses three repositories.

The [view](../../app/src/multi.rs) reads Git history on a background thread.
Changing the selection cancels an active read and clears the previous rows.
Leaving the view, closing it or choosing Cancel requests cancellation. A running Git command can finish.
The app ignores results from a cancelled request. Refresh starts a new read after cancellation.

The [reader](../../core/src/multi_repo.rs) saves one starting revision for each nonempty repository.
It compares the author times at the front of each queue and preserves the Git order within each repository.
Each queue holds at most 50 commits. The app retains loaded pages and renders the visible rows.
The reader does not modify the index, worktree or branch.

## Windows checks

The [adapter test](../../core/src/multi_repo.rs) reads two rows, adds a commit and requests six more rows.
It checks the exact order across four roots and verifies that only a new reader includes the extra commit.
The [view test](../../app/src/multi.rs) covers duplicate names, selection changes, stale rows and cancellation.

The [desktop probe](../samples/combined-history.json) runs at 192 DPI.

1. Use the mouse and keyboard to select four repositories.
2. Press Enter. Click Cancel during [loading](../screenshots/combined-history/loading.png). Verify that [no rows remain](../screenshots/combined-history/cancelled.png).
3. Press Enter again without clicking the list. Check the [first page](../screenshots/combined-history/combined.png).
4. Click Load More. Check [all 103 entries](../screenshots/combined-history/more.png) and [scroll to the oldest commit](../screenshots/combined-history/scrolled.png).
5. Click Refresh. Compare the [first visible rows](../screenshots/combined-history/refreshed.png) with the first page.
6. [Deselect a repository](../screenshots/combined-history/deselected.png) and verify that the old results disappear.
7. Compare HEAD and status in all four repositories. Also check the Project index and working diff.

The window checks passed. An earlier build lost keyboard focus after Cancel.
The final build restores focus and accepts Enter immediately. The four repositories retained their original state.
The repository suite passed 49 tests. The app suite passed 144 tests and skipped four external checks.
Formatting and the release build passed. The desktop shortcut points to the tested executable.
SHA-256 `A58B15C9D6B754C72022CDC1C787920F5F1CBCCD5C3ED40B67FC4B1996764E76`.

## Reproduction

Use the [Project fixture](../samples/project-tabs/project-sample.manifest.json) and three temporary repositories built by the [probe](../tools/probe_multi.py).
Each additional repository contains 34 commits. Run from `native/rebased` with a new capture directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib repo::tests:: -j 2 -- --test-threads=3
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/multi --repositories
```

This view covers read operations. Multi-root writes, S7 resource measurements and the paired Rebased comparison remain open.
