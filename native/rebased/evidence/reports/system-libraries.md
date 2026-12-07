# Build scripts and system libraries

cargo-deny and cargo-about read crate metadata. They do not read the C
libraries that a `-sys` crate links. This file maps the sys crates in the
`gpui 0.2.2` closure to their system libraries. It comes from the published
gpui manifest and `Cargo.lock`. It is a manifest review, not a live scan.

## Windows, this machine, x86_64-pc-windows-gnu

- `windows`, `windows-core`, `windows-numerics`, `windows-registry`: Win32,
  Direct2D, DirectWrite and DXGI. GPUI uses these for the Windows renderer.
- `embed-resource`: a build dependency. It embeds the DPI-awareness manifest
  that the `windows-manifest` feature enables. This supports the 100, 150 and
  200 percent scaling evidence.
- No external C library is needed. The MinGW import libraries link the OS
  libraries.

## Linux, untested

- `wayland-backend`, `wayland-client`, `wayland-protocols`: libwayland.
- `x11rb`, `as-raw-xcb-connection`, `xkbcommon`, `zed-xim`: libX11, libxcb
  and libxkbcommon.
- `zed-font-kit` with `source-fontconfig-dlopen`: a runtime `dlopen` of
  libfontconfig and FreeType. FreeType has a dual FTL or GPLv2 licence. This
  is the main `zed-industries/zed#55470` risk. Confirm the FTL option.
- `cosmic-text`, `blade-graphics`, `ashpd`: text shaping, Vulkan and D-Bus.
- `scap`, `oo7`: screen capture and the desktop secret service.

## macOS, untested

- `cocoa`, `cocoa-foundation`, `core-foundation`, `core-graphics`,
  `core-text`, `metal`, `objc`, `objc2`: the Apple system frameworks.
- `zed-font-kit`: CoreText fonts.
- `bindgen`, `cbindgen`, `naga`: build dependencies for the Metal shader
  build.

## Build scripts

`dependency-list.txt` lists every crate. A crate with a `build.rs` file is a
build script. Known build-script crates in this closure include
`embed-resource`, `bindgen`, `cbindgen`, `naga`, `serde`, `thiserror`,
`proc-macro2`, `syn` and the `-sys` crates. This list is not complete.
Run `cargo tree -e build` on the connected machine and record the full list.

## Status

No Linux or macOS system library was inspected on this machine. Both
platforms are untested. The Windows mapping is from the manifests.
