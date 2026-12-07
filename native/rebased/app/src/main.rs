//! GPUI vertical slice with M0 and M1 surfaces.
//!
//! M0 surfaces:
//! 1. A one-million-line virtual log. It has two layouts: an editor area and a
//!    tool window. A separate OS window also shows the tool-window layout.
//! 2. A 10 MB file editor that opens a real 10 MB file.
//! 3. A plain text diff.
//! 4. A three-way merge with a conflict resolution entry.
//!
//! M1 surfaces read a real repository through `RepositorySession`:
//! `Status (git)`, `Commit log`, and `Commit diff`. The repository is the
//! directory in the `REBASED_REPO` environment variable. Without it, the app
//! creates a small temporary fixture with three commits.
//!
//! M3 write surfaces use the `RepositorySession` write adapters:
//! `Diff (write)` shows the unstaged (index to work tree) diff of the selected
//! status path, or the staged (HEAD to index) diff after `t`. `Merge (git)`
//! lists local branches, merges a branch into HEAD, and aborts a merge. The
//! Status surface stages, unstages, and commits.
//!
//! The data for every surface comes from `rebased-core`. The app crate holds
//! only rendering and interaction.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use gpui::{
    div, prelude::*, px, rgb, size, uniform_list, App, Application, Bounds, Context, FocusHandle, Focusable, KeyDownEvent, ScrollHandle,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, WindowBounds, WindowKind, WindowOptions,
};
use rebased_core::{
    diff_lines, init_repo, merge, paged_hunks, paged_rows, BranchInfo, CommitDetail, CommitSummary, DiffLine, LargeFile, MergeHunk,
    MergeResult, MergeStatus, RepositorySession, Resolution, SampleFile, StatusEntry, VirtualLog, WriteMergeResult, DEFAULT_LOG_LINES,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Status,
    CommitLog,
    CommitDiff,
    WriteDiff,
    WriteMerge,
    Log,
    Editor,
    Diff,
    Merge,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogLayout {
    EditorArea,
    ToolWindow,
}

/// Number of commit summaries in one loaded page of the Commit log surface.
///
/// The surface keeps one page in memory. A move past the loaded page loads the
/// next or previous page with `RepositorySession::log(skip, limit)`. The header
/// shows the loaded range and the full history count.
const COMMIT_LOG_PAGE: usize = 2_000;

/// Number of rendered rows in one page of a large commit diff.
const DIFF_ROW_PAGE: usize = 2_000;

/// A commit diff with more rendered rows than this value is read one row page
/// at a time. A smaller diff keeps the complete row list.
const LARGE_DIFF_ROWS: usize = 4_000;

/// The source of a large diff and the loaded row page.
struct DiffPageState {
    old: String,
    new: String,
    first_row: usize,
    total_rows: usize,
    /// Top row of the viewport inside this page.
    scroll_row: usize,
}

/// Start index of the page that holds `index`.
fn page_start_for(index: usize, page: usize) -> usize {
    (index / page) * page
}

/// Number of rows to request for a page that starts at `start`.
fn page_limit_for(total: usize, start: usize, page: usize) -> usize {
    page.min(total.saturating_sub(start))
}

/// One-based first and last row labels of a loaded window.
fn window_labels(total: usize, start: usize, len: usize) -> (usize, usize) {
    if len == 0 || total == 0 {
        (0, 0)
    } else {
        (start + 1, start + len)
    }
}

const DIFF_OLD: &str = "first line\nsecond line\nthird line\n中文日志行: 缓存未命中\nfifth line";
const DIFF_NEW: &str = "first line\nSECOND line\nthird line\n中文日志行: 缓存命中\ninserted line\nfifth line";
const MERGE_BASE: &str = "header\nvalue = 1\nfooter";
const MERGE_OURS: &str = "header\nvalue = 2\nfooter";
const MERGE_THEIRS: &str = "header\nvalue = 3\nfooter";

/// Render diff lines as colored rows. The commit diff and the commit log
/// preview share this form.
fn commit_diff_row(line: &DiffLine) -> gpui::Div {
    let (sign, text, color) = match line {
        DiffLine::Context(text) => ("  ", text.as_str(), rgb(0xd4d4d4)),
        DiffLine::Added(text) => ("+ ", text.as_str(), rgb(0x4ec9b0)),
        DiffLine::Removed(text) => ("- ", text.as_str(), rgb(0xf14c4c)),
    };
    div().px_2().text_xs().text_color(color).child(format!("{sign}{text}"))
}

fn commit_diff_rows(lines: &[DiffLine]) -> Vec<gpui::Div> {
    lines.iter().map(commit_diff_row).collect()
}

/// Render one Diff (write) row. The cursor row wins over a selected row.
fn write_diff_row(line: &DiffLine, selected: bool, cursor: bool) -> gpui::Div {
    let (sign, text, color) = match line {
        DiffLine::Context(text) => ("  ", text.as_str(), rgb(0xd4d4d4)),
        DiffLine::Added(text) => ("+ ", text.as_str(), rgb(0x4ec9b0)),
        DiffLine::Removed(text) => ("- ", text.as_str(), rgb(0xf14c4c)),
    };
    let background = if cursor {
        rgb(0x094771)
    } else if selected {
        rgb(0x264f78)
    } else {
        rgb(0x1e1e1e)
    };
    div()
        .px_2()
        .text_xs()
        .text_color(color)
        .bg(background)
        .child(format!("{sign}{text}"))
}

/// One short line that names the outcome of `git merge`.
fn merge_note(branch: &str, result: &WriteMergeResult) -> String {
    let oid = result.oid.as_deref().map(|oid| &oid[..oid.len().min(12)]).unwrap_or("");
    match result.status {
        MergeStatus::FastForward => format!("merge {branch}: fast-forward to {oid}"),
        MergeStatus::CreatedCommit => format!("merge {branch}: merge commit {oid}"),
        MergeStatus::AlreadyUpToDate => format!("merge {branch}: already up to date"),
        MergeStatus::Conflicts => format!("merge {branch}: {} conflicted path(s)", result.conflicted_paths.len()),
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1920.0), px(1080.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(RootView::new);
                let focus = view.read(cx).focus_handle.clone();
                window.focus(&focus);
                view
            },
        )
        .unwrap();
        cx.activate(true);
    });
}

struct RootView {
    surface: Surface,
    log_layout: LogLayout,
    log: VirtualLog,
    editor: Option<LargeFile>,
    editor_bytes: usize,
    diff: Vec<DiffLine>,
    merge: MergeResult,
    git: GitPanel,
    focus_handle: FocusHandle,
    status_scroll: ScrollHandle,
    commit_scroll: UniformListScrollHandle,
    diff_scroll: UniformListScrollHandle,
    write_diff_scroll: UniformListScrollHandle,
    merge_scroll: ScrollHandle,
}

/// The read state of the M1 Git surfaces and the M3 write state.
struct GitPanel {
    repo_path: PathBuf,
    repo_source: &'static str,
    session: Option<RepositorySession>,
    error: Option<String>,
    status: Vec<StatusEntry>,
    status_selected: Option<usize>,
    commits: Vec<CommitSummary>,
    log_total: usize,
    log_start: usize,
    selected: Option<usize>,
    detail: Option<CommitDetail>,
    diff: Vec<DiffLine>,
    diff_page: Option<DiffPageState>,
    write_message: String,
    write_diff: Vec<DiffLine>,
    write_diff_path: Option<String>,
    write_diff_raw: String,
    /// False shows the index to work-tree diff. True shows the staged diff.
    write_diff_staged: bool,
    /// For each flat `write_diff` row: `(hunk index, line index in that hunk)`.
    write_line_map: Vec<(usize, usize)>,
    write_diff_cursor: usize,
    write_selected_lines: HashSet<usize>,
    branches: Vec<BranchInfo>,
    merge_selected: Option<usize>,
    merge_result_note: Option<String>,
    conflicted: Vec<String>,
    last_write_note: Option<String>,
}

