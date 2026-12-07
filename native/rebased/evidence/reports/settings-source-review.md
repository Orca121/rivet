# Settings matrix source review (partial)

Date: 2026-12-07 (Asia/Shanghai).

Oracle commit: `578a2c695f5f8696fbc2da4754474493e6e918eb`.

Static source review only. No settings importer was implemented.

| Matrix ID | Original storage | Source | Notes |
|---|---|---|---|
| SM-001 | `vcs.xml` | `GitSharedSettings.java` (`@State` / `@Storage("vcs.xml")`) | Shared Git settings component |
| SM-009 | `git.xml` | `GitVcsApplicationSettings.java` (`Git.Application.Settings`, roaming disabled) | Path to Git, annotate options, credential helper, staging UI flags |
| SM-019 | `security.xml` | `SSHConnectionSettings.java` (roaming disabled) | SSH connection metadata; secrets must not enter migration files |

Other SM rows remain `not_started` / `unconfirmed` until their original files are sparse-checked out and read.
