//! GPUI vertical slice with four surfaces.
//!
//! 1. A one-million-line virtual log. It has two layouts: an editor area and a
//!    tool window. A separate OS window also shows the tool-window layout.
//! 2. A 10 MB file editor that opens a real 10 MB file.
//! 3. A plain text diff.
//! 4. A three-way merge with a conflict resolution entry.
//!
//! The data for every surface comes from `rebased-core`. The app crate holds
//! only rendering and interaction.

use gpui::{
    div, prelude::*, px, rgb, size, uniform_list, App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowKind,
    WindowOptions,
};
use rebased_core::{diff_lines, merge, DiffLine, LargeFile, MergeHunk, MergeResult, Resolution, SampleFile, VirtualLog, DEFAULT_LOG_LINES};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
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

const DIFF_OLD: &str = "first line\nsecond line\nthird line\n中文日志行: 缓存未命中\nfifth line";
const DIFF_NEW: &str = "first line\nSECOND line\nthird line\n中文日志行: 缓存命中\ninserted line\nfifth line";
const MERGE_BASE: &str = "header\nvalue = 1\nfooter";
const MERGE_OURS: &str = "header\nvalue = 2\nfooter";
const MERGE_THEIRS: &str = "header\nvalue = 3\nfooter";

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1180.0), px(760.0)), cx);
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
}

impl RootView {
    fn new() -> Self {
        let path = std::env::temp_dir().join("m0_gpui_10mb.txt");
        let (editor, editor_bytes) = match SampleFile::write_10mb(&path).and_then(|n| LargeFile::open(&path).map(|f| (f, n))) {
            Ok((f, n)) => (Some(f), n),
            Err(_) => (None, 0),
        };
        RootView {
            surface: Surface::Log,
            log_layout: LogLayout::EditorArea,
            log: VirtualLog::new(DEFAULT_LOG_LINES),
            editor,
            editor_bytes,
            diff: diff_lines(DIFF_OLD, DIFF_NEW),
            merge: merge(MERGE_BASE, MERGE_OURS, MERGE_THEIRS),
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
            .child(Self::surface_button("Log", Surface::Log, self.surface == Surface::Log, cx))
            .child(Self::surface_button(
                "10 MB editor",
                Surface::Editor,
                self.surface == Surface::Editor,
                cx,
            ))
            .child(Self::surface_button("Diff", Surface::Diff, self.surface == Surface::Diff, cx))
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
            Surface::Log => match self.log_layout {
                LogLayout::EditorArea => {
                    container = container
                        .child(div().text_sm().child("Log — editor area layout (1,000,000 virtual lines)"))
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
                                .child(div().px_2().text_sm().child("Log — tool window layout (docked)"))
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
            .child(div().text_sm().child("Plain text diff (CJK line included)"))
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
