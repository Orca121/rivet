# Git Log display and merge preview

Windows, Git 2.56.1.windows.1, 192 DPI, 2880 × 1704 client pixels.
The local build used the existing binary name override to produce rivet.exe.
Use the executable name from the current checkout.

## Reproduce

Run in native/rebased with the Windows SDK shader compiler available.
Use a new output directory for each capture.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test --workspace --offline --locked --no-fail-fast -- --test-threads=3
cargo build --release --locked --offline -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/release/rivet.exe target/check-log-preview --log
```

The first parallel run timed out in the terminal session test. That test passed alone.
The three-thread run passed 65 app tests, 225 core tests and five probe tests. Six tests were ignored.
The release build used a separate output directory. The app test build emitted a linker directive warning.

## Fixture and checks

The probe creates an isolated repository and configuration. The merge object is 278f6bb7d808dd2f70e9e08009d488f14ab744da.
The merge has a 2001 author date and a 2023 committer date.
The first parent comparison adds feature.txt. The second adds main-only.txt.
The core test gc_204 checks each path list against Git and rejects invalid parent selections.

The probe checks settings across two launches. It compares captured regions for the file list, diff and splitter movement.
It compares HEAD, staged entries, status and unstaged differences before and after the run.
The output directory contains result.json and the window captures.

## Limits

This check covers the dark theme at one scale. It does not certify visual parity or milestone completion.
The merge view selects one parent at a time. It does not show all parent groups together.
## Signed commit and issue hover

The extended Windows probe uses Git 2.56.1.windows.1, the same display scale and a separate temporary repository.
It creates a disposable SSH key and allowed signers file in that directory. Each run therefore produces different commit IDs.
The signed fixture uses the same branch layout. One commit references #42.

```powershell
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/log-signed-03 --log-signed
```

The [record](../samples/log-signed.json) identifies the captured HEAD.
The verification executable had SHA-256 `8B21D0982A7C8B18200409CF8B40D43210817C86D6FA460C640055B02AC833B4`.
Git returned G for the signed commit. Only that row displayed the green verification icon.
The [settings capture](../screenshots/native-ui/log-signed/draft-0.png) shows the delay after one Up key press.
The delay changed from 500 to 750 ms and survived restart.
The [hover capture](../screenshots/native-ui/log-signed/issue.png) shows the local reference on the third row.
The card disappeared on pointer exit. Both preview splitters worked. The repository state checks passed.

The workspace suite passed 298 tests with six ignored.
After the final card styling and metadata change, the release build and signed window probe passed.
The filtered app test command `cargo test -p rebased-app --offline --locked m5_` passed 19 tests with one ignored.

The four signed and verified icons come from `plugins/git4idea/backend/resources/icons`.
The status mapping follows GitCommitSignatureLoader. The verifier uses standard Git programs.
The display test covers SSH. OpenPGP and X.509 signing were not tested end to end.
The card uses loaded commits and cached pull or merge requests. It does not query remote issue trackers.
The probe checks visibility after the delay. It does not measure timing accuracy.
