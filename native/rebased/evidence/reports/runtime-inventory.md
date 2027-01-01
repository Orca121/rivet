# Windows runtime inventory

On 2026-12-13 two separate temporary profiles produced identical JSON with Rebased 1.1.24, build 263.7307.SNAPSHOT.
The [original P4 executable](original-p4-2026-12-11.md) matched the recorded SHA-256.
The unmodified output SHA-256 was `B2B04ED662B3E7D3DF3754EFBEB01D2230BE9263B14368CC19F2C0DA2CBDB267`.
The probe runs in the original JBR. It does not ship with the Rust application.

Run from native/rebased with the installed Windows product and an existing target directory.

```powershell
python evidence/tools/inventory/collect.py D:/software/detachhead/Rebased target/profiles.json
python evidence/tools/inventory/collect.py D:/software/detachhead/Rebased target/repeat.json
Get-FileHash target/profiles.json,target/repeat.json
python evidence/tools/inventory/index_registry.py target/profiles.json ../../docs/rust-migration/FEATURE_INVENTORY.json 2026-12-13
python -B evidence/tools/inventory/test_registry.py
```

Both collection runs exited successfully. Both snapshot tests passed.
The [inventory](../../../../docs/rust-migration/FEATURE_INVENTORY.json) has 4,258 pending records.

| Registry | Count |
|---|---:|
| Loaded bundled plugins | 18 |
| Enabled content modules | 472 |
| Application and default project extension points | 1,322 and 73 |
| Application and default project settings registrations | 34 and 25 |
| Tool window registrations | 10 |
| Actions and groups | 1,654 and 650 |

The active keymap was `$default`. It assigned shortcuts to 647 entries. No action lookup failed.
Both Project factories remain in the inventory. Registration alone cannot establish visibility.
The class plugin identifies the implementation class owner. A different plugin can register a shared action class.
Children came from a null action event. Anonymous children use class names. The temporary probe adds one application starter registration.

Scope labels are preliminary. The generator uses plugin ownership and names. It assigns no exclusions.
Review each row against the feature matrix before changing its status.
The historical empty-items check applied only to the static seed.
[Six Git project states](m0-project-context.md) add ordered settings paths, tool windows, toolbar presentations and shortcuts.
Other dynamic groups, context overrides, services, OS integration and behavior after each action remain open.
The default project has no repository. No fixture or performance measurement was involved.
