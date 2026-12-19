# File and issue settings on Windows

The [fixture](../samples/project-tabs/project-sample.manifest.json) ran in an isolated workspace at 192 DPI with a 2880 × 1704 client area.
The [probe results](../samples/settings-files.json) show eight options across five pages after restart.

| Page | Check |
| --- | --- |
| [File Types](../screenshots/settings-files/file-types.png) | Search by exact page name. Hide *.dat and *.bak files. |
| [Scopes](../screenshots/settings-files/scopes.png) | Limit Search Everywhere to src/* and *.md. |
| [File Encodings](../screenshots/settings-files/encodings.png) | Create UTF-8 files with a byte order mark. |
| [File and Code Templates](../screenshots/settings-files/file-and-code.png) | Enable Markdown headings and CRLF. |
| [Issue Navigation](../screenshots/settings-files/issue-navigation.png) | Turn off the three reference types without opening a browser. |

The probe created [Example.md](../screenshots/settings-files/created.png) from Project and compared all bytes with the expected content.
HEAD, the index and tracked changes were unchanged.
The first run timed out during window capture. A fresh run passed both launches.
No external links were opened. The rules cover local issue previews and the configured GitHub or GitLab remote.
The M5 filter passed 51 tests with one ignored. No other platform was tested.
The release SHA-256 was 902BD9DE7C2019BA886F77F4E29461A6BD44830D31C62B821EB7562612BEBF6D.

Use the [workspace build instructions](settings-workspace.md) and a fresh output directory.

```powershell
cargo test --offline --locked -p rebased-app -p rebased-core m5_ -- --test-threads=3
python -B evidence/tools/probe_settings.py target/verify/release/rivet.exe target/settings-files-check --files
```
