# Licence closure review

Status: Dependency review PASS on Linux for the current pin (2026-12-07 Asia/Shanghai). M0 overall remains PARTIAL for other kill gates. `cargo deny 0.22.3` passes advisories, bans, licenses and sources after a targeted `cargo update -p serde_json` (1.0.154 → 1.0.157), authorized on this date. The `gpui = "=0.2.2"` pin is unchanged. Parent of the serde commit: `e48559c379631a1cac5d8f43e6351b35ec4a1fc2`.

The Windows-era PASS note below is historical. The full Linux deny output is
in `cargo-deny-linux.txt`. `cargo-about.html` was last regenerated earlier
on 2026-12-07 after adding `MPL-2.0` to `about.toml`; it was not regenerated
for this `serde_json` bump.

| Check | Linux result 2026-12-07 |
|---|---|
| advisories | ok — serde_json 1.0.157 clears RUSTSEC-2026-0650 |
| bans | ok (duplicate versions warn) |
| sources | ok |
| licenses | ok with MPL-2.0 allow |
| cargo-about HTML | generated earlier the same day; not regenerated for 1.0.157 |

## Historical Windows note

## Crate list

`Cargo.lock` holds 713 packages. The lock is the pin. No package has a git source.

`gpui` resolves to one version, `0.2.2`, with checksum `979b45cfa6ec723b6f42330915a1b3769b930d02b2d505f9697f8ca602bee707`.

All 713 manifests are now extracted. `licence-inventory-raw.txt` holds the earlier partial pass and stays as history.

## Licence findings

The report rejects three crates. All three reach the build through `gpui`:

| Crate | Licence | Path | Ships in the binary |
|---|---|---|---|
| `cbindgen 0.28.0` | `MPL-2.0` | build dependency of `gpui` | no |
| `dwrote 0.11.5` | `MPL-2.0` | `zed-font-kit` → `gpui` | yes |
| `option-ext 0.2.0` | `MPL-2.0` | `dirs` → `zed-font-kit` → `gpui` | yes |

`MPL-2.0` is a file-level copyleft licence. It was not in the strict allow list of `deny.toml`. The project approved it on 2026-12-07, because `dwrote` and `option-ext` reach the binary through `zed-font-kit`, which `gpui` needs for font discovery. `cbindgen` is a build tool, so its code does not enter the binary. The decision is recorded in `deny.toml` and in `HOW_TO_REVIEW.md`.

## Copyleft expressions

Two crates offer a GPL or LGPL option:

- `self_cell 1.3.0`: `Apache-2.0 OR GPL-2.0-only`. Choose Apache-2.0.
- `r-efi 6.0.0`: `MIT OR Apache-2.0 OR LGPL-2.1-or-later`. Choose MIT.

Both offer a permissive alternative. `cargo deny check` accepts them, because one branch of each expression is allowed. The product stays Apache-2.0 compatible. Rescan the whole tree after every GPUI upgrade.

`deny.toml` allows `Unicode-DFS-2016`, but no crate uses it now. The check reports the unused allowance as a warning. Remove the entry or leave it as history.

## Bans

`multiple-versions = "warn"`. The lock holds duplicate versions for many crates, including `ashpd`, `cocoa`, `core-foundation`, `digest` and `windows`. The report lists them; none blocks the gate.

## GPUI forks

The published `gpui 0.2.2` manifest replaces the upstream git forks with crates.io packages:

- `zed-font-kit 0.14.1-zed`, with `source-fontconfig-dlopen`
- `zed-xim 0.4.0-zed`

They are registry packages, not git sources. The licence scan covers them. See `system-libraries.md` for the C libraries they load.

## Build scripts and system libraries

`cargo-deny` and `cargo-about` read crate metadata. They do not read the C libraries that a `-sys` crate links. `system-libraries.md` maps those libraries and names the build-script crates.

## Commands

Run from `native/rebased/`:

- `cargo deny check` writes to `evidence/reports/cargo-deny.txt`.
- `cargo about generate -o evidence/reports/cargo-about.html about.hbs` is not run yet.
- `cargo tree -e features > evidence/reports/dependency-tree.txt` needs the full fetch and is not run yet.
