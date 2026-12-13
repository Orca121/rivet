//! GPUI application for the Rebased MVP.
//!
//! M0 surfaces:
//! 1. A one-million-line virtual log. It has two layouts: an editor area and a
//!    tool window. A separate OS window also shows the tool-window layout.
//! 2. A 10 MB file editor that opens a real 10 MB file.
//! 3. A plain text diff.
//! 4. A three-way merge with a conflict resolution entry.
//!
//! M1 surfaces read a real repository through `RepositorySession`:
//! `Status (git)`, `Commit log`, and `Commit diff`.
//!
//! M3 write surfaces use the `RepositorySession` write adapters:
//! `Diff (write)` shows the unstaged (index to work tree) diff of the selected
//! status path, or the staged (HEAD to index) diff after `t`. `Merge (git)`
//! lists local branches, merges a branch into HEAD, and aborts a merge. The
//! Status surface stages, unstages, and commits.
//!
//! M4 surfaces open a repository from the command line, `REBASED_REPO` or the
//! current directory, keep a recent list, show branches, edit a commit
//! message, show credential and SSH facts, and edit the MVP settings.
//!
//! The data for every surface comes from `rebased-core`. The app crate holds
//! only rendering and interaction.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Instant;

mod commit;
mod github;
mod gitlab;
mod idea_import;
mod log_refresh;
mod log_viewport;
mod preview;
mod settings_import;
mod skin;
mod terminal;
mod ui;
mod workspace;

use gpui::{
    base::Table,
    canvas,
    component::dock::{panel_handle, BasePanel, DockArea, DockLayout, DockPlacement, DockSkin, Panel as DockPanel, PanelEvent},
    component::table::{Column, DataTable, TableDelegate, TableEvent, TableState},
    div, point,
    prelude::*,
    px, rgb, size, uniform_list, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, PathBuilder, ScrollHandle, ScrollStrategy, SharedString, UniformListScrollHandle, WeakEntity, Window, WindowAppearance,
    WindowBounds, WindowOptions,
};
use rebased_core::{
    blame_file, build_text_index, cherry_pick, clone_repository, combined_log, create_tag, default_path, delete_tag, diff_lines, init_repo,
    interactive_rebase, layout_graph_lanes, list_remotes, list_tags, ls_files, merge, paged_hunks, paged_rows, reset_hard, resolve_inside,
    resolve_repository, revert_commit, search_everywhere, search_files, search_text, shelf_apply, shelf_delete, shelf_list, shelf_save,
    stash_drop, stash_list, stash_pop, stash_push, BlameLine, Bookmarks, BranchInfo, CombinedCommit, CommitDetail, CommitSummary,
    CredentialSshFacts, DiffLine, FileRevision, GraphRow, IntelliJHistory, LargeFile, LocalHistory, LogQuery, MergeHunk, MergeResult,
    MergeStatus, RebaseAction, RebaseStep, RepositorySession, Resolution, SampleFile, SearchHit, Settings, ShelfEntry, StashEntry,
    StatusEntry, SymbolHit, TagInfo, ThemeMode, VirtualLog, WriteMergeResult, DEFAULT_LOG_LINES,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Welcome,
    Status,
    CommitLog,
    CommitDiff,
    Commit,
    Branches,
    Stash,
    Blame,
    History,
    Shelf,
    Search,
    Rebase,
    Project,
    LocalHistory,
    Multi,
    Bookmarks,
    Tags,
    GitHub,
    GitLab,
    Credentials,
    Settings,
    WriteDiff,
    WriteMerge,
    Log,
    Editor,
    Diff,
    Merge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ChangeRow {
    Dir {
        path: String,
        name: String,
        depth: usize,
        count: usize,
    },
    File {
        index: usize,
        name: String,
        depth: usize,
    },
}

#[derive(Default)]
struct ChangeTree {
    dirs: BTreeMap<String, ChangeTree>,
    files: Vec<(usize, String)>,
}

/// The text field that owns the keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InputKind {
    BranchName,
    CommitMessage,
    LogFilter,
    ShelfName,
    SearchQuery,
    OpenPath,
    CloneUrl,
    CloneDestination,
    TagName,
    GitHubComment,
    GitHubTitle,
    GitHubBody,
    GitHubReview,
    GitHubMergeConfirm,
    GitLabComment,
    GitLabTitle,
    GitLabBody,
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
        DiffLine::Context(text) => ("  ", text.as_str(), rgb(ui::fg())),
        DiffLine::Added(text) => ("+ ", text.as_str(), rgb(ui::success())),
        DiffLine::Removed(text) => ("- ", text.as_str(), rgb(ui::error())),
    };
    div().px_2().text_xs().text_color(color).child(format!("{sign}{text}"))
}

impl ChangeTree {
    fn file_count(&self) -> usize {
        self.files.len() + self.dirs.values().map(ChangeTree::file_count).sum::<usize>()
    }
}

fn build_change_rows(status: &[StatusEntry], indices: &[usize], expanded: &HashSet<String>) -> Vec<ChangeRow> {
    let mut tree = ChangeTree::default();
    for &index in indices {
        let Some(entry) = status.get(index) else {
            continue;
        };
        let parts: Vec<&str> = entry.path.split('/').collect();
        let Some((file, dirs)) = parts.split_last() else {
            continue;
        };
        let mut node = &mut tree;
        for dir in dirs {
            node = node.dirs.entry((*dir).to_string()).or_default();
        }
        node.files.push((index, (*file).to_string()));
    }
    let mut rows = Vec::new();
    flatten_change_tree(&tree, "", 0, expanded, &mut rows);
    rows
}

fn flatten_change_tree(tree: &ChangeTree, prefix: &str, depth: usize, expanded: &HashSet<String>, rows: &mut Vec<ChangeRow>) {
    for (name, child) in &tree.dirs {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        rows.push(ChangeRow::Dir {
            path: path.clone(),
            name: name.clone(),
            depth,
            count: child.file_count(),
        });
        if expanded.contains(&path) {
            flatten_change_tree(child, &path, depth + 1, expanded, rows);
        }
    }
    let mut files = tree.files.clone();
    files.sort_by(|a, b| a.1.cmp(&b.1));
    for (index, name) in files {
        rows.push(ChangeRow::File { index, name, depth });
    }
}

fn graph_canvas(row: GraphRow) -> impl IntoElement {
    const COLORS: [u32; 6] = [0x4a88c7, 0x4a88c7, 0x4a88c7, 0xb180e0, 0x4ec9b0, 0xd7ba7d];
    canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, _| {
            let lane_step = 11.0;
            let origin_x = f32::from(bounds.origin.x);
            let x = |lane: usize| origin_x + lane as f32 * lane_step + 5.5;
            let top = f32::from(bounds.origin.y);
            let height = f32::from(bounds.size.height);
            let mid = top + height / 2.0;
            let bottom = top + height;
            let color = |lane: usize| COLORS[lane % COLORS.len()];

            let mut stroke = |from: (f32, f32), to: (f32, f32), color: u32, curve: bool| {
                let mut builder = PathBuilder::stroke(px(1.4));
                builder.move_to(point(px(from.0), px(from.1)));
                if curve {
                    builder.curve_to(point(px(to.0), px(to.1)), point(px(from.0), px(to.1)));
                } else {
                    builder.line_to(point(px(to.0), px(to.1)));
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, rgb(color));
                }
            };

            for lane in row.before.iter().copied().filter(|lane| *lane != row.lane) {
                stroke((x(lane), top), (x(lane), mid), color(lane), false);
            }
            for lane in row.after.iter().copied().filter(|lane| *lane != row.lane) {
                let from = if row.before.contains(&lane) { mid } else { mid };
                stroke((x(lane), from), (x(lane), bottom), color(lane), false);
            }
            for lane in row.parents.iter().copied() {
                let start = (x(row.lane), mid);
                let end = (x(lane), bottom);
                stroke(start, end, color(lane), lane != row.lane);
            }

            let nx = x(row.lane);
            let mut node = PathBuilder::fill();
            node.move_to(point(px(nx), px(mid - 3.5)));
            node.line_to(point(px(nx + 3.5), px(mid)));
            node.line_to(point(px(nx), px(mid + 3.5)));
            node.line_to(point(px(nx - 3.5), px(mid)));
            node.close();
            if let Ok(path) = node.build() {
                window.paint_path(path, rgb(color(row.lane)));
            }
        },
    )
    .w(px(70.0))
    .h(px(24.0))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SideRow {
    old_no: Option<usize>,
    old_text: String,
    old_changed: bool,
    new_no: Option<usize>,
    new_text: String,
    new_changed: bool,
}

fn side_by_side_rows(diff: &[DiffLine]) -> Vec<SideRow> {
    let mut rows = Vec::new();
    let mut old_no = 1usize;
    let mut new_no = 1usize;
    let mut index = 0usize;
    while index < diff.len() {
        match &diff[index] {
            DiffLine::Context(text) => {
                rows.push(SideRow {
                    old_no: Some(old_no),
                    old_text: text.clone(),
                    old_changed: false,
                    new_no: Some(new_no),
                    new_text: text.clone(),
                    new_changed: false,
                });
                old_no += 1;
                new_no += 1;
                index += 1;
            }
            DiffLine::Removed(_) | DiffLine::Added(_) => {
                let mut removed = Vec::new();
                let mut added = Vec::new();
                while index < diff.len() {
                    match &diff[index] {
                        DiffLine::Removed(text) => removed.push(text.clone()),
                        DiffLine::Added(text) => added.push(text.clone()),
                        DiffLine::Context(_) => break,
                    }
                    index += 1;
                }
                let count = removed.len().max(added.len());
                for offset in 0..count {
                    let old_text = removed.get(offset).cloned();
                    let new_text = added.get(offset).cloned();
                    rows.push(SideRow {
                        old_no: old_text.as_ref().map(|_| {
                            let number = old_no;
                            old_no += 1;
                            number
                        }),
                        old_text: old_text.unwrap_or_default(),
                        old_changed: true,
                        new_no: new_text.as_ref().map(|_| {
                            let number = new_no;
                            new_no += 1;
                            number
                        }),
                        new_text: new_text.unwrap_or_default(),
                        new_changed: true,
                    });
                }
            }
        }
    }
    rows
}

#[derive(Clone, Debug)]
struct DetailFileNode {
    name: String,
    path: String,
    dir: bool,
    children: Vec<DetailFileNode>,
}

fn build_detail_tree(paths: &[String]) -> Vec<DetailFileNode> {
    fn insert(nodes: &mut Vec<DetailFileNode>, parts: &[&str], prefix: &str, full: &str) {
        let Some((name, rest)) = parts.split_first() else {
            return;
        };
        if rest.is_empty() {
            if !nodes.iter().any(|node| !node.dir && node.name == *name) {
                nodes.push(DetailFileNode {
                    name: (*name).to_string(),
                    path: full.to_string(),
                    dir: false,
                    children: Vec::new(),
                });
            }
            return;
        }
        let dir_path = format!("{prefix}{name}/");
        let position = nodes.iter().position(|node| node.dir && node.name == *name);
        let index = match position {
            Some(index) => index,
            None => {
                nodes.push(DetailFileNode {
                    name: (*name).to_string(),
                    path: dir_path.clone(),
                    dir: true,
                    children: Vec::new(),
                });
                nodes.len() - 1
            }
        };
        insert(&mut nodes[index].children, rest, &dir_path, full);
    }
    fn sort(nodes: &mut [DetailFileNode]) {
        nodes.sort_by(|left, right| right.dir.cmp(&left.dir).then_with(|| left.name.cmp(&right.name)));
        for node in nodes {
            sort(&mut node.children);
        }
    }
    let mut roots = Vec::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        insert(&mut roots, &parts, "", path);
    }
    sort(&mut roots);
    roots
}

/// Format a strict ISO timestamp the way the original Log shows it.
fn log_time(value: &str) -> String {
    let mut parts = value.split('T');
    let date = parts.next().unwrap_or(value).replace('-', "/");
    let time = parts.next().map(|time| time.get(0..5).unwrap_or("")).unwrap_or("");
    if time.is_empty() {
        date
    } else {
        format!("{date} {time}")
    }
}

fn commit_diff_rows(lines: &[DiffLine]) -> Vec<gpui::Div> {
    lines.iter().map(commit_diff_row).collect()
}

/// Render one Diff (write) row. The cursor row wins over a selected row.
fn write_diff_row(line: &DiffLine, selected: bool, cursor: bool) -> gpui::Div {
    let (sign, text, color) = match line {
        DiffLine::Context(text) => ("  ", text.as_str(), rgb(ui::fg())),
        DiffLine::Added(text) => ("+ ", text.as_str(), rgb(ui::success())),
        DiffLine::Removed(text) => ("- ", text.as_str(), rgb(ui::error())),
    };
    let background = if cursor {
        rgb(ui::selection())
    } else if selected {
        rgb(ui::selection_dim())
    } else {
        rgb(ui::bg())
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

/// Stable 64-bit key for one repository path.
fn path_key(repo: &Path) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in repo.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Per-repository directory for the tier 1 local history store.
fn repo_history_dir(repo: &Path) -> PathBuf {
    default_path()
        .parent()
        .unwrap_or(Path::new("."))
        .join("local-history")
        .join(format!("{:016x}", path_key(repo)))
}

/// Per-repository file for the persistent text index.
fn repo_index_path(repo: &Path) -> PathBuf {
    default_path()
        .parent()
        .unwrap_or(Path::new("."))
        .join("text-index")
        .join(format!("{:016x}.txt", path_key(repo)))
}

/// Per-repository file for the bookmark list.
fn repo_bookmarks_path(repo: &Path) -> PathBuf {
    default_path()
        .parent()
        .unwrap_or(Path::new("."))
        .join("bookmarks")
        .join(format!("{:016x}.txt", path_key(repo)))
}

/// Format milliseconds since the Unix epoch as UTC `YYYY-MM-DD HH:MM`.
fn format_time(timestamp_ms: u64) -> String {
    let seconds = timestamp_ms / 1000;
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        remainder / 3600,
        (remainder % 3600) / 60
    )
}

/// Convert days since the Unix epoch to a calendar date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 } as u32;
    year += i64::from(month <= 2);
    (year, month, day)
}

/// Write the panic message and a backtrace to `log_path`.
fn install_crash_hook(log_path: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| format!("{}:{}:{}", location.file(), location.line(), location.column()))
            .unwrap_or_default();
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let text = format!(
            "rebased crash {seconds}\nmessage: {info}\nlocation: {location}\n\n{}\n",
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::write(&log_path, text);
        previous(info);
    }));
}

fn main() {
    if std::env::var("REBASED_START").as_deref() == Ok("controls") {
        preview::open();
        return;
    }
    let config_dir = default_path().parent().unwrap_or(Path::new(".")).to_path_buf();
    let crash_log = config_dir.join("crash.log");
    let session_marker = config_dir.join("session.marker");
    install_crash_hook(crash_log.clone());
    let crash_note = std::fs::read_to_string(&crash_log).ok().map(|text| {
        let _ = std::fs::remove_file(&crash_log);
        let detail = text.lines().skip(1).take(2).collect::<Vec<_>>().join("; ");
        format!("The previous session crashed. {detail}")
    });
    let unclean = session_marker.exists();
    let restore_recent = crash_note.is_some() || unclean;
    let startup_note = crash_note.or_else(|| unclean.then(|| "The previous session ended unexpectedly.".to_string()));
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let _ = std::fs::write(&session_marker, format!("{seconds}\n"));
    if std::env::var_os("REBASED_PANIC_ON_START").is_some() {
        panic!("REBASED_PANIC_ON_START");
    }
    gpui::application().with_assets(ui::Assets).run(move |cx: &mut App| {
        gpui::init(cx);
        ui::load_fonts(cx);
        let marker = session_marker.clone();
        let _quit_subscription = cx.on_app_quit(move |_| {
            let marker = marker.clone();
            async move {
                let _ = std::fs::remove_file(marker);
            }
        });
        let closed_marker = session_marker.clone();
        let _close_subscription = cx.on_window_closed(move |_, _| {
            let _ = std::fs::remove_file(&closed_marker);
        });
        let window_size = cx
            .primary_display()
            .map(|display| {
                let display = display.bounds().size;
                size(
                    px((f32::from(display.width) * 0.8).min(1160.0)),
                    px((f32::from(display.height) * 0.8).min(760.0)),
                )
            })
            .unwrap_or_else(|| size(px(1280.0), px(800.0)));
        let bounds = Bounds::centered(None, window_size, cx);
        let _ = std::fs::write(
            std::env::temp_dir().join("rivet-window.log"),
            format!(
                "display={:?} window={:?} bounds={:?}",
                cx.primary_display().map(|d| d.bounds()),
                window_size,
                bounds
            ),
        );
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| RootView::new(session_marker.clone(), startup_note, restore_recent, cx));
                let focus = view.read(cx).focus_handle.clone();
                window.set_window_title("Rebased");
                window.focus(&focus, cx);
                cx.new(|cx| gpui::component::Root::new(view, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

struct LogTable {
    total: usize,
    session: Option<RepositorySession>,
    query: LogQuery,
    requested: Option<usize>,
    loading: bool,
    root: WeakEntity<RootView>,
    selected: Vec<usize>,
    revision: u64,
    commits: Vec<CommitSummary>,
    graph_rows: Vec<GraphRow>,
    log_start: usize,
    head_branch: String,
    head_oid: String,
}

impl TableDelegate for LogTable {
    fn render_tr(&mut self, row: usize, _: &mut Window, _: &mut Context<TableState<Self>>) -> gpui::Stateful<gpui::Div> {
        let index = row;
        let selected = self.selected.binary_search(&index).is_ok();
        let root = self.root.clone();
        div()
            .id(("log-row", row))
            .when(selected, |row| row.bg(rgb(ui::selection())))
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let Some(root) = root.upgrade() else { return };
                let range = event.modifiers.shift;
                let toggle = event.modifiers.secondary(cx);
                root.update(cx, |this, cx| {
                    this.input = None;
                    this.log_focused = true;
                    this.surface = Surface::CommitLog;
                    window.focus(&this.focus_handle, cx);
                    if range || toggle {
                        this.change_log_selection(index, range, toggle, cx);
                    } else if this.git.selected == Some(index) && this.git.selected_commits.len() > 1 {
                        this.select_commit(index, cx);
                    }
                });
            })
    }

    fn columns_count(&self, _: &App) -> usize {
        5
    }

    fn rows_count(&self, _: &App) -> usize {
        self.total
    }

    fn visible_rows_changed(&mut self, rows: std::ops::Range<usize>, _: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.request_viewport(rows, cx);
    }

    fn column(&self, index: usize, _: &App) -> Column {
        match index {
            0 => Column::new("graph", "").width(px(56.0)).resizable(false).movable(false),
            1 => Column::new("subject", "Subject").width(px(240.0)),
            2 => Column::new("branch", "Branch").width(px(90.0)),
            3 => Column::new("author", "Author").width(px(80.0)),
            _ => Column::new("date", "Date").width(px(140.0)),
        }
    }

    fn render_td(&mut self, row: usize, col: usize, _: &mut Window, _: &mut Context<TableState<Self>>) -> impl IntoElement {
        let global = row;
        let Some(row) = global.checked_sub(self.log_start) else {
            return div().into_any_element();
        };
        let Some(commit) = self.commits.get(row) else {
            return div().into_any_element();
        };
        match col {
            0 => match self.graph_rows.get(row) {
                Some(graph) => graph_canvas(graph.clone()).into_any_element(),
                None => div().into_any_element(),
            },
            1 => div().overflow_hidden().child(commit.subject.clone()).into_any_element(),
            2 => {
                if commit.oid == self.head_oid && !self.head_branch.is_empty() {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_color(rgb(ui::accent()))
                        .child(ui::icon("icons/branch.svg"))
                        .child(self.head_branch.clone())
                        .into_any_element()
                } else {
                    div().into_any_element()
                }
            }
            3 => div()
                .text_color(rgb(ui::muted()))
                .child(commit.author_name.clone())
                .into_any_element(),
            _ => div()
                .text_color(rgb(ui::muted()))
                .child(log_time(&commit.author_time))
                .into_any_element(),
        }
    }
}

#[derive(Clone, Copy)]
enum WorkspacePanelKind {
    Commit,
    Diff,
    Log,
    Console,
}

struct WorkspacePanel {
    root: WeakEntity<RootView>,
    kind: WorkspacePanelKind,
    focus_handle: FocusHandle,
}

impl WorkspacePanel {
    fn new(root: WeakEntity<RootView>, kind: WorkspacePanelKind, cx: &mut App) -> Self {
        Self {
            root,
            kind,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl EventEmitter<PanelEvent> for WorkspacePanel {}

impl Focusable for WorkspacePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for WorkspacePanel {
    fn closable(&self, _: &App) -> bool {
        false
    }

    fn panel_name(&self) -> &'static str {
        match self.kind {
            WorkspacePanelKind::Commit => "RivetCommit",
            WorkspacePanelKind::Diff => "RivetDiff",
            WorkspacePanelKind::Log => "RivetLog",
            WorkspacePanelKind::Console => "RivetConsole",
        }
    }
}

impl DockPanel for WorkspacePanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        match self.kind {
            WorkspacePanelKind::Commit => "Commit",
            WorkspacePanelKind::Diff => "Diff",
            WorkspacePanelKind::Log => "Log",
            WorkspacePanelKind::Console => "Console",
        }
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }

    fn title_bar(&self, _: &App) -> bool {
        true
    }
}

impl Render for WorkspacePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(root) = self.root.upgrade() else {
            return div().into_any_element();
        };
        match self.kind {
            WorkspacePanelKind::Commit => root.update(cx, |root, cx| root.commit_pane(cx).into_any_element()),
            WorkspacePanelKind::Diff => root.update(cx, |root, cx| root.commit_diff_panel(cx).into_any_element()),
            WorkspacePanelKind::Log => root.update(cx, |root, cx| {
                root.commit_log_panel(cx, root.log_layout == LogLayout::ToolWindow)
                    .into_any_element()
            }),
            WorkspacePanelKind::Console => root.update(cx, |root, cx| root.git_console_panel(cx).into_any_element()),
        }
    }
}

#[derive(Clone, Copy)]
enum SplitTarget {
    CommitPane,
    LogList,
}

