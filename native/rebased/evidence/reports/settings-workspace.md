# Workspace preferences on Windows

The [test fixture](../samples/project-tabs/project-sample.manifest.json) used a private repository and a local settings file.
The [probe](../tools/probe_settings.py) used window messages at 192 DPI in a 2880 × 1704 client area.
The [record](../samples/settings-workspace.json) covers 12 changes across six pages.

| Page after restart | Checks |
| --- | --- |
| [Terminal](../screenshots/settings-workspace/terminal.png) | PowerShell, scrolling on input and block cursor |
| [Notifications](../screenshots/settings-workspace/notifications.png) | Error badge and status bar messages |
| [Confirmation](../screenshots/settings-workspace/confirmation.png) | Stash and shelf removal prompts |
| [Shelf](../screenshots/settings-workspace/shelf.png) | Keep changes and stage after unshelving |
| [GitHub](../screenshots/settings-workspace/github.png) | Open requests and diff preview |
| [GitLab](../screenshots/settings-workspace/gitlab.png) | Closed requests |

The probe checked for early writes, applied the draft, cancelled a later edit and restarted the application.
The work tree, HEAD and index did not change.
It did not sign in, run a remote review or test another platform.
The app suite passed 83 tests with four ignored. The M5 core filter passed 14 tests.
The release SHA-256 was 8C3C7512DFF370E4C15B7461EEB286C5D7DEE4641D4494DCCB2ED47B648DE6CB.

## Reproduce

Run in native/rebased with a fresh output directory and a Windows SDK shader compiler.
The local binary name is rivet.exe. The package default is rebased-app.exe.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo test --offline --locked -p rebased-core --lib m5_ -- --test-threads=3
cargo test --offline --locked -p rebased-app -- --test-threads=3
cargo build --release --locked --offline --target-dir target/verify -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/workspace-settings-check --workspace
```