impl GitPanel {
    fn load() -> Self {
        let (repo_path, repo_source) = match std::env::var_os("REBASED_REPO") {
            Some(path) => (PathBuf::from(path), "REBASED_REPO"),
            None => match create_fixture() {
                Ok(path) => (path, "temporary fixture"),
                Err(error) => {
                    return Self {
                        repo_path: PathBuf::from("<fixture failed>"),
                        repo_source: "temporary fixture",
                        session: None,
                        error: Some(error),
                        status: Vec::new(),
                        status_selected: None,
                        commits: Vec::new(),
                        log_total: 0,
                        log_start: 0,
                        selected: None,
                        detail: None,
                        diff: Vec::new(),
                        diff_page: None,
                        write_message: "m3 write commit".to_string(),
                        write_diff: Vec::new(),
                        write_diff_path: None,
                        write_diff_raw: String::new(),
                        write_diff_staged: false,
                        write_line_map: Vec::new(),
                        write_diff_cursor: 0,
                        write_selected_lines: HashSet::new(),
                        branches: Vec::new(),
                        merge_selected: None,
                        merge_result_note: None,
                        conflicted: Vec::new(),
                        last_write_note: None,
                    };
                }
            },
        };

        let mut panel = Self {
            repo_path,
            repo_source,
            session: None,
            error: None,
            status: Vec::new(),
            status_selected: None,
            commits: Vec::new(),
            log_total: 0,
            log_start: 0,
            selected: None,
            detail: None,
            diff: Vec::new(),
            diff_page: None,
            write_message: "m3 write commit".to_string(),
            write_diff: Vec::new(),
            write_diff_path: None,
            write_diff_raw: String::new(),
            write_diff_staged: false,
            write_line_map: Vec::new(),
            write_diff_cursor: 0,
            write_selected_lines: HashSet::new(),
            branches: Vec::new(),
            merge_selected: None,
            merge_result_note: None,
            conflicted: Vec::new(),
            last_write_note: None,
        };
        match RepositorySession::open(&panel.repo_path) {
            Ok(session) => {
                panel.session = Some(session);
                panel.refresh();
            }
            Err(error) => panel.error = Some(error.to_string()),
        }
        panel
    }

    fn refresh(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.error = None;
        let previous_path = self.selected_status_path();
        match session.status() {
            Ok(status) => {
                self.status = status;
                self.status_selected = previous_path
                    .and_then(|path| self.status.iter().position(|entry| entry.path == path))
                    .or_else(|| if self.status.is_empty() { None } else { Some(0) });
            }
            Err(error) => self.error = Some(format!("status: {error}")),
        }
        self.log_total = session.commit_count_fast().unwrap_or(0);
        if self.log_total == 0 {
            self.commits.clear();
            self.log_start = 0;
            self.selected = None;
            self.detail = None;
            self.diff.clear();
            return;
        }
        if self.load_log_page(0) {
            self.load_commit(0);
        }
    }

    /// Load one page of commit summaries. `start` is the skip count.
    ///
    /// The method returns false when the Git read fails. The caller keeps the
    /// current page in that case.
    fn load_log_page(&mut self, start: usize) -> bool {
        let Some(session) = self.session.clone() else {
            return false;
        };
        if self.log_total == 0 {
            return false;
        }
        let start = start.min(self.log_total - 1);
        let limit = page_limit_for(self.log_total, start, COMMIT_LOG_PAGE);
        match session.log(start, limit) {
            Ok(commits) => {
                self.commits = commits;
                self.log_start = start;
                true
            }
            Err(error) => {
                self.error = Some(format!("log: {error}"));
                false
            }
        }
    }

    /// Load the page that holds the global commit index when it is absent.
    fn ensure_loaded(&mut self, index: usize) -> bool {
        if index < self.log_start || index >= self.log_start.saturating_add(self.commits.len()) {
            let start = page_start_for(index, COMMIT_LOG_PAGE);
            return self.load_log_page(start);
        }
        true
    }

