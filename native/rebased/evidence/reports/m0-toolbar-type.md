# Project and branch labels on Windows

The compact GPUI button sizes its own content. The selector now applies the UI font directly to its text.
The Windows default uses Microsoft YaHei UI at 12 logical pixels. Custom UI settings still apply.
The toolbar uses 40 logical pixels. The project badge uses 16.

The supplied reference and previous Rivet screenshots measured 2880 by 1704 pixels.
The table gives inclusive pixel bounds from the top left at 192 DPI.

| Text | Reference | Previous Rivet | Current Rivet, both themes |
|---|---|---|---|
| rivet | 240,31 to 287,49 | 240,34 to 281,50 | 240,31 to 287,49 |
| dev | 583,31 to 622,49 | 585,34 to 619,50 | 583,31 to 622,49 |

Run from native/rebased with a new output directory.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_toolbar.py target/verify/release/rivet.exe target/toolbar-check
```

The probe creates a temporary repository with one empty commit on dev.
The [manifest](../screenshots/native-ui/toolbar-type/toolbar.json) records the Git version, fixture HEAD, executable hash and dimensions.
See the [light](../screenshots/native-ui/toolbar-type/log-light.png) and [dark](../screenshots/native-ui/toolbar-type/log-dark.png) captures.
The probe allows two pixels per edge. The recorded edges matched exactly.
The application tests passed 128 cases and skipped four. Formatting passed.

These measurements do not identify the original font file or establish full toolbar parity.
The original screenshot uses a different header background and project icon. Other DPI settings remain untested.
