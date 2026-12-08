# Original P4 baseline attempt, 2026-12-08

This report records an attempt to measure the original Rebased product on this
Windows host. It records no P4 number, because the product did not reach the
first screen inside the measured window.

## Product identity

| Item | Value |
|---|---|
| Release | Rebased 1.1.25, published 2026-12-05 |
| Asset | `rebased.win.zip`, 335,898,005 bytes |
| SHA-256 | `da3001b104e28c3a6282763a015ee1a0e6ffecfa02ea3606b59e22c2a6622a82` |
| GitHub asset digest | matches the local SHA-256 |
| Release commit | `0ce83f16ff6762b74d2e46826fe069d7eed38c61` (from the tag) |
| Oracle commit | `578a2c695f5f8696fbc2da4754474493e6e918eb`, 2026-11-27 |
| Runtime | bundled JBR, `product-info.json` build `263.8311.SNAPSHOT` |

The release is 8 days newer than the oracle commit. A report that uses this
release must name both commits.

## Fixture

`evidence/tools/build_fixture.py --commits 2000` made the repository.

| Field | Value |
|---|---|
| Path | `D:/m0-baseline/fixtures/p4-repo` |
| Commits | 2,000 |
| HEAD | `0266c6362185c4194418884c9a9361a82fccf2ab` |
| Tree | `3a2b568675840117485881813020f145cf3ba0e7` |
| Git directory | 666,937 bytes, one pack, 6,000 objects |
| Work tree SHA-256 | `24e614bf66f906494dde7871868eddba79d533f452fcb08fddfec2be96f82636` |
| Git | 2.56.1.windows.1 |

The work tree holds one modified file and one untracked file, so the Changes
view has entries.

## Method

`evidence/tools/probe_original.py` starts the product with the repository path.
It samples the process tree every 10 ms and records every visible top-level
window. The P4 start mark is the first window whose title contains the
repository name. The probe reads working set and private bytes from
`GetProcessMemoryInfo`.

## Result

| Run | Trust prompt, ms | First main window | Peak working set, bytes | Peak private bytes, bytes |
|---|---|---|---|---|
| 1 | 3,388 | absent | 581,103,616 | 503,975,936 |
| 2 | 3,168 | absent | 600,436,736 | 522,993,664 |
| 3 | 2,603 | absent | 638,332,928 | 589,594,624 |

The only titled window in each run was `Trust and Open Project 'p4-repo'?`.
The probe stopped at 40 s. These values are not P4 numbers.

## Blocker

The trust prompt is modal. The app did not show the main frame while the
prompt was open. A seed of `config/options/trusted-paths.xml` with
`Trusted.Paths.Settings.TRUSTED_PATHS` and `Trusted.Paths.TRUSTED_PROJECT_PATHS`
did not suppress the prompt. A real mouse click at the lower right of the
dialog closed it once, but that run did not reach the main frame before the
probe ended.

## Not done

- P4 original number.
- P0 original frame times. The million-commit fixture was not built.
- Windows release build of the Rust app. This host has no `fxc.exe` and no
  Windows SDK.
