# M6 Windows release build and preview package, 2026-12-11

The Windows x86_64 release build now succeeds on this host. This does not
unblock the M6 decision: the package is unsigned and has no installer, update
feed or rollback drill.

## fxc discovery

`fxc.exe` is installed under `D:\Windows Kits\10\bin\10.0.26100.0\x64\`.
GPUI 0.2.2 first looks for `C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\fxc.exe`
and then for `fxc.exe` on `PATH`. The SDK is on `D:` here, so the build sets:

```cmd
set GPUI_FXC_PATH=D:\Windows Kits\10\bin\10.0.26100.0\x64\fxc.exe
```

The binary reports Direct3D Shader Compiler 10.1.

## Build

```cmd
cd /d D:\repository\rivet\native\rebased
cargo build --release -p rebased-app
```

Result: success in 17m 32s. The binary is
`target\release\rebased-app.exe`, 34 MB. The only warning is a
future-incompatibility note for `proc-macro-error2 2.0.1`.

## Smoke test

The release binary opened `C:\Users\patri\AppData\Local\Temp\rivet-pr-check`
and showed Status, GitHub and GitLab in the toolbar. Screenshot:
`evidence/screenshots/m6-release-app.png`.

## Preview package

```cmd
powershell -ExecutionPolicy Bypass -File scripts\package-preview.ps1 -Configuration release
```

| Field | Value |
|---|---|
| Archive | `target\rebased-preview-release.zip` |
| Bytes | 11,484,191 |
| SHA-256 | `D6E81977B694AE3728FC05E6D46ACA7F8E0DE143D7B71FB11B8D48C8780390A9` |
| Configuration | release |
| Signed | no |
| Installer | no |
| Update feed | no |

## Still blocked for M6

- Installer and code signing.
- Windows aarch64, Linux and macOS packages.
- Update feed and rollback drill.
- Security and fuzz run.
- Release-build long-run and memory evidence.
