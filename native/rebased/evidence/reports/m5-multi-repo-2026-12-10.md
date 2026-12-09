# M5 multi-repository combined log

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64.

## Scope

The Multi surface reads a combined log from up to three recent repositories.
It does not keep the three repositories open at the same time. Each load opens
a session per repository and drops it after the merge.

This delivers the `combined Log` part of scenario S7. S7 also requires three
open worktrees, a peak under 240 MB, and state retention when one repository
closes. Those parts do not run here, so S7 is not passed.

## Merge

| Item | Value |
|---|---|
| Source | `RepositorySession::log`, one page per repository |
| Page size | 50 commits |
| Result limit | 200 commits |
| Order | Author time, newest first |
| Buffer | One page per repository |
| Time parse | Strict ISO 8601, with a timezone offset |
| Cancel | A cancel token stops the merge |

A repository page refills only when its buffer is empty. The merge takes the
newest buffered commit each round, so memory is the page size times the
repository count plus the result.

## UI

| Key | Action |
|---|---|
| `w` | Open the Multi surface |
| Up/Down | Select a recent repository |
| Space | Add or remove it; at most three |
| Enter | Read the combined log |
| Esc | Return to Status |

The toolbar has a `Multi` button. The left column lists the recent
repositories. The right column shows the merged commits with the repository
name, the short object ID, the subject and the author.

## Evidence

```
cargo test -p rebased-core --lib
test result: ok. 170 passed; 0 failed

cargo test -p rebased-app
test result: ok. 4 passed; 0 failed

cargo fmt --check
clean
```

New tests:

- `merge_orders_three_repositories_by_time`
- `empty_and_invalid_inputs`
- `iso_timezones_are_normalized`

The tests create three repositories with fixed commit dates and exercise a
page size of one.

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-multi-selected.png` | `w`, then Space on each of three recent repositories |
| `evidence/screenshots/m5-multi-log.png` | Enter: three commits from three repositories, newest first |

## Limits

- No memory measurement. The 240 MB S7 peak is unverified.
- No persistent session per repository. A load opens the sessions again.
- The author time, not the commit time, sets the order.
- A repository with a missing or broken Git executable fails the whole load.
- The result is capped at 200 commits; paging beyond that is absent.
