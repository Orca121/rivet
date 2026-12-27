# POST-007 Reword in Interactive Rebase

From [Interactive Rebase](interactive-rebase.md), select a commit and press R or choose Reword.
The editor shows the original subject and body. Escape cancels this edit and returns to the plan.
OK or Ctrl+Enter stores the draft in the plan. Blank messages cannot replace the original.
Select an edited row to see its proposed message. Choose Pick to keep the original message instead.
Review shows the number of messages to change. Only Start Rebasing or Ctrl+Enter in Review starts the rewrite.

## Git behavior

The [review](../../core/src/write_ops/rebase.rs) associates messages with full commit IDs.
Each Reword step must have a corresponding nonblank message.
The [adapter](../../core/src/write_ops/rebase/messages.rs) passes a fixed sequence editor and message editor to native Git.
It writes message text to files. The shell does not evaluate this text.
Git can use a different comment character for this operation to keep lines that start with a hash.

Git stores the pending messages in the worktree's rebase-merge directory during the operation.
The [Continue action](../../core/src/write_ops/recovery.rs) uses the same editor when it detects these messages.
Use Rivet to continue the rebase. A separate Git client can use its own editor and ignore the proposed messages.

## Checks

The [adapter tests](../../core/src/write_ops/tests/rebase.rs) use private repositories.
They cover root and reordered commits, blank messages, Unicode, literal shell characters, trailers, conflict recovery and abort.
The [Windows probe](../tools/probe_rebase.py) uses the [Project fixture](../samples/project-tabs/project-sample.manifest.json) at 192 DPI.
It adds two commits, edits the earlier one and reads the result with native Git.

## Windows results

The [sample](../samples/rebase-reword.json) records the old and new tips and the message read from Git.

1. Press R. Replace the [original message](../screenshots/rebase-reword/original.png), cancel and reopen it. The original selection and Git state were unchanged.
2. Delete the message and choose OK. The [blank message warning](../screenshots/rebase-reword/blank.png) appeared.
3. Enter a [Chinese subject and a body starting with #42](../screenshots/rebase-reword/edited.png). The warning cleared without moving the buttons.
4. Confirm the draft. The [review](../screenshots/rebase-reword/confirm.png) showed one message change. The repository was unchanged.
5. Start the rebase. Check the [updated log](../screenshots/rebase-reword/finished.png) and both messages. Git retained the second message and the original tree.

The write suite passed 67 tests and skipped the network clone test.
The app suite passed 143 tests and skipped four checks for external data or services.
The release build and formatting check passed. The desktop shortcut targets this release.
SHA-256 `8EAD37DCF061B170638CB6867D70D090B9A426A57A1D4F625D51214A759D2DE1`.
These checks cover Rivet on Windows. The paired Rebased review and other platforms remain open.

## Reproduction

Use a fresh capture directory under `native/rebased`.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib write_ops:: -j 2 -- --test-threads=2
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/reword --reword
```
