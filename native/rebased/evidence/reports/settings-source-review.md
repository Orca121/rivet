# Settings matrix source review

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

Static source review only. No settings importer was implemented.

| Matrix ID | Original storage | Source | Notes |
|---|---|---|---|
| SM-001 | `vcs.xml` | `GitSharedSettings.java` | Shared Git settings |
| SM-002 / SM-010 | `window.state.xml` | `WindowManagerImpl.kt` (`WindowManager`) | Frame/layout; roaming disabled |
| SM-003 | workspace file | `StoragePathMacros.WORKSPACE_FILE` (e.g. `Git.Pull.Settings`) | Per-project |
| SM-004 / SM-012 | project store / `.idea` | project store path macros / `.idea` | Path-level review |
| SM-005 | `keymap.xml` + `keymaps/` | `KeymapManagerImpl.kt`; bundled `plugins/keymaps/` | PER_OS roaming |
| SM-006 | `laf.xml` | `LafManagerImpl.kt`; `platform-resources/src/themes/` | Theme id; token map open |
| SM-007 | editor schemes | `platform-resources/src/themes/*Scheme*.xml` | Token map open |
| SM-008 | `recentProjects.xml` | `RecentProjectsManagerBase.kt` | Roaming disabled |
| SM-009 | `git.xml` | `GitVcsApplicationSettings.java` | Roaming disabled |
| SM-015 | `github.xml` | `GHPersistentAccounts.kt` | Metadata only; no secrets |
| SM-016 | `gitlab.xml` | `GitLabPersistentAccounts.kt` | Metadata only; no secrets |
| SM-017 | `terminal.xml` | `TerminalOptionsProvider.kt` | post_mvp |
| SM-018 | `textmate.xml` | `TextMateUserBundlesSettings.kt` | post_mvp |
| SM-019 | `security.xml` | `SSHConnectionSettings.java` | No secrets in migration files |

Still open: SM-011 (Log location switch), SM-013 (index switch), SM-014 (language packs).