#[derive(Clone, Copy)]
enum SplitDrag {
    CommitPane { start_x: f32, start_width: f32 },
    LogList { start_x: f32, start_width: f32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogPopup {
    Branch,
    User,
    Date,
    Paths,
}

struct RootView {
    surface: Surface,
    session_marker: PathBuf,
    startup_note: Option<String>,
    log_layout: LogLayout,
    log: VirtualLog,
    editor: Option<LargeFile>,
    diff: Vec<DiffLine>,
    merge: MergeResult,
    git: GitPanel,
    settings: Settings,
    settings_path: PathBuf,
    settings_selected: usize,
    settings_note: Option<String>,
    import_backup: bool,
    commit_pane_width: f32,
    log_list_width: f32,
    drag_split: Option<SplitDrag>,
    detail_expanded: HashSet<String>,
    detail_selected: Option<String>,
    log_speed_search: String,
    log_focused: bool,
    kit_dark: Option<bool>,
    log_table: Option<gpui::Entity<TableState<LogTable>>>,
    log_table_subscription: Option<gpui::Subscription>,
    workspace_dock: Option<gpui::Entity<DockArea>>,
    workspace: Option<workspace::Workspace>,
    workspace_target: Option<WorkspacePanelKind>,
    log_popup: Option<LogPopup>,
    console_tab: usize,
    terminal: Option<gpui::Entity<terminal::Terminal>>,
    indexing: Option<rebased_core::CancelToken>,
    welcome_selected: usize,
    welcome_note: Option<String>,
    clone_pending_url: Option<String>,
    clone_pending_destination: Option<PathBuf>,
    input: Option<InputKind>,
    input_text: String,
    frame_log: Option<PathBuf>,
    frame_started: bool,
    frame_samples: Vec<f64>,
    last_frame: Option<Instant>,
    log_scroll: UniformListScrollHandle,
    log_offset: usize,
    multi_cursor: usize,
    multi_selected: Vec<PathBuf>,
    multi_commits: Vec<CombinedCommit>,
    multi_note: Option<String>,
    focus_handle: FocusHandle,
    status_scroll: UniformListScrollHandle,
    untracked_scroll: UniformListScrollHandle,
    diff_scroll: UniformListScrollHandle,
    write_diff_scroll: UniformListScrollHandle,
    merge_scroll: ScrollHandle,
}
impl Drop for RootView {
    fn drop(&mut self) {
        self.cancel_indexing();
        let _ = std::fs::remove_file(&self.session_marker);
    }
}

/// The read state of the M1 Git surfaces and the M3 write state.
struct GitPanel {
    repo_path: PathBuf,
    repo_source: &'static str,
    session: Option<RepositorySession>,
    error: Option<String>,
    status: Vec<StatusEntry>,
    status_changes: Vec<usize>,
    status_untracked: Vec<usize>,
    change_rows: Vec<ChangeRow>,
    untracked_rows: Vec<ChangeRow>,
    expanded_change_dirs: HashSet<String>,
    expanded_untracked_dirs: HashSet<String>,
    status_selected: Option<usize>,
    commits: Vec<CommitSummary>,
    graph_rows: Vec<GraphRow>,
    log_total: usize,
    log_start: usize,
    log_revision: u64,
    preserve_log_view: bool,
    log_anchor: Option<usize>,
    selected: Option<usize>,
    selected_commits: Vec<usize>,
    multi_detail: Vec<CommitDetail>,
    detail: Option<CommitDetail>,
    diff: Vec<DiffLine>,
    diff_page: Option<DiffPageState>,
    write_message: String,
    amend: Option<commit::Amendment>,
    push_review: Option<commit::PushReview>,
    push_running: bool,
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
    merge_path: Option<String>,
    last_write_note: Option<String>,
    credential_facts: Option<CredentialSshFacts>,
    stashes: Vec<StashEntry>,
    stash_selected: Option<usize>,
    blame: Vec<BlameLine>,
    blame_path: Option<String>,
    file_history: Vec<CommitSummary>,
    history_path: Option<String>,
    log_filter: Option<String>,
    log_branch_filters: Vec<String>,
    log_author_filters: Vec<String>,
    log_since_days: Option<u32>,
    log_paths_filter: Vec<String>,
    log_match_case: bool,
    log_regex: bool,
    shelf_dir: PathBuf,
    shelf: Vec<ShelfEntry>,
    shelf_selected: Option<usize>,
    search_query: String,
    search_files_hits: Vec<String>,
    search_symbol_hits: Vec<SymbolHit>,
    search_text_hits: Vec<SearchHit>,
    search_preview: String,
    search_match_case: bool,
    search_selected: Option<usize>,
    rebase_commits: Vec<CommitSummary>,
    rebase_actions: Vec<RebaseAction>,
    rebase_base: Option<String>,
    rebase_selected: Option<usize>,
    rebase_note: Option<String>,
    project_files: Vec<String>,
    project_selected: Option<usize>,
    project_preview: String,
    local_history: Option<LocalHistory>,
    intellij_history: Option<IntelliJHistory>,
    imported: Option<LocalHistory>,
    importing: bool,
    local_path: Option<String>,
    local_revisions: Vec<FileRevision>,
    local_selected: Option<usize>,
    local_note: Option<String>,
    text_index: Option<PathBuf>,
    text_index_ready: bool,
    text_index_note: Option<String>,
    bookmarks: Option<Bookmarks>,
    bookmark_cursor: usize,
    bookmark_preview: String,
    bookmark_note: Option<String>,
    tags: Vec<TagInfo>,
    tag_selected: Option<usize>,
    tag_note: Option<String>,
    github_repo: Option<String>,
    github_prs: Vec<github::PullRequest>,
    github_selected: Option<usize>,
    github_detail: String,
    github_note: Option<String>,
    github_pending_title: Option<String>,
    github_show_diff: bool,
    github_state: String,
    gitlab_project: Option<String>,
    gitlab_mrs: Vec<gitlab::MergeRequest>,
    gitlab_selected: Option<usize>,
    gitlab_detail: String,
    gitlab_note: Option<String>,
    gitlab_pending_title: Option<String>,
}

impl GitPanel {
    fn empty() -> Self {
        Self {
            repo_path: PathBuf::new(),
            repo_source: "welcome",
            session: None,
            error: None,
            status: Vec::new(),
            status_changes: Vec::new(),
            status_untracked: Vec::new(),
            change_rows: Vec::new(),
            untracked_rows: Vec::new(),
            expanded_change_dirs: HashSet::new(),
            expanded_untracked_dirs: HashSet::new(),
            status_selected: None,
            commits: Vec::new(),
            graph_rows: Vec::new(),
            log_total: 0,
            log_start: 0,
            log_revision: 0,
            preserve_log_view: false,
            log_anchor: None,
            selected: None,
            selected_commits: Vec::new(),
            multi_detail: Vec::new(),
            detail: None,
            diff: Vec::new(),
            diff_page: None,
            write_message: String::new(),
            amend: None,
            push_review: None,
            push_running: false,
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
            merge_path: None,
            last_write_note: None,
            credential_facts: None,
            stashes: Vec::new(),
            stash_selected: None,
            blame: Vec::new(),
            blame_path: None,
            file_history: Vec::new(),
            history_path: None,
            log_filter: None,
            log_branch_filters: Vec::new(),
            log_author_filters: Vec::new(),
            log_since_days: None,
            log_paths_filter: Vec::new(),
            log_match_case: false,
            log_regex: false,
            shelf_dir: default_path().parent().unwrap_or(Path::new(".")).join("shelf"),
            shelf: Vec::new(),
            shelf_selected: None,
            search_query: String::new(),
            search_files_hits: Vec::new(),
            search_symbol_hits: Vec::new(),
            search_text_hits: Vec::new(),
            search_preview: String::new(),
            search_match_case: false,
            search_selected: None,
            rebase_commits: Vec::new(),
            rebase_actions: Vec::new(),
            rebase_base: None,
            rebase_selected: None,
            rebase_note: None,
            project_files: Vec::new(),
            project_selected: None,
            project_preview: String::new(),
            local_history: None,
            intellij_history: None,
            imported: None,
            importing: false,
            local_path: None,
            local_revisions: Vec::new(),
            local_selected: None,
            local_note: None,
            text_index: None,
            text_index_ready: false,
            text_index_note: None,
            bookmarks: None,
            bookmark_cursor: 0,
            bookmark_preview: String::new(),
            bookmark_note: None,
            tags: Vec::new(),
            tag_selected: None,
            tag_note: None,
            github_repo: None,
            github_prs: Vec::new(),
            github_selected: None,
            github_detail: String::new(),
            github_note: None,
            github_pending_title: None,
            github_show_diff: false,
            github_state: "all".to_string(),
            gitlab_project: None,
            gitlab_mrs: Vec::new(),
            gitlab_selected: None,
            gitlab_detail: String::new(),
            gitlab_note: None,
            gitlab_pending_title: None,
        }
    }

    fn open(path: &Path, source: &'static str) -> Self {
        let mut panel = Self::empty();
        panel.repo_path = path.to_path_buf();
        panel.repo_source = source;
        match RepositorySession::open(path) {
            Ok(session) => {
                panel.session = Some(session);
                panel.refresh();
                panel.load_branches();
                panel.local_history = LocalHistory::open(&repo_history_dir(path)).ok();
                panel.intellij_history = std::env::var_os("REBASED_INTELLIJ_HISTORY")
                    .map(PathBuf::from)
                    .and_then(|dir| IntelliJHistory::open(&dir).ok());
                panel.imported = idea_import::active(&repo_history_dir(path)).unwrap_or_else(|error| {
                    panel.local_note = Some(error);
                    None
                });
                panel.snapshot_local("open");
                panel.text_index = Some(repo_index_path(path));
                panel.bookmarks = Bookmarks::open(&repo_bookmarks_path(path)).ok();
                let remotes = list_remotes(path).unwrap_or_default();
                let fetch_remote = remotes.iter().find(|remote| remote.direction == "fetch");
                panel.github_repo = fetch_remote.and_then(|remote| github::repository_from_remote(&remote.url));
                panel.gitlab_project = fetch_remote.and_then(|remote| gitlab::project_from_remote(&remote.url));
            }
            Err(error) => panel.error = Some(error.to_string()),
        }
        panel
    }

    /// Load the local branches and the read-only credential facts.
    fn load_credentials(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        match session.credential_ssh_facts() {
            Ok(facts) => self.credential_facts = Some(facts),
            Err(error) => self.last_write_note = Some(format!("credentials: {error}")),
        }
    }

    /// Switch to a branch by name and refresh every surface.
    fn switch_to_branch(&mut self, name: &str) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.last_write_note = Some(match session.switch_branch(name) {
            Ok(()) => format!("switched to {name}"),
            Err(error) => format!("switch {name}: {error}"),
        });
        self.refresh();
        self.load_branches();
    }

    /// Create a branch from HEAD and switch to it.
    fn create_and_switch_branch(&mut self, name: &str) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let note = match session.create_branch(name, None).and_then(|_| session.switch_branch(name)) {
            Ok(()) => format!("created {name}"),
            Err(error) => format!("create {name}: {error}"),
        };
        self.last_write_note = Some(note);
        self.refresh();
        self.load_branches();
    }

    fn load_stashes(&mut self) {
        match stash_list(&self.repo_path) {
            Ok(stashes) => {
                self.stash_selected = self
                    .stash_selected
                    .filter(|index| *index < stashes.len())
                    .or_else(|| (!stashes.is_empty()).then_some(0));
                self.stashes = stashes;
            }
            Err(error) => {
                self.stashes.clear();
                self.stash_selected = None;
                self.last_write_note = Some(format!("stash: {error}"));
            }
        }
    }

    fn push_stash(&mut self) {
        self.last_write_note = Some(match stash_push(&self.repo_path, "m5 stash") {
            Ok(note) if note.is_empty() => "stash: no local changes".to_string(),
            Ok(note) => note,
            Err(error) => format!("stash push: {error}"),
        });
        self.refresh();
        self.load_stashes();
    }

    fn pop_selected_stash(&mut self) {
        let Some(index) = self.stash_selected else {
            return;
        };
        self.last_write_note = Some(match stash_pop(&self.repo_path, index) {
            Ok(()) => format!("stash applied and dropped {index}"),
            Err(error) => format!("stash pop: {error}"),
        });
        self.refresh();
        self.load_stashes();
    }

    fn drop_selected_stash(&mut self) {
        let Some(index) = self.stash_selected else {
            return;
        };
        self.last_write_note = Some(match stash_drop(&self.repo_path, index) {
            Ok(()) => format!("stash dropped {index}"),
            Err(error) => format!("stash drop: {error}"),
        });
        self.load_stashes();
    }

    fn selected_status_path_name(&self) -> Option<String> {
        self.status_selected
            .and_then(|index| self.status.get(index))
            .map(|entry| entry.path.clone())
    }

    fn load_blame(&mut self) {
        let Some(path) = self.selected_status_path_name() else {
            self.blame.clear();
            self.blame_path = None;
            return;
        };
        match blame_file(&self.repo_path, &path, None) {
            Ok(lines) => {
                self.blame = lines;
                self.blame_path = Some(path);
            }
            Err(error) => {
                self.blame.clear();
                self.blame_path = None;
                self.last_write_note = Some(format!("blame: {error}"));
            }
        }
    }

    fn load_file_history(&mut self) {
        let Some(path) = self.selected_status_path_name() else {
            self.file_history.clear();
            self.history_path = None;
            return;
        };
        let Some(session) = self.session.clone() else {
            return;
        };
        match session.file_history(&path, 100) {
            Ok(commits) => {
                self.file_history = commits;
                self.history_path = Some(path);
            }
            Err(error) => {
                self.file_history.clear();
                self.history_path = None;
                self.last_write_note = Some(format!("history: {error}"));
            }
        }
    }

    /// Load one filtered commit page. An empty pattern clears the filter.
    fn apply_log_filter(&mut self, pattern: &str) {
        self.log_filter = Some(pattern.trim().to_string()).filter(|pattern| !pattern.is_empty());
        self.reload_log_query();
    }

    fn browse_log_branch(&mut self, name: &str) {
        self.log_branch_filters = vec![name.to_owned()];
        self.reload_log_query();
    }

    fn log_query(&self) -> LogQuery {
        LogQuery {
            all_branches: self.log_branch_filters.is_empty(),
            text: self.log_filter.clone(),
            branches: self
                .log_branch_filters
                .iter()
                .map(|name| {
                    self.branches
                        .iter()
                        .find(|branch| &branch.name == name)
                        .map_or_else(|| name.clone(), |branch| branch.refname.clone())
                })
                .collect(),
            authors: self.log_author_filters.clone(),
            since_days: self.log_since_days,
            paths: self.log_paths_filter.clone(),
            match_case: self.log_match_case,
            regex: self.log_regex,
        }
    }

    fn reload_log_query(&mut self) {
        self.refresh_log(false);
    }

    fn clear_log_filter(&mut self) {
        self.log_filter = None;
        self.log_branch_filters.clear();
        self.log_author_filters.clear();
        self.log_since_days = None;
        self.log_paths_filter.clear();
        self.reload_log_query();
    }

    fn load_shelf(&mut self) {
        match shelf_list(&self.shelf_dir) {
            Ok(entries) => {
                self.shelf_selected = self
                    .shelf_selected
                    .filter(|index| *index < entries.len())
                    .or_else(|| (!entries.is_empty()).then_some(0));
                self.shelf = entries;
            }
            Err(error) => {
                self.shelf.clear();
                self.shelf_selected = None;
                self.last_write_note = Some(format!("shelf: {error}"));
            }
        }
    }

    fn save_shelf(&mut self, name: &str) {
        self.last_write_note = Some(match shelf_save(&self.repo_path, &self.shelf_dir, name) {
            Ok(entry) => {
                let _ = reset_hard(&self.repo_path);
                self.refresh();
                format!("shelf saved {} ({} bytes)", entry.name, entry.bytes)
            }
            Err(error) => format!("shelf save: {error}"),
        });
        self.load_shelf();
    }

    fn apply_selected_shelf(&mut self) {
        let Some(index) = self.shelf_selected else {
            return;
        };
        let Some(entry) = self.shelf.get(index).cloned() else {
            return;
        };
        self.last_write_note = Some(match shelf_apply(&self.repo_path, &entry.path) {
            Ok(()) => format!("shelf applied {}", entry.name),
            Err(error) => format!("shelf apply: {error}"),
        });
        self.refresh();
    }

    fn delete_selected_shelf(&mut self) {
        let Some(index) = self.shelf_selected else {
            return;
        };
        let Some(entry) = self.shelf.get(index).cloned() else {
            return;
        };
        self.last_write_note = Some(match shelf_delete(&entry.path) {
            Ok(()) => format!("shelf deleted {}", entry.name),
            Err(error) => format!("shelf delete: {error}"),
        });
        self.load_shelf();
    }

    fn run_search(&mut self, query: &str) {
        self.search_query = query.to_string();
        self.search_symbol_hits.clear();
        self.search_files_hits.clear();
        self.search_text_hits.clear();
        if self.text_index_ready {
            let Some(index) = self.text_index.clone() else {
                return;
            };
            match search_everywhere(&index, query, 200, self.search_match_case) {
                Ok(found) => {
                    self.search_files_hits = found.files;
                    self.search_symbol_hits = found.symbols;
                    self.search_text_hits = found
                        .text
                        .into_iter()
                        .map(|hit| SearchHit {
                            path: hit.path,
                            line: hit.line,
                            text: hit.text,
                        })
                        .collect();
                }
                Err(error) => self.text_index_note = Some(format!("text index: {error}")),
            }
        } else {
            self.search_files_hits = search_files(&self.repo_path, query, 200).unwrap_or_default();
            self.search_text_hits = search_text(&self.repo_path, query, 200).unwrap_or_default();
        }
        let total = self.search_total();
        self.search_selected = if total == 0 { None } else { Some(0) };
        self.load_search_preview();
    }

    /// Actions whose name contains every query term.
    fn search_action_matches(&self) -> Vec<(String, Surface)> {
        const ACTIONS: &[(&str, Surface)] = &[
            ("Status", Surface::Status),
            ("Commit log", Surface::CommitLog),
            ("Commit", Surface::Commit),
            ("Branches", Surface::Branches),
            ("Diff", Surface::Diff),
            ("Merge", Surface::Merge),
            ("Stash", Surface::Stash),
            ("Shelf", Surface::Shelf),
            ("Search", Surface::Search),
            ("Rebase", Surface::Rebase),
            ("Project", Surface::Project),
            ("Local history", Surface::LocalHistory),
            ("Multi-repository", Surface::Multi),
            ("Bookmarks", Surface::Bookmarks),
            ("Blame", Surface::Blame),
            ("File history", Surface::History),
            ("GitHub", Surface::GitHub),
            ("GitLab", Surface::GitLab),
            ("Settings", Surface::Settings),
            ("Credentials", Surface::Credentials),
            ("Editor", Surface::Editor),
            ("Log", Surface::Log),
        ];
        let terms: Vec<String> = self.search_query.split_whitespace().map(|term| term.to_lowercase()).collect();
        if terms.is_empty() {
            return Vec::new();
        }
        ACTIONS
            .iter()
            .filter(|(name, _)| terms.iter().all(|term| name.to_lowercase().contains(term)))
            .map(|(name, surface)| ((*name).to_string(), *surface))
            .collect()
    }

    fn search_total(&self) -> usize {
        self.search_files_hits.len() + self.search_symbol_hits.len() + self.search_text_hits.len() + self.search_action_matches().len()
    }

    fn toggle_search_case(&mut self) {
        self.search_match_case = !self.search_match_case;
        let query = self.search_query.clone();
        self.run_search(&query);
    }

    fn load_search_preview(&mut self) {
        let Some(index) = self.search_selected else {
            self.search_preview.clear();
            return;
        };
        let files = self.search_files_hits.len();
        let symbols = self.search_symbol_hits.len();
        let text = self.search_text_hits.len();
        if index < files {
            let path = self.search_files_hits[index].clone();
            self.search_preview = self.preview_around(&path, 0);
        } else if index < files + symbols {
            let symbol = self.search_symbol_hits[index - files].clone();
            self.search_preview = self.preview_around(&symbol.path, symbol.line);
        } else if index < files + symbols + text {
            let hit = self.search_text_hits[index - files - symbols].clone();
            self.search_preview = self.preview_around(&hit.path, hit.line);
        } else {
            let actions = self.search_action_matches();
            if let Some((name, _)) = actions.get(index.saturating_sub(files + symbols + text)) {
                self.search_preview = format!("Action: {name}\nPress Enter to switch to this surface.");
            }
        }
    }

