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
//! The data for every surface comes from `rebased-core`. The app crate holds
//! only rendering and interaction.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui::{
    div, prelude::*, px, rgb, size, uniform_list, App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowKind,
    WindowOptions,
};
use rebased_core::{
    diff_lines, init_repo, merge, CommitDetail, CommitSummary, DiffLine, LargeFile, MergeHunk, MergeResult, RepositorySession, Resolution,
    SampleFile, StatusEntry, VirtualLog, DEFAULT_LOG_LINES,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Status,
    CommitLog,
    CommitDiff,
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

/// Maximum number of commit summaries that the Commit log surface keeps.
///
/// The S1 fixture has 1000 commits, so the surface holds the complete history
/// of that fixture. A larger repository keeps the newest 10,000 rows. The
/// header shows the total when the cap hides older rows.
const COMMIT_LOG_LIMIT: usize = 10_000;

const DIFF_OLD: &str = "first line\nsecond line\nthird line\n中文日志行: 缓存未命中\nfifth line";
const DIFF_NEW: &str = "first line\nSECOND line\nthird line\n中文日志行: 缓存命中\ninserted line\nfifth line";
const MERGE_BASE: &str = "header\nvalue = 1\nfooter";
const MERGE_OURS: &str = "header\nvalue = 2\nfooter";
const MERGE_THEIRS: &str = "header\nvalue = 3\nfooter";

/// Render diff lines as colored rows. The commit diff and the commit log
/// preview share this form.
fn commit_diff_rows(lines: &[DiffLine]) -> Vec<gpui::Div> {
    lines
        .iter()
        .map(|line| {
            let (sign, text, color) = match line {
                DiffLine::Context(text) => ("  ", text.as_str(), rgb(0xd4d4d4)),
                DiffLine::Added(text) => ("+ ", text.as_str(), rgb(0x4ec9b0)),
                DiffLine::Removed(text) => ("- ", text.as_str(), rgb(0xf14c4c)),
            };
            div().px_2().text_xs().text_color(color).child(format!("{sign}{text}"))
        })
        .collect()
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1920.0), px(1080.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| RootView::new()),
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
}

/// The read state of the M1 Git surfaces.
struct GitPanel {
    repo_path: PathBuf,
    repo_source: &'static str,
    session: Option<RepositorySession>,
    error: Option<String>,
    status: Vec<StatusEntry>,
    commits: Vec<CommitSummary>,
    log_total: usize,
    selected: Option<usize>,
    detail: Option<CommitDetail>,
    diff: Vec<DiffLine>,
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
                        commits: Vec::new(),
                        log_total: 0,
                        selected: None,
                        detail: None,
                        diff: Vec::new(),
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
            commits: Vec::new(),
            log_total: 0,
            selected: None,
            detail: None,
            diff: Vec::new(),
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
        match session.status() {
            Ok(status) => self.status = status,
            Err(error) => self.error = Some(format!("status: {error}")),
        }
        self.log_total = session.commit_count().unwrap_or(0);
        let limit = self.log_total.min(COMMIT_LOG_LIMIT);
        match session.log(0, limit) {
            Ok(commits) => self.commits = commits,
            Err(error) => {
                self.commits.clear();
                self.error = Some(format!("log: {error}"));
            }
        }
        if self.commits.is_empty() {
            self.selected = None;
            self.detail = None;
            self.diff.clear();
        } else {
            self.load_commit(0);
        }
    }

    fn load_commit(&mut self, index: usize) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let Some(summary) = self.commits.get(index).cloned() else {
            return;
        };
        self.selected = Some(index);
        match session.commit_detail(&summary.oid) {
            Ok(detail) => {
                let parent = detail.parents.first().cloned().or_else(|| session.empty_tree_oid().ok());
                self.detail = Some(detail);
                self.diff = match parent {
                    Some(parent) => session
                        .text_diff_lines_honoring_attributes(&parent, &summary.oid, None)
                        .unwrap_or_default(),
                    None => Vec::new(),
                };
            }
            Err(error) => {
                self.error = Some(format!("commit: {error}"));
                self.detail = None;
                self.diff.clear();
            }
        }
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
    fn new() -> Self {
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
        }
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
                this.surface = target;
                cx.notify();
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
                container = container.child(self.status_panel());
            }
            Surface::CommitLog => {
                container = container.child(self.commit_log_panel(cx));
            }
            Surface::CommitDiff => {
                container = container.child(self.commit_diff_panel());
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

    fn status_panel(&self) -> impl IntoElement {
        let mut rows = Vec::new();
        if let Some(error) = &self.git.error {
            rows.push(div().px_2().text_xs().text_color(rgb(0xf14c4c)).child(error.clone()));
        }
        if self.git.status.is_empty() {
            rows.push(div().px_2().text_xs().text_color(rgb(0x9cdcfe)).child("working tree clean"));
        }
        for entry in &self.git.status {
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
            rows.push(div().px_2().text_xs().text_color(color).child(text));
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(format!(
                "Status (git) — {} entries — {}",
                self.git.status.len(),
                self.git.repo_path.display()
            )))
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x8a8a8a))
                    .child("index worktree  path  (?? untracked, M modified, D deleted)"),
            )
            .child(
                div()
                    .id("status-list")
                    .flex_1()
                    .border_1()
                    .border_color(rgb(0x3c3c3c))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn commit_log_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = Vec::new();
        for (index, commit) in self.git.commits.iter().enumerate() {
            let selected = self.git.selected == Some(index);
            list.push(
                div()
                    .id(SharedString::from(format!("commit-{index}")))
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
                        this.git.load_commit(index);
                        this.surface = Surface::CommitLog;
                        cx.notify();
                    })),
            );
        }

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

        let header = if self.git.log_total > self.git.commits.len() {
            format!(
                "Commit log (git) — {} of {} commits kept (residency limit {COMMIT_LOG_LIMIT}) — {}",
                self.git.commits.len(),
                self.git.log_total,
                self.git.repo_path.display()
            )
        } else {
            format!(
                "Commit log (git) — {} commits — {}",
                self.git.commits.len(),
                self.git.repo_path.display()
            )
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .child(div().text_sm().child(header))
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
                            .overflow_y_scroll()
                            .children(list),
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

    fn commit_diff_panel(&self) -> impl IntoElement {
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
                    .id("commit-diff")
                    .flex_1()
                    .border_1()
                    .border_color(rgb(0x3c3c3c))
                    .overflow_y_scroll()
                    .children(commit_diff_rows(&self.git.diff)),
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
            .bg(rgb(0x007acc))
            .text_color(rgb(0xffffff))
            .child(div().text_xs().child(format!(
                "Repository ({}): {}{facts}",
                self.git.repo_source,
                self.git.repo_path.display()
            )))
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

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x1e1e1e))
            .text_color(rgb(0xd4d4d4))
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
