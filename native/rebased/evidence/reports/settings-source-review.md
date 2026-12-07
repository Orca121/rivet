# Settings matrix source review

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

Static source review only. No settings importer was implemented.

| Matrix ID | Original storage | Source | Notes |
|---|---|---|---|
| SM-001 | `vcs.xml` | `GitSharedSettings.java` | Shared Git settings |
| SM-002 / SM-010 | `window.state.xml` | `WindowManagerImpl.kt` | Frame/layout |
| SM-003 | workspace file | `StoragePathMacros.WORKSPACE_FILE` | Per-project |
| SM-004 / SM-012 | project store / `.idea` | store path macros | Path-level |
| SM-005 | `keymap.xml` + `keymaps/` | `KeymapManagerImpl.kt` | PER_OS |
| SM-006 | `laf.xml` | `LafManagerImpl.kt` | Theme id |
| SM-007 | editor schemes | `platform-resources/src/themes/*Scheme*.xml` | |
| SM-008 | `recentProjects.xml` | `RecentProjectsManagerBase.kt` | |
| SM-009 | `git.xml` | `GitVcsApplicationSettings.java` | |
| SM-011 | `vcs.xml` (`Vcs.Log.App.Settings`) | `VcsLogApplicationSettings.kt` | Log UI properties |
| SM-013 | `vcs.xml` (`Vcs.Log.Settings` / `index`) | `VcsLogSharedSettings.java` | Index switch |
| SM-014 | — | **source gap** | No language-pack module in sparse Rebased layout |
| SM-015 | `github.xml` | `GHPersistentAccounts.kt` | Metadata only |
| SM-016 | `gitlab.xml` | `GitLabPersistentAccounts.kt` | Metadata only |
| SM-017 | `terminal.xml` | `TerminalOptionsProvider.kt` | post_mvp |
| SM-018 | `textmate.xml` | `TextMateUserBundlesSettings.kt` | post_mvp |
| SM-019 | `security.xml` | `SSHConnectionSettings.java` | No secrets in migration files |
