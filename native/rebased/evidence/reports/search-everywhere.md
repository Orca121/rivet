# Search Everywhere on Windows

[Original reference](../screenshots/original-ui/10-search-everywhere.png) and [Rivet overlay](../screenshots/search-everywhere/all.png).
The dark-theme test ran at 192 DPI with a 2880 × 1704 client area. Git was 2.56.1.windows.1.
The [fixture manifest](../samples/project-tabs/project-sample.manifest.json) describes the starting tree and file hashes.
Each run used a fresh repository and a private settings file.

## Reproduce

From native/rebased, use the Windows SDK shader compiler and fresh output directories.
The executable name comes from a local override.

```powershell
$env:GIT_OPTIONAL_LOCKS='0'
cargo fmt --check
cargo test -p rebased-core -p rebased-app --offline --locked -- --test-threads=3
cargo build --release --locked --offline --target-dir target/verify -p rebased-app -j 4
cargo build --locked --offline --manifest-path evidence/tools/windows-frame/Cargo.toml --target-dir target/frame
$env:REBASED_FRAME=(Resolve-Path target/frame/debug/rebased-frame.exe).Path
python -B evidence/tools/probe_search.py target/verify/release/rivet.exe target/search-indexed --indexed
python -B evidence/tools/probe_search.py target/verify/release/rivet.exe target/search-unindexed
```

Formatting and release compilation passed. The executable SHA-256 was 425E00DD04F6863AEE73A771D9D734427D8A9FBB0CCDBF2A8D04722F2A2BCCCE.
The suites passed 308 tests with six ignored. The Windows test linker reported a corrupt .drectve section.
The Windows reserved-name test expected file creation failures and passed.

## Scope

The [indexed run](../samples/search-indexed.json) built the persistent index and found [the main function](../screenshots/search-everywhere/symbols.png).
The [unindexed run](../samples/search-unindexed.json) used Git and checked that no text index directory appeared.
Both runs switched tabs with Tab and opened main.rs with Enter.
The [text match](../screenshots/search-everywhere/text.png) for `Line 158` points to line 163 because the fixture has a four-line preamble and starts at zero.
The probe typed a prefix, searched for [Settings](../screenshots/search-everywhere/action.png), pressed Escape and typed the second part.
It verified the original bytes before Save and the exact combined edit after Save. HEAD and the Git index were unchanged.

The All tab searches names and actions. Text searches file contents separately.
The Symbols tab currently covers indexed Rust declarations. Search scopes cover tracked files.
See the [right editor group checks](search-split.md) for split behavior.
Non-project sources and the full original action catalog remain open.
The probe uses window messages. Physical shortcuts, IME composition, other platforms and P12 performance remain unverified.
