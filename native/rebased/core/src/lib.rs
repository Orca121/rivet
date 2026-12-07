//! Data models for the M0 GPUI kill-gate slice.
//!
//! This crate has no UI dependency. It holds the four data models that the
//! GPUI surfaces render: a virtual log, a large file view, a line diff and a
//! three-way merge.

pub mod diff;
pub mod file;
pub mod git_compat;
pub mod log;
pub mod merge;

pub use diff::{diff_lines, DiffLine};
pub use file::{LargeFile, SampleFile};
pub use git_compat::{
    detect_object_format, detect_ref_format, detect_repo, host_git_version, init_bare_repo, init_repo, is_bare_repository,
    is_shallow_repository, list_attributes, ls_files, migrate_ref_format, sparse_checkout_list, specialty_available, GitVersion,
    RepoGitFacts,
};
pub use log::{VirtualLog, DEFAULT_LOG_LINES};
pub use merge::{merge, MergeError, MergeHunk, MergeResult, Resolution};
