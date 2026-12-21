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

## Expanded selectors

GPUI Kit 0.13 uses 0.875 rem for menu text. The two selectors now set a local rem size for their content.
The project list puts the name above the path. Each item keeps the full path as its accessible label.
The toolbar measurements stayed unchanged.

Run the command above with a new output directory and append `--menus --settle 12`.
One earlier run found an unresponsive window after five seconds. The cause is unknown.
The [menu manifest](../screenshots/native-ui/selector-menus/toolbar.json) records both themes at 192 DPI.
The project and branch names measured 48 and 40 physical pixels wide in both locations.
The toolbar text measured 19 pixels high. The menu text measured 19 pixels in light mode and 20 in dark mode.
The test allows one pixel of variation in each dimension.

| Theme | Project | Branch | Actions |
|---|---|---|---|
| Light | [Projects](../screenshots/native-ui/selector-menus/log-light-project.png) | [Branches](../screenshots/native-ui/selector-menus/log-light-branch.png) | [Submenu](../screenshots/native-ui/selector-menus/log-light-submenu.png) |
| Dark | [Projects](../screenshots/native-ui/selector-menus/log-dark-project.png) | [Branches](../screenshots/native-ui/selector-menus/log-dark-branch.png) | [Submenu](../screenshots/native-ui/selector-menus/log-dark-submenu.png) |

The probe sent Up and Right to enter the branch submenu. Escape restored the sampled workspace region.
Git reported the same branch, HEAD and clean status. The application tests passed 128 cases and skipped four.
The supplied reference shows only closed selectors. The open menus still need the paired M5 review.
