# Commit message inspections on Windows

Editor > Inspections and Version Control > Commit share three rules.
Each rule keeps its severity when disabled. Missing or unknown levels use Warning.
The Commit panel shows the highest severity. Ties prefer the subject, then the blank line, then the body.
Error highlights a problem. It does not block Git.

## Window checks

The [probe](../tools/probe_settings.py) used the [Project fixture](../samples/project-tabs/project-sample.manifest.json) with a private dark theme configuration at 192 DPI.
The [record](../samples/settings-inspections.json) includes the saved settings and the sequence of notices.

| Action | Observation |
| --- | --- |
| Enable all rules and use the [severity menu](../screenshots/settings-inspections/blank-level.png). | Arrow keys and Enter selected Error for a missing blank line. |
| Apply the [subject settings](../screenshots/settings-inspections/subject-draft.png), disable all rules, then cancel. | All three rules remained enabled. The body retained Warning and 72 characters. |
| Enter a [long subject](../screenshots/settings-inspections/weak-subject.png). | A gray Weak Warning appeared above the commit controls. |
| Add [body text](../screenshots/settings-inspections/error-blank.png) without a blank line. | A red Error replaced the subject notice. |
| Click the error and disable the [blank line rule](../screenshots/settings-inspections/notice-settings.png). | The [subject notice](../screenshots/settings-inspections/fallback.png) returned without editing the message. |
| Click the subject notice. | [Inspections](../screenshots/settings-inspections/subject-settings.png) selected the subject rule and showed a partial group selection. |
| Enable the blank line rule again. | The [error](../screenshots/settings-inspections/restored.png) returned. |
| Restart and open [Commit](../screenshots/settings-inspections/commit-subject.png). | The subject retained Weak Warning and a margin of 40. |

The probe compared notice colors, selected rows and rendered subject options.
HEAD, index entries, Git status and the tracked diff stayed unchanged. The probe did not submit a commit.
The paired Rebased review remains open.

## Reproduction

Run from `native/rebased` with a new capture directory.

```powershell
cargo fmt --check
cargo test --offline --locked -p rebased-core --lib settings::tests:: -j 2
cargo test --offline --locked -p rebased-app -j 2 -- --test-threads=3
cargo build --offline --locked --release --target-dir target/verify -p rebased-app -j 4
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/inspections --inspections
```

Formatting and the release build passed. The settings suite passed 28 tests. The application suite passed 131 tests and ignored four.
The test build emitted a linker warning about a corrupt .drectve at the end of a definition file.
