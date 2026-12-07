# Local history format and licence review

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

This is an M0 risk review. It is not an implementation of local history.

## Sources read

- `platform/lvcs-impl/src/com/intellij/history/core/PersistentChangeListStorage.kt`
- `platform/lvcs-impl/src/com/intellij/history/core/ChangeListStorage.java`
- `platform/lvcs-impl/src/com/intellij/history/core/LocalHistoryStorage.java`
- `platform/lvcs-impl/src/com/intellij/history/core/LocalHistoryRecordsTable.java`
- `platform/lvcs-impl/src/com/intellij/history/core/DataStreamUtil.java`
- `plugins/git4idea/localHistory/resources/intellij.vcs.git.localHistory.xml`
- `LICENSE.txt`, `NOTICE.txt`

## Format

| Item | Value |
|---|---|
| Storage file basename | `changes` under a Local History storage directory |
| Change-list logical version | `7` |
| Records table impl version | `4` |
| Record linkage | doubly linked list (`prev` / `next`) plus per-record timestamp |
| Rebuild triggers | logical version mismatch, or VFS creation timestamp mismatch |

## Semantics

| Operation | Behaviour |
|---|---|
| read | `iterate()` walks backward from the last record through storage blocks |
| append | `writeNextSet` → optional in-memory queue → serialize `ChangeSet` into a new record |
| purge | deletes obsolete records by age / activity interval |
| export | no dedicated export API; migration must copy via iterate/streams |
| rollback of migration | keep original store immutable; write a separate store after copy+verify (guide §7.8) |

## Licence

LVCS implementation files declare Apache-2.0. The repository `LICENSE.txt` is JetBrains Open-Source Build Terms v1.3 applying to the open-source build whose underlying OSS is Apache-2.0. `NOTICE.txt` attributes IntelliJ IDEA code to JetBrains s.r.o.

## Open gap

Guide §7.8 requires covering Rebased’s rule that every non-binary file is versioned. The platform filter path is project/versioned-index based (`IdeaGateway`). The Rebased-specific override still needs an explicit source citation after that path is sparse-checked out. Marked `partial` in `M0.md`.