    fn preview_around(&self, path: &str, focus_line: usize) -> String {
        let Some(full) = resolve_inside(&self.repo_path, path).ok() else {
            return format!("{path} leaves the repository");
        };
        let bytes = match std::fs::read(full) {
            Ok(bytes) => bytes,
            Err(error) => return format!("read {path}: {error}"),
        };
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(256 * 1024)]);
        let lines: Vec<&str> = text.lines().collect();
        let (start, end) = if focus_line == 0 {
            (0, lines.len().min(200))
        } else {
            let center = focus_line.saturating_sub(1);
            (center.saturating_sub(5), (center + 6).min(lines.len()))
        };
        let mut preview = String::new();
        for number in start..end {
            preview.push_str(&format!("{:>5}: {}\n", number + 1, lines[number]));
        }
        if preview.is_empty() {
            preview = format!("{path} is empty");
        }
        preview
    }

    /// Build the persistent text index and rerun the current query.
    fn set_indexing(&mut self, enabled: bool) {
        self.text_index_ready = enabled && self.text_index.as_ref().is_some_and(|index| index.is_file());
        self.text_index_note = (!enabled).then(|| "Indexing is disabled in Settings".into());
        self.search_symbol_hits.clear();
        self.search_text_hits.clear();
        self.search_files_hits.clear();
        self.search_preview.clear();
        self.search_selected = None;
    }

    fn selected_commit_oid(&self) -> Option<String> {
        let index = self.selected?;
        let offset = index.checked_sub(self.log_start)?;
        self.commits.get(offset).map(|commit| commit.oid.clone())
    }

    fn cherry_pick_selected(&mut self) {
        let Some(oid) = self.selected_commit_oid() else {
            self.last_write_note = Some("cherry-pick: select a commit first".to_string());
            return;
        };
        self.last_write_note = Some(match cherry_pick(&self.repo_path, &oid) {
            Ok(()) => format!("cherry-pick applied {oid}"),
            Err(error) => format!("cherry-pick: {error}"),
        });
        self.refresh();
    }

    fn revert_selected(&mut self) {
        let Some(oid) = self.selected_commit_oid() else {
            self.last_write_note = Some("revert: select a commit first".to_string());
            return;
        };
        self.last_write_note = Some(match revert_commit(&self.repo_path, &oid) {
            Ok(()) => format!("revert created for {oid}"),
            Err(error) => format!("revert: {error}"),
        });
        self.refresh();
    }

    fn load_tags(&mut self) {
        match list_tags(&self.repo_path) {
            Ok(tags) => {
                self.tags = tags;
                self.tag_selected = self
                    .tag_selected
                    .filter(|index| *index < self.tags.len())
                    .or_else(|| (!self.tags.is_empty()).then_some(0));
            }
            Err(error) => self.tag_note = Some(format!("tags: {error}")),
        }
    }

    fn create_tag_from_input(&mut self, name: &str) {
        self.tag_note = Some(match create_tag(&self.repo_path, name, None) {
            Ok(()) => format!("created tag {name}"),
            Err(error) => format!("tag: {error}"),
        });
        self.load_tags();
    }

    fn delete_selected_tag(&mut self) {
        let Some(index) = self.tag_selected else {
            return;
        };
        let Some(tag) = self.tags.get(index).cloned() else {
            return;
        };
        self.tag_note = Some(match delete_tag(&self.repo_path, &tag.name) {
            Ok(()) => format!("deleted tag {}", tag.name),
            Err(error) => format!("tag: {error}"),
        });
        self.load_tags();
    }

    fn load_github(&mut self) {
        let Some(repository) = self.github_repo.clone() else {
            self.github_prs.clear();
            self.github_selected = None;
            self.github_detail.clear();
            self.github_note = Some("No GitHub remote in this repository.".to_string());
            return;
        };
        match github::list_pull_requests(&repository, &self.github_state) {
            Ok(requests) => {
                self.github_prs = requests;
                self.github_selected = if self.github_prs.is_empty() { None } else { Some(0) };
                self.github_note = None;
                self.load_github_detail();
            }
            Err(error) => {
                self.github_prs.clear();
                self.github_selected = None;
                self.github_detail.clear();
                self.github_note = Some(format!("GitHub: {error}"));
            }
        }
    }

    fn load_github_detail(&mut self) {
        let Some(repository) = self.github_repo.clone() else {
            return;
        };
        let Some(index) = self.github_selected else {
            self.github_detail.clear();
            return;
        };
        let Some(request) = self.github_prs.get(index).cloned() else {
            self.github_detail.clear();
            return;
        };
        self.github_detail = if self.github_show_diff {
            match github::pull_request_diff(&repository, &request.number) {
                Ok(text) => text,
                Err(error) => format!("GitHub: {error}"),
            }
        } else {
            match github::pull_request_text(&repository, &request.number) {
                Ok(text) => text,
                Err(error) => format!("GitHub: {error}"),
            }
        };
    }

    fn comment_selected_pr(&mut self, body: &str) {
        let Some(repository) = self.github_repo.clone() else {
            return;
        };
        let Some(index) = self.github_selected else {
            return;
        };
        let Some(request) = self.github_prs.get(index).cloned() else {
            return;
        };
        match github::comment(&repository, &request.number, body) {
            Ok(()) => {
                self.github_note = Some(format!("commented on #{}", request.number));
                self.load_github_detail();
            }
            Err(error) => self.github_note = Some(format!("GitHub: {error}")),
        }
    }

    fn create_pr(&mut self, title: &str, body: &str) {
        let Some(repository) = self.github_repo.clone() else {
            self.github_note = Some("GitHub: no GitHub remote".to_string());
            return;
        };
        let cwd = self.repo_path.clone();
        let base = match github::default_branch(&repository) {
            Ok(branch) => branch,
            Err(error) => {
                self.github_note = Some(format!("GitHub: {error}"));
                return;
            }
        };
        let head = match rebased_core::write_ops::checked_out_branch(&cwd) {
            Ok(branch) => branch,
            Err(error) => {
                self.github_note = Some(format!("GitHub: {error}"));
                return;
            }
        };
        match github::create_pull_request(&cwd, &repository, title, body, &base, &head) {
            Ok(url) => {
                self.load_github();
                self.github_note = Some(format!("created pull request: {url}"));
            }
            Err(error) => self.github_note = Some(format!("GitHub: {error}")),
        }
    }

    fn checkout_selected_pr(&mut self) {
        let Some(index) = self.github_selected else {
            return;
        };
        let Some(request) = self.github_prs.get(index).cloned() else {
            return;
        };
        let cwd = self.repo_path.clone();
        match github::checkout_pull_request(&cwd, &request.number) {
            Ok(note) => {
                self.refresh();
                self.load_github();
                self.github_note = Some(note);
            }
            Err(error) => self.github_note = Some(format!("GitHub: {error}")),
        }
    }

    fn load_gitlab(&mut self) {
        let Some(project) = self.gitlab_project.clone() else {
            self.gitlab_mrs.clear();
            self.gitlab_selected = None;
            self.gitlab_detail.clear();
            self.gitlab_note = Some("No gitlab.com remote in this repository.".to_string());
            return;
        };
        match gitlab::list_merge_requests(&project) {
            Ok(requests) => {
                self.gitlab_mrs = requests;
                self.gitlab_selected = if self.gitlab_mrs.is_empty() { None } else { Some(0) };
                self.gitlab_note = None;
                self.load_gitlab_detail();
            }
            Err(error) => {
                self.gitlab_mrs.clear();
                self.gitlab_selected = None;
                self.gitlab_detail.clear();
                self.gitlab_note = Some(format!("GitLab: {error}"));
            }
        }
    }

    fn load_gitlab_detail(&mut self) {
        let Some(project) = self.gitlab_project.clone() else {
            return;
        };
        let Some(index) = self.gitlab_selected else {
            self.gitlab_detail.clear();
            return;
        };
        let Some(request) = self.gitlab_mrs.get(index).cloned() else {
            self.gitlab_detail.clear();
            return;
        };
        self.gitlab_detail = match gitlab::merge_request_text(&project, &request.iid) {
            Ok(text) => text,
            Err(error) => format!("GitLab: {error}"),
        };
    }

    fn selected_gitlab(&self) -> Option<(String, String)> {
        let project = self.gitlab_project.clone()?;
        let request = self.gitlab_mrs.get(self.gitlab_selected?)?;
        Some((project, request.iid.clone()))
    }

    fn comment_selected_mr(&mut self, text: &str) {
        let Some((project, iid)) = self.selected_gitlab() else {
            self.gitlab_note = Some("No merge request selected".to_string());
            return;
        };
        self.gitlab_note = Some(match gitlab::comment_merge_request(&project, &iid, text) {
            Ok(_) => format!("comment added to !{iid}"),
            Err(error) => format!("GitLab: {error}"),
        });
        self.load_gitlab_detail();
    }

    fn create_mr(&mut self, title: &str, body: &str) {
        let Some(project) = self.gitlab_project.clone() else {
            return;
        };
        let source = match rebased_core::write_ops::checked_out_branch(&self.repo_path) {
            Ok(branch) => branch,
            Err(error) => {
                self.gitlab_note = Some(format!("GitLab: {error}"));
                return;
            }
        };
        let target = rebased_core::write_ops::origin_default_branch(&self.repo_path).unwrap_or_else(|| "main".to_string());
        self.gitlab_note = Some(match gitlab::create_merge_request(&project, &source, &target, title, body) {
            Ok(text) => text,
            Err(error) => format!("GitLab: {error}"),
        });
        self.load_gitlab();
    }

    fn approve_selected_mr(&mut self) {
        let Some((project, iid)) = self.selected_gitlab() else {
            return;
        };
        self.gitlab_note = Some(match gitlab::approve_merge_request(&project, &iid) {
            Ok(text) => text,
            Err(error) => format!("GitLab: {error}"),
        });
        self.load_gitlab_detail();
    }

    fn merge_selected_mr(&mut self) {
        let Some((project, iid)) = self.selected_gitlab() else {
            return;
        };
        self.gitlab_note = Some(match gitlab::merge_merge_request(&project, &iid) {
            Ok(text) => text,
            Err(error) => format!("GitLab: {error}"),
        });
        self.load_gitlab();
    }

    fn merge_selected_pr(&mut self) {
        let Some(index) = self.github_selected else {
            return;
        };
        let Some(request) = self.github_prs.get(index).cloned() else {
            return;
        };
        match github::merge_pull_request(&self.repo_path, &request.number) {
            Ok(()) => {
                self.load_github();
                self.github_note = Some(format!("merged #{}", request.number));
            }
            Err(error) => self.github_note = Some(format!("GitHub: {error}")),
        }
    }

    fn review_selected_pr(&mut self, body: &str) {
        let Some(index) = self.github_selected else {
            return;
        };
        let Some(request) = self.github_prs.get(index).cloned() else {
            return;
        };
        match github::review_comment(&self.repo_path, &request.number, body) {
            Ok(()) => {
                self.github_note = Some(format!("reviewed #{}", request.number));
                self.load_github_detail();
            }
            Err(error) => self.github_note = Some(format!("GitHub: {error}")),
        }
    }

    fn load_rebase(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        match session.log(0, 20) {
            Ok(mut commits) => {
                commits.reverse();
                self.rebase_base = commits
                    .first()
                    .and_then(|commit| session.commit_detail(&commit.oid).ok())
                    .and_then(|detail| detail.parents.first().cloned());
                self.rebase_actions = vec![RebaseAction::Pick; commits.len()];
                self.rebase_selected = if commits.is_empty() { None } else { Some(commits.len() - 1) };
                self.rebase_commits = commits;
                self.rebase_note = None;
            }
            Err(error) => self.rebase_note = Some(format!("rebase: {error}")),
        }
    }

    fn toggle_rebase_drop(&mut self) {
        let Some(index) = self.rebase_selected else {
            return;
        };
        if let Some(action) = self.rebase_actions.get_mut(index) {
            *action = if *action == RebaseAction::Drop {
                RebaseAction::Pick
            } else {
                RebaseAction::Drop
            };
        }
    }

    fn set_rebase_action(&mut self, action: RebaseAction) {
        let Some(index) = self.rebase_selected else {
            return;
        };
        if action != RebaseAction::Pick && index == 0 {
            self.rebase_note = Some("rebase: the first commit cannot squash or fixup".to_string());
            return;
        }
        if let Some(slot) = self.rebase_actions.get_mut(index) {
            *slot = action;
        }
    }

    fn move_rebase(&mut self, delta: isize) {
        let Some(index) = self.rebase_selected else {
            return;
        };
        let target = index as isize + delta;
        if target < 0 || target >= self.rebase_commits.len() as isize {
            return;
        }
        let target = target as usize;
        self.rebase_commits.swap(index, target);
        self.rebase_actions.swap(index, target);
        self.rebase_selected = Some(target);
    }

    fn run_rebase(&mut self) {
        let Some(base) = self.rebase_base.clone() else {
            self.rebase_note = Some("rebase: no parent commit".to_string());
            return;
        };
        if self.rebase_commits.is_empty() {
            return;
        }
        let steps: Vec<RebaseStep> = self
            .rebase_commits
            .iter()
            .zip(self.rebase_actions.iter())
            .map(|(commit, action)| RebaseStep {
                action: *action,
                oid: commit.oid.clone(),
            })
            .collect();
        self.rebase_note = Some(match interactive_rebase(&self.repo_path, &base, &steps) {
            Ok(outcome) => {
                self.refresh();
                format!(
                    "rebase: {} commit(s) applied, HEAD {}",
                    outcome.applied,
                    &outcome.head[..outcome.head.len().min(12)]
                )
            }
            Err(error) => format!("rebase: {error}"),
        });
        self.load_rebase();
    }

    fn load_project(&mut self) {
        match ls_files(&self.repo_path) {
            Ok(files) => {
                self.project_selected = self
                    .project_selected
                    .filter(|index| *index < files.len())
                    .or_else(|| (!files.is_empty()).then_some(0));
                self.project_files = files;
                self.load_project_preview();
            }
            Err(error) => {
                self.project_files.clear();
                self.project_selected = None;
                self.project_preview = format!("project: {error}");
            }
        }
    }

    fn load_project_preview(&mut self) {
        let Some(index) = self.project_selected else {
            self.project_preview.clear();
            return;
        };
        let Some(path) = self.project_files.get(index).cloned() else {
            return;
        };
        let Some(full) = resolve_inside(&self.repo_path, &path).ok() else {
            self.project_preview = format!("{path} leaves the repository");
            return;
        };
        match std::fs::read(full) {
            Ok(bytes) => {
                let end = bytes.len().min(16 * 1024);
                let text = String::from_utf8_lossy(&bytes[..end]);
                self.project_preview = text.lines().take(200).collect::<Vec<_>>().join("\n");
            }
            Err(error) => self.project_preview = format!("read {path}: {error}"),
        }
    }

    fn snapshot_local(&mut self, label: &str) {
        let paths: Vec<String> = self.status.iter().map(|entry| entry.path.clone()).collect();
        let repo = self.repo_path.clone();
        let Some(history) = self.local_history.as_mut() else {
            return;
        };
        match history.snapshot_paths(&repo, &paths, label) {
            Ok(snapshot) => {
                self.local_note = Some(format!("local history: snapshot {} with {} path(s)", snapshot.id, snapshot.files));
            }
            Err(error) => self.local_note = Some(format!("local history: {error}")),
        }
    }

    fn history_paths(&self) -> Vec<String> {
        let mut paths: Vec<_> = self
            .local_history
            .iter()
            .chain(self.imported.iter())
            .flat_map(|history| history.paths())
            .map(str::to_owned)
            .collect();
        paths.sort_unstable();
        paths.dedup();
        paths
    }

    fn move_history_path(&mut self, delta: isize) {
        let paths = self.history_paths();
        if paths.is_empty() {
            return;
        }
        let current = paths.iter().position(|path| Some(path) == self.local_path.as_ref()).unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(paths.len() as isize) as usize;
        self.local_path = Some(paths[next].clone());
        self.load_local();
    }

    fn load_local(&mut self) {
        if self.local_path.is_none() {
            self.local_path = self.selected_status_path_name().or_else(|| self.history_paths().into_iter().next());
        }
        self.local_revisions.clear();
        self.local_selected = None;
        let Some(path) = &self.local_path else { return };
        if let Some(history) = &self.local_history {
            self.local_revisions = history.file_revisions(path);
        }
        if let Some(imported) = &self.imported {
            self.local_revisions
                .extend(imported.file_revisions(path).into_iter().map(|mut revision| {
                    revision.blob = revision.blob.map(|id| format!("idea:{id}"));
                    revision
                }));
            self.local_revisions.sort_by_key(|item| std::cmp::Reverse(item.timestamp_ms));
        }
        self.local_selected = (!self.local_revisions.is_empty()).then_some(0);
    }

    fn revert_local(&mut self) {
        let Some(index) = self.local_selected else {
            return;
        };
        let Some(revision) = self.local_revisions.get(index).cloned() else {
            return;
        };
        let Some(blob) = revision.blob else {
            self.local_note = Some("local history: the path was absent in this snapshot".to_string());
            return;
        };
        let repo = self.repo_path.clone();
        let result = (|| {
            let native = self.local_history.as_mut().ok_or("Local history is not open")?;
            native.snapshot_paths(&repo, std::slice::from_ref(&revision.path), "before revert")?;
            if let Some(id) = blob.strip_prefix("idea:") {
                self.imported
                    .as_ref()
                    .ok_or("Imported history is disabled")?
                    .revert_file(&repo, &revision.path, id)?;
            } else {
                native.revert_file(&repo, &revision.path, &blob)?;
            }
            native.snapshot_paths(&repo, std::slice::from_ref(&revision.path), "revert")?;
            Ok::<_, String>(())
        })();
        self.local_note = Some(match result {
            Ok(()) => format!("reverted {} to snapshot {}", revision.path, revision.snapshot),
            Err(error) => format!("revert: {error}"),
        });
        self.refresh();
        self.load_local();
    }

    fn add_bookmark(&mut self) {
        let Some(path) = self.selected_status_path_name() else {
            self.bookmark_note = Some("select a Status path first".to_string());
            return;
        };
        let result = self.bookmarks.as_mut().map(|bookmarks| bookmarks.add(&path));
        self.bookmark_note = Some(match result {
            Some(Ok(true)) => format!("bookmarked {path}"),
            Some(Ok(false)) => format!("{path} is already bookmarked"),
            Some(Err(error)) => format!("bookmark: {error}"),
            None => "bookmarks are not open".to_string(),
        });
    }

    fn remove_bookmark(&mut self) {
        let index = self.bookmark_cursor;
        let result = self.bookmarks.as_mut().map(|bookmarks| bookmarks.remove_at(index));
        self.bookmark_note = Some(match result {
            Some(Ok(true)) => "bookmark removed".to_string(),
            Some(Ok(false)) => "no bookmark on this row".to_string(),
            Some(Err(error)) => format!("bookmark: {error}"),
            None => "bookmarks are not open".to_string(),
        });
        let remaining = self.bookmarks.as_ref().map(|bookmarks| bookmarks.paths().len()).unwrap_or(0);
        self.bookmark_cursor = self.bookmark_cursor.min(remaining.saturating_sub(1));
        self.load_bookmark_preview();
    }

    fn load_bookmark_preview(&mut self) {
        let Some(path) = self
            .bookmarks
            .as_ref()
            .and_then(|bookmarks| bookmarks.paths().get(self.bookmark_cursor))
            .cloned()
        else {
            self.bookmark_preview.clear();
            return;
        };
        let Some(full) = resolve_inside(&self.repo_path, &path).ok() else {
            self.bookmark_preview = format!("{path} leaves the repository");
            return;
        };
        match std::fs::read(full) {
            Ok(bytes) => {
                let end = bytes.len().min(16 * 1024);
                self.bookmark_preview = String::from_utf8_lossy(&bytes[..end])
                    .lines()
                    .take(200)
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            Err(error) => self.bookmark_preview = format!("read {path}: {error}"),
        }
    }

    fn rebuild_status_groups(&mut self) {
        self.status_changes.clear();
        self.status_untracked.clear();
        for (index, entry) in self.status.iter().enumerate() {
            if entry.index == '?' || entry.worktree == '?' {
                self.status_untracked.push(index);
            } else {
                self.status_changes.push(index);
            }
        }
        self.rebuild_change_tree();
    }

    fn rebuild_change_tree(&mut self) {
        self.change_rows = build_change_rows(&self.status, &self.status_changes, &self.expanded_change_dirs);
        self.untracked_rows = build_change_rows(&self.status, &self.status_untracked, &self.expanded_untracked_dirs);
    }

    fn toggle_change_dir(&mut self, path: &str, untracked: bool) {
        let set = if untracked {
            &mut self.expanded_untracked_dirs
        } else {
            &mut self.expanded_change_dirs
        };
        if !set.remove(path) {
            set.insert(path.to_string());
        }
        self.rebuild_change_tree();
    }

    fn toggle_staged(&mut self, index: usize) {
        let Some(entry) = self.status.get(index).cloned() else {
            return;
        };
        let Some(session) = self.session.clone() else {
            return;
        };
        let result = if entry.index == '?' || entry.worktree == '?' {
            session.stage_path(&entry.path, false)
        } else if entry.index != ' ' {
            session.unstage_path(&entry.path)
        } else {
            session.stage_path(&entry.path, false)
        };
        self.last_write_note = Some(match result {
            Ok(()) => format!("index: {}", entry.path),
            Err(error) => format!("index {}: {error}", entry.path),
        });
        self.refresh();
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
                self.rebuild_status_groups();
                self.status_selected = previous_path
                    .and_then(|path| self.status.iter().position(|entry| entry.path == path))
                    .or_else(|| if self.status.is_empty() { None } else { Some(0) });
            }
            Err(error) => self.error = Some(format!("status: {error}")),
        }
        self.refresh_log(true);
    }

    fn refresh_log(&mut self, preserve: bool) {
        let Some(session) = &self.session else {
            return;
        };
        let query = self.log_query();
        let count = if query.is_empty() {
            session.commit_count_fast()
        } else {
            session.log_query_count(&query)
        };
        let total = match count {
            Ok(total) => total,
            Err(error) => {
                self.error = Some(format!("count: {error}"));
                return;
            }
        };
        let (start, selection) = if preserve {
            (log_refresh::page_start(self, total), log_refresh::Selection::capture(self))
        } else {
            (0, log_refresh::Selection::default())
        };
        if self.load_log_page(start, total) {
            self.preserve_log_view = preserve;
            selection.restore(self);
        }
    }

    /// Load one page of commit summaries. `start` is the skip count.
    ///
    /// The method returns false when the Git read fails. The caller keeps the
    /// current page in that case.
    fn load_log_page(&mut self, start: usize, total: usize) -> bool {
        let Some(session) = self.session.clone() else {
            return false;
        };
        let start = start.min(total.saturating_sub(1));
        let limit = page_limit_for(total, start, COMMIT_LOG_PAGE);
        let query = self.log_query();
        let result = if query.is_empty() {
            session.log(start, limit)
        } else {
            session.log_query(start, limit, &query)
        };
        match result {
            Ok(commits) => {
                self.commits = commits;
                self.rebuild_graph_rows();
                self.log_start = start;
                self.log_total = total;
                self.log_revision += 1;
                self.preserve_log_view = false;
                true
            }
            Err(error) => {
                self.error = Some(format!("log: {error}"));
                false
            }
        }
    }

    fn rebuild_graph_rows(&mut self) {
        let input: Vec<(&str, &[String])> = self
            .commits
            .iter()
            .map(|commit| (commit.oid.as_str(), commit.parents.as_slice()))
            .collect();
        self.graph_rows = layout_graph_lanes(&input);
    }

    /// Load the page that holds the global commit index when it is absent.
    fn ensure_loaded(&mut self, index: usize) -> bool {
        if index < self.log_start || index >= self.log_start.saturating_add(self.commits.len()) {
            let start = page_start_for(index, COMMIT_LOG_PAGE);
            return self.load_log_page(start, self.log_total);
        }
        true
    }

    fn load_commit_set(&mut self, indices: &[usize]) {
        if indices.len() <= 1 {
            if let Some(index) = indices.first().copied() {
                self.load_commit(index);
            } else {
                self.selected = None;
                self.selected_commits.clear();
                self.multi_detail.clear();
                self.detail = None;
                self.diff.clear();
                self.diff_page = None;
            }
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let summaries: Vec<_> = indices
            .iter()
            .take(50)
            .filter_map(|index| self.commits.get(index.checked_sub(self.log_start)?))
            .collect();
        let details = session.selected_details(&summaries).unwrap_or_else(|error| {
            self.error = Some(format!("Selected commits: {error}"));
            Vec::new()
        });
        self.selected = indices.last().copied();
        self.selected_commits = indices.to_vec();
        self.detail = details.first().cloned();
        self.multi_detail = details;
        self.diff.clear();
        self.diff_page = None;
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
        self.selected_commits = vec![index];
        self.multi_detail.clear();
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
    fn load_file_diff(&mut self, path: &str) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(detail) = self.detail.clone() else {
            return;
        };
        let parent = detail.parents.first().cloned().or_else(|| session.empty_tree_oid().ok());
        let Some(parent) = parent else {
            return;
        };
        if let Ok(text) = session.text_diff_honoring_attributes(&parent, &detail.summary.oid, Some(path)) {
            let total = paged_rows(&text, 0, 0).total_rows;
            self.diff = paged_rows(&text, 0, total).lines;
            self.diff_page = None;
        }
    }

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
        .env("GIT_OPTIONAL_LOCKS", "0")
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
    fn ensure_terminal(&mut self, cx: &mut Context<Self>) -> gpui::Entity<terminal::Terminal> {
        if self.terminal.as_ref().is_none_or(|terminal| terminal.read(cx).exited()) {
            let path = self.git.repo_path.clone();
            self.terminal = Some(cx.new(|cx| terminal::Terminal::new(path, cx)));
        }
        self.terminal.clone().expect("terminal initialized")
    }

    fn show_console_tab(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.console_tab = tab;
        self.workspace_target = Some(WorkspacePanelKind::Console);
        if tab == 2 {
            let terminal = self.ensure_terminal(cx);
            window.focus(&terminal.read(cx).focus_handle(cx), cx);
        } else {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn new(session_marker: PathBuf, startup_note: Option<String>, restore_recent: bool, cx: &mut Context<Self>) -> Self {
        let settings_path = default_path();
        let mut settings = Settings::load(&settings_path);
        let cli = std::env::args().nth(1);
        let env_repo = std::env::var("REBASED_REPO").ok();
        let cwd = std::env::current_dir().ok();
        let mut resolved = resolve_repository(cli.as_deref(), env_repo.as_deref(), cwd.as_deref());
        if resolved.is_none() && restore_recent {
            resolved = settings
                .recent
                .first()
                .and_then(|path| resolve_repository(None, Some(&path.to_string_lossy()), None));
        }
        if resolved.is_none() && std::env::var_os("REBASED_FIXTURE").is_some() {
            resolved = create_fixture().ok();
        }
        let (mut git, surface) = match resolved {
            Some(path) => {
                settings.push_recent(path.clone());
                settings.save(&settings_path).ok();
                (GitPanel::open(&path, "repository"), Surface::Status)
            }
            None => (GitPanel::empty(), Surface::Welcome),
        };
        git.set_indexing(settings.enable_indexing);
        let log_layout = if settings.log_in_editor {
            LogLayout::EditorArea
        } else {
            LogLayout::ToolWindow
        };
        let surface = match std::env::var("REBASED_START").ok().as_deref() {
            Some("log") => Surface::CommitLog,
            Some("status") => Surface::Status,
            Some("settings") => Surface::Settings,
            _ if std::env::var_os("REBASED_FRAME_LOG").is_some() => Surface::Log,
            _ => surface,
        };

        let mut view = RootView {
            surface,
            session_marker,
            startup_note,
            log_layout,
            log: VirtualLog::new(DEFAULT_LOG_LINES),
            editor: None,
            diff: diff_lines(DIFF_OLD, DIFF_NEW),
            merge: merge(MERGE_BASE, MERGE_OURS, MERGE_THEIRS),
            git,
            settings,
            import_backup: settings_path.with_extension("before-import.txt").exists(),
            settings_note: None,
            settings_path,
            settings_selected: 0,
            commit_pane_width: 240.0,
            log_list_width: 620.0,
            drag_split: None,
            detail_expanded: HashSet::new(),
            detail_selected: None,
            log_speed_search: String::new(),
            log_focused: surface == Surface::CommitLog,
            kit_dark: None,
            log_table: None,
            log_table_subscription: None,
            workspace_dock: None,
            workspace: None,
            workspace_target: (surface == Surface::CommitLog).then_some(WorkspacePanelKind::Log),
            log_popup: None,
            console_tab: 1,
            terminal: None,
            indexing: None,
            welcome_selected: 0,
            welcome_note: None,
            clone_pending_url: None,
            clone_pending_destination: None,
            input: None,
            input_text: String::new(),
            frame_log: std::env::var_os("REBASED_FRAME_LOG").map(PathBuf::from),
            frame_started: false,
            frame_samples: Vec::new(),
            last_frame: None,
            log_scroll: UniformListScrollHandle::new(),
            log_offset: 0,
            multi_cursor: 0,
            multi_selected: Vec::new(),
            multi_commits: Vec::new(),
            multi_note: None,
            focus_handle: cx.focus_handle(),
            status_scroll: UniformListScrollHandle::new(),
            untracked_scroll: UniformListScrollHandle::new(),
            diff_scroll: UniformListScrollHandle::new(),
            write_diff_scroll: UniformListScrollHandle::new(),
            merge_scroll: ScrollHandle::new(),
        };
        if let Some(command) = std::env::var_os("REBASED_TERMINAL_COMMAND") {
            view.console_tab = 2;
            view.workspace_target = Some(WorkspacePanelKind::Console);
            view.surface = Surface::Status;
            view.ensure_terminal(cx)
                .update(cx, |term, cx| term.write(format!("{}\r", command.to_string_lossy()).as_bytes(), cx));
        }
        view
    }

    fn load_merge_view(&mut self, cx: &mut Context<Self>) {
        if self.git.conflicted.is_empty() {
            self.git.load_conflicted();
        }
        let Some(path) = self.git.conflicted.first().cloned() else {
            return;
        };
        let Some(session) = self.git.session.clone() else {
            return;
        };
        match session.merge_versions(&path) {
            Ok((base, ours, theirs)) => {
                self.merge = merge(&base, &ours, &theirs);
                self.git.merge_path = Some(path);
            }
            Err(error) => self.git.merge_result_note = Some(format!("merge {path}: {error}")),
        }
        cx.notify();
    }

    fn start_split(&mut self, target: SplitTarget, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let start_x = f32::from(event.position.x);
        self.drag_split = Some(match target {
            SplitTarget::CommitPane => SplitDrag::CommitPane {
                start_x,
                start_width: self.commit_pane_width,
            },
            SplitTarget::LogList => SplitDrag::LogList {
                start_x,
                start_width: self.log_list_width,
            },
        });
        cx.notify();
    }

    fn drag_split(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag_split else {
            return;
        };
        let delta = f32::from(event.position.x)
            - match drag {
                SplitDrag::CommitPane { start_x, .. } | SplitDrag::LogList { start_x, .. } => start_x,
            };
        match drag {
            SplitDrag::CommitPane { start_width, .. } => {
                self.commit_pane_width = (start_width + delta).clamp(180.0, 420.0);
            }
            SplitDrag::LogList { start_width, .. } => {
                self.log_list_width = (start_width + delta).clamp(300.0, 900.0);
            }
        }
        cx.notify();
    }

    fn cancel_indexing(&mut self) {
        if let Some(token) = self.indexing.take() {
            token.cancel();
        }
    }

    fn start_indexing(&mut self, incremental: bool, cx: &mut Context<Self>) {
        if !self.settings.enable_indexing || self.indexing.is_some() {
            return;
        }
        let Some(index) = self.git.text_index.clone() else { return };
        let repo = self.git.repo_path.clone();
        let token = rebased_core::CancelToken::new();
        self.indexing = Some(token.clone());
        self.git.text_index_note = Some("Updating index...".into());
        cx.spawn(async move |this, cx| {
            let cancel = token.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    if incremental {
                        rebased_core::text_index::refresh_text_index(&repo, &index, Some(&cancel))
                    } else {
                        build_text_index(&repo, &index, Some(&cancel))
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if token.is_cancelled() {
                    return;
                }
                this.indexing = None;
                match result {
                    Ok(stats) => {
                        this.git.text_index_ready = true;
                        this.git.text_index_note =
                            Some(format!("{} files, {} reused, {} skipped", stats.files, stats.reused, stats.skipped));
                        if this.surface == Surface::Search {
                            let query = this.git.search_query.clone();
                            this.git.run_search(&query);
                        }
                    }
                    Err(error) => this.git.text_index_note = Some(format!("Index: {error}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_history_import(&mut self, cx: &mut Context<Self>) {
        if self.git.importing || self.git.session.is_none() {
            return;
        }
        let repo = self.git.repo_path.clone();
        let base = repo_history_dir(&repo);
        self.git.importing = true;
        self.git.local_note = Some("Checking IntelliJ history...".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = repo.clone();
            let result = cx
                .background_executor()
                .spawn(async move { idea_import::toggle(&base, &path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.git.repo_path != repo {
                    return;
                }
                this.git.importing = false;
                this.git.local_note = Some(match result {
                    Ok(imported) => {
                        let note = imported.as_ref().map_or_else(
                            || "Import disabled. Native history is unchanged.".to_owned(),
                            |history| format!("{} verified IntelliJ revisions", history.snapshots().len()),
                        );
                        this.git.imported = imported;
                        this.git.local_path = None;
                        this.git.load_local();
                        note
                    }
                    Err(error) => format!("Import: {error}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn set_surface(&mut self, surface: Surface, cx: &mut Context<Self>) {
        self.surface = surface;
        self.workspace_target = match surface {
            Surface::CommitLog => Some(WorkspacePanelKind::Log),
            Surface::CommitDiff => Some(WorkspacePanelKind::Diff),
            Surface::Status => Some(WorkspacePanelKind::Commit),
            _ => None,
        };
        self.log_focused = surface == Surface::CommitLog;
        if surface != Surface::Commit {
            self.input = None;
            self.input_text.clear();
        }
        match surface {
            Surface::Editor if self.editor.is_none() => {
                self.editor = open_editor_sample().ok();
            }
            Surface::WriteDiff => self.git.sync_write_diff(),
            Surface::WriteMerge => self.git.enter_write_merge(),
            Surface::Merge => self.load_merge_view(cx),
            Surface::Commit => {
                self.input = Some(InputKind::CommitMessage);
                self.input_text = self.git.write_message.clone();
            }
            Surface::Branches => self.git.load_branches(),
            Surface::Stash => self.git.load_stashes(),
            Surface::Blame => self.git.load_blame(),
            Surface::History => self.git.load_file_history(),
            Surface::Shelf => self.git.load_shelf(),
            Surface::Search => {
                if self.git.text_index_ready {
                    self.start_indexing(true, cx);
                }
                self.input = Some(InputKind::SearchQuery);
                self.input_text = self.git.search_query.clone();
                self.git.load_search_preview();
            }
            Surface::Rebase => self.git.load_rebase(),
            Surface::Project => self.git.load_project(),
            Surface::LocalHistory => {
                self.git.local_path = None;
                self.git.load_local();
            }
            Surface::Bookmarks => self.git.load_bookmark_preview(),
            Surface::Tags => self.git.load_tags(),
            Surface::GitHub => self.git.load_github(),
            Surface::GitLab => self.git.load_gitlab(),
            Surface::Credentials => self.git.load_credentials(),
            _ => {}
        }
        cx.notify();
    }

    /// Handle one key press of the navigation, write and settings model.
    ///
    /// Bindings: `1` Status, `2` Commit log, `3` Commit diff, `4` Diff
    /// (write), `5` Merge (git), `6` Commit, `7` Branches, `8` Credentials,
    /// `9` Settings. Tab cycles the repository surfaces. Up/Down or `k`/`j`
    /// move the selection. Enter opens the selected item. On Branches, `n`
    /// starts a new branch name. On Settings, Space toggles the selected row.
    /// Escape returns to the parent surface.
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key == "tab" && !modifiers.alt && !modifiers.platform {
            if modifiers.control {
                let next = match self.surface {
                    Surface::Status => Surface::CommitLog,
                    Surface::CommitLog => Surface::CommitDiff,
                    Surface::CommitDiff => Surface::Commit,
                    Surface::Commit => Surface::WriteDiff,
                    Surface::WriteDiff => Surface::WriteMerge,
                    Surface::WriteMerge => Surface::Branches,
                    Surface::Branches => Surface::Stash,
                    Surface::Stash => Surface::Blame,
                    Surface::Blame => Surface::History,
                    Surface::History => Surface::Shelf,
                    Surface::Shelf => Surface::Search,
                    Surface::Search => Surface::Rebase,
                    Surface::Rebase => Surface::Project,
                    Surface::Project => Surface::LocalHistory,
                    Surface::LocalHistory => Surface::Multi,
                    Surface::Multi => Surface::Bookmarks,
                    Surface::Bookmarks => Surface::Tags,
                    Surface::Tags => Surface::GitHub,
                    Surface::GitHub => Surface::GitLab,
                    Surface::GitLab => Surface::Credentials,
                    Surface::Credentials => Surface::Settings,
                    _ => Surface::Status,
                };
                self.set_surface(next, cx);
                window.focus(&self.focus_handle, cx);
            } else if modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            cx.stop_propagation();
            return;
        }
        if matches!(event.keystroke.key.as_str(), "space" | "enter") && !self.focus_handle.is_focused(window) && self.input.is_none() {
            return;
        }
        if event.keystroke.key == "f2" || (modifiers.control && event.keystroke.key == "t") {
            if self
                .terminal
                .as_ref()
                .is_some_and(|term| term.read(cx).focus_handle(cx).is_focused(window))
            {
                window.focus(&self.focus_handle, cx);
            } else {
                if self.surface != Surface::Status {
                    self.set_surface(Surface::Status, cx);
                }
                self.show_console_tab(2, window, cx);
            }
            return;
        }
        let log_active = self.surface == Surface::CommitLog || (self.surface == Surface::Status && self.log_focused);
        if modifiers.secondary(cx) && log_active && self.input.is_none() && event.keystroke.key == "a" {
            self.select_all_log(cx);
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        if self.input.is_some() {
            self.handle_input_key(event, cx);
            return;
        }
        if event.keystroke.key == "escape" && self.log_popup.take().is_some() {
            cx.notify();
            return;
        }
        if event.keystroke.key == "escape" && !self.log_speed_search.is_empty() {
            self.log_speed_search.clear();
            cx.notify();
            return;
        }
        if log_active {
            let key = event.keystroke.key.as_str();
            if key == "/" || key == "slash" || key == "oem_2" {
                self.log_speed_search.clear();
                self.input = Some(InputKind::LogFilter);
                self.input_text = self.git.log_filter.clone().unwrap_or_default();
                cx.notify();
                return;
            }
            if key == "backspace" && !self.log_speed_search.is_empty() {
                self.log_speed_search.pop();
                self.speed_search_log(cx);
                return;
            }
            if key.chars().count() == 1 && (!self.log_speed_search.is_empty() || !key.as_bytes()[0].is_ascii_digit()) {
                self.log_speed_search.push_str(key);
                self.speed_search_log(cx);
                return;
            }
        }
        if modifiers.shift && log_active && matches!(event.keystroke.key.as_str(), "up" | "down") {
            self.extend_log_selection(if event.keystroke.key == "down" { 1 } else { -1 }, cx);
            return;
        }
        match event.keystroke.key.as_str() {
            "1" => self.set_surface(Surface::Status, cx),
            "2" => self.set_surface(Surface::CommitLog, cx),
            "3" => self.set_surface(Surface::CommitDiff, cx),
            "4" => self.set_surface(Surface::WriteDiff, cx),
            "5" => self.set_surface(Surface::WriteMerge, cx),
            "6" => self.set_surface(Surface::Commit, cx),
            "7" => self.set_surface(Surface::Branches, cx),
            "8" => self.set_surface(Surface::Credentials, cx),
            "9" => self.set_surface(Surface::Settings, cx),
            "0" => self.set_surface(Surface::Log, cx),
            "e" => self.set_surface(Surface::Editor, cx),
            "c" if self.surface == Surface::Welcome => {
                self.input = Some(InputKind::CloneUrl);
                self.input_text.clear();
                cx.notify();
            }
            "o" => {
                if self.surface == Surface::GitHub {
                    self.git.checkout_selected_pr();
                    cx.notify();
                } else if self.surface == Surface::Welcome {
                    self.input = Some(InputKind::OpenPath);
                    self.input_text.clear();
                    cx.notify();
                } else {
                    self.set_surface(Surface::Diff, cx);
                }
            }
            "m" => {
                if self.surface == Surface::GitHub {
                    self.input = Some(InputKind::GitHubMergeConfirm);
                    self.input_text.clear();
                    cx.notify();
                } else {
                    self.set_surface(Surface::Merge, cx);
                }
            }
            "z" => self.set_surface(Surface::Stash, cx),
            "v" => self.set_surface(Surface::Blame, cx),
            "y" => self.set_surface(Surface::History, cx),
            "x" => self.set_surface(Surface::Shelf, cx),
            "g" => {
                if event.keystroke.modifiers.shift {
                    self.set_surface(Surface::GitHub, cx);
                } else {
                    self.set_surface(Surface::Search, cx);
                }
            }
            "r" => {
                if self.surface == Surface::GitHub {
                    self.input = Some(InputKind::GitHubReview);
                    self.input_text.clear();
                    cx.notify();
                } else if self.surface == Surface::GitLab {
                    self.git.load_gitlab();
                    cx.notify();
                } else if self.surface == Surface::CommitLog {
                    self.git.revert_selected();
                    cx.notify();
                } else {
                    self.set_surface(Surface::Rebase, cx);
                }
            }
            "b" => self.set_surface(Surface::Project, cx),
            "l" => self.set_surface(Surface::LocalHistory, cx),
            "w" => self.set_surface(Surface::Multi, cx),
            "t" => {
                if self.surface == Surface::WriteDiff {
                    self.git.toggle_write_diff_mode();
                    cx.notify();
                } else {
                    self.set_surface(Surface::Tags, cx);
                }
            }
            "q" => self.set_surface(Surface::Bookmarks, cx),
            "up" | "k" => self.move_selection(-1, cx),
            "down" | "j" => self.move_selection(1, cx),
            "left" if log_active => self.select_log_related(true, cx),
            "right" if log_active => self.select_log_related(false, cx),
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
                Surface::Welcome => self.open_selected_recent(cx),
                Surface::CommitLog | Surface::Status if log_active => {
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
                Surface::Branches => self.switch_selected_branch(cx),
                Surface::Settings => self.toggle_setting(self.settings_selected, cx),
                Surface::Stash => {
                    self.git.pop_selected_stash();
                    cx.notify();
                }
                Surface::Shelf => {
                    self.git.apply_selected_shelf();
                    cx.notify();
                }
                Surface::LocalHistory => {
                    self.git.revert_local();
                    cx.notify();
                }
                Surface::Multi => {
                    self.load_multi();
                    cx.notify();
                }
                Surface::Bookmarks => {
                    self.git.load_bookmark_preview();
                    cx.notify();
                }
                Surface::Search => self.activate_search(cx),
                _ => {}
            },
            "n" if self.surface == Surface::Branches => {
                self.input = Some(InputKind::BranchName);
                self.input_text.clear();
                cx.notify();
            }
            "p" if self.surface == Surface::Stash => {
                self.git.push_stash();
                cx.notify();
            }
            "a" if self.surface == Surface::Stash => {
                self.git.pop_selected_stash();
                cx.notify();
            }
            "d" if self.surface == Surface::Stash => {
                self.git.drop_selected_stash();
                cx.notify();
            }
            "p" if self.surface == Surface::CommitLog => {
                self.git.cherry_pick_selected();
                cx.notify();
            }
            "p" if self.surface == Surface::Shelf => {
                self.input = Some(InputKind::ShelfName);
                self.input_text.clear();
                cx.notify();
            }
            "a" if self.surface == Surface::Shelf => {
                self.git.apply_selected_shelf();
                cx.notify();
            }
            "d" if self.surface == Surface::Shelf => {
                self.git.delete_selected_shelf();
                cx.notify();
            }
            "d" if self.surface == Surface::Rebase => {
                self.git.toggle_rebase_drop();
                cx.notify();
            }
            "f" if self.surface == Surface::Rebase => {
                self.git.set_rebase_action(RebaseAction::Fixup);
                cx.notify();
            }
            "s" if self.surface == Surface::Rebase => {
                self.git.set_rebase_action(RebaseAction::Squash);
                cx.notify();
            }
            "p" if self.surface == Surface::Rebase => {
                self.git.set_rebase_action(RebaseAction::Pick);
                cx.notify();
            }
            "[" if self.surface == Surface::Rebase => {
                self.git.move_rebase(-1);
                cx.notify();
            }
            "]" if self.surface == Surface::Rebase => {
                self.git.move_rebase(1);
                cx.notify();
            }
            "a" if self.surface == Surface::Rebase => {
                self.git.run_rebase();
                cx.notify();
            }
            "i" if self.surface == Surface::LocalHistory => self.toggle_history_import(cx),
            "left" | "right" if self.surface == Surface::LocalHistory => {
                self.git.move_history_path(if event.keystroke.key == "left" { -1 } else { 1 });
                cx.notify();
            }
            "s" if self.surface == Surface::LocalHistory => {
                self.git.snapshot_local("manual");
                self.git.load_local();
                cx.notify();
            }
            "i" if self.surface == Surface::Search => {
                self.start_indexing(false, cx);
                cx.notify();
            }
            "c" if self.surface == Surface::GitHub => {
                self.input = Some(InputKind::GitHubComment);
                self.input_text.clear();
                cx.notify();
            }
            "n" if self.surface == Surface::GitHub => {
                self.input = Some(InputKind::GitHubTitle);
                self.input_text.clear();
                cx.notify();
            }
            "d" if self.surface == Surface::GitHub => {
                self.git.github_show_diff = !self.git.github_show_diff;
                self.git.load_github_detail();
                cx.notify();
            }
            "c" if self.surface == Surface::GitLab => {
                self.input = Some(InputKind::GitLabComment);
                self.input_text.clear();
                cx.notify();
            }
            "n" if self.surface == Surface::GitLab => {
                self.input = Some(InputKind::GitLabTitle);
                self.input_text.clear();
                cx.notify();
            }
            "a" if self.surface == Surface::GitLab => {
                self.git.approve_selected_mr();
                cx.notify();
            }
            "p" if self.surface == Surface::GitLab => {
                self.git.merge_selected_mr();
                cx.notify();
            }
            "f" if self.surface == Surface::GitHub => {
                self.git.github_state = match self.git.github_state.as_str() {
                    "all" => "open",
                    "open" => "closed",
                    "closed" => "merged",
                    _ => "all",
                }
                .to_string();
                self.git.load_github();
                cx.notify();
            }
            "c" if self.surface == Surface::Search => {
                self.git.toggle_search_case();
                cx.notify();
            }
            "space" if self.surface == Surface::Multi => {
                self.toggle_multi_repo();
                cx.notify();
            }
            "a" if self.surface == Surface::Bookmarks => {
                self.git.add_bookmark();
                cx.notify();
            }
            "d" if self.surface == Surface::Bookmarks => {
                self.git.remove_bookmark();
                cx.notify();
            }
            "n" if self.surface == Surface::Tags => {
                self.input = Some(InputKind::TagName);
                self.input_text.clear();
                cx.notify();
            }
            "d" if self.surface == Surface::Tags => {
                self.git.delete_selected_tag();
                cx.notify();
            }
            "space" if self.surface == Surface::Settings => self.toggle_setting(self.settings_selected, cx),
            "/" if self.surface == Surface::CommitLog => {
                self.input = Some(InputKind::LogFilter);
                self.input_text = self.git.log_filter.clone().unwrap_or_default();
                cx.notify();
            }
            "s" if self.surface == Surface::Status => {
                self.git.stage_selected();
                cx.notify();
            }
            "u" if self.surface == Surface::Status => {
                self.git.unstage_selected();
                cx.notify();
            }
            "c" if self.surface == Surface::Status => {
                self.git.submit_index(false);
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
            "escape" => match self.surface {
                Surface::CommitDiff => self.set_surface(Surface::CommitLog, cx),
                Surface::CommitLog => {
                    if self.git.log_filter.is_some() {
                        self.git.clear_log_filter();
                        cx.notify();
                    }
                }
                Surface::Commit
                | Surface::Branches
                | Surface::Stash
                | Surface::Blame
                | Surface::History
                | Surface::Shelf
                | Surface::Search
                | Surface::Rebase
                | Surface::Project
                | Surface::LocalHistory
                | Surface::Multi
                | Surface::Bookmarks
                | Surface::Tags
                | Surface::GitHub
                | Surface::GitLab
                | Surface::Credentials
                | Surface::Settings
                | Surface::WriteDiff
                | Surface::WriteMerge => self.set_surface(Surface::Status, cx),
                _ => {}
            },
            _ => {}
        }
    }

    /// Handle keys while a text field owns the keyboard.
    fn handle_input_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                self.input = None;
                self.input_text.clear();
            }
            "enter" if self.input == Some(InputKind::CommitMessage) && self.surface == Surface::Status => {
                self.input_text.push('\n');
            }
            "enter" => {
                let kind = self.input.take();
                let text = self.input_text.trim().to_string();
                self.input_text.clear();
                match kind {
                    Some(InputKind::BranchName) => {
                        if !text.is_empty() {
                            self.git.create_and_switch_branch(&text);
                        }
                        self.set_surface(Surface::Branches, cx);
                    }
                    Some(InputKind::CommitMessage) => {
                        if !text.is_empty() {
                            self.git.write_message = text;
                            self.git.submit_index(false);
                        }
                        self.set_surface(Surface::Status, cx);
                    }
                    Some(InputKind::LogFilter) => {
                        self.git.apply_log_filter(&text);
                        self.set_surface(Surface::CommitLog, cx);
                    }
                    Some(InputKind::ShelfName) => {
                        if !text.is_empty() {
                            self.git.save_shelf(&text);
                        }
                        self.set_surface(Surface::Shelf, cx);
                    }
                    Some(InputKind::SearchQuery) => {
                        self.git.run_search(&text);
                        self.set_surface(Surface::Search, cx);
                    }
                    Some(InputKind::OpenPath) => {
                        if !text.is_empty() {
                            self.open_repository(PathBuf::from(text), cx);
                        }
                    }
                    Some(InputKind::GitHubComment) => {
                        if !text.is_empty() {
                            self.git.comment_selected_pr(&text);
                        }
                        cx.notify();
                    }
                    Some(InputKind::GitHubTitle) => {
                        if text.is_empty() {
                            self.set_surface(Surface::GitHub, cx);
                        } else {
                            self.git.github_pending_title = Some(text);
                            self.input = Some(InputKind::GitHubBody);
                            self.input_text.clear();
                            cx.notify();
                        }
                    }
                    Some(InputKind::GitHubBody) => {
                        let title = self.git.github_pending_title.take().unwrap_or_default();
                        if !title.is_empty() {
                            self.git.create_pr(&title, &text);
                        }
                        cx.notify();
                    }
                    Some(InputKind::GitHubReview) => {
                        if !text.is_empty() {
                            self.git.review_selected_pr(&text);
                        }
                        cx.notify();
                    }
                    Some(InputKind::GitHubMergeConfirm) => {
                        if text == "merge" {
                            self.git.merge_selected_pr();
                        } else {
                            self.git.github_note = Some("merge cancelled; type merge to confirm".to_string());
                        }
                        cx.notify();
                    }
                    Some(InputKind::GitLabComment) => {
                        if !text.is_empty() {
                            self.git.comment_selected_mr(&text);
                        }
                        cx.notify();
                    }
                    Some(InputKind::GitLabTitle) => {
                        if text.is_empty() {
                            self.set_surface(Surface::GitLab, cx);
                        } else {
                            self.git.gitlab_pending_title = Some(text);
                            self.input = Some(InputKind::GitLabBody);
                            self.input_text.clear();
                            cx.notify();
                        }
                    }
                    Some(InputKind::GitLabBody) => {
                        let title = self.git.gitlab_pending_title.take().unwrap_or_default();
                        if !title.is_empty() {
                            self.git.create_mr(&title, &text);
                        }
                        cx.notify();
                    }
                    Some(InputKind::CloneUrl) => {
                        if !text.is_empty() {
                            let destination = Self::default_clone_destination(&text);
                            self.clone_pending_url = Some(text);
                            self.clone_pending_destination = Some(destination.clone());
                            self.input = Some(InputKind::CloneDestination);
                            self.input_text = destination.display().to_string();
                            cx.notify();
                        }
                    }
                    Some(InputKind::CloneDestination) => {
                        let url = self.clone_pending_url.take().unwrap_or_default();
                        let destination = if text.is_empty() {
                            self.clone_pending_destination.take()
                        } else {
                            Some(PathBuf::from(text))
                        };
                        if let (false, Some(destination)) = (url.is_empty(), destination) {
                            self.clone_to(&url, &destination, cx);
                        }
                    }
                    Some(InputKind::TagName) => {
                        if !text.is_empty() {
                            self.git.create_tag_from_input(&text);
                        }
                        self.set_surface(Surface::Tags, cx);
                    }
                    None => {}
                }
            }
            "backspace" => {
                self.input_text.pop();
            }
            "space" => self.input_text.push(' '),
            _ => {
                if let Some(text) = &event.keystroke.key_char {
                    if !text.is_empty() && !text.chars().any(char::is_control) {
                        self.input_text.push_str(text);
                    }
                }
            }
        }
        if self.input == Some(InputKind::CommitMessage) {
            self.git.write_message.clone_from(&self.input_text);
        }
        cx.notify();
    }

    /// Default destination for a clone URL: `<settings dir>/clones/<name>`, with a
    /// numeric suffix when that directory already exists.
    fn default_clone_destination(url: &str) -> PathBuf {
        let base = default_path().parent().unwrap_or(Path::new(".")).join("clones");
        let raw_name = url.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or("repository");
        let name = raw_name.trim_end_matches(".git");
        let name = if name.is_empty() { "repository" } else { name };
        let mut destination = base.join(name);
        let mut counter = 2usize;
        while destination.exists() {
            destination = base.join(format!("{name}-{counter}"));
            counter += 1;
        }
        destination
    }

    /// Open the selected recent repository from the Welcome surface.
    fn open_selected_recent(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.settings.recent.get(self.welcome_selected).cloned() else {
            return;
        };
        self.open_repository(path, cx);
    }

    fn clone_to(&mut self, url: &str, destination: &Path, cx: &mut Context<Self>) {
        match clone_repository(url, destination) {
            Ok(()) => {
                self.welcome_note = None;
                self.open_repository(destination.to_path_buf(), cx);
            }
            Err(error) => self.welcome_note = Some(format!("clone: {error}")),
        }
    }

    /// Open a repository path and remember it in the recent list.
    fn open_repository(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.terminal = None;
        self.console_tab = 1;
        self.cancel_indexing();
        self.git = GitPanel::open(&path, "recent");
        self.git.set_indexing(self.settings.enable_indexing);
        self.log_table = None;
        self.log_table_subscription = None;
        self.settings.push_recent(path);
        let _ = self.settings.save(&self.settings_path);
        self.set_surface(Surface::Status, cx);
    }

    /// Switch to the selected branch and refresh the list.
    fn activate_search(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.git.search_selected else {
            return;
        };
        let base = self.git.search_files_hits.len() + self.git.search_symbol_hits.len() + self.git.search_text_hits.len();
        if index < base {
            return;
        }
        let actions = self.git.search_action_matches();
        if let Some((_, surface)) = actions.get(index - base) {
            self.set_surface(*surface, cx);
        }
    }

    fn switch_selected_branch(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.git.merge_selected else {
            return;
        };
        let Some(branch) = self.git.branches.get(index).cloned() else {
            return;
        };
        self.git.switch_to_branch(&branch.name);
        cx.notify();
    }

    fn toggle_multi_repo(&mut self) {
        let Some(path) = self.settings.recent.get(self.multi_cursor).cloned() else {
            return;
        };
        if let Some(position) = self.multi_selected.iter().position(|repo| repo == &path) {
            self.multi_selected.remove(position);
            self.multi_note = None;
        } else if self.multi_selected.len() >= 3 {
            self.multi_note = Some("select at most three repositories".to_string());
        } else {
            self.multi_selected.push(path);
            self.multi_note = None;
        }
    }

    fn load_multi(&mut self) {
        if self.multi_selected.is_empty() {
            self.multi_note = Some("select a repository with Space".to_string());
            return;
        }
        match combined_log(&self.multi_selected, 50, 200, None) {
            Ok(commits) => {
                self.multi_note = Some(format!(
                    "{} commit(s) from {} repository(ies)",
                    commits.len(),
                    self.multi_selected.len()
                ));
                self.multi_commits = commits;
            }
            Err(error) => self.multi_note = Some(format!("combined log: {error}")),
        }
    }

    fn multi_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut repos = div().flex().flex_col().gap_1();
        if self.settings.recent.is_empty() {
            repos = repos.child(div().text_sm().text_color(rgb(ui::muted())).child("No recent repository."));
        }
        for (index, path) in self.settings.recent.iter().enumerate() {
            let cursor = self.multi_cursor == index;
            let selected = self.multi_selected.iter().any(|repo| repo == path);
            repos = repos.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .text_xs()
                    .bg(if cursor { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .child(format!("{} {}", if selected { "[x]" } else { "[ ]" }, path.display()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.multi_cursor = index;
                        cx.notify();
                    })),
            );
        }
        let mut commits = div().flex().flex_col().gap_1();
        if self.multi_commits.is_empty() {
            commits = commits.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("Select repositories, then press Enter."),
            );
        }
        for (index, commit) in self.multi_commits.iter().enumerate() {
            let name = commit
                .repo
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| commit.repo.display().to_string());
            commits = commits.child(
                div()
                    .id(index)
                    .px_2()
                    .text_xs()
                    .child(format!("{} {}  {} — {}", name, commit.short_oid, commit.subject, commit.author)),
            );
        }
        let note = self.multi_note.clone().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .child(format!("Multi-repository log — {} commit(s)", self.multi_commits.len())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects a repository · Space toggles it · Enter reads the combined log · Esc back"),
            )
            .child(div().text_xs().text_color(rgb(ui::muted())).child(note))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        div()
                            .id("multi-repos")
                            .w(px(420.0))
                            .flex_none()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(repos),
                    )
                    .child(
                        div()
                            .id("multi-log")
                            .flex_1()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(commits),
                    ),
            )
    }

    /// Toggle one MVP setting and save the file.
    fn toggle_setting(&mut self, index: usize, cx: &mut Context<Self>) {
        match index {
            0 => {
                self.settings.log_in_editor = !self.settings.log_in_editor;
                self.log_layout = if self.settings.log_in_editor {
                    LogLayout::EditorArea
                } else {
                    LogLayout::ToolWindow
                };
            }
            1 => self.settings.store_project_settings = !self.settings.store_project_settings,
            2 => {
                self.cancel_indexing();
                self.settings.enable_indexing = !self.settings.enable_indexing;
                self.git.set_indexing(self.settings.enable_indexing);
            }
            3 => self.settings.theme = self.settings.theme.next(),
            4 => return self.import_settings(cx),
            _ => {}
        }
        let _ = self.settings.save(&self.settings_path);
        cx.notify();
    }

    fn schedule_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, |this, window, cx| this.record_frame(window, cx));
    }

    fn record_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        if let Some(last) = self.last_frame {
            self.frame_samples.push((now - last).as_secs_f64() * 1000.0);
        }
        self.last_frame = Some(now);
        if self.surface == Surface::Log {
            self.log_offset = (self.log_offset + 40) % self.log.len();
        }
        if self.frame_samples.len() >= 600 {
            if let Some(path) = self.frame_log.take() {
                let text: String = self.frame_samples.iter().map(|value| format!("{value:.3}\n")).collect();
                let _ = std::fs::write(path, text);
            }
            self.frame_samples.clear();
            return;
        }
        self.schedule_frame(window, cx);
        cx.notify();
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        match self.surface {
            Surface::Status if !self.log_focused => {
                if self.git.status.is_empty() {
                    return;
                }
                let current = self.git.status_selected.unwrap_or(0) as isize;
                let next = (current + delta).clamp(0, self.git.status.len() as isize - 1) as usize;
                self.git.status_selected = Some(next);
                self.status_scroll.scroll_to_item(next, ScrollStrategy::Center);
                cx.notify();
            }
            Surface::CommitLog | Surface::Status => {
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
            Surface::Branches => {
                if self.git.branches.is_empty() {
                    return;
                }
                let current = self.git.merge_selected.unwrap_or(0) as isize;
                let next = (current + delta).clamp(0, self.git.branches.len() as isize - 1) as usize;
                self.git.merge_selected = Some(next);
                cx.notify();
            }
            Surface::Welcome => {
                if self.settings.recent.is_empty() {
                    return;
                }
                let current = self.welcome_selected as isize;
                self.welcome_selected = (current + delta).clamp(0, self.settings.recent.len() as isize - 1) as usize;
                cx.notify();
            }
            Surface::Settings => {
                let current = self.settings_selected as isize;
                self.settings_selected = (current + delta).clamp(0, 4) as usize;
                cx.notify();
            }
            Surface::Stash => {
                if self.git.stashes.is_empty() {
                    return;
                }
                let current = self.git.stash_selected.unwrap_or(0) as isize;
                self.git.stash_selected = Some((current + delta).clamp(0, self.git.stashes.len() as isize - 1) as usize);
                cx.notify();
            }
            Surface::Shelf => {
                if self.git.shelf.is_empty() {
                    return;
                }
                let current = self.git.shelf_selected.unwrap_or(0) as isize;
                self.git.shelf_selected = Some((current + delta).clamp(0, self.git.shelf.len() as isize - 1) as usize);
                cx.notify();
            }
            Surface::Search => {
                let total = self.git.search_total();
                if total == 0 {
                    return;
                }
                let current = self.git.search_selected.unwrap_or(0) as isize;
                self.git.search_selected = Some((current + delta).clamp(0, total as isize - 1) as usize);
                self.git.load_search_preview();
                cx.notify();
            }
            Surface::Rebase => {
                if self.git.rebase_commits.is_empty() {
                    return;
                }
                let current = self.git.rebase_selected.unwrap_or(0) as isize;
                self.git.rebase_selected = Some((current + delta).clamp(0, self.git.rebase_commits.len() as isize - 1) as usize);
                cx.notify();
            }
            Surface::Project => {
                if self.git.project_files.is_empty() {
                    return;
                }
                let current = self.git.project_selected.unwrap_or(0) as isize;
                self.git.project_selected = Some((current + delta).clamp(0, self.git.project_files.len() as isize - 1) as usize);
                self.git.load_project_preview();
                cx.notify();
            }
            Surface::LocalHistory => {
                if self.git.local_revisions.is_empty() {
                    return;
                }
                let current = self.git.local_selected.unwrap_or(0) as isize;
                self.git.local_selected = Some((current + delta).clamp(0, self.git.local_revisions.len() as isize - 1) as usize);
                cx.notify();
            }
            Surface::Multi => {
                if self.settings.recent.is_empty() {
                    return;
                }
                let current = self.multi_cursor as isize;
                self.multi_cursor = (current + delta).clamp(0, self.settings.recent.len() as isize - 1) as usize;
                cx.notify();
            }
            Surface::Bookmarks => {
                let Some(bookmarks) = self.git.bookmarks.as_ref() else {
                    return;
                };
                if bookmarks.paths().is_empty() {
                    return;
                }
                let current = self.git.bookmark_cursor as isize;
                self.git.bookmark_cursor = (current + delta).clamp(0, bookmarks.paths().len() as isize - 1) as usize;
                self.git.load_bookmark_preview();
                cx.notify();
            }
            Surface::Tags => {
                if self.git.tags.is_empty() {
                    return;
                }
                let current = self.git.tag_selected.unwrap_or(0) as isize;
                self.git.tag_selected = Some((current + delta).clamp(0, self.git.tags.len() as isize - 1) as usize);
                cx.notify();
            }
            Surface::GitHub => {
                if self.git.github_prs.is_empty() {
                    return;
                }
                let current = self.git.github_selected.unwrap_or(0) as isize;
                self.git.github_selected = Some((current + delta).clamp(0, self.git.github_prs.len() as isize - 1) as usize);
                self.git.load_github_detail();
                cx.notify();
            }
            Surface::GitLab => {
                if self.git.gitlab_mrs.is_empty() {
                    return;
                }
                let current = self.git.gitlab_selected.unwrap_or(0) as isize;
                self.git.gitlab_selected = Some((current + delta).clamp(0, self.git.gitlab_mrs.len() as isize - 1) as usize);
                self.git.load_gitlab_detail();
                cx.notify();
            }
            _ => {}
        }
    }

    fn jump_selection(&mut self, to_end: bool, cx: &mut Context<Self>) {
        match self.surface {
            Surface::Status if !self.log_focused => {
                if self.git.status.is_empty() {
                    return;
                }
                let index = if to_end { self.git.status.len() - 1 } else { 0 };
                self.git.status_selected = Some(index);
                self.status_scroll.scroll_to_item(index, ScrollStrategy::Center);
                cx.notify();
            }
            Surface::CommitLog | Surface::Status => {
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
            Surface::Branches => {
                if self.git.branches.is_empty() {
                    return;
                }
                self.git.merge_selected = Some(if to_end { self.git.branches.len() - 1 } else { 0 });
                cx.notify();
            }
            Surface::Welcome => {
                if self.settings.recent.is_empty() {
                    return;
                }
                self.welcome_selected = if to_end { self.settings.recent.len() - 1 } else { 0 };
                cx.notify();
            }
            Surface::Settings => {
                self.settings_selected = if to_end { 4 } else { 0 };
                cx.notify();
            }
            Surface::Stash => {
                if self.git.stashes.is_empty() {
                    return;
                }
                self.git.stash_selected = Some(if to_end { self.git.stashes.len() - 1 } else { 0 });
                cx.notify();
            }
            Surface::Shelf => {
                if self.git.shelf.is_empty() {
                    return;
                }
                self.git.shelf_selected = Some(if to_end { self.git.shelf.len() - 1 } else { 0 });
                cx.notify();
            }
            Surface::Search => {
                let total = self.git.search_total();
                if total == 0 {
                    return;
                }
                self.git.search_selected = Some(if to_end { total - 1 } else { 0 });
                self.git.load_search_preview();
                cx.notify();
            }
            Surface::Rebase => {
                if self.git.rebase_commits.is_empty() {
                    return;
                }
                self.git.rebase_selected = Some(if to_end { self.git.rebase_commits.len() - 1 } else { 0 });
                cx.notify();
            }
            Surface::Project => {
                if self.git.project_files.is_empty() {
                    return;
                }
                self.git.project_selected = Some(if to_end { self.git.project_files.len() - 1 } else { 0 });
                self.git.load_project_preview();
                cx.notify();
            }
            Surface::LocalHistory => {
                if self.git.local_revisions.is_empty() {
                    return;
                }
                self.git.local_selected = Some(if to_end { self.git.local_revisions.len() - 1 } else { 0 });
                cx.notify();
            }
            Surface::Multi => {
                if self.settings.recent.is_empty() {
                    return;
                }
                self.multi_cursor = if to_end { self.settings.recent.len() - 1 } else { 0 };
                cx.notify();
            }
            Surface::Bookmarks => {
                let Some(bookmarks) = self.git.bookmarks.as_ref() else {
                    return;
                };
                if bookmarks.paths().is_empty() {
                    return;
                }
                self.git.bookmark_cursor = if to_end { bookmarks.paths().len() - 1 } else { 0 };
                self.git.load_bookmark_preview();
                cx.notify();
            }
            Surface::Tags => {
                if self.git.tags.is_empty() {
                    return;
                }
                self.git.tag_selected = Some(if to_end { self.git.tags.len() - 1 } else { 0 });
                cx.notify();
            }
            Surface::GitHub => {
                if self.git.github_prs.is_empty() {
                    return;
                }
                self.git.github_selected = Some(if to_end { self.git.github_prs.len() - 1 } else { 0 });
                self.git.load_github_detail();
                cx.notify();
            }
            Surface::GitLab => {
                if self.git.gitlab_mrs.is_empty() {
                    return;
                }
                self.git.gitlab_selected = Some(if to_end { self.git.gitlab_mrs.len() - 1 } else { 0 });
                self.git.load_gitlab_detail();
                cx.notify();
            }
            _ => {}
        }
    }

    fn speed_search_log(&mut self, cx: &mut Context<Self>) {
        let needle = self.log_speed_search.to_lowercase();
        if needle.is_empty() || self.git.commits.is_empty() {
            cx.notify();
            return;
        }
        let selected = self.git.selected.unwrap_or(self.git.log_start);
        let start = selected.saturating_sub(self.git.log_start);
        let count = self.git.commits.len();
        for offset in 0..count {
            let index = (start + offset) % count;
            let commit = &self.git.commits[index];
            if commit.subject.to_lowercase().contains(&needle)
                || commit.author_name.to_lowercase().contains(&needle)
                || commit.short_oid.to_lowercase().starts_with(&needle)
            {
                let global = self.git.log_start + index;
                self.select_commit(global, cx);
                return;
            }
        }
        cx.notify();
    }

    fn select_log_related(&mut self, parent: bool, cx: &mut Context<Self>) {
        let Some(detail) = self.git.detail.as_ref() else {
            return;
        };
        let current = detail.summary.oid.clone();
        let target = if parent {
            detail.parents.first().cloned()
        } else {
            self.git
                .commits
                .iter()
                .find(|commit| commit.parents.iter().any(|oid| oid == &current))
                .map(|commit| commit.oid.clone())
        };
        let Some(target) = target else {
            return;
        };
        if let Some(index) = self.git.commits.iter().position(|commit| commit.oid == target) {
            let global = self.git.log_start + index;
            self.select_commit(global, cx);
        }
    }

    fn change_log_selection(&mut self, target: usize, range: bool, toggle: bool, cx: &mut Context<Self>) {
        let anchor = self.git.log_anchor.or(self.git.selected).unwrap_or(target);
        let indices = log_refresh::select(&self.git.selected_commits, anchor, target, range, toggle);
        self.git.load_commit_set(&indices);
        if indices.binary_search(&target).is_ok() {
            self.git.selected = Some(target);
        }
        self.git.log_anchor = if range { Some(anchor) } else { self.git.selected };
        self.reveal_log_selection(cx);
    }

    fn extend_log_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.git.commits.is_empty() {
            return;
        }
        let first = self.git.log_start;
        let last = first + self.git.commits.len() - 1;
        let target = self.git.selected.unwrap_or(first).saturating_add_signed(delta).clamp(first, last);
        self.change_log_selection(target, true, false, cx);
    }

    fn select_all_log(&mut self, cx: &mut Context<Self>) {
        if self.git.commits.is_empty() {
            return;
        }
        let indices: Vec<usize> = (self.git.log_start..self.git.log_start + self.git.commits.len()).collect();
        self.git.load_commit_set(&indices);
        self.git.log_anchor = indices.first().copied();
        cx.notify();
    }

    fn select_commit(&mut self, index: usize, cx: &mut Context<Self>) {
        self.git.load_commit(index);
        self.git.log_anchor = self.git.selected;
        self.reveal_log_selection(cx);
    }

    fn reveal_log_selection(&self, cx: &mut Context<Self>) {
        if let (Some(table), Some(selected)) = (&self.log_table, self.git.selected) {
            let state = table.read(cx);
            if state.delegate().revision == self.git.log_revision {
                state.vertical_scroll_handle.scroll_to_item(selected, ScrollStrategy::Top);
            }
        }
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

    fn shell_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let project = self
            .git
            .repo_path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "Rebased".to_string());
        let branch = self
            .git
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.name.clone())
            .unwrap_or_else(|| "no branch".to_string());
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(40.0))
                    .px_3()
                    .gap_2()
                    .bg(rgb(ui::chrome()))
                    .child(ui::logo(20.0))
                    .child(
                        div()
                            .id("shell-project")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .text_sm()
                            .cursor_pointer()
                            .child(project)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_surface(Surface::Welcome, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("shell-branch")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .text_sm()
                            .text_color(rgb(ui::fg()))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(ui::icon("icons/branch.svg"))
                            .child(branch)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_surface(Surface::Branches, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(Self::shell_icon(
                        "icons/search.svg",
                        Surface::Search,
                        self.surface == Surface::Search,
                        cx,
                    ))
                    .child(Self::shell_icon(
                        "icons/settings.svg",
                        Surface::Settings,
                        self.surface == Surface::Settings,
                        cx,
                    ))
                    .child(Self::shell_icon(
                        "icons/vcs.svg",
                        Surface::GitHub,
                        self.surface == Surface::GitHub,
                        cx,
                    )),
            )
            .child(ui::separator(true))
    }

    fn shell_icon<'a>(icon: &'static str, target: Surface, active: bool, cx: &'a Context<'a, Self>) -> impl IntoElement + use<'a> {
        ui::icon_button(
            SharedString::from(format!("shell-icon-{icon}")),
            icon,
            active,
            cx.listener(move |this, _, _, cx| {
                this.set_surface(target, cx);
            }),
        )
    }

    fn shell_stripe(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_center()
            .w(px(44.0))
            .h_full()
            .py_2()
            .gap_1()
            .bg(rgb(ui::chrome()))
            .child(Self::shell_icon(
                "icons/vcs.svg",
                Surface::Status,
                self.surface == Surface::Status,
                cx,
            ))
            .child(Self::shell_icon(
                "icons/project.svg",
                Surface::Project,
                self.surface == Surface::Project,
                cx,
            ))
            .child(Self::shell_icon(
                "icons/branch.svg",
                Surface::Branches,
                self.surface == Surface::Branches,
                cx,
            ))
            .child(Self::shell_icon(
                "icons/commit.svg",
                Surface::CommitLog,
                self.surface == Surface::CommitLog,
                cx,
            ))
            .child(Self::shell_icon(
                "icons/search.svg",
                Surface::Search,
                self.surface == Surface::Search,
                cx,
            ))
            .child(Self::shell_icon(
                "icons/bookmarks.svg",
                Surface::Bookmarks,
                self.surface == Surface::Bookmarks,
                cx,
            ))
            .child(div().flex_1())
            .child(Self::shell_icon(
                "icons/settings.svg",
                Surface::Settings,
                self.surface == Surface::Settings,
                cx,
            ))
    }

    fn shell_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let branch = self
            .git
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.name.clone())
            .unwrap_or_else(|| "no branch".to_string());
        let changed = self.git.status.len();
        div().flex().flex_col().w_full().child(ui::separator(true)).child(
            div()
                .flex()
                .items_center()
                .h(px(24.0))
                .px_2()
                .gap_3()
                .bg(rgb(ui::chrome()))
                .text_xs()
                .text_color(rgb(ui::muted()))
                .child(
                    div()
                        .id("status-bar-branch")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(ui::icon("icons/branch.svg"))
                        .child(branch)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_surface(Surface::Branches, cx);
                        })),
                )
                .child("Git")
                .child(div().flex_1())
                .child(
                    div()
                        .id("status-bar-changes")
                        .cursor_pointer()
                        .child(format!("{changed} change(s)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_surface(Surface::Status, cx);
                        })),
                )
                .child(self.git.repo_path.display().to_string()),
        )
    }

    fn git_workspace_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some(dock) = &self.workspace_dock {
            return dock.clone().into_any_element();
        }
        div()
            .flex()
            .flex_row()
            .size_full()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(self.commit_pane(cx))
            .child(ui::splitter(
                "split-commit-pane",
                ui::SplitHandle,
                cx.listener(|this, event, _, cx| {
                    this.start_split(SplitTarget::CommitPane, event, cx);
                }),
                cx.listener(|this, event: &gpui::DragMoveEvent<ui::SplitHandle>, _, cx| {
                    this.drag_split(&event.event, cx);
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(div().flex_1().min_h_0().overflow_hidden().child(self.commit_log_panel(cx, false)))
                    .child(self.git_console_panel(cx)),
            )
            .into_any_element()
    }

    fn commit_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let changes = uniform_list(
            "workspace-changes",
            self.git.change_rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|position| {
                        let row = this.git.change_rows[position].clone();
                        match row {
                            ChangeRow::Dir { path, name, depth, count } => {
                                let expanded = this.git.expanded_change_dirs.contains(&path);
                                div()
                                    .id(SharedString::from(format!("change-dir-{path}")))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .py_1()
                                    .pl(px(depth as f32 * 12.0 + 8.0))
                                    .pr_2()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(rgb(ui::fg()))
                                    .child(if expanded { "▾" } else { "▸" })
                                    .child(name)
                                    .child(div().text_color(rgb(ui::muted())).child(format!("{count}")))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.git.toggle_change_dir(&path, false);
                                        cx.notify();
                                    }))
                            }
                            ChangeRow::File { index, name, depth } => {
                                let entry = &this.git.status[index];
                                let selected = this.git.status_selected == Some(index);
                                let color = if entry.index == 'D' || entry.worktree == 'D' {
                                    rgb(ui::error())
                                } else {
                                    rgb(ui::fg())
                                };
                                div()
                                    .id(SharedString::from(format!("workspace-change-{index}")))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .py_1()
                                    .pl(px(depth as f32 * 12.0 + 8.0))
                                    .pr_2()
                                    .cursor_pointer()
                                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                                    .text_xs()
                                    .text_color(color)
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("check-change-{index}")))
                                            .cursor_pointer()
                                            .child(ui::checkbox(entry.index != ' ' && entry.index != '?'))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.git.toggle_staged(index);
                                                cx.notify();
                                            })),
                                    )
                                    .child(name)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.git.status_selected = Some(index);
                                        cx.notify();
                                    }))
                            }
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.status_scroll)
        .h_full();
        let untracked = uniform_list(
            "workspace-untracked",
            self.git.untracked_rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|position| {
                        let row = this.git.untracked_rows[position].clone();
                        match row {
                            ChangeRow::Dir { path, name, depth, count } => {
                                let expanded = this.git.expanded_untracked_dirs.contains(&path);
                                div()
                                    .id(SharedString::from(format!("untracked-dir-{path}")))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .py_1()
                                    .pl(px(depth as f32 * 12.0 + 8.0))
                                    .pr_2()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(rgb(ui::fg()))
                                    .child(if expanded { "▾" } else { "▸" })
                                    .child(name)
                                    .child(div().text_color(rgb(ui::muted())).child(format!("{count}")))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.git.toggle_change_dir(&path, true);
                                        cx.notify();
                                    }))
                            }
                            ChangeRow::File { index, name, depth } => {
                                let selected = this.git.status_selected == Some(index);
                                div()
                                    .id(SharedString::from(format!("workspace-untracked-{index}")))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .py_1()
                                    .pl(px(depth as f32 * 12.0 + 8.0))
                                    .pr_2()
                                    .cursor_pointer()
                                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                                    .text_xs()
                                    .text_color(rgb(ui::success()))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("check-untracked-{index}")))
                                            .cursor_pointer()
                                            .child(ui::checkbox(
                                                this.git.status[index].index != ' ' && this.git.status[index].index != '?',
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.git.toggle_staged(index);
                                                cx.notify();
                                            })),
                                    )
                                    .child(name)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.git.status_selected = Some(index);
                                        cx.notify();
                                    }))
                            }
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.untracked_scroll)
        .h_full();

        let message = if self.git.write_message.is_empty() {
            "Commit Message".to_string()
        } else {
            self.git.write_message.clone()
        };
        let message_color = if self.git.write_message.is_empty() {
            rgb(ui::muted())
        } else {
            rgb(ui::fg())
        };
        div()
            .flex()
            .flex_col()
            .when(self.workspace_dock.is_some(), |view| view.w_full().min_w_0())
            .when(self.workspace_dock.is_none(), |view| {
                view.w(px(self.commit_pane_width))
                    .flex_none()
                    .child(ui::tool_window_header("Commit", "icons/commit.svg"))
            })
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.log_focused = false;
                    this.surface = Surface::Status;
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .bg(rgb(ui::panel()))
            .child(ui::separator(true))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .text_color(rgb(ui::muted()))
                            .child(format!("Changes {}", self.git.status_changes.len())),
                    )
                    .child(div().flex_1().min_h_0().child(changes))
                    .child(ui::separator(true))
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .text_color(rgb(ui::muted()))
                            .child(format!("Unversioned Files {}", self.git.status_untracked.len())),
                    )
                    .child(div().h(px(110.0)).flex_none().min_h_0().child(untracked)),
            )
            .child(ui::separator(true))
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .id("workspace-amend")
                    .gap_1()
                    .cursor_pointer()
                    .child(ui::checkbox(self.git.amend.is_some()))
                    .child(commit::label("amend"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.git.toggle_amend();
                        this.input = Some(InputKind::CommitMessage);
                        this.input_text = this.git.write_message.clone();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("workspace-commit-message")
                    .mx_2()
                    .mb_2()
                    .h(px(72.0))
                    .p_2()
                    .border_1()
                    .border_color(rgb(ui::border()))
                    .rounded_sm()
                    .text_xs()
                    .text_color(message_color)
                    .cursor_pointer()
                    .child(message)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.input = Some(InputKind::CommitMessage);
                        this.input_text = this.git.write_message.clone();
                        cx.notify();
                    })),
            )
            .child(self.push_controls(cx))
            .when(self.git.push_review.is_none() && !self.git.push_running, |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .pb_2()
                        .child(
                            ui::button(
                                "workspace-commit-button",
                                if self.git.amend.is_some() {
                                    commit::label("amend.action")
                                } else {
                                    "Commit"
                                },
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input = None;
                                this.git.submit_index(false);
                                cx.notify();
                            })),
                        )
                        .child(
                            ui::button(
                                "workspace-commit-push",
                                if self.git.amend.is_some() {
                                    commit::label("amend.push")
                                } else {
                                    "Commit and Push…"
                                },
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input = None;
                                this.git.submit_index(true);
                                cx.notify();
                            })),
                        ),
                )
            })
    }

    fn git_console_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let note = self.git.last_write_note.clone().unwrap_or_else(|| "no command yet".to_string());
        let branch = self
            .git
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.name.clone())
            .unwrap_or_else(|| "no branch".to_string());
        div()
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .bg(rgb(ui::panel()))
            .child(ui::separator(true))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.0))
                    .px_1()
                    .gap_1()
                    .bg(rgb(ui::chrome()))
                    .child(ui::tab(
                        "console-tab-git",
                        "Git",
                        self.console_tab == 0,
                        cx.listener(|this, _, window, cx| this.show_console_tab(0, window, cx)),
                    ))
                    .child(ui::tab(
                        "console-tab-console",
                        "Console",
                        self.console_tab == 1,
                        cx.listener(|this, _, window, cx| this.show_console_tab(1, window, cx)),
                    ))
                    .child(ui::tab(
                        "console-tab-terminal",
                        "Terminal",
                        self.console_tab == 2,
                        cx.listener(|this, _, window, cx| this.show_console_tab(2, window, cx)),
                    ))
                    .child(div().flex_1())
                    .child(ui::icon_button(
                        "console-more",
                        "icons/more.svg",
                        false,
                        cx.listener(|this, _, window, cx| this.show_console_tab((this.console_tab + 1) % 3, window, cx)),
                    )),
            )
            .child(ui::separator(true))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .p_2()
                    .gap_1()
                    .text_xs()
                    .text_color(rgb(ui::fg()))
                    .child(if self.console_tab == 2 {
                        div().size_full().min_h_0().children(self.terminal.clone()).into_any_element()
                    } else if self.console_tab == 1 {
                        div()
                            .child(format!("$ git status --porcelain  ({branch})"))
                            .child(format!(
                                "{} changed path(s) in {}",
                                self.git.status.len(),
                                self.git.repo_path.display()
                            ))
                            .child(div().text_color(rgb(ui::muted())).child(note))
                            .into_any_element()
                    } else {
                        div()
                            .child(format!("Git — {branch}"))
                            .child(format!(
                                "{} changed path(s) in {}",
                                self.git.status.len(),
                                self.git.repo_path.display()
                            ))
                            .child(div().text_color(rgb(ui::muted())).child(note))
                            .into_any_element()
                    }),
            )
    }

    fn log_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        uniform_list(
            "log-virtual-list",
            self.log.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                let start = (range.start + this.log_offset) % this.log.len().max(1);
                this.log
                    .window(start, range.len())
                    .into_iter()
                    .enumerate()
                    .map(|(k, line)| div().id(range.start + k).px_2().text_xs().text_color(rgb(ui::fg())).child(line))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.log_scroll)
        .h_full()
    }

    fn content(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut container = div()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .p_1()
            .gap_1()
            .bg(rgb(ui::panel()));
        if let Some(note) = &self.startup_note {
            container = container.child(div().text_xs().text_color(rgb(ui::muted())).child(note.clone()));
        }
        match self.surface {
            Surface::Status | Surface::CommitLog | Surface::CommitDiff => {
                container = container.child(self.git_workspace_panel(cx));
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
                        .child(div().flex_1().border_1().border_color(rgb(ui::border())).child(self.log_list(cx)));
                }
                LogLayout::ToolWindow => {
                    container = container
                        .child(
                            div()
                                .text_sm()
                                .child("Editor area shows the diff while the Log sits in a docked tool window"),
                        )
                        .child(div().flex_1().border_1().border_color(rgb(ui::border())).child(self.diff_panel()))
                        .child(
                            div()
                                .h(px(240.0))
                                .flex_none()
                                .border_1()
                                .border_color(rgb(ui::accent()))
                                .child(div().px_2().text_sm().child("Synthetic log (M0) — tool window layout (docked)"))
                                .child(self.log_list(cx)),
                        );
                }
            },
            Surface::Welcome => {
                container = container.child(self.welcome_panel(cx));
            }
            Surface::Commit => {
                container = container.child(self.commit_panel());
            }
            Surface::Branches => {
                container = container.child(self.branches_panel(cx));
            }
            Surface::Credentials => {
                container = container.child(self.credentials_panel());
            }
            Surface::Settings => {
                container = container.child(self.settings_panel(cx));
            }
            Surface::Stash => {
                container = container.child(self.stash_panel(cx));
            }
            Surface::Blame => {
                container = container.child(self.blame_panel());
            }
            Surface::History => {
                container = container.child(self.history_panel());
            }
            Surface::Shelf => {
                container = container.child(self.shelf_panel(cx));
            }
            Surface::Search => {
                container = container.child(self.search_panel(cx));
            }
            Surface::Rebase => {
                container = container.child(self.rebase_panel(cx));
            }
            Surface::Project => {
                container = container.child(self.project_panel(cx));
            }
            Surface::LocalHistory => {
                container = container.child(self.local_history_panel(cx));
            }
            Surface::Multi => {
                container = container.child(self.multi_panel(cx));
            }
            Surface::Bookmarks => {
                container = container.child(self.bookmarks_panel(cx));
            }
            Surface::Tags => {
                container = container.child(self.tags_panel(cx));
            }
            Surface::GitHub => {
                container = container.child(self.github_panel(cx));
            }
            Surface::GitLab => {
                container = container.child(self.gitlab_panel(cx));
            }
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

    fn welcome_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_1();
        if self.settings.recent.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No recent repository. Pass a repository path on the command line."),
            );
        } else {
            for (index, path) in self.settings.recent.iter().enumerate() {
                let selected = index == self.welcome_selected;
                list = list.child(
                    div()
                        .id(index)
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                        .text_sm()
                        .child(path.display().to_string())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.welcome_selected = index;
                            this.open_selected_recent(cx);
                        })),
                );
            }
        }
        let mut panel =
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(ui::logo(32.0))
                        .child(div().text_lg().child("Rebased")),
                )
                .child(div().text_sm().text_color(rgb(ui::fg())).child(
                    "Open a recent repository. Up/Down selects, Enter opens. o opens a path. c clones a URL into a chosen directory.",
                ))
                .child(list);
        if matches!(
            self.input,
            Some(InputKind::OpenPath) | Some(InputKind::CloneUrl) | Some(InputKind::CloneDestination)
        ) {
            let message = if self.input_text.is_empty() {
                match self.input {
                    Some(InputKind::CloneUrl) => "Type a repository URL, then press Enter".to_string(),
                    Some(InputKind::CloneDestination) => "Type a destination directory, then press Enter".to_string(),
                    _ => "Type a repository path, then press Enter".to_string(),
                }
            } else {
                self.input_text.clone()
            };
            panel = panel.child(
                div()
                    .px_2()
                    .py_2()
                    .border_1()
                    .border_color(rgb(ui::accent()))
                    .text_sm()
                    .child(message),
            );
        }
        if let Some(note) = &self.welcome_note {
            panel = panel.child(div().text_xs().text_color(rgb(ui::muted())).child(note.clone()));
        }
        panel
    }

    fn commit_panel(&self) -> impl IntoElement {
        let staged = self
            .git
            .status
            .iter()
            .filter(|entry| {
                let code = entry.code();
                code[0] != ' ' && code[0] != '?'
            })
            .count();
        let message = if self.input_text.is_empty() {
            "Type a commit message".to_string()
        } else {
            self.input_text.clone()
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child("Commit"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Type a message · Enter commits the index · Esc cancels"),
            )
            .child(
                div()
                    .px_2()
                    .py_2()
                    .border_1()
                    .border_color(rgb(ui::border()))
                    .text_sm()
                    .child(message),
            )
            .child(
                div()
                    .text_xs()
                    .child(format!("staged paths: {staged} · repository: {}", self.git.repo_path.display())),
            )
            .child(div().text_xs().child(self.git.last_write_note.clone().unwrap_or_default()))
    }

    fn branches_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_1();
        if self.git.branches.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No local branch. Open a repository first."),
            );
        }
        for (index, branch) in self.git.branches.iter().enumerate() {
            let selected = self.git.merge_selected == Some(index);
            let short = branch.oid.get(..7).unwrap_or(&branch.oid);
            let marker = if branch.current { "*" } else { " " };
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                    .text_sm()
                    .child(format!("{marker} {:<24} {}", branch.name, short))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.merge_selected = Some(index);
                        this.switch_selected_branch(cx);
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child("Branches"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · Enter switches · n creates a branch · Esc returns"),
            )
            .child(list)
            .child(div().text_xs().child(self.git.last_write_note.clone().unwrap_or_default()))
    }

    fn credentials_panel(&self) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_1().text_sm();
        match &self.git.credential_facts {
            Some(facts) => {
                body = body
                    .child(format!(
                        "credential.helper: {}",
                        if facts.credential_helpers.is_empty() {
                            "(none)".to_string()
                        } else {
                            facts.credential_helpers.join(", ")
                        }
                    ))
                    .child(format!(
                        "core.sshCommand: {}",
                        facts.ssh_command.clone().unwrap_or_else(|| "(none)".to_string())
                    ))
                    .child(format!("SSH_AUTH_SOCK: {}", facts.ssh_agent_sock_present))
                    .child(format!(
                        "~/.ssh: {}",
                        facts
                            .ssh_dir
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| "(none)".to_string())
                    ))
                    .child(format!(
                        "ssh config: {} · known_hosts: {}",
                        facts.ssh_config_present, facts.known_hosts_present
                    ))
                    .child(format!(
                        "public keys: {}",
                        if facts.public_key_names.is_empty() {
                            "(none)".to_string()
                        } else {
                            facts.public_key_names.join(", ")
                        }
                    ));
            }
            None => body = body.child("Open a repository to read the credential and SSH facts."),
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child("Credentials and SSH"))
            .child(body)
    }

    fn settings_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = [
            ("Show the log in the editor window", self.settings.log_in_editor),
            ("Store project settings in the project root", self.settings.store_project_settings),
            ("Enable indexing files for search", self.settings.enable_indexing),
        ];
        let mut list = div().flex().flex_col().gap_1();
        for (index, (label, value)) in rows.iter().enumerate() {
            let selected = index == self.settings_selected;
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                    .text_sm()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ui::checkbox(*value))
                    .child(*label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_selected = index;
                        this.toggle_setting(index, cx);
                    })),
            );
        }
        let theme_selected = self.settings_selected == 3;
        let theme_label = match self.settings.theme {
            ThemeMode::System => "Theme: System",
            ThemeMode::Light => "Theme: Light",
            ThemeMode::Dark => "Theme: Dark",
        };
        list = list.child(
            div()
                .id(3usize)
                .px_2()
                .py_1()
                .rounded_sm()
                .cursor_pointer()
                .bg(if theme_selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                .text_sm()
                .child(theme_label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_selected = 3;
                    this.toggle_setting(3, cx);
                })),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child("Settings"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · Space toggles · Esc returns"),
            )
            .child(list)
            .child(
                ui::button("import-settings", self.settings_import_label(), self.settings_selected == 4).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings_selected = 4;
                        this.import_settings(cx);
                    },
                )),
            )
            .children(self.settings_note.clone().map(|note| div().text_xs().child(note)))
            .child(div().text_xs().child(format!("file: {}", self.settings_path.display())))
    }

    fn stash_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().child(ui::table_header(&[
            ui::TableColumn {
                title: "Stash",
                width: 180.0,
            },
            ui::TableColumn {
                title: "Message",
                width: 420.0,
            },
        ]));
        if self.git.stashes.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No stash entry. Press p to stash the current changes."),
            );
        }
        for (index, entry) in self.git.stashes.iter().enumerate() {
            let selected = self.git.stash_selected == Some(index);
            list = list.child(
                ui::table_row(
                    index,
                    selected,
                    false,
                    [
                        div().w(px(180.0)).flex_none().child(entry.refname.clone()),
                        div().flex_1().min_w_0().overflow_hidden().child(entry.message.clone()),
                    ],
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.git.stash_selected = Some(index);
                    this.git.pop_selected_stash();
                    cx.notify();
                })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child("Stash"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · p pushes the work tree · a or Enter pops · d drops · Esc back"),
            )
            .child(list)
            .child(div().text_xs().child(self.git.last_write_note.clone().unwrap_or_default()))
    }

    fn blame_panel(&self) -> impl IntoElement {
        let mut rows = div().flex().flex_col();
        if self.git.blame.is_empty() {
            rows = rows.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("Select a status path, then open Blame (v)."),
            );
        }
        for line in &self.git.blame {
            let short = line.oid.get(..8).unwrap_or(&line.oid);
            rows = rows.child(div().px_2().text_xs().child(format!("{short}  {}", line.line)));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child(format!(
                "Blame — {}",
                self.git.blame_path.clone().unwrap_or_else(|| "(no path)".to_string())
            )))
            .child(rows)
    }

    fn history_panel(&self) -> impl IntoElement {
        let mut rows = div().flex().flex_col();
        if self.git.file_history.is_empty() {
            rows = rows.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("Select a status path, then open History (y)."),
            );
        }
        for commit in &self.git.file_history {
            rows = rows.child(
                div()
                    .px_2()
                    .text_xs()
                    .child(format!("{}  {}  {}", commit.short_oid, commit.subject, commit.author_name)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child(format!(
                "File history — {}",
                self.git.history_path.clone().unwrap_or_else(|| "(no path)".to_string())
            )))
            .child(rows)
    }

    fn shelf_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_1();
        if self.git.shelf.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No shelf patch. Press p to save the current work tree and index diff."),
            );
        }
        for (index, entry) in self.git.shelf.iter().enumerate() {
            let selected = self.git.shelf_selected == Some(index);
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                    .text_sm()
                    .child(format!("{}  ({} bytes)", entry.name, entry.bytes))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.shelf_selected = Some(index);
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child(format!("Shelf — {}", self.git.shelf_dir.display())))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · p saves the current changes · a or Enter applies · d deletes · Esc back"),
            )
            .child(list)
            .child(div().text_xs().child(self.git.last_write_note.clone().unwrap_or_default()))
    }

    fn search_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let files_len = self.git.search_files_hits.len();
        let symbols_len = self.git.search_symbol_hits.len();
        let text_len = self.git.search_text_hits.len();
        let actions = self.git.search_action_matches();
        let actions_len = actions.len();
        let total = files_len + symbols_len + text_len + actions_len;
        let mut rows = div().flex().flex_col().gap_1();
        if self.git.search_query.is_empty() {
            rows = rows.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("Press g and type a search string."),
            );
        } else if total == 0 {
            rows = rows.child(div().text_sm().text_color(rgb(ui::muted())).child("No match."));
        }
        let mut offset = 0;
        if files_len > 0 {
            rows = rows.child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("Files ({files_len})")),
            );
        }
        for (index, path) in self.git.search_files_hits.iter().enumerate() {
            let selected = self.git.search_selected == Some(offset + index);
            rows = rows.child(
                div()
                    .id(offset + index)
                    .px_2()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .text_color(rgb(ui::success()))
                    .child(format!("file: {path}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.search_selected = Some(offset + index);
                        this.git.load_search_preview();
                        cx.notify();
                    })),
            );
        }
        offset += files_len;
        if symbols_len > 0 {
            rows = rows.child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("Symbols ({symbols_len})")),
            );
        }
        for (index, symbol) in self.git.search_symbol_hits.iter().enumerate() {
            let selected = self.git.search_selected == Some(offset + index);
            rows = rows.child(
                div()
                    .id(offset + index)
                    .px_2()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .text_color(rgb(ui::muted()))
                    .child(format!("{}: {}  {}:{}", symbol.kind, symbol.name, symbol.path, symbol.line))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.search_selected = Some(offset + index);
                        this.git.load_search_preview();
                        cx.notify();
                    })),
            );
        }
        offset += symbols_len;
        if text_len > 0 {
            rows = rows.child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("Text ({text_len})")),
            );
        }
        for (index, hit) in self.git.search_text_hits.iter().enumerate() {
            let selected = self.git.search_selected == Some(offset + index);
            rows = rows.child(
                div()
                    .id(offset + index)
                    .px_2()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .child(format!("{}:{}  {}", hit.path, hit.line, hit.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.search_selected = Some(offset + index);
                        this.git.load_search_preview();
                        cx.notify();
                    })),
            );
        }
        offset += text_len;
        if actions_len > 0 {
            rows = rows.child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("Actions ({actions_len})")),
            );
        }
        for (index, (name, _)) in actions.iter().enumerate() {
            let selected = self.git.search_selected == Some(offset + index);
            rows = rows.child(
                div()
                    .id(offset + index)
                    .px_2()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .text_color(rgb(ui::accent()))
                    .child(format!("action: {name}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.search_selected = Some(offset + index);
                        this.git.load_search_preview();
                        cx.notify();
                    })),
            );
        }
        let mut preview = div().flex().flex_col();
        for line in self.git.search_preview.lines() {
            preview = preview.child(div().px_2().text_xs().child(line.to_string()));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_sm().child(format!(
                "Search — {files_len}F {symbols_len}S {text_len}T {actions_len}A — q: {} — index: {} — case: {}",
                self.git.search_query,
                if self.git.text_index_ready { "on" } else { "off" },
                if self.git.search_match_case { "match" } else { "ignore" }
            )))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("g query · Enter run/activate · Esc leave · i index · c case · Up/Down select"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(self.git.text_index_note.clone().unwrap_or_default()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        div()
                            .id("search-preview")
                            .w(px(360.0))
                            .flex_none()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(preview),
                    )
                    .child(
                        div()
                            .id("search-results")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(rows),
                    ),
            )
    }

    fn rebase_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_1();
        if self.git.rebase_commits.is_empty() {
            list = list.child(div().text_sm().text_color(rgb(ui::muted())).child("No commit to rebase."));
        }
        for (index, commit) in self.git.rebase_commits.iter().enumerate() {
            let action = self.git.rebase_actions.get(index).copied().unwrap_or(RebaseAction::Pick);
            let label = match action {
                RebaseAction::Pick => "pick",
                RebaseAction::Reword => "reword",
                RebaseAction::Squash => "squash",
                RebaseAction::Fixup => "fixup",
                RebaseAction::Drop => "drop",
            };
            let selected = self.git.rebase_selected == Some(index);
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                    .text_sm()
                    .child(format!("{label:<7} {}  {}", commit.short_oid, commit.subject))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.rebase_selected = Some(index);
                        cx.notify();
                    })),
            );
        }
        let base = self.git.rebase_base.clone().unwrap_or_else(|| "(root)".to_string());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child(format!(
                "Interactive rebase — base {base} — {} commit(s), oldest first",
                self.git.rebase_commits.len()
            )))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · d drop/pick · f fixup · s squash · p pick · [ ] move · a runs (rewrites history) · Esc back"),
            )
            .child(list)
            .child(div().text_xs().child(self.git.rebase_note.clone().unwrap_or_default()))
    }

    fn project_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let files = uniform_list(
            "project-files",
            self.git.project_files.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let path = this.git.project_files[index].clone();
                        let selected = this.git.project_selected == Some(index);
                        div()
                            .id(index)
                            .px_2()
                            .text_xs()
                            .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                            .child(path)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.git.project_selected = Some(index);
                                this.git.load_project_preview();
                                cx.notify();
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .h_full();
        let mut preview = div().flex().flex_col();
        for line in self.git.project_preview.lines() {
            preview = preview.child(div().px_2().text_xs().child(line.to_string()));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .child(format!("Project — {} tracked files", self.git.project_files.len())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · the preview shows up to 200 lines · Esc back"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        div()
                            .id("project-list")
                            .w(px(420.0))
                            .flex_none()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(files),
                    )
                    .child(
                        div()
                            .id("project-preview")
                            .flex_1()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(preview),
                    ),
            )
    }

    fn local_history_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.git.local_path.clone().unwrap_or_default();
        let revisions = &self.git.local_revisions;
        let list = uniform_list(
            "local-history-revisions",
            revisions.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let revision = &this.git.local_revisions[index];
                        let selected = this.git.local_selected == Some(index);
                        let kind = if revision.blob.is_some() { "file" } else { "absent" };
                        div()
                            .id(index)
                            .px_2()
                            .text_xs()
                            .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                            .child(format!(
                                "#{}  {}  {}  {} B  {}",
                                revision.snapshot,
                                format_time(revision.timestamp_ms),
                                revision.label,
                                revision.size,
                                kind
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.git.local_selected = Some(index);
                                cx.notify();
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .h_full();
        let note = self.git.local_note.clone().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .child(format!("Local history — {path} — {} revision(s)", revisions.len())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Left/Right changes file | Up/Down selects | Enter reverts | S snapshots | I imports or toggles IntelliJ history | Esc back"),
            )
            .child(div().text_xs().text_color(rgb(ui::muted())).child(note))
            .child(div().text_xs().text_color(rgb(ui::muted())).child({
                match &self.git.intellij_history {
                    Some(history) => {
                        let latest = history.entries().last();
                        format!(
                            "IntelliJ store — {} change set(s){}",
                            history.entries().len(),
                            latest
                                .map(|entry| format!(", latest {} at {}", entry.label, format_time(entry.timestamp_ms)))
                                .unwrap_or_default()
                        )
                    }
                    None => "IntelliJ store — set REBASED_INTELLIJ_HISTORY to a LocalHistory directory".to_string(),
                }
            }))
            .child(
                div()
                    .id("local-history-list")
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(rgb(ui::border()))
                    .child(list),
            )
    }

    fn bookmarks_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let paths = self
            .git
            .bookmarks
            .as_ref()
            .map(|bookmarks| bookmarks.paths().to_vec())
            .unwrap_or_default();
        let mut list = div().flex().flex_col().gap_1();
        if paths.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No bookmark. Select a Status path, then press a."),
            );
        }
        for (index, path) in paths.iter().enumerate() {
            let selected = self.git.bookmark_cursor == index;
            let path = path.clone();
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .child(path.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.bookmark_cursor = index;
                        this.git.load_bookmark_preview();
                        cx.notify();
                    })),
            );
        }
        let mut preview = div().flex().flex_col();
        for line in self.git.bookmark_preview.lines() {
            preview = preview.child(div().px_2().text_xs().child(line.to_string()));
        }
        let note = self.git.bookmark_note.clone().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_sm().child(format!("Bookmarks — {} path(s)", paths.len())))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("a bookmarks the selected Status path · d removes it · Up/Down selects · Enter previews · Esc back"),
            )
            .child(div().text_xs().text_color(rgb(ui::muted())).child(note))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        div()
                            .id("bookmark-list")
                            .w(px(420.0))
                            .flex_none()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(list),
                    )
                    .child(
                        div()
                            .id("bookmark-preview")
                            .flex_1()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(preview),
                    ),
            )
    }

    fn tags_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().child(ui::table_header(&[
            ui::TableColumn {
                title: "Tag",
                width: 180.0,
            },
            ui::TableColumn {
                title: "Commit",
                width: 90.0,
            },
            ui::TableColumn {
                title: "Subject",
                width: 420.0,
            },
        ]));
        if self.git.tags.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No tag. Press n to create one at HEAD."),
            );
        }
        for (index, tag) in self.git.tags.iter().enumerate() {
            let selected = self.git.tag_selected == Some(index);
            list = list.child(
                ui::table_row(
                    index,
                    selected,
                    false,
                    [
                        div().w(px(180.0)).flex_none().child(tag.name.clone()),
                        div().w(px(90.0)).flex_none().text_color(rgb(ui::muted())).child(tag.oid.clone()),
                        div().flex_1().min_w_0().overflow_hidden().child(tag.subject.clone()),
                    ],
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.git.tag_selected = Some(index);
                    cx.notify();
                })),
            );
        }
        let note = self.git.tag_note.clone().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_sm().child(format!("Tags — {}", self.git.tags.len())))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("n creates a tag at HEAD · d deletes the selected tag · Up/Down · Esc back"),
            )
            .child(div().text_xs().text_color(rgb(ui::muted())).child(note))
            .child(
                div()
                    .id("tag-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .border_1()
                    .border_color(rgb(ui::border()))
                    .child(list),
            )
    }

    fn github_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let repository = self.git.github_repo.clone().unwrap_or_else(|| "no GitHub remote".to_string());
        let mut list = div().flex().flex_col().gap_1();
        if self.git.github_prs.is_empty() {
            let empty = if self.git.github_state == "all" {
                "No pull request. Sign in with `gh auth login`.".to_string()
            } else {
                format!("No {} pull request.", self.git.github_state)
            };
            list = list.child(div().text_sm().text_color(rgb(ui::muted())).child(empty));
        }
        for (index, request) in self.git.github_prs.iter().enumerate() {
            let selected = self.git.github_selected == Some(index);
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .child(format!(
                        "#{} {} — {} ({} {}) {}→{}",
                        request.number,
                        request.title,
                        request.author,
                        request.state,
                        request.review_decision,
                        request.head_ref,
                        request.base_ref
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.github_selected = Some(index);
                        this.git.load_github_detail();
                        cx.notify();
                    })),
            );
        }
        let mut detail = div().flex().flex_col();
        for line in self.git.github_detail.lines() {
            detail = detail.child(div().px_2().text_xs().child(line.to_string()));
        }
        let mut panel =
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .child(format!(
                            "GitHub — {repository} — {} pull request(s) — state: {}",
                            self.git.github_prs.len(),
                            self.git.github_state
                        )),
                )
                .child(div().text_xs().text_color(rgb(ui::muted())).child(
                    "Up/Down selects · n new PR · o checkout · r review · c comment · d diff · m merge · f state · Esc back · gh CLI credentials are used",
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(ui::muted()))
                        .child(self.git.github_note.clone().unwrap_or_default()),
                );
        let placeholder = match self.input {
            Some(InputKind::GitLabComment) => "Type a merge request comment, then Enter",
            Some(InputKind::GitLabTitle) => "Merge request title, then Enter",
            Some(InputKind::GitLabBody) => "Merge request body, then Enter (empty is allowed)",
            Some(InputKind::GitHubComment) => "Type a comment, then press Enter",
            Some(InputKind::GitHubTitle) => "Pull request title, then Enter",
            Some(InputKind::GitHubBody) => "Pull request body, then Enter (empty is allowed)",
            Some(InputKind::GitHubReview) => "Review comment, then Enter",
            Some(InputKind::GitHubMergeConfirm) => "Type merge, then Enter to squash-merge and delete the branch",
            _ => "",
        };
        if !placeholder.is_empty() {
            let message = if self.input_text.is_empty() {
                placeholder.to_string()
            } else {
                self.input_text.clone()
            };
            panel = panel.child(
                div()
                    .px_2()
                    .py_2()
                    .border_1()
                    .border_color(rgb(ui::accent()))
                    .text_sm()
                    .child(message),
            );
        }
        panel.child(
            div()
                .flex()
                .flex_row()
                .flex_1()
                .min_h_0()
                .gap_2()
                .child(
                    div()
                        .id("github-list")
                        .w(px(420.0))
                        .flex_none()
                        .border_1()
                        .border_color(rgb(ui::border()))
                        .child(list),
                )
                .child(
                    div()
                        .id("github-detail")
                        .flex_1()
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(rgb(ui::border()))
                        .child(detail),
                ),
        )
    }

    fn gitlab_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let project = self
            .git
            .gitlab_project
            .clone()
            .unwrap_or_else(|| "no gitlab.com remote".to_string());
        let mut list = div().flex().flex_col().gap_1();
        if self.git.gitlab_mrs.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(ui::muted()))
                    .child("No merge request. Set GITLAB_TOKEN for private projects."),
            );
        }
        for (index, request) in self.git.gitlab_mrs.iter().enumerate() {
            let selected = self.git.gitlab_selected == Some(index);
            list = list.child(
                div()
                    .id(index)
                    .px_2()
                    .py_1()
                    .text_xs()
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .child(format!(
                        "!{} {} — {} ({} {}) {}→{}",
                        request.iid, request.title, request.author, request.state, request.draft, request.source, request.target
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.gitlab_selected = Some(index);
                        this.git.load_gitlab_detail();
                        cx.notify();
                    })),
            );
        }
        let mut detail = div().flex().flex_col();
        for line in self.git.gitlab_detail.lines() {
            detail = detail.child(div().px_2().text_xs().child(line.to_string()));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .child(format!("GitLab — {project} — {} merge request(s)", self.git.gitlab_mrs.len())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Up/Down selects · r refresh · c comment · n new · a approve · p merge · Esc back"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(self.git.gitlab_note.clone().unwrap_or_default()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .child(
                        div()
                            .id("gitlab-list")
                            .w(px(420.0))
                            .flex_none()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(list),
                    )
                    .child(
                        div()
                            .id("gitlab-detail")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(rgb(ui::border()))
                            .child(detail),
                    ),
            )
    }

    fn commit_log_panel(&self, cx: &mut Context<Self>, show_branches: bool) -> impl IntoElement {
        let filter_text = self.git.log_filter.clone().unwrap_or_else(|| "Text or hash".to_string());
        let has_filter = self.git.log_filter.is_some();
        let mut detail = vec![];
        let multi = self.git.selected_commits.len() > 1;
        if multi {
            detail.push(
                div()
                    .text_sm()
                    .child(format!("{} commits selected", self.git.selected_commits.len())),
            );
            if self.git.multi_detail.len() < self.git.selected_commits.len() {
                detail.push(div().px_2().text_xs().text_color(rgb(ui::muted())).child(format!(
                    "summarizing {} of {} selected commits",
                    self.git.multi_detail.len(),
                    self.git.selected_commits.len()
                )));
            }
            for commit in &self.git.multi_detail {
                detail.push(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(rgb(ui::fg()))
                        .child(format!("{}  {}", commit.summary.short_oid, commit.summary.subject)),
                );
            }
            let mut paths: Vec<String> = self
                .git
                .multi_detail
                .iter()
                .flat_map(|commit| commit.changed_paths.clone())
                .collect();
            paths.sort();
            paths.dedup();
            detail.push(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("{} file(s) in the selection", paths.len())),
            );
            let tree = build_detail_tree(&paths);
            detail.extend(self.detail_tree_rows(&tree, 0, cx));
            detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("Select a single commit to preview a patch"),
            );
        } else {
            match &self.git_detail() {
                Some(commit) => {
                    detail.push(
                        div()
                            .text_sm()
                            .child(format!("{}  {}", commit.summary.short_oid, commit.summary.subject)),
                    );
                    if !commit.body.is_empty() {
                        detail.push(div().px_2().text_xs().text_color(rgb(ui::fg())).child(commit.body.clone()));
                    }
                    let parents = if commit.parents.is_empty() {
                        "none (root commit)".to_string()
                    } else {
                        commit.parents.join(", ")
                    };
                    detail.push(
                        div()
                            .px_2()
                            .py_1()
                            .text_xs()
                            .text_color(rgb(ui::muted()))
                            .child(format!("{} file(s)", commit.changed_paths.len())),
                    );
                    let tree = build_detail_tree(&commit.changed_paths);
                    detail.extend(self.detail_tree_rows(&tree, 0, cx));
                    detail.push(
                        div()
                            .px_2()
                            .text_xs()
                            .text_color(rgb(ui::muted()))
                            .child(format!("parents: {parents}")),
                    );
                    if !self.git.diff.is_empty() {
                        detail.push(div().px_2().text_xs().text_color(rgb(ui::accent())).child("patch preview:"));
                        for line in commit_diff_rows(&self.git.diff) {
                            detail.push(line);
                        }
                    }
                }
                None => detail.push(
                    div()
                        .text_xs()
                        .text_color(rgb(ui::muted()))
                        .child("Select a commit to view changes"),
                ),
            }
        }

        let search = div()
            .id("log-search")
            .flex_1()
            .min_w(px(180.0))
            .h(px(26.0))
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_sm()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::panel()))
            .cursor_pointer()
            .child(ui::icon("icons/search.svg"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(if has_filter { ui::fg() } else { ui::muted() }))
                    .child(filter_text),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.input = Some(InputKind::LogFilter);
                this.input_text = this.git.log_filter.clone().unwrap_or_default();
                cx.notify();
            }));

        let branch_chip = match self.git.log_branch_filters.as_slice() {
            [] => "Branch".to_string(),
            [branch] => format!("Branch: {branch}"),
            branches => format!("Branch: {} selected", branches.len()),
        };
        let user_chip = match self.git.log_author_filters.as_slice() {
            [] => "User".to_string(),
            [author] => format!("User: {author}"),
            authors => format!("User: {} selected", authors.len()),
        };
        let date_chip = self
            .git
            .log_since_days
            .map(|days| format!("Date: {days}d"))
            .unwrap_or_else(|| "Date".to_string());
        let path_chip = match self.git.log_paths_filter.as_slice() {
            [] => "Paths".to_string(),
            [path] => format!("Path: {path}"),
            [first, ..] => format!("Path: {first} +{}", self.git.log_paths_filter.len() - 1),
        };
        let (first, last) = self
            .log_table
            .as_ref()
            .map(|table| {
                let page = table.read(cx).delegate();
                window_labels(page.total, page.log_start, page.commits.len())
            })
            .unwrap_or_default();
        let toolbar = div()
            .flex()
            .items_center()
            .h(px(36.0))
            .px_2()
            .gap_2()
            .child(search)
            .child(ui::chip(".*", self.git.log_regex).on_click(cx.listener(|this, _, _, cx| {
                this.git.log_regex = !this.git.log_regex;
                this.git.reload_log_query();
                cx.notify();
            })))
            .child(ui::chip("Cc", self.git.log_match_case).on_click(cx.listener(|this, _, _, cx| {
                this.git.log_match_case = !this.git.log_match_case;
                this.git.reload_log_query();
                cx.notify();
            })))
            .child(
                ui::chip(branch_chip, !self.git.log_branch_filters.is_empty()).on_click(cx.listener(|this, _, _, cx| {
                    this.log_popup = Some(LogPopup::Branch);
                    cx.notify();
                })),
            )
            .child(
                ui::chip(user_chip, !self.git.log_author_filters.is_empty()).on_click(cx.listener(|this, _, _, cx| {
                    this.log_popup = Some(LogPopup::User);
                    cx.notify();
                })),
            )
            .child(
                ui::chip(date_chip, self.git.log_since_days.is_some()).on_click(cx.listener(|this, _, _, cx| {
                    this.log_popup = Some(LogPopup::Date);
                    cx.notify();
                })),
            )
            .child(
                ui::chip(path_chip, !self.git.log_paths_filter.is_empty()).on_click(cx.listener(|this, _, _, cx| {
                    this.log_popup = Some(LogPopup::Paths);
                    cx.notify();
                })),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("{first}–{last} of {}", self.git.log_total)),
            )
            .child(div().flex_1())
            .child(ui::icon_button(
                "log-refresh",
                "icons/refresh.svg",
                false,
                cx.listener(|this, _, _, cx| {
                    this.git.load_branches();
                    this.git.refresh();
                    cx.notify();
                }),
            ))
            .child(ui::icon_button(
                "log-more",
                "icons/more.svg",
                false,
                cx.listener(|this, _, _, cx| this.set_surface(Surface::Settings, cx)),
            ))
            .when(show_branches, |bar| {
                bar.child(ui::icon_button(
                    "hide-log",
                    "icons/close.svg",
                    false,
                    cx.listener(|this, _, window, cx| this.hide_log(window, cx)),
                ))
            });

        let mut log_body = div().flex().flex_row().flex_1().min_h_0().min_w_0().overflow_hidden();
        if show_branches {
            log_body = log_body.child(self.log_branches_panel(cx));
        }
        log_body = log_body
            .child(
                Table::new("commit-list")
                    .row_count(self.git.log_total)
                    .column_count(5)
                    .w(px(self.log_list_width))
                    .max_w(gpui::relative(if show_branches { 0.51 } else { 0.64 }))
                    .min_w_0()
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .bg(rgb(ui::panel()))
                    .child(
                        div().h_full().child(
                            DataTable::new(self.log_table.as_ref().expect("log table initialized before render"))
                                .stripe(false)
                                .bordered(false),
                        ),
                    ),
            )
            .child(ui::splitter(
                "split-log-detail",
                ui::SplitHandle,
                cx.listener(|this, event, _, cx| {
                    this.start_split(SplitTarget::LogList, event, cx);
                }),
                cx.listener(|this, event: &gpui::DragMoveEvent<ui::SplitHandle>, _, cx| {
                    this.drag_split(&event.event, cx);
                }),
            ))
            .child(
                div()
                    .id("commit-detail")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap_1()
                    .border_1()
                    .border_color(rgb(ui::border()))
                    .overflow_y_scroll()
                    .children(detail),
            );
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(ui::panel()))
            .w_full()
            .child(toolbar)
            .child(ui::separator(true))
            .child(log_body)
            .when(self.log_popup.is_some(), |panel| panel.child(self.log_filter_popup(cx)))
    }

    fn log_filter_popup(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let popup = self.log_popup.unwrap_or(LogPopup::Branch);
        let mut list = div().flex().flex_col().gap_1().p_1();
        match popup {
            LogPopup::Branch => {
                list = list.child(
                    div()
                        .id("log-branch-all")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_xs()
                        .child("All branches")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.log_branch_filters.clear();
                            this.git.reload_log_query();
                            cx.notify();
                        })),
                );
                for (index, branch) in self.git.branches.iter().enumerate() {
                    let name = branch.name.clone();
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("log-filter-branch-{index}")))
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .child(ui::icon("icons/branch.svg"))
                            .child(ui::checkbox(self.git.log_branch_filters.contains(&name)))
                            .child(name.clone())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(position) = this.git.log_branch_filters.iter().position(|value| value == &name) {
                                    this.git.log_branch_filters.remove(position);
                                } else {
                                    this.git.log_branch_filters.push(name.clone());
                                }
                                this.git.reload_log_query();
                                cx.notify();
                            })),
                    );
                }
            }
            LogPopup::User => {
                list = list.child(
                    div()
                        .id("log-user-all")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_xs()
                        .child("All users")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.log_author_filters.clear();
                            this.git.reload_log_query();
                            cx.notify();
                        })),
                );
                let mut authors: Vec<String> = self.git.commits.iter().map(|commit| commit.author_name.clone()).collect();
                authors.sort();
                authors.dedup();
                for (index, author) in authors.into_iter().enumerate() {
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("log-filter-user-{index}")))
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .child(ui::checkbox(self.git.log_author_filters.contains(&author)))
                            .child(author.clone())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(position) = this.git.log_author_filters.iter().position(|value| value == &author) {
                                    this.git.log_author_filters.remove(position);
                                } else {
                                    this.git.log_author_filters.push(author.clone());
                                }
                                this.git.reload_log_query();
                                cx.notify();
                            })),
                    );
                }
            }
            LogPopup::Date => {
                for (label, days) in [
                    ("All dates", None),
                    ("Last 24 Hours", Some(1)),
                    ("Last 7 Days", Some(7)),
                    ("Last 30 Days", Some(30)),
                    ("Last Year", Some(365)),
                ] {
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("log-date-{label}")))
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.git.log_since_days = days;
                                this.git.reload_log_query();
                                this.log_popup = None;
                                cx.notify();
                            })),
                    );
                }
            }
            LogPopup::Paths => {
                list = list.child(
                    div()
                        .id("log-path-all")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_xs()
                        .child("All paths")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git.log_paths_filter.clear();
                            this.git.reload_log_query();
                            cx.notify();
                        })),
                );
                let mut paths: Vec<String> = self
                    .git
                    .detail
                    .as_ref()
                    .map(|commit| commit.changed_paths.clone())
                    .unwrap_or_default();
                paths.sort();
                paths.dedup();
                for (index, path) in paths.into_iter().enumerate() {
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("log-filter-path-{index}")))
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .child(ui::icon("icons/file.svg"))
                            .child(ui::checkbox(self.git.log_paths_filter.contains(&path)))
                            .child(path.clone())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(position) = this.git.log_paths_filter.iter().position(|value| value == &path) {
                                    this.git.log_paths_filter.remove(position);
                                } else {
                                    this.git.log_paths_filter.push(path.clone());
                                }
                                this.git.reload_log_query();
                                cx.notify();
                            })),
                    );
                }
            }
        }
        let left: f32 = match popup {
            LogPopup::Branch => 620.0,
            LogPopup::User => 680.0,
            LogPopup::Date => 740.0,
            LogPopup::Paths => 800.0,
        };
        div()
            .id("log-filter-popup")
            .absolute()
            .top(px(104.0))
            .left(px(left.min(800.0)))
            .w(px(320.0))
            .max_h(px(360.0))
            .overflow_y_scroll()
            .rounded_sm()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::chrome()))
            .shadow_lg()
            .child(list)
    }

    fn detail_tree_rows(&self, nodes: &[DetailFileNode], depth: usize, cx: &mut Context<Self>) -> Vec<gpui::Div> {
        let mut rows = Vec::new();
        for node in nodes {
            let expanded = self.detail_expanded.contains(&node.path);
            let selected = self.detail_selected.as_deref() == Some(node.path.as_str());
            let path = node.path.clone();
            let is_dir = node.dir;
            let row = div()
                .flex()
                .items_center()
                .gap_1()
                .h(px(24.0))
                .pl(px(depth as f32 * 12.0 + 4.0))
                .pr_2()
                .cursor_pointer()
                .text_xs()
                .bg(if selected { rgb(ui::selection()) } else { rgb(ui::panel()) })
                .child(div().w(px(10.0)).flex_none().child(if node.dir {
                    if expanded {
                        "▾"
                    } else {
                        "▸"
                    }
                } else {
                    ""
                }))
                .child(ui::icon(if node.dir { "icons/project.svg" } else { "icons/file.svg" }))
                .child(node.name.clone())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if is_dir {
                            if !this.detail_expanded.remove(&path) {
                                this.detail_expanded.insert(path.clone());
                            }
                        } else {
                            this.detail_selected = Some(path.clone());
                            this.git.load_file_diff(&path);
                        }
                        cx.notify();
                    }),
                );
            rows.push(row);
            if node.dir && expanded {
                rows.extend(self.detail_tree_rows(&node.children, depth + 1, cx));
            }
        }
        rows
    }

    fn log_branches_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self
            .git
            .branches
            .iter()
            .find(|branch| branch.current)
            .map(|branch| branch.name.clone())
            .unwrap_or_else(|| "no branch".to_string());
        let mut rows = div().flex().flex_col().gap_1().p_1();
        rows = rows.child(div().text_xs().text_color(rgb(ui::muted())).child("HEAD (Current Branch)"));
        rows = rows.child(
            div()
                .id("log-current-branch")
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded_sm()
                .when(self.git.log_branch_filters.contains(&current), |row| row.bg(rgb(ui::selection())))
                .text_xs()
                .child(ui::icon("icons/branch.svg"))
                .child(current.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.git.branches.iter().any(|branch| branch.current) {
                        this.git.browse_log_branch(&current);
                        cx.notify();
                    }
                })),
        );
        rows = rows.child(div().text_xs().text_color(rgb(ui::muted())).child("Local"));
        for (index, branch) in self.git.branches.iter().enumerate() {
            if branch.current {
                continue;
            }
            let name = branch.name.clone();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("log-branch-{index}")))
                    .when(self.git.log_branch_filters.contains(&name), |row| row.bg(rgb(ui::selection())))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_xs()
                    .child(ui::icon("icons/branch.svg"))
                    .child(branch.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.browse_log_branch(&name);
                        cx.notify();
                    })),
            );
        }
        div()
            .w(px(230.0))
            .max_w(gpui::relative(0.23))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::panel()))
            .child(
                div()
                    .m_2()
                    .h(px(26.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_sm()
                    .border_1()
                    .border_color(rgb(ui::border()))
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(ui::icon("icons/search.svg"))
                    .child("Branch or tag"),
            )
            .child(rows)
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
        let side_rows = side_by_side_rows(&self.git.diff);
        let side_count = side_rows.len();
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(header))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child(format!("{basis}  —  {}", self.git.repo_path.display())),
            )
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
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
                    .border_color(rgb(ui::border()))
                    .child(
                        uniform_list("commit-diff-lines", side_count, {
                            let rows = side_rows;
                            cx.processor(move |_this, range: std::ops::Range<usize>, _, _| {
                                range
                                    .map(|index| {
                                        let row = rows[index].clone();
                                        div()
                                            .flex()
                                            .w_full()
                                            .items_start()
                                            .h(px(20.0))
                                            .text_xs()
                                            .font_family(ui::FONT_MONO)
                                            .child(
                                                div()
                                                    .w(px(40.0))
                                                    .flex_none()
                                                    .pr_2()
                                                    .text_color(rgb(ui::muted()))
                                                    .child(row.old_no.map(|number| number.to_string()).unwrap_or_default()),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .px_2()
                                                    .bg(if row.old_changed { rgb(ui::remove_bg()) } else { rgb(ui::panel()) })
                                                    .child(row.old_text),
                                            )
                                            .child(div().w(px(1.0)).h_full().bg(rgb(ui::border())))
                                            .child(
                                                div()
                                                    .w(px(40.0))
                                                    .flex_none()
                                                    .pr_2()
                                                    .text_color(rgb(ui::muted()))
                                                    .child(row.new_no.map(|number| number.to_string()).unwrap_or_default()),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .px_2()
                                                    .bg(if row.new_changed { rgb(ui::add_bg()) } else { rgb(ui::panel()) })
                                                    .child(row.new_text),
                                            )
                                    })
                                    .collect::<Vec<_>>()
                            })
                        })
                        .w_full()
                        .track_scroll(&self.diff_scroll)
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
                    .text_color(rgb(ui::muted()))
                    .child(format!("{}  —  {rows} diff rows", self.git.repo_path.display())),
            )
            .child(div().px_2().text_xs().text_color(rgb(ui::muted())).child(keys));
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
                .border_color(rgb(ui::border()))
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
                    .track_scroll(&self.write_diff_scroll)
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
                    .bg(if selected { rgb(ui::selection()) } else { rgb(ui::bg()) })
                    .text_color(if branch.current { rgb(ui::success()) } else { rgb(ui::fg()) })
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
                        rgb(ui::success())
                    } else {
                        rgb(ui::error())
                    })
                    .child(note.clone())
                    .into_any_element(),
            ),
            None => detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("select a branch and press Enter to merge")
                    .into_any_element(),
            ),
        }
        if self.git.conflicted.is_empty() {
            detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::muted()))
                    .child("no unmerged paths")
                    .into_any_element(),
            );
        } else {
            detail.push(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(ui::error()))
                    .child("conflicted paths:")
                    .into_any_element(),
            );
            for path in &self.git.conflicted {
                detail.push(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(rgb(ui::error()))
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
            .child(div().px_2().text_xs().text_color(rgb(ui::muted())).child(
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
                            .border_color(rgb(ui::border()))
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
                            .border_color(rgb(ui::border()))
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
                            .bg(rgb(ui::accent()))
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
                            .bg(rgb(ui::button_bg()))
                            .text_xs()
                            .child("Abort merge (a)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git.abort_merge();
                                cx.notify();
                            })),
                    ),
            )
    }
    fn diff_panel(&self) -> impl IntoElement {
        let rows = self
            .diff
            .iter()
            .map(|d| {
                let (sign, text, color) = match d {
                    DiffLine::Context(s) => ("  ", s.as_str(), rgb(ui::fg())),
                    DiffLine::Added(s) => ("+ ", s.as_str(), rgb(ui::success())),
                    DiffLine::Removed(s) => ("- ", s.as_str(), rgb(ui::error())),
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
            .child(div().flex_1().border_1().border_color(rgb(ui::border())).children(rows))
    }
    fn merge_column(title: &'static str, lines: &[String], accent: u32) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .border_1()
            .border_color(rgb(ui::border()))
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(accent))
                    .bg(rgb(ui::chrome()))
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .p_2()
                    .gap_1()
                    .font_family(ui::FONT_MONO)
                    .text_xs()
                    .children(lines.iter().map(|line| div().child(line.clone()))),
            )
    }

    fn merge_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let status = if self.merge.is_clean() {
            "clean — no unresolved conflicts".to_string()
        } else {
            format!("{} unresolved conflict(s)", self.merge.conflict_count())
        };
        let path = self
            .git
            .merge_path
            .clone()
            .unwrap_or_else(|| "no conflicted path selected".to_string());
        let mut rows = vec![
            div().text_sm().child(format!("Merge Revisions — {status}")),
            div().text_xs().text_color(rgb(ui::muted())).child(path),
        ];
        for (i, h) in self.merge.hunks().iter().enumerate() {
            match h {
                MergeHunk::Resolved(lines) => {
                    for line in lines {
                        rows.push(
                            div()
                                .px_2()
                                .text_xs()
                                .font_family(ui::FONT_MONO)
                                .text_color(rgb(ui::fg()))
                                .child(line.clone()),
                        );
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
                        .map(|lines| lines.join(" | "))
                        .unwrap_or_else(|| "unresolved".to_string());
                    let result = resolution.clone().unwrap_or_else(|| {
                        let mut lines = vec!["Choose a side below".to_string()];
                        lines.push(format!("base: {}", base.join(" | ")));
                        lines
                    });
                    rows.push(
                        div()
                            .flex()
                            .flex_col()
                            .p_2()
                            .gap_2()
                            .border_1()
                            .border_color(rgb(0xcca700))
                            .child(div().text_xs().text_color(rgb(ui::fg())).child(format!("Conflict #{i} — {chosen}")))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_1()
                                    .min_h(px(120.0))
                                    .gap_2()
                                    .child(Self::merge_column("Local (ours)", ours, 0x569cd6))
                                    .child(Self::merge_column("Result", &result, 0x6a9955))
                                    .child(Self::merge_column("Remote (theirs)", theirs, 0xcc7832)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(Self::resolve_button("Accept Left", i, Resolution::Ours, cx))
                                    .child(Self::resolve_button("Accept Right", i, Resolution::Theirs, cx))
                                    .child(Self::resolve_button("Keep Base", i, Resolution::Base, cx)),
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
        div().flex().flex_col().size_full().gap_2().child(
            div()
                .id("merge-scroll")
                .flex_1()
                .overflow_y_scroll()
                .border_1()
                .border_color(rgb(ui::border()))
                .children(rows),
        )
    }
    fn editor_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.editor {
            Some(f) => {
                let count = f.line_count();
                let bytes = f.byte_len();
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
                        div().flex_1().border_1().border_color(rgb(ui::border())).child(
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
    fn resolve_button(label: &'static str, index: usize, r: Resolution, cx: &Context<Self>) -> impl IntoElement {
        ui::button(SharedString::from(format!("{label}-{index}")), label, false).on_click(cx.listener(move |this, _, _, cx| {
            let _ = this.merge.resolve_conflict(index, r.clone());
            cx.notify();
        }))
    }
}

fn open_editor_sample() -> std::io::Result<LargeFile> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rebased-editor-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("sample.txt");
    let result = SampleFile::write_10mb(&path).and_then(|_| LargeFile::open(&path));
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_dir(dir);
    result
}

impl Focusable for RootView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl RootView {
    fn sync_log_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (head, oid) = self
            .git
            .branches
            .iter()
            .find(|branch| branch.current)
            .map_or(("", ""), |branch| (branch.name.as_str(), branch.oid.as_str()));
        let row = self.git.selected;
        if let Some(table) = &self.log_table {
            let state = table.read(cx);
            let current = state.delegate();
            if current.revision == self.git.log_revision && current.head_branch == head && current.head_oid == oid {
                if current.selected != self.git.selected_commits || state.selected_row() != row {
                    table.update(cx, |state, cx| {
                        state.delegate_mut().selected.clone_from(&self.git.selected_commits);
                        if state.selected_row() != row {
                            match row {
                                Some(row) => state.set_selected_row(row, cx),
                                None => state.clear_selection(cx),
                            }
                        }
                        cx.notify();
                    });
                }
                return;
            }
        }
        let delegate = LogTable {
            total: self.git.log_total,
            session: self.git.session.clone(),
            query: self.git.log_query(),
            requested: None,
            loading: false,
            root: cx.entity().downgrade(),
            selected: self.git.selected_commits.clone(),
            revision: self.git.log_revision,
            commits: self.git.commits.clone(),
            graph_rows: self.git.graph_rows.clone(),
            log_start: self.git.log_start,
            head_branch: head.to_owned(),
            head_oid: oid.to_owned(),
        };
        let selected = row;
        if let Some(table) = &self.log_table {
            table.update(cx, |state, cx| {
                let preserve = self.git.preserve_log_view || state.delegate().revision == delegate.revision;
                if preserve {
                    log_refresh::restore_scroll(state, &self.git);
                }
                *state.delegate_mut() = delegate;
                if preserve {
                    let visible = state.visible_range().rows().clone();
                    state.delegate_mut().request_viewport(visible, cx);
                }
                if state.selected_row() != selected {
                    match selected {
                        Some(row) => state.set_selected_row(row, cx),
                        None => state.clear_selection(cx),
                    }
                }
                if !preserve || state.delegate().commits.is_empty() {
                    state
                        .vertical_scroll_handle
                        .scroll_to_item_strict(selected.unwrap_or(0), ScrollStrategy::Top);
                }
                cx.notify();
            });
            return;
        }
        let table = cx.new(|cx| TableState::new(delegate, window, cx).select_on_modifier_click(false));
        if let Some(row) = selected {
            table.update(cx, |state, cx| state.set_selected_row(row, cx));
        }
        self.log_table_subscription = Some(cx.subscribe_in(&table, window, |this, _, event, _, cx| {
            if let TableEvent::SelectRow(row) = event {
                let global = *row;
                if this.git.selected != Some(global) {
                    this.select_commit(global, cx);
                }
            } else if let TableEvent::DoubleClickedRow(row) = event {
                let global = *row;
                this.select_commit(global, cx);
                this.set_surface(Surface::CommitDiff, cx);
            }
        }));
        self.log_table = Some(table);
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = match self.settings.theme {
            ThemeMode::System => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        if self.kit_dark != Some(dark) {
            self.kit_dark = Some(dark);
            skin::install(cx, dark);
        }
        self.sync_log_table(window, cx);
        self.sync_workspace_dock(window, cx);
        if self.frame_log.is_some() && !self.frame_started {
            self.frame_started = true;
            self.schedule_frame(window, cx);
        }
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(ui::bg()))
            .text_color(rgb(ui::fg()))
            .font_family(ui::FONT_UI)
            .text_size(px(ui::metrics::BODY))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event, window, cx| this.handle_key(event, window, cx)))
            .child(self.shell_top_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .w_full()
                    .h_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.shell_stripe(cx))
                    .child(self.content(cx)),
            )
            .child(self.shell_status_bar(cx));
        root
    }
}

/// A separate OS window that shows the Log in the tool-window layout.

#[cfg(test)]
mod tests {
    #[test]
    fn m0_editor_sample_remains_readable_after_cleanup() {
        let sample = super::open_editor_sample().unwrap();
        assert!(sample.byte_len() >= 10 * 1024 * 1024);
        assert!(sample.line(0).starts_with("00000000 "));
    }

    use super::*;

    #[test]
    fn m1_browsing_a_branch_preserves_head_index_and_dirty_files() {
        let dir = create_fixture().unwrap();
        fixture_git(&dir, &["branch", "topic", "HEAD~1"]).unwrap();
        fixture_git(&dir, &["tag", "topic", "HEAD"]).unwrap();
        fixture_git(&dir, &["add", "scratch.txt"]).unwrap();
        let session = RepositorySession::open(&dir).unwrap();
        let status = session.status().unwrap();
        let head = std::fs::read(dir.join(".git/HEAD")).unwrap();
        let mut panel = GitPanel::empty();
        panel.session = Some(session.clone());
        panel.load_branches();
        panel.browse_log_branch("topic");
        assert_eq!(panel.log_total, 2, "{:?}", panel.error);
        assert_eq!(panel.commits[0].oid, session.log(1, 1).unwrap()[0].oid);
        assert_eq!(std::fs::read(dir.join(".git/HEAD")).unwrap(), head);
        assert_eq!(session.status().unwrap(), status);
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
            "alpha\nbeta\ngamma\ndelta\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disabled_index_does_not_read_a_persisted_index() {
        let mut git = GitPanel::empty();
        git.text_index = Some(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
        git.set_indexing(true);
        assert!(git.text_index_ready);
        git.set_indexing(false);
        assert!(!git.text_index_ready);
        assert!(git.text_index_note.is_some());
    }

    #[test]
    fn detail_tree_groups_paths_into_folders() {
        let tree = build_detail_tree(&["src/main.rs".into(), "src/lib.rs".into(), "README.md".into()]);
        assert_eq!(tree.len(), 2);
        assert!(tree[0].dir);
        assert_eq!(tree[0].name, "src");
        assert_eq!(tree[0].children.len(), 2);
        assert_eq!(tree[0].children[0].path, "src/lib.rs");
        assert!(!tree[1].dir);
        assert_eq!(tree[1].path, "README.md");
    }

    #[test]
    fn log_time_matches_the_original_format() {
        assert_eq!(log_time("2023-11-16T15:32:45+09:00"), "2023/11/16 15:32");
        assert_eq!(log_time("2023-11-16"), "2023/11/16");
    }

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
    #[test]
    fn side_by_side_pairs_removed_and_added_lines() {
        let diff = vec![
            DiffLine::Context("same".to_string()),
            DiffLine::Removed("old".to_string()),
            DiffLine::Added("new".to_string()),
            DiffLine::Context("tail".to_string()),
        ];
        let rows = side_by_side_rows(&diff);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].old_no, Some(1));
        assert_eq!(rows[0].new_no, Some(1));
        assert_eq!(rows[1].old_text, "old");
        assert_eq!(rows[1].new_text, "new");
        assert!(rows[1].old_changed && rows[1].new_changed);
        assert_eq!(rows[2].old_no, Some(3));
        assert_eq!(rows[2].new_no, Some(3));
        assert_eq!(rows[2].old_text, "tail");
    }

    #[test]
    fn change_tree_groups_directories_and_respects_expansion() {
        let status = vec![
            StatusEntry {
                index: ' ',
                worktree: 'M',
                path: "src/a.rs".to_string(),
                original_path: None,
            },
            StatusEntry {
                index: ' ',
                worktree: 'M',
                path: "src/sub/b.rs".to_string(),
                original_path: None,
            },
            StatusEntry {
                index: '?',
                worktree: '?',
                path: "README.md".to_string(),
                original_path: None,
            },
        ];
        let indices = vec![0, 1, 2];
        let collapsed = build_change_rows(&status, &indices, &HashSet::new());
        assert_eq!(
            collapsed,
            vec![
                ChangeRow::Dir {
                    path: "src".to_string(),
                    name: "src".to_string(),
                    depth: 0,
                    count: 2
                },
                ChangeRow::File {
                    index: 2,
                    name: "README.md".to_string(),
                    depth: 0
                },
            ]
        );

        let mut expanded = HashSet::new();
        expanded.insert("src".to_string());
        let rows = build_change_rows(&status, &indices, &expanded);
        assert_eq!(
            rows,
            vec![
                ChangeRow::Dir {
                    path: "src".to_string(),
                    name: "src".to_string(),
                    depth: 0,
                    count: 2
                },
                ChangeRow::Dir {
                    path: "src/sub".to_string(),
                    name: "sub".to_string(),
                    depth: 1,
                    count: 1
                },
                ChangeRow::File {
                    index: 0,
                    name: "a.rs".to_string(),
                    depth: 1
                },
                ChangeRow::File {
                    index: 2,
                    name: "README.md".to_string(),
                    depth: 0
                },
            ]
        );
    }
}