    fn load_commit(&mut self, index: usize) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if !self.ensure_loaded(index) {
            return;
        }
        let Some(summary) = self.commits.get(index - self.log_start).cloned() else {
            return;
        };
        self.selected = Some(index);
        match session.commit_detail(&summary.oid) {
            Ok(detail) => {
                let parent = detail.parents.first().cloned().or_else(|| session.empty_tree_oid().ok());
                self.detail = Some(detail);
                self.diff_page = None;
                self.diff.clear();
                if let Some(parent) = parent {
                    let text = session
                        .text_diff_honoring_attributes(&parent, &summary.oid, None)
                        .unwrap_or_default();
                    let total = paged_rows(&text, 0, 0).total_rows;
                    if total > LARGE_DIFF_ROWS {
                        let page = paged_rows(&text, 0, DIFF_ROW_PAGE);
                        self.diff = page.lines;
                        self.diff_page = Some(DiffPageState {
                            old: parent,
                            new: summary.oid.clone(),
                            first_row: 0,
                            total_rows: total,
                            scroll_row: 0,
                        });
                    } else {
                        self.diff = paged_rows(&text, 0, total).lines;
                    }
                }
            }
            Err(error) => {
                self.error = Some(format!("commit: {error}"));
                self.detail = None;
                self.diff.clear();
                self.diff_page = None;
            }
        }
    }

    /// Load the next or the previous row page of a large diff.
    ///
    /// The method re-reads the diff from Git. It does not keep the full diff
    /// text, so memory stays at one row page.
    fn load_diff_page(&mut self, forward: bool) -> bool {
        let Some(state) = self.diff_page.take() else {
            return false;
        };
        let Some(session) = self.session.clone() else {
            self.diff_page = Some(state);
            return false;
        };
        let next_first = if forward {
            state.first_row + DIFF_ROW_PAGE
        } else {
            state.first_row.saturating_sub(DIFF_ROW_PAGE)
        };
        if next_first >= state.total_rows {
            self.diff_page = Some(state);
            return false;
        }
        let text = match session.text_diff_honoring_attributes(&state.old, &state.new, None) {
            Ok(text) => text,
            Err(error) => {
                self.error = Some(format!("diff: {error}"));
                self.diff_page = Some(state);
                return false;
            }
        };
        let page = paged_rows(&text, next_first, DIFF_ROW_PAGE);
        if page.is_empty() {
            self.diff_page = Some(state);
            return false;
        }
        self.diff = page.lines;
        self.diff_page = Some(DiffPageState {
            first_row: next_first,
            total_rows: state.total_rows,
            scroll_row: 0,
            ..state
        });
        true
    }

    /// Path of the selected Status entry.
    fn selected_status_path(&self) -> Option<String> {
        self.status_selected
            .and_then(|index| self.status.get(index))
            .map(|entry| entry.path.clone())
    }

    /// Read the unified diff for `write_diff_path` in the current mode.
    ///
    /// Unstaged mode reads the index to work-tree diff. Staged mode reads the
    /// HEAD to index diff. The raw text is kept so that the UI can map every
    /// flat display row to its hunk and line index. Selection and cursor reset
    /// on a fresh diff.
    fn load_write_diff(&mut self) {
        let Some(path) = self.write_diff_path.clone() else {
            self.clear_write_diff();
            return;
        };
        let Some(session) = self.session.clone() else {
            self.clear_write_diff();
            return;
        };
        let result = if self.write_diff_staged {
            session.cached_unified_diff(&path)
        } else {
            session.unstaged_unified_diff(&path)
        };
        match result {
            Ok(raw) => {
                let page = paged_hunks(&raw, 0, usize::MAX);
                self.write_diff.clear();
                self.write_line_map.clear();
                for (hunk_index, hunk) in page.hunks.iter().enumerate() {
                    for (line_index, line) in hunk.lines.iter().enumerate() {
                        self.write_line_map.push((hunk_index, line_index));
                        self.write_diff.push(line.clone());
                    }
                }
                self.write_diff_raw = raw;
                self.write_selected_lines.clear();
                self.write_diff_cursor = self.write_diff_cursor.min(self.write_diff.len().saturating_sub(1));
            }
            Err(error) => {
                self.clear_write_diff();
                self.last_write_note = Some(format!("diff {path}: {error}"));
            }
        }
    }

    /// Switch between the unstaged and the staged diff and reload the rows.
    fn toggle_write_diff_mode(&mut self) {
        self.write_diff_staged = !self.write_diff_staged;
        self.write_selected_lines.clear();
        self.write_diff_cursor = 0;
        self.load_write_diff();
    }

    fn clear_write_diff(&mut self) {
        self.write_diff.clear();
        self.write_diff_raw.clear();
        self.write_line_map.clear();
        self.write_selected_lines.clear();
        self.write_diff_cursor = 0;
    }

    /// Copy the Status selection into the write diff and read the diff.
    fn sync_write_diff(&mut self) {
        self.write_diff_path = self.selected_status_path();
        self.load_write_diff();
    }

    /// Toggle the selected state of the line at the write cursor.
    ///
    /// A context line is never selected. Staging also ignores a context row.
    fn toggle_write_line(&mut self) {
        let Some(line) = self.write_diff.get(self.write_diff_cursor) else {
            return;
        };
        if matches!(line, DiffLine::Context(_)) {
            return;
        }
        if !self.write_selected_lines.remove(&self.write_diff_cursor) {
            self.write_selected_lines.insert(self.write_diff_cursor);
        }
    }

    /// Select every Added and Removed line of the hunk at the write cursor.
    fn select_write_hunk(&mut self) {
        let Some(&(hunk_index, _)) = self.write_line_map.get(self.write_diff_cursor) else {
            return;
        };
        let page = paged_hunks(&self.write_diff_raw, hunk_index, 1);
        let Some(hunk) = page.hunks.first() else {
            return;
        };
        let Some(start) = self.write_line_map.iter().position(|&(index, _)| index == hunk_index) else {
            return;
        };
        let rows: Vec<usize> = hunk
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| !matches!(line, DiffLine::Context(_)))
            .map(|(line_index, _)| start + line_index)
            .collect();
        self.write_selected_lines.extend(rows);
    }

    /// Stage the selection on the Diff (write) surface.
    ///
    /// A non-empty selection is grouped by hunk, and each group stages only
    /// its selected lines. An empty selection stages the whole hunk at the
    /// cursor. Staging needs the unstaged diff, so the method refuses in the
    /// staged mode.
    fn stage_write_selection(&mut self) {
        if self.write_diff_staged {
            self.last_write_note = Some("stage: press t for the unstaged diff".to_string());
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(path) = self.write_diff_path.clone() else {
            self.last_write_note = Some("stage: no path selected".to_string());
            return;
        };
        if self.write_selected_lines.is_empty() {
            let Some(&(hunk_index, _)) = self.write_line_map.get(self.write_diff_cursor) else {
                self.last_write_note = Some(format!("stage {path}: no hunk at the cursor"));
                return;
            };
            self.last_write_note = Some(match session.stage_hunk_from_worktree(&path, hunk_index) {
                Ok(()) => format!("staged hunk {} of {path}", hunk_index + 1),
                Err(error) => format!("stage {path}: {error}"),
            });
        } else {
            let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for &flat in &self.write_selected_lines {
                if let Some(&(hunk_index, line_index)) = self.write_line_map.get(flat) {
                    groups.entry(hunk_index).or_default().push(line_index);
                }
            }
            let mut staged = 0usize;
            let mut failure = None;
            for (hunk_index, mut lines) in groups {
                lines.sort_unstable();
                match session.stage_lines_from_worktree(&path, hunk_index, &lines) {
                    Ok(()) => staged += 1,
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            self.last_write_note = Some(match failure {
                Some(error) => format!("stage {path}: {error}"),
                None => format!("staged {staged} hunk group(s) of {path}"),
            });
        }
        self.write_selected_lines.clear();
        self.refresh();
        self.load_write_diff();
    }

    /// Unstage the selection on the Diff (write) surface.
    ///
    /// A non-empty selection is grouped by hunk, and each group unstages only
    /// its selected lines. An empty selection unstages the whole hunk at the
    /// cursor. Unstaging needs the staged diff, so the method refuses in the
    /// unstaged mode. It never calls the path level `unstage_path`.
    fn unstage_write_selection(&mut self) {
        if !self.write_diff_staged {
            self.last_write_note = Some("unstage: press t for the staged diff".to_string());
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(path) = self.write_diff_path.clone() else {
            self.last_write_note = Some("unstage: no path selected".to_string());
            return;
        };
        if self.write_selected_lines.is_empty() {
            let Some(&(hunk_index, _)) = self.write_line_map.get(self.write_diff_cursor) else {
                self.last_write_note = Some(format!("unstage {path}: no hunk at the cursor"));
                return;
            };
            self.last_write_note = Some(match session.unstage_hunk_from_index(&path, hunk_index) {
                Ok(()) => format!("unstaged hunk {} of {path}", hunk_index + 1),
                Err(error) => format!("unstage {path}: {error}"),
            });
        } else {
            let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for &flat in &self.write_selected_lines {
                if let Some(&(hunk_index, line_index)) = self.write_line_map.get(flat) {
                    groups.entry(hunk_index).or_default().push(line_index);
                }
            }
            let mut unstaged = 0usize;
            let mut failure = None;
            for (hunk_index, mut lines) in groups {
                lines.sort_unstable();
                match session.unstage_lines_from_index(&path, hunk_index, &lines) {
                    Ok(()) => unstaged += 1,
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            self.last_write_note = Some(match failure {
                Some(error) => format!("unstage {path}: {error}"),
                None => format!("unstaged {unstaged} hunk group(s) of {path}"),
            });
        }
        self.write_selected_lines.clear();
        self.refresh();
        self.load_write_diff();
    }

    fn stage_selected(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(path) = self.selected_status_path() else {
            self.last_write_note = Some("stage: no path selected".to_string());
            return;
        };
        self.last_write_note = Some(match session.stage_path(&path, false) {
            Ok(()) => format!("staged {path}"),
            Err(error) => format!("stage {path}: {error}"),
        });
        self.refresh();
    }

    fn unstage_selected(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(path) = self.selected_status_path() else {
            self.last_write_note = Some("unstage: no path selected".to_string());
            return;
        };
        self.last_write_note = Some(match session.unstage_path(&path) {
            Ok(()) => format!("unstaged {path}"),
            Err(error) => format!("unstage {path}: {error}"),
        });
        self.refresh();
    }

    fn commit_index(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.last_write_note = Some(match session.create_commit(&self.write_message) {
            Ok(result) => format!("commit {}", result.short_oid),
            Err(error) => format!("commit: {error}"),
        });
        self.refresh();
    }

    /// Load local branches and keep the selected branch when it still exists.
    fn load_branches(&mut self) {
        let previous = self
            .merge_selected
            .and_then(|index| self.branches.get(index))
            .map(|branch| branch.name.clone());
        let Some(session) = self.session.clone() else {
            self.branches.clear();
            self.merge_selected = None;
            return;
        };
        match session.branches() {
            Ok(branches) => {
                self.branches = branches;
                self.merge_selected = previous
                    .and_then(|name| self.branches.iter().position(|branch| branch.name == name))
                    .or_else(|| self.branches.iter().position(|branch| !branch.current))
                    .or_else(|| (!self.branches.is_empty()).then_some(0));
            }
            Err(error) => {
                self.branches.clear();
                self.merge_selected = None;
                self.merge_result_note = Some(format!("branches: {error}"));
            }
        }
    }

    fn load_conflicted(&mut self) {
        let Some(session) = self.session.clone() else {
            self.conflicted.clear();
            return;
        };
        match session.conflicted_paths() {
            Ok(paths) => self.conflicted = paths,
            Err(error) => {
                self.conflicted.clear();
                self.merge_result_note = Some(format!("conflicts: {error}"));
            }
        }
    }

    /// Refresh the branch list and the unmerged paths for the Merge surface.
    fn enter_write_merge(&mut self) {
        self.load_branches();
        self.load_conflicted();
    }

    fn merge_selected_branch(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(index) = self.merge_selected else {
            self.merge_result_note = Some("merge: no branch selected".to_string());
            return;
        };
        let Some(branch) = self.branches.get(index).cloned() else {
            self.merge_result_note = Some("merge: no branch selected".to_string());
            return;
        };
        self.merge_result_note = Some(match session.merge_branch(&branch.name, Some("m3 merge")) {
            Ok(result) => {
                self.conflicted = result.conflicted_paths.clone();
                merge_note(&branch.name, &result)
            }
            Err(error) => format!("merge {}: {error}", branch.name),
        });
        self.refresh();
        self.load_branches();
        self.load_conflicted();
    }

    fn abort_merge(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.merge_result_note = Some(match session.abort_merge() {
            Ok(()) => {
                self.conflicted.clear();
                "merge aborted".to_string()
            }
            Err(error) => format!("abort: {error}"),
        });
        self.refresh();
        self.load_branches();
        self.load_conflicted();
    }
}

/// Create a repository with three commits and a dirty work tree.
fn create_fixture() -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("system clock: {error}"))?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rebased-m1-fixture-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    init_repo(&dir, None, None)?;

    let notes = dir.join("notes.txt");
    std::fs::write(&notes, "alpha\n").map_err(|error| format!("write notes.txt: {error}"))?;
    fixture_commit(&dir, "Add notes")?;

    std::fs::write(&notes, "alpha\nbeta\n").map_err(|error| format!("write notes.txt: {error}"))?;
    fixture_commit(
        &dir,
        "Extend notes with a second line\n\nThis commit demonstrates a real text diff.",
    )?;

    std::fs::write(&notes, "alpha\nbeta\ngamma\n").map_err(|error| format!("write notes.txt: {error}"))?;
    fixture_commit(&dir, "Add a third line")?;

    // Leave a modified tracked file and an untracked file for the Status surface.
    std::fs::write(&notes, "alpha\nbeta\ngamma\ndelta\n").map_err(|error| format!("write notes.txt: {error}"))?;
    std::fs::write(dir.join("scratch.txt"), "not tracked yet\n").map_err(|error| format!("write scratch.txt: {error}"))?;
    Ok(dir)
}

fn fixture_commit(dir: &Path, message: &str) -> Result<(), String> {
    fixture_git(dir, &["add", "-A"])?;
    fixture_git(
        dir,
        &[
            "-c",
            "user.name=Maintainer",
            "-c",
            "user.email=maintainer@example.invalid",
            "commit",
            "-q",
            "-m",
            message,
        ],
    )
}

fn fixture_git(dir: &Path, args: &[&str]) -> Result<(), String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|error| format!("failed to run `git {}`: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

impl RootView {
    fn new(cx: &mut Context<Self>) -> Self {
        let path = std::env::temp_dir().join("m0_gpui_10mb.txt");
        let (editor, editor_bytes) = match SampleFile::write_10mb(&path).and_then(|n| LargeFile::open(&path).map(|f| (f, n))) {
            Ok((f, n)) => (Some(f), n),
            Err(_) => (None, 0),
        };
        RootView {
            surface: Surface::Status,
            log_layout: LogLayout::EditorArea,
            log: VirtualLog::new(DEFAULT_LOG_LINES),
            editor,
            editor_bytes,
            diff: diff_lines(DIFF_OLD, DIFF_NEW),
            merge: merge(MERGE_BASE, MERGE_OURS, MERGE_THEIRS),
            git: GitPanel::load(),
            focus_handle: cx.focus_handle(),
            status_scroll: ScrollHandle::new(),
            commit_scroll: UniformListScrollHandle::new(),
            diff_scroll: UniformListScrollHandle::new(),
            write_diff_scroll: UniformListScrollHandle::new(),
            merge_scroll: ScrollHandle::new(),
        }
    }

    fn set_surface(&mut self, surface: Surface, cx: &mut Context<Self>) {
        self.surface = surface;
        match surface {
            Surface::WriteDiff => self.git.sync_write_diff(),
            Surface::WriteMerge => self.git.enter_write_merge(),
            _ => {}
        }
        cx.notify();
    }

    /// Handle one key press of the navigation and write model.
    ///
    /// Bindings: `1` Status, `2` Commit log, `3` Commit diff, `4` Diff
    /// (write), `5` Merge (git). Tab cycles Status, Commit log, Commit diff,
    /// Diff (write), Merge (git), and back to Status. Up/Down or `k`/`j`
    /// move the selection or the write cursor. Home/End jump to the first or
    /// last row. PageUp/PageDown page. Enter opens the selected commit in
    /// Commit diff and merges the selected branch in Merge (git). On Status,
    /// `s` stages the selected path, `u` unstages it, and `c` commits the
    /// index with `write_message`. On Diff (write), `t` toggles the unstaged
    /// and the staged diff, Space toggles the line at the cursor, `h` selects
    /// every changed line of the hunk, `s` stages the selection (an empty
    /// selection stages the hunk at the cursor), and `u` unstages the
    /// selection in the staged diff. On Merge (git), `a` aborts the merge.
    /// Escape returns to the parent surface.
    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "1" => self.set_surface(Surface::Status, cx),
            "2" => self.set_surface(Surface::CommitLog, cx),
            "3" => self.set_surface(Surface::CommitDiff, cx),
            "4" => self.set_surface(Surface::WriteDiff, cx),
            "5" => self.set_surface(Surface::WriteMerge, cx),
            "tab" => {
                let next = match self.surface {
                    Surface::Status => Surface::CommitLog,
                    Surface::CommitLog => Surface::CommitDiff,
                    Surface::CommitDiff => Surface::WriteDiff,
                    Surface::WriteDiff => Surface::WriteMerge,
                    Surface::WriteMerge => Surface::Status,
                    _ => Surface::Status,
                };
                self.set_surface(next, cx);
            }
            "up" | "k" => self.move_selection(-1, cx),
            "down" | "j" => self.move_selection(1, cx),
            "home" => self.jump_selection(false, cx),
            "end" => self.jump_selection(true, cx),
            "pageup" => match self.surface {
                Surface::CommitDiff => self.scroll_diff(-40, cx),
                Surface::WriteDiff => self.move_write_diff_cursor(-40, cx),
                _ => self.move_selection(-20, cx),
            },
            "pagedown" => match self.surface {
                Surface::CommitDiff => self.scroll_diff(40, cx),
                Surface::WriteDiff => self.move_write_diff_cursor(40, cx),
                _ => self.move_selection(20, cx),
            },
            "enter" => match self.surface {
                Surface::CommitLog => {
                    if let Some(index) = self.git.selected {
                        self.git.load_commit(index);
                        if let Some(page) = self.git.diff_page.as_mut() {
                            page.scroll_row = 0;
                        }
                        self.diff_scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                        self.set_surface(Surface::CommitDiff, cx);
                    }
                }
                Surface::WriteMerge => {
                    self.git.merge_selected_branch();
                    cx.notify();
                }
                _ => {}
            },
            "s" if self.surface == Surface::Status => {
                self.git.stage_selected();
                cx.notify();
            }
            "u" if self.surface == Surface::Status => {
                self.git.unstage_selected();
                cx.notify();
            }
            "c" if self.surface == Surface::Status => {
                self.git.commit_index();
                cx.notify();
            }
            "a" if self.surface == Surface::WriteMerge => {
                self.git.abort_merge();
                cx.notify();
            }
            "space" if self.surface == Surface::WriteDiff => {
                self.git.toggle_write_line();
                cx.notify();
            }
            "h" if self.surface == Surface::WriteDiff => {
                self.git.select_write_hunk();
                cx.notify();
            }
            "s" if self.surface == Surface::WriteDiff => {
                self.git.stage_write_selection();
                cx.notify();
            }
            "u" if self.surface == Surface::WriteDiff => {
                self.git.unstage_write_selection();
                cx.notify();
            }
            "t" if self.surface == Surface::WriteDiff => {
                self.git.toggle_write_diff_mode();
                cx.notify();
            }
            "escape" => match self.surface {
                Surface::CommitDiff => self.set_surface(Surface::CommitLog, cx),
                Surface::WriteDiff | Surface::WriteMerge => self.set_surface(Surface::Status, cx),
                _ => {}
            },
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        match self.surface {
            Surface::Status => {
                if self.git.status.is_empty() {
                    return;
                }
                let current = self.git.status_selected.unwrap_or(0) as isize;
                let next = (current + delta).clamp(0, self.git.status.len() as isize - 1) as usize;
                self.git.status_selected = Some(next);
                self.status_scroll.scroll_to_item(next);
                cx.notify();
            }
            Surface::CommitLog => {
                if self.git.log_total == 0 {
                    return;
                }
                let current = self.git.selected.unwrap_or(0) as isize;
                let next = (current + delta).clamp(0, self.git.log_total as isize - 1) as usize;
                self.select_commit(next, cx);
            }
            Surface::CommitDiff => {
                self.scroll_diff(if delta > 0 { 1 } else { -1 }, cx);
            }
            Surface::WriteDiff => {
                self.move_write_diff_cursor(if delta > 0 { 1 } else { -1 }, cx);
            }
            Surface::WriteMerge => {
                if self.git.branches.is_empty() {
                    return;
                }
                let current = self.git.merge_selected.unwrap_or(0) as isize;
                let next = (current + delta).clamp(0, self.git.branches.len() as isize - 1) as usize;
                self.git.merge_selected = Some(next);
                self.merge_scroll.scroll_to_item(next);
                cx.notify();
            }
            _ => {}
        }
    }

    fn jump_selection(&mut self, to_end: bool, cx: &mut Context<Self>) {
        match self.surface {
            Surface::Status => {
                if self.git.status.is_empty() {
                    return;
                }
                let index = if to_end { self.git.status.len() - 1 } else { 0 };
                self.git.status_selected = Some(index);
                self.status_scroll.scroll_to_item(index);
                cx.notify();
            }
            Surface::CommitLog => {
                if self.git.log_total == 0 {
                    return;
                }
                let index = if to_end { self.git.log_total - 1 } else { 0 };
                self.select_commit(index, cx);
            }
            Surface::WriteDiff => {
                self.jump_write_diff_cursor(to_end, cx);
            }
            Surface::WriteMerge => {
                if self.git.branches.is_empty() {
                    return;
                }
                let index = if to_end { self.git.branches.len() - 1 } else { 0 };
                self.git.merge_selected = Some(index);
                self.merge_scroll.scroll_to_item(index);
                cx.notify();
            }
            _ => {}
        }
    }

    fn select_commit(&mut self, index: usize, cx: &mut Context<Self>) {
        self.git.load_commit(index);
        let row = index.saturating_sub(self.git.log_start);
        self.commit_scroll.scroll_to_item(row, ScrollStrategy::Center);
        cx.notify();
    }

    /// Move the diff viewport by `delta` rows. The uniform list reports the
    /// first visible row, so the target row stays in bounds.
    fn scroll_diff(&mut self, delta: isize, cx: &mut Context<Self>) {
        let top = self.diff_scroll.0.borrow().base_handle.top_item();
        let last = self.git.diff.len().saturating_sub(1);
        if let Some(state) = self.git.diff_page.as_mut() {
            let target = state.scroll_row as isize + delta;
            if target > last as isize {
                if self.git.load_diff_page(true) {
                    self.diff_scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                }
                cx.notify();
                return;
            }
            if target < 0 {
                if self.git.load_diff_page(false) {
                    if let Some(page) = self.git.diff_page.as_mut() {
                        page.scroll_row = self.git.diff.len().saturating_sub(1);
                    }
                    let row = self.git.diff.len().saturating_sub(1);
                    self.diff_scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
                }
                cx.notify();
                return;
            }
            state.scroll_row = target.max(0) as usize;
        }
        let target = (top as isize + delta).clamp(0, last as isize) as usize;
        self.diff_scroll.scroll_to_item_strict(target, ScrollStrategy::Top);
        cx.notify();
    }

    /// Move the write diff cursor by `delta` rows and keep it visible.
    fn move_write_diff_cursor(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.git.write_diff.is_empty() {
            return;
        }
        let last = self.git.write_diff.len() - 1;
        let current = self.git.write_diff_cursor.min(last) as isize;
        self.git.write_diff_cursor = (current + delta).clamp(0, last as isize) as usize;
        self.write_diff_scroll
            .scroll_to_item_strict(self.git.write_diff_cursor, ScrollStrategy::Center);
        cx.notify();
    }

    /// Move the write diff cursor to the first or the last row.
    fn jump_write_diff_cursor(&mut self, to_end: bool, cx: &mut Context<Self>) {
        if self.git.write_diff.is_empty() {
            return;
        }
        self.git.write_diff_cursor = if to_end { self.git.write_diff.len() - 1 } else { 0 };
        self.write_diff_scroll
            .scroll_to_item_strict(self.git.write_diff_cursor, ScrollStrategy::Top);
        cx.notify();
    }

    fn surface_button(label: &'static str, target: Surface, active: bool, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id(SharedString::from(label))
            .px_2()
            .cursor_pointer()
            .rounded_sm()
            .bg(if active { rgb(0x0e639c) } else { rgb(0x333337) })
            .text_sm()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_surface(target, cx);
            }))
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(40.0))
            .flex_none()
            .bg(rgb(0x252526))
            .child(Self::surface_button(
                "Status (git)",
                Surface::Status,
                self.surface == Surface::Status,
                cx,
            ))
            .child(Self::surface_button(
                "Commit log",
                Surface::CommitLog,
                self.surface == Surface::CommitLog,
                cx,
            ))
            .child(Self::surface_button(
                "Commit diff",
                Surface::CommitDiff,
                self.surface == Surface::CommitDiff,
                cx,
            ))
            .child(Self::surface_button(
                "Diff (write)",
                Surface::WriteDiff,
                self.surface == Surface::WriteDiff,
                cx,
            ))
            .child(Self::surface_button(
                "Merge (git)",
                Surface::WriteMerge,
                self.surface == Surface::WriteMerge,
                cx,
            ))
            .child(Self::surface_button(
                "Log (synthetic)",
                Surface::Log,
                self.surface == Surface::Log,
                cx,
            ))
            .child(Self::surface_button(
                "10 MB editor",
                Surface::Editor,
                self.surface == Surface::Editor,
                cx,
            ))
            .child(Self::surface_button(
                "Diff (sample)",
                Surface::Diff,
                self.surface == Surface::Diff,
                cx,
            ))
            .child(Self::surface_button("Merge", Surface::Merge, self.surface == Surface::Merge, cx))
            .child(
                div()
                    .id("layout-editor")
                    .px_2()
                    .cursor_pointer()
                    .rounded_sm()
                    .bg(if self.log_layout == LogLayout::EditorArea {
                        rgb(0x0e639c)
                    } else {
                        rgb(0x333337)
                    })
                    .text_sm()
                    .child("Log: editor area")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.log_layout = LogLayout::EditorArea;
                        this.surface = Surface::Log;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("layout-tool")
                    .px_2()
                    .cursor_pointer()
                    .rounded_sm()
                    .bg(if self.log_layout == LogLayout::ToolWindow {
                        rgb(0x0e639c)
                    } else {
                        rgb(0x333337)
                    })
                    .text_sm()
                    .child("Log: tool window")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.log_layout = LogLayout::ToolWindow;
                        this.surface = Surface::Log;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("open-tool-window")
                    .px_2()
                    .cursor_pointer()
                    .rounded_sm()
                    .bg(rgb(0x3a3d41))
                    .text_sm()
                    .child("Open Log OS tool window")
                    .on_click(|_, _, cx: &mut App| {
                        let bounds = Bounds::centered(None, size(px(900.0), px(420.0)), cx);
                        let _ = cx.open_window(
                            WindowOptions {
                                window_bounds: Some(WindowBounds::Windowed(bounds)),
                                kind: WindowKind::PopUp,
                                ..Default::default()
                            },
                            |_, cx| {
                                cx.new(|_| LogToolWindow {
                                    log: VirtualLog::new(DEFAULT_LOG_LINES),
                                })
                            },
                        );
                    }),
            )
    }

    fn log_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        uniform_list(
            "log-virtual-list",
            self.log.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                let start = range.start;
                this.log
                    .window(start, range.len())
                    .into_iter()
                    .enumerate()
                    .map(|(k, line)| div().id(start + k).px_2().text_xs().text_color(rgb(0x9cdcfe)).child(line))
                    .collect::<Vec<_>>()
            }),
        )
        .h_full()
    }

    fn content(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut container = div().flex().flex_col().flex_1().p_2().gap_2().bg(rgb(0x1e1e1e));
        match self.surface {
            Surface::Status => {
                container = container.child(self.status_panel(cx));
            }
            Surface::CommitLog => {
                container = container.child(self.commit_log_panel(cx));
            }
            Surface::CommitDiff => {
                container = container.child(self.commit_diff_panel(cx));
            }
            Surface::WriteDiff => {
                container = container.child(self.write_diff_panel(cx));
            }
            Surface::WriteMerge => {
                container = container.child(self.write_merge_panel(cx));
            }
            Surface::Log => match self.log_layout {
                LogLayout::EditorArea => {
                    container = container
                        .child(
                            div()
                                .text_sm()
                                .child("Synthetic log (M0) — editor area layout (1,000,000 virtual lines)"),
                        )
                        .child(div().flex_1().border_1().border_color(rgb(0x3c3c3c)).child(self.log_list(cx)));
                }
                LogLayout::ToolWindow => {
                    container = container
                        .child(
                            div()
                                .text_sm()
                                .child("Editor area shows the diff while the Log sits in a docked tool window"),
                        )
                        .child(div().flex_1().border_1().border_color(rgb(0x3c3c3c)).child(self.diff_panel()))
                        .child(
                            div()
                                .h(px(240.0))
                                .flex_none()
                                .border_1()
                                .border_color(rgb(0x0e639c))
                                .child(div().px_2().text_sm().child("Synthetic log (M0) — tool window layout (docked)"))
                                .child(self.log_list(cx)),
                        );
                }
            },
            Surface::Editor => {
                container = container.child(self.editor_panel(cx));
            }
            Surface::Diff => {
                container = container.child(self.diff_panel());
            }
            Surface::Merge => {
                container = container.child(self.merge_panel(cx));
            }
        }
        container
    }

    fn status_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = Vec::<gpui::AnyElement>::new();
        if let Some(error) = &self.git.error {
            rows.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0xf14c4c))
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        if self.git.status.is_empty() {
            rows.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x9cdcfe))
                    .child("working tree clean")
                    .into_any_element(),
            );
        }
        for (index, entry) in self.git.status.iter().enumerate() {
            let color = if entry.index == '?' {
                rgb(0x4ec9b0)
            } else if entry.index == 'D' || entry.worktree == 'D' {
                rgb(0xf14c4c)
            } else {
                rgb(0xd7ba7d)
            };
            let mut text = format!("{}{}  {}", entry.index, entry.worktree, entry.path);
            if let Some(original) = &entry.original_path {
                text.push_str(&format!("  <- {original}"));
            }
            let selected = self.git.status_selected == Some(index);
            rows.push(
                div()
                    .id(SharedString::from(format!("status-{index}")))
                    .px_2()
                    .text_xs()
                    .cursor_pointer()
                    .bg(if selected { rgb(0x094771) } else { rgb(0x1e1e1e) })
                    .text_color(color)
                    .child(text)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.status_selected = Some(index);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(format!(
                "Status (git) — {} entries — {} — commit message: {}{}",
                self.git.status.len(),
                self.git.repo_path.display(),
                self.git.write_message,
                self.git
                    .last_write_note
                    .as_deref()
                    .map(|note| format!(" — {note}"))
                    .unwrap_or_default()
            )))
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child("index worktree  path  (?? untracked, M modified, D deleted) — Up/Down select · s stage · u unstage · c commit"),
            )
            .child(
                div()
                    .id("status-list")
                    .flex_1()
                    .border_1()
                    .border_color(rgb(0x3c3c3c))
                    .overflow_y_scroll()
                    .track_scroll(&self.status_scroll)
                    .children(rows),
            )
    }

    fn commit_log_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let list = uniform_list(
            "commit-virtual-list",
            self.git.commits.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                let mut rows = Vec::new();
                for index in range {
                    let Some(commit) = this.git.commits.get(index).cloned() else {
                        continue;
                    };
                    let global = this.git.log_start + index;
                    let selected = this.git.selected == Some(global);
                    rows.push(
                        div()
                            .id(SharedString::from(format!("commit-{global}")))
                            .px_2()
                            .py_1()
                            .cursor_pointer()
                            .bg(if selected { rgb(0x094771) } else { rgb(0x1e1e1e) })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x569cd6))
                                    .child(format!("{}  {}", commit.short_oid, commit.subject)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x8a8a8a))
                                    .child(format!("{}  {}", commit.author_name, commit.author_time)),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.git.load_commit(global);
                                this.surface = Surface::CommitLog;
                                cx.notify();
                            })),
                    );
                }
                rows
            }),
        )
        .track_scroll(self.commit_scroll.clone())
        .h_full();

        let mut detail = vec![];
        match &self.git_detail() {
            Some(commit) => {
                detail.push(
                    div()
                        .text_sm()
                        .child(format!("{}  {}", commit.summary.short_oid, commit.summary.subject)),
                );
                if !commit.body.is_empty() {
                    detail.push(div().px_2().text_xs().text_color(rgb(0xd4d4d4)).child(commit.body.clone()));
                }
                let parents = if commit.parents.is_empty() {
                    "none (root commit)".to_string()
                } else {
                    commit.parents.join(", ")
                };
                detail.push(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(rgb(0x8a8a8a))
                        .child(format!("parents: {parents}")),
                );
                detail.push(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(rgb(0x8a8a8a))
                        .child(format!("changed paths: {}", commit.changed_paths.join(", "))),
                );
                if !self.git.diff.is_empty() {
                    detail.push(div().px_2().text_xs().text_color(rgb(0x569cd6)).child("patch preview:"));
                    for line in commit_diff_rows(&self.git.diff) {
                        detail.push(line);
                    }
                }
            }
            None => detail.push(div().text_xs().text_color(rgb(0xf14c4c)).child("select a commit")),
        }

        let (first, last) = window_labels(self.git.log_total, self.git.log_start, self.git.commits.len());
        let residency = if self.git.log_total > self.git.commits.len() {
            format!("window {COMMIT_LOG_PAGE}, paged")
        } else {
            "all commits loaded".to_string()
        };
        let header = format!(
            "Commit log (git) — showing {first}–{last} of {} commits ({residency}) — {}",
            self.git.log_total,
            self.git.repo_path.display()
        );

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(header))
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child("Up/Down or j/k select · edge loads the next page · Enter opens Commit diff · Home/End jump to history ends"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .gap_2()
                    .child(
                        div()
                            .id("commit-list")
                            .w(px(620.0))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .border_1()
                            .border_color(rgb(0x3c3c3c))
                            .child(list),
                    )
                    .child(
                        div()
                            .id("commit-detail")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap_1()
                            .border_1()
                            .border_color(rgb(0x3c3c3c))
                            .overflow_y_scroll()
                            .children(detail),
                    ),
            )
    }

    fn git_detail(&self) -> Option<&CommitDetail> {
        self.git.detail.as_ref()
    }

    fn commit_diff_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut header = "Commit diff (git) — no commit selected".to_string();
        let mut basis = String::new();
        if let Some(commit) = &self.git.detail {
            header = format!("Commit diff (git) — {} {}", commit.summary.short_oid, commit.summary.subject);
            basis = if commit.parents.is_empty() {
                "against the empty tree (root commit)".to_string()
            } else {
                format!("against the first parent {}", &commit.parents[0][..commit.parents[0].len().min(12)])
            };
        }
        if let Some(page) = &self.git.diff_page {
            let first = page.first_row + 1;
            let last = (page.first_row + DIFF_ROW_PAGE).min(page.total_rows);
            basis = format!("{basis}  —  rows {first}–{last} of {} (paged)", page.total_rows);
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(header))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child(format!("{basis}  —  {}", self.git.repo_path.display())),
            )
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child("PageUp/PageDown or Up/Down scroll · Esc returns to Commit log"),
            )
            .child(
                div()
                    .id("commit-diff")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .border_1()
                    .border_color(rgb(0x3c3c3c))
                    .child(
                        uniform_list(
                            "commit-diff-lines",
                            self.git.diff.len(),
                            cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                                range.map(|index| commit_diff_row(&this.git.diff[index])).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(self.diff_scroll.clone())
                        .h_full(),
                    ),
            )
    }

    fn write_diff_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.git.write_diff_path.clone();
        let rows = self.git.write_diff.len();
        let cursor = self.git.write_diff_cursor.min(rows.saturating_sub(1));
        let selection = self.git.write_selected_lines.len();
        let mode = if self.git.write_diff_staged { "staged" } else { "unstaged" };
        let header = match &path {
            Some(path) if rows == 0 => format!("Diff (write) — {mode} — {path}"),
            Some(path) => format!("Diff (write) — {mode} — {path} — row {}/{rows} — {selection} selected", cursor + 1),
            None => format!("Diff (write) — {mode} — no path selected"),
        };
        let hint = if path.is_none() {
            Some("Select a path in Status, then press 4.")
        } else if rows == 0 {
            Some(if self.git.write_diff_staged {
                "No staged diff for this path."
            } else {
                "No unstaged diff: the path is untracked or unchanged."
            })
        } else {
            None
        };
        let keys = if self.git.write_diff_staged {
            "Up/Down move the cursor · Space selects a line · h selects the hunk · u unstages (empty selection: the hunk at the cursor) · t shows the unstaged diff · PageUp/PageDown · Esc returns to Status"
        } else {
            "Up/Down move the cursor · Space selects a line · h selects the hunk · s stages (empty selection: the hunk at the cursor) · t shows the staged diff · PageUp/PageDown · Esc returns to Status"
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(header))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child(format!("{}  —  {rows} diff rows", self.git.repo_path.display())),
            )
            .child(div().px_2().text_xs().text_color(rgb(0x8a8a8a)).child(keys));
        if let Some(hint) = hint {
            panel = panel.child(div().px_2().text_xs().text_color(rgb(0xcca700)).child(hint));
        }
        panel.child(
            div()
                .id("write-diff")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .border_1()
                .border_color(rgb(0x3c3c3c))
                .child(
                    uniform_list(
                        "write-diff-lines",
                        rows,
                        cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                            range
                                .map(|index| {
                                    write_diff_row(
                                        &this.git.write_diff[index],
                                        this.git.write_selected_lines.contains(&index),
                                        this.git.write_diff_cursor == index,
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(self.write_diff_scroll.clone())
                    .h_full(),
                ),
        )
    }

    fn write_merge_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut branch_rows = Vec::<gpui::AnyElement>::new();
        for (index, branch) in self.git.branches.iter().enumerate() {
            let selected = self.git.merge_selected == Some(index);
            let marker = if branch.current { "*" } else { " " };
            let short = &branch.oid[..branch.oid.len().min(12)];
            let head = if branch.current { "  (HEAD)" } else { "" };
            branch_rows.push(
                div()
                    .id(SharedString::from(format!("branch-{index}")))
                    .px_2()
                    .py_1()
                    .cursor_pointer()
                    .text_xs()
                    .bg(if selected { rgb(0x094771) } else { rgb(0x1e1e1e) })
                    .text_color(if branch.current { rgb(0x4ec9b0) } else { rgb(0xd4d4d4) })
                    .child(format!("{marker} {short}  {}{head}", branch.name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.merge_selected = Some(index);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if branch_rows.is_empty() {
            branch_rows.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0xcca700))
                    .child("no local branches")
                    .into_any_element(),
            );
        }

        let mut detail = Vec::<gpui::AnyElement>::new();
        match &self.git.merge_result_note {
            Some(note) => detail.push(
                div()
                    .px_2()
                    .text_sm()
                    .text_color(if self.git.conflicted.is_empty() {
                        rgb(0x4ec9b0)
                    } else {
                        rgb(0xf14c4c)
                    })
                    .child(note.clone())
                    .into_any_element(),
            ),
            None => detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child("select a branch and press Enter to merge")
                    .into_any_element(),
            ),
        }
        if self.git.conflicted.is_empty() {
            detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child("no unmerged paths")
                    .into_any_element(),
            );
        } else {
            detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0xf14c4c))
                    .child("conflicted paths:")
                    .into_any_element(),
            );
            for path in &self.git.conflicted {
                detail.push(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(rgb(0xf14c4c))
                        .child(path.clone())
                        .into_any_element(),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(format!(
                "Merge (git) — {} local branch(es) — {}",
                self.git.branches.len(),
                self.git.repo_path.display()
            )))
            .child(div().px_2().text_xs().text_color(rgb(0x8a8a8a)).child(
                "Up/Down select · Enter merges into HEAD with message \"m3 merge\" · a aborts · Esc returns to Status · local refs only",
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap_2()
                    .child(
                        div()
                            .id("branch-list")
                            .w(px(460.0))
                            .flex_none()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(rgb(0x3c3c3c))
                            .track_scroll(&self.merge_scroll)
                            .children(branch_rows),
                    )
                    .child(
                        div()
                            .id("merge-detail")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap_1()
                            .border_1()
                            .border_color(rgb(0x3c3c3c))
                            .children(detail),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        div()
                            .id("merge-selected")
                            .px_2()
                            .py_1()
                            .cursor_pointer()
                            .rounded_sm()
                            .bg(rgb(0x0e639c))
                            .text_xs()
                            .child("Merge selected (Enter)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git.merge_selected_branch();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("abort-merge")
                            .px_2()
                            .py_1()
                            .cursor_pointer()
                            .rounded_sm()
                            .bg(rgb(0x3a3d41))
                            .text_xs()
                            .child("Abort merge (a)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git.abort_merge();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn chrome_bar(&self) -> impl IntoElement {
        let facts = self
            .git
            .session
            .as_ref()
            .map(|session| format!(" — refs {}, objects {}", session.facts().ref_format, session.facts().object_format))
            .unwrap_or_default();
        div()
            .h(px(24.0))
            .flex_none()
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(0x007acc))
            .text_color(rgb(0xffffff))
            .child(div().text_xs().child(format!(
                "Repository ({}): {}{facts}",
                self.git.repo_source,
                self.git.repo_path.display()
            )))
            .child(
                div()
                    .text_xs()
                    .child("keys: 1 Status · 2 Commit log · 3 Commit diff · 4 Diff (write) · 5 Merge (git) · Tab cycles · Esc back"),
            )
    }

    fn editor_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.editor {
            Some(f) => {
                let count = f.line_count();
                let bytes = self.editor_bytes;
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .child(format!("10 MB file editor — {bytes} bytes, {count} lines (virtualized)")),
                    )
                    .child(
                        div().flex_1().border_1().border_color(rgb(0x3c3c3c)).child(
                            uniform_list(
                                "editor-virtual-list",
                                count,
                                cx.processor(move |this, range: std::ops::Range<usize>, _, _| {
                                    let start = range.start;
                                    let lines = this.editor.as_ref().map(|f| f.lines(start, range.len())).unwrap_or_default();
                                    lines
                                        .into_iter()
                                        .enumerate()
                                        .map(|(k, line)| div().id(start + k).px_2().text_xs().child(line))
                                        .collect::<Vec<_>>()
                                }),
                            )
                            .h_full(),
                        ),
                    )
            }
            None => div().text_sm().child("Could not create the 10 MB sample file"),
        }
    }

    fn diff_panel(&self) -> impl IntoElement {
        let rows = self
            .diff
            .iter()
            .map(|d| {
                let (sign, text, color) = match d {
                    DiffLine::Context(s) => ("  ", s.as_str(), rgb(0xd4d4d4)),
                    DiffLine::Added(s) => ("+ ", s.as_str(), rgb(0x4ec9b0)),
                    DiffLine::Removed(s) => ("- ", s.as_str(), rgb(0xf14c4c)),
                };
                div().px_2().text_sm().text_color(color).child(format!("{sign}{text}"))
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .child("Plain text diff (M0 sample with a CJK line — not from a repository)"),
            )
            .child(div().flex_1().border_1().border_color(rgb(0x3c3c3c)).children(rows))
    }

    fn merge_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let status = if self.merge.is_clean() {
            "clean — no unresolved conflicts".to_string()
        } else {
            format!("{} unresolved conflict(s)", self.merge.conflict_count())
        };
        let mut rows = vec![div().text_sm().child(format!("Three-way merge — {status}"))];
        for (i, h) in self.merge.hunks().iter().enumerate() {
            match h {
                MergeHunk::Resolved(lines) => {
                    for l in lines {
                        rows.push(div().px_2().text_sm().text_color(rgb(0x9cdcfe)).child(l.clone()));
                    }
                }
                MergeHunk::Conflict {
                    base,
                    ours,
                    theirs,
                    resolution,
                } => {
                    let chosen = resolution
                        .as_ref()
                        .map(|v| format!("resolved: {}", v.join(" | ")))
                        .unwrap_or_else(|| "unresolved — choose a side below".to_string());
                    rows.push(
                        div()
                            .flex()
                            .flex_col()
                            .p_2()
                            .gap_2()
                            .border_1()
                            .border_color(rgb(0xcca700))
                            .child(div().text_sm().child(format!("Conflict #{i}: {chosen}")))
                            .child(div().text_xs().child(format!("base:   {}", base.join(" | "))))
                            .child(div().text_xs().child(format!("ours:   {}", ours.join(" | "))))
                            .child(div().text_xs().child(format!("theirs: {}", theirs.join(" | "))))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(Self::resolve_button("Accept ours", i, Resolution::Ours, cx))
                                    .child(Self::resolve_button("Accept theirs", i, Resolution::Theirs, cx))
                                    .child(Self::resolve_button("Keep base", i, Resolution::Base, cx)),
                            ),
                    );
                }
            }
        }
        if self.merge.is_clean() {
            if let Ok(text) = self.merge.merged_text() {
                rows.push(div().px_2().text_sm().child(format!("merged text: {}", text.replace('\n', " | "))));
            }
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().flex_1().border_1().border_color(rgb(0x3c3c3c)).children(rows))
    }

    fn resolve_button(label: &'static str, index: usize, r: Resolution, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("{label}-{index}")))
            .px_2()
            .cursor_pointer()
            .rounded_sm()
            .bg(rgb(0x3a3d41))
            .text_xs()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                let _ = this.merge.resolve_conflict(index, r.clone());
                cx.notify();
            }))
    }
}

