# Rivet work remaining through M5

Windows review on dev, 27 December 2026. The [guide](../../../../rewrite-guide.md) defines each exit condition.
The [initial matrix](../../../../docs/rust-migration/M0.md) lists 19 MVP rows, 20 post-MVP rows and 54 inventory rows.
Its initial status values predate the current implementation. The [runtime export](runtime-inventory.md) counts registrations, including extension points.
Neither count measures completed workflows.

## Open checks by milestone

| Stage | Work to close |
| --- | --- |
| M0 | [Five Windows workspace views](m0-windows-views.md) passed at native 192 DPI and virtualized 96 DPI. [Six Rebased states](m0-project-context.md) cover a local project. Review other registration contexts and native 96 DPI. Memory and process checks are on hold. |
| M1 | Check both Log placements, focus, scrolling, filters and read results against Rebased. [Divider checks](pane-restore.md) cover Rivet at one scale. |
| M2 | Measure frame time, paging, refresh, large diffs and memory. The [million-row check](native-review-2026-12-13.md) verified selected rows only. |
| M3 | Check signed operations, hooks, credentials, SSH and binary conflicts. Compare Git state and P7/P8. See [recovery](git-recovery.md). |
| M4 | Complete migration, OS integration, restart, failure recovery and the MVP regression matrix. See the [Windows audit](native-review-2026-12-13.md). |
| M5 | Finish the workflows below and remaining inventory. Run P9, P11 and P12. Complete the [paired desktop review](../../../../docs/rust-migration/UI-PLAN.md). |

## Twenty post-MVP rows with an implementation path

These rows still require behavioral checks and may need more implementation. This review does not grant parity.

| ID | Current evidence or entry point | Open example |
| --- | --- | --- |
| POST-001, 002 | [GitHub](../../app/src/github.rs) and [GitLab](../../app/src/gitlab.rs) | Verify account, review and write workflows on authorized test projects. |
| POST-003 | [Terminal](../../app/src/terminal.rs) | Exercise IME, full-screen input and sustained output. |
| POST-004 | [Search Everywhere](search-everywhere.md) and [index](../../core/src/text_index.rs) | Compare indexing on and off, refresh and cancellation. |
| POST-005 | [History import](../../app/src/idea_import.rs) | Verify renamed paths, deleted children, retention and rollback across real stores. |
| POST-006, 008 | [Stash and Shelf](../../core/src/write_ops.rs) | Compare conflicts, stale selections and recovery. |
| POST-007 | [Interactive rebase](interactive-rebase.md), [successive conflicts](interactive-rebase.md#two-successive-conflicts) and [Reword](rebase-reword.md) | Compare merge behavior and message editing with Rebased. |
| POST-009, 010 | [Blame and file history](../../app/src/main.rs) | Compare renames, selections and navigation. |
| POST-011, 012, 013 | [Tags, cherry-pick and revert](m5-git-enhancements-2026-12-10.md) | Compare refs, worktree, index and UI after success or interruption. |
| POST-014 | [Git Reset](git-reset.md) | Compare all four modes with Rebased. Check large trees and multi-root behavior. |
| POST-015 | [Named changelists](named-changelists.md) | Compare list membership, active list behavior and commit selection with Rebased. |
| POST-016 | [Create and apply patches](external-patches.md) | Compare file selection, formats, path mapping, conflicts and preview behavior with Rebased. |
| POST-017 | [Working tree rollback](worktree-rollback.md) | Compare selection, file scope, line endings and recovery with Rebased. |
| POST-018 | [Git file actions](git-file-actions.md) | Check nested ignore rule precedence, multi-selection, links and menu behavior against Rebased. |
| POST-019 | [Commit dialog and tool window](commit-dialog.md) | Compare keyboard focus, Diff navigation, amend, and push review with Rebased. |
| POST-020 | [Multi-repository Git Log](log-roots.md) and [branch and tag creation](log-references.md) | Check other write actions, S7 memory use and linked worktree behavior. |

Other visible surfaces also need checks, including [accessibility](settings-vision.md), Project, Welcome, Bookmarks and viewers.
The [baseline debt](../../../../docs/rust-migration/BASELINE_DEBT.md) distinguishes historical samples from pending comparisons.
