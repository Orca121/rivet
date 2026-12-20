# Project image viewer and image colors on Windows

Project tabs open static PNG, JPEG and BMP images through GPUI. The file reader rejects links and paths outside the work tree.
Headers must fit the initial 1 MiB preview. The file limit is 8 MiB.
Each side must fit 4096 pixels. The pixel count must fit 4,194,304 pixels.
The application decodes in the background. The tab cache retains up to 32 MiB of decoded pixels.
That bound excludes temporary buffers, concurrent decoders, GPU storage and the rest of the process.

The toolbar follows the original order in `images/resources/META-INF/plugin.xml`.
The chessboard icons come from `images/resources/org/intellij/images/icons/expui`.
Other image icons come from `platform/icons/src/expui/image`. The source files carry Apache 2.0 notices.
The zoom ratios follow ImageZoomModel. The smart size follows ZoomOptions.
The two chessboard cells use distinct color keys so each can change independently.

## Reproduce

Use `../samples/project-tabs/project-sample.manifest.json` and set REBASED_FRAME to the Windows frame helper.
Use a fresh output directory. The probe adds untracked PNG, JPEG and BMP samples to its temporary working directory.
The samples include the Rivet logo, a truncated PNG, a JPEG from platform tests and three 2048 by 2048 indexed bitmaps.

```text
cargo fmt --check
cargo build --locked --offline --release -p rebased-app -j 4
python evidence/tools/probe_settings.py target/verify/release/rivet.exe target/images-check --images
```

## Results

- The Windows release build and format check passed. See `../samples/images-windows.json` for the executable digest and pixel counts.
- Applying the background changed the preview and the open image. Both cell colors and the grid color reached the viewer.
- Grid lines stayed hidden at 200 percent. The probe detected them at 400 percent.
- The image moved during a drag. Actual Size and Fit restored the initial pixels for the logo.
- The second process restored both toggles. A truncated PNG cleared the old preview.
- The JPEG occupied 800 by 800 device pixels at 200 percent display scale. Returning to the PNG restored the initial view.
- The first large bitmap kept its actual size after opening two other large bitmaps.
- Sample bytes, HEAD, index, status and tracked changes stayed unchanged.
- The Windows workspace passed 382 tests. Six were ignored. Run the locked offline workspace tests with three test threads.
- The application test binary omitted debug symbols. Windows reserved-name diagnostics were expected in the Git compatibility checks.
- `probe_project_edit.py` passed the text edit, save conflict, close guard, tab reorder and scratch checks.
- `probe_project.py` passed the light-theme tree, resizing, scrolling and file switching checks.

## Limits

This is a Rivet-only functional check. Paired runs are pending for the final M5 review.
Other platforms, animated formats, huge images and overall peak memory remain unverified.
SVG keeps the text editor. Unsupported binary formats keep the binary description.