impl Focusable for RootView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x1e1e1e))
            .text_color(rgb(0xd4d4d4))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event, _, cx| this.handle_key(event, cx)))
            .child(self.toolbar(cx))
            .child(self.content(cx))
            .child(self.chrome_bar())
    }
}

/// A separate OS window that shows the Log in the tool-window layout.
struct LogToolWindow {
    log: VirtualLog,
}

impl Render for LogToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x252526))
            .text_color(rgb(0xcccccc))
            .child(div().px_2().text_sm().child("Log — OS tool window (WindowKind::PopUp)"))
            .child(
                div().flex_1().child(
                    uniform_list(
                        "tool-window-log",
                        self.log.len(),
                        cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                            let start = range.start;
                            this.log
                                .window(start, range.len())
                                .into_iter()
                                .enumerate()
                                .map(|(k, line)| div().id(start + k).px_2().text_xs().child(line))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .h_full(),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_start_aligns_to_the_page_size() {
        assert_eq!(page_start_for(0, 4), 0);
        assert_eq!(page_start_for(3, 4), 0);
        assert_eq!(page_start_for(4, 4), 4);
        assert_eq!(page_start_for(4_499, COMMIT_LOG_PAGE), 4_000);
        assert_eq!(page_start_for(11_999, COMMIT_LOG_PAGE), 10_000);
    }

    #[test]
    fn page_limit_clamps_the_last_page() {
        assert_eq!(page_limit_for(4_500, 4_000, 2_000), 500);
        assert_eq!(page_limit_for(12_000, 10_000, 2_000), 2_000);
        assert_eq!(page_limit_for(3, 0, 2_000), 3);
        assert_eq!(page_limit_for(0, 0, 2_000), 0);
    }

    #[test]
    fn window_labels_show_the_loaded_range() {
        assert_eq!(window_labels(12_000, 0, 2_000), (1, 2_000));
        assert_eq!(window_labels(12_000, 2_000, 2_000), (2_001, 4_000));
        assert_eq!(window_labels(12_000, 10_000, 2_000), (10_001, 12_000));
        assert_eq!(window_labels(0, 0, 0), (0, 0));
        assert_eq!(window_labels(12_000, 10_000, 0), (0, 0));
    }

    #[test]
    fn home_and_end_target_the_first_and_last_page() {
        assert_eq!(page_start_for(0, COMMIT_LOG_PAGE), 0);
        assert_eq!(page_start_for(11_999, COMMIT_LOG_PAGE), 10_000);
        assert_eq!(
            page_limit_for(12_000, page_start_for(11_999, COMMIT_LOG_PAGE), COMMIT_LOG_PAGE),
            2_000
        );
    }
}
