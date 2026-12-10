# M5 Git enhancements: cherry-pick, revert and tags

Date: 2026-12-10 (Asia/Shanghai).
Host: Windows 11, x64.

## Core

| API | Git command |
|---|---|
| `cherry_pick` | `git cherry-pick --no-edit <oid>` |
| `revert_commit` | `git revert --no-edit <oid>` |
| `abort_cherry_pick` | `git cherry-pick --abort` |
| `abort_revert` | `git revert --abort` |
| `list_tags` | `for-each-ref refs/tags` with name, short OID and subject |
| `create_tag` | `git tag <name> [target]` |
| `delete_tag` | `git tag -d <name>` |

The object ID must be 4 to 64 hex digits. A tag name cannot be empty, start
with `-`, contain whitespace, `..`, `~ ^ : ? * [ \`, or end with `.` or `/`.
The tag target cannot be empty or start with `-`.

## UI

| Surface | Key | Action |
|---|---|---|
| Commit log | `p` | Cherry-pick the selected commit |
| Commit log | `r` | Revert the selected commit; other surfaces keep `r` for Rebase |
| Tags | `t` | Open Tags |
| Tags | `n` | Create a tag at HEAD |
| Tags | `d` | Delete the selected tag |
| Tags | Up/Down | Select a tag |
| Tags | Esc | Return |

The second toolbar row has a `Tags` button. `t` on the write-diff surface
keeps the existing mode toggle; other surfaces open Tags.

## Evidence

```
cargo test -p rebased-core --lib
test result: ok. 189 passed; 0 failed

cargo test -p rebased-app
test result: ok. 4 passed; 0 failed
```

New tests:

- `cherry_pick_applies_a_commit_from_another_branch`
- `revert_commit_restores_the_previous_content`
- `cherry_pick_conflict_can_be_aborted`
- `tags_are_listed_created_and_deleted`

The UI check used a scratch repository with two commits:

| Screenshot | Action |
|---|---|
| `evidence/screenshots/m5-tags.png` | `t`, `n`, type `v1`, Enter: the tag row appears |
| `evidence/screenshots/m5-revert.png` | `2`, `r`: a `Revert "second"` commit appears and its diff is shown |

After the checks, `git tag` is empty and `git log` shows the revert commit.

## Limits

- Conflicts are reported in the note, but the abort functions are not bound
  to a key yet.
- Tags are lightweight only. There is no annotated or signed tag, and no
  `git push --tags`.
- The cherry-pick key uses the selected commit from the loaded log; a commit
  outside the loaded page is not reachable.
- Revert uses the default message with `--no-edit`.
