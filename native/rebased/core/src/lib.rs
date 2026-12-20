//! Data models for the M0 GPUI kill-gate slice and the M1 read session.
//!
//! This crate has no UI dependency. It holds the four data models that the
//! GPUI surfaces render: a virtual log, a large file view, a line diff and a
//! three-way merge. It also holds a read-only Git repository session over the
//! `git-cli` adapter.

pub mod bookmarks;
pub mod cache;
pub mod cancel;
pub mod commit_graph;
pub mod diff;
mod escaped;
pub mod file;
pub mod file_masks;
pub mod git_compat;
pub mod graph_lanes;
pub mod index;
pub mod intellij_history;
pub mod keymap;
pub mod language;
pub mod local_history;
pub mod locations;
pub mod log;
pub mod merge;
pub mod multi_repo;
pub mod paths;
pub mod process;
pub mod project;
pub mod query_index;
pub mod refresh;
pub mod repo;
pub mod settings;
pub mod text_index;
pub mod topology;
pub mod write_ops;

pub use bookmarks::Bookmarks;
pub use cache::{ByteCache, CacheStats};
pub use cancel::{CancelToken, Cancelled};
pub use commit_graph::CommitGraph;
pub use diff::{diff_lines, paged_hunks, paged_rows, DiffHunk, DiffLine, DiffPage, RowPage};
pub use file::{LargeFile, SampleFile};
pub use git_compat::{
    alternates_file, case_collisions, detect_alternates, detect_fsmonitor, detect_index, detect_lfs, detect_object_format,
    detect_partial_clone, detect_racy_index, detect_ref_format, detect_repo, detect_sparse_index, detect_untracked_cache, grafts_file,
    host_git_version, index_executable_paths, init_bare_repo, init_repo, is_bare_repository, is_shallow_repository,
    is_windows_reserved_path, list_attributes, list_remotes, list_submodules, list_worktrees, ls_files, migrate_ref_format, read_index,
    ref_namespaces, replace_refs, sparse_checkout_list, specialty_available, submodule_status, windows_reserved_paths, CaseCollision,
    GitVersion, GraftEntry, IndexFacts, LfsFacts, PartialCloneFacts, RacyIndexFacts, RemoteUrl, ReplaceRef, RepoGitFacts, SubmoduleInfo,
    SubmoduleStatus, UntrackedCacheFacts, WorktreeEntry,
};
pub use graph_lanes::{layout as layout_graph_lanes, GraphRow};
pub use index::{IndexEntry, IndexExtension, IndexFile};
pub use intellij_history::{IntelliJEntry, IntelliJHistory};
pub use local_history::{FileRevision, HistorySnapshot, LocalHistory};
pub use log::{VirtualLog, DEFAULT_LOG_LINES};
pub use merge::{merge, MergeError, MergeHunk, MergeResult, Resolution};
pub use multi_repo::{combined_log, CombinedCommit};
pub use paths::resolve_inside;
pub use query_index::{IndexRecord, IndexStats, QueryFilter, QueryIndex, QueryPage};
pub use refresh::{refresh_plan, snapshot, RefTip, RefreshPlan, RepoSnapshot};
pub use repo::{
    CommitDetail, CommitSummary, LogQuery, LogReference, ReferenceKind, RepoDiff, RepoDiffLine, RepoError, RepositorySession, StatusEntry,
};
pub use settings::{default_path, resolve_repository, Settings, ThemeMode};
pub use text_index::{build_text_index, search_everywhere, search_text_index, IndexSearch, SymbolHit, TextHit, TextIndexStats};
pub use topology::{disk_topology, DiskTopology, PackInfo};
pub use write_ops::{
    abort_cherry_pick, abort_merge, abort_revert, blame_file, cached_unified_diff, cherry_pick, clone_repository, conflicted_paths,
    create_branch, create_commit, create_tag, delete_tag, detect_credential_ssh, interactive_rebase, list_branches, list_tags,
    merge_branch, remote_add, remote_list, reset_hard, revert_commit, search_files, search_text, shelf_apply, shelf_delete, shelf_list,
    shelf_save, stage_patch, stage_path, stash_apply, stash_drop, stash_list, stash_pop, stash_push, switch_branch, unified_patch_for_hunk,
    unified_patch_for_selected_lines, unified_unstage_patch_for_selected_lines, unstage_patch, unstage_path, unstaged_unified_diff,
    worktree_unified_diff, BlameLine, BranchInfo, CommitResult, CredentialSshFacts, MergeResult as WriteMergeResult, MergeStatus,
    RebaseAction, RebaseOutcome, RebaseStep, SearchHit, ShelfEntry, StashEntry, TagInfo,
};
