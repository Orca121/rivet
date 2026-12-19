# Rivet desktop design

Open [rivet.pen](rivet.pen) in pen.dev. Keep [logo.png](logo.png) beside it.
The logo comes from the 256 px output of `native/rebased/app/build.rs`.

## Screens

| Frame | Preview | Reference | Logical size |
| --- | --- | --- | --- |
| 01 | [Settings, Version Control, Log](previews/V2aO7u.png) | [Rebased settings](../native/rebased/evidence/screenshots/original-ui/11-settings.png), dialog origin (276, 76) | 888 × 695 |
| 02 | [Commit and Git Log](previews/MTxHg.png) | [Rebased status](../native/rebased/evidence/screenshots/original-ui/02-status.png) | 1440 × 852 |
| 03 | [Project and editor](previews/J2A3K5.png) | Rivet project fixture, expanded src folder, main.rs selected | 1440 × 852 |

The [reference capture](../native/rebased/evidence/reports/original-ui-parity-2026-12-11.md) uses Rebased 1.1.24 on Windows at 200% scaling.
The Project frame needs a matching original capture. Its path is sample text.
The design uses Open Sans at 12.4 for the Windows UI approximation and JetBrains Mono at 13 for code.
Keep the system UI font in the application. Some icon shapes differ from the reference.

## Measurements

Use logical pixels in GPUI. The PNG files use two image pixels per logical pixel.

| Element | Measurement |
| --- | --- |
| Settings navigation | 216 wide in the Log view, 25 per row |
| Form | 16 square checkboxes, 29 between regular row centers |
| Dialog buttons | 72 × 28 with 12 between buttons |
| Changes and Project trees | 24 per row |
| Commit pane | 360 including borders |
| Git Log | 26 per row, 1.5 for the graph line |

The reusable controls sit above the screens. The Project screen also uses the toolbar, tool stripe and Log tab from frame 02.
Edit the shared controls first. Check the references after changing a component.

## Verification

Export the three screen frames as PNG at scale 2 into `design/previews`. Keep the pen.dev node IDs as file names.
Run `python -B design/verify.py` with Python 3.10 or later and Pillow.
After a deliberate variable change, run `python -B design/verify.py --tokens` to refresh [tokens.json](tokens.json).

The check reads the saved document, checks component references and compares selected color runs against the two original screenshots.
It checks sizes and exports for all three screens. It cannot verify font rasterization, keyboard focus, drag behavior or a running GPUI build.
