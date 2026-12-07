//! Data models for the M0 GPUI kill-gate slice and the M1 read session.
//!
//! This crate has no UI dependency. It holds the four data models that the
//! GPUI surfaces render: a virtual log, a large file view, a line diff and a
//! three-way merge. It also holds a read-only Git repository session over the
//! `git-cli` adapter.

pub mod diff;
pub mod file;
pub mod git_compat;
pub mod log;
pub mod merge;
pub mod repo;

pub use diff::{diff_lines, DiffLine};
pub use file::{LargeFile, SampleFile};
pub use git_compat::{
    alternates_file, detect_alternates, detect_fsmonitor, detect_object_format, detect_partial_clone, detect_ref_format, detect_repo,
    host_git_version, init_bare_repo, init_repo, is_bare_repository, is_shallow_repository, list_attributes, list_remotes, list_submodules,
    list_worktrees, ls_files, migrate_ref_format, replace_refs, sparse_checkout_list, specialty_available, submodule_status, GitVersion,
    PartialCloneFacts, RemoteUrl, ReplaceRef, RepoGitFacts, SubmoduleInfo, SubmoduleStatus, WorktreeEntry,
};
pub use log::{VirtualLog, DEFAULT_LOG_LINES};
pub use merge::{merge, MergeError, MergeHunk, MergeResult, Resolution};
pub use repo::{CommitDetail, CommitSummary, RepoDiff, RepoDiffLine, RepoError, RepositorySession, StatusEntry};
