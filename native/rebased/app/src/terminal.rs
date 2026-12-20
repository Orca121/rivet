use std::io::{Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use gpui::{
    canvas, div, point, prelude::*, px, rgb, size, App, Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, Pixels, Point, ScrollEvent, UTF16Selection, Window,
};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};

use crate::{colors::Console, ui};
use rebased_core::settings::Preferences;

const ROWS: u16 = 6;
const COLS: u16 = 100;
#[derive(Clone, Copy)]
struct Grid {
    line: f32,
    cell: f32,
}
impl Grid {
    fn measure(face: &rebased_core::settings::Typeface, cx: &App) -> Self {
        let system = cx.text_system();
        let font = system.resolve_font(&gpui::font(face.family.clone()));
        let width = f32::from(system.layout_width(font, px(face.size as f32), '0'));
        Self {
            line: ui::line_height(face),
            cell: width.max(1.),
        }
    }
    fn dimensions(self, bounds: Bounds<Pixels>) -> (u16, u16) {
        (
            (f32::from(bounds.size.height) / self.line).floor().clamp(1., 150.) as u16,
            (f32::from(bounds.size.width) / self.cell).floor().clamp(10., 400.) as u16,
        )
    }

    fn cursor(self, bounds: Bounds<Pixels>, row: u16, col: u16) -> Bounds<Pixels> {
        Bounds::new(
            bounds.origin + point(px(col as f32 * self.cell), px(row as f32 * self.line)),
            size(px(self.cell), px(self.line)),
        )
    }
}

enum Input {
    Bytes(Vec<u8>),
    Resize(u16, u16),
}

enum Output {
    Data(Vec<u8>),
    Closed(String),
}

fn dimensions(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn shell(path: &Path, powershell: bool) -> CommandBuilder {
    #[cfg(windows)]
    let mut command = if powershell {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut command = CommandBuilder::new(PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        command.arg("-NoLogo");
        command
    } else {
        let mut command = CommandBuilder::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()));
        command.arg("/D");
        command
    };
    #[cfg(unix)]
    let _ = powershell;
    #[cfg(unix)]
    let mut command = CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    command.cwd(path);
    command.env("TERM", "xterm-256color");
    command.env("GIT_OPTIONAL_LOCKS", "0");
    command
}

fn start(path: PathBuf, powershell: bool) -> (SyncSender<Input>, Receiver<Output>) {
    let (input, commands) = mpsc::sync_channel(128);
    let (events, output) = async_channel::bounded(16);
    std::thread::spawn(move || {
        let result = run(&path, powershell, commands, &events);
        let message = result.unwrap_or_else(|e| format!("Terminal: {e}"));
        let _ = events.send_blocking(Output::Closed(message));
    });
    (input, output)
}

fn run(path: &Path, powershell: bool, commands: mpsc::Receiver<Input>, events: &Sender<Output>) -> Result<String, String> {
    let pair = native_pty_system().openpty(dimensions(ROWS, COLS)).map_err(|e| e.to_string())?;
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    let mut child = pair.slave.spawn_command(shell(path, powershell)).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let sink = events.clone();
    #[cfg(windows)]
    let (ready, handshake) = mpsc::sync_channel(1);
    let drain = std::thread::spawn(move || {
        let mut bytes = [0u8; 8192];
        #[cfg(windows)]
        let mut greeting = Vec::new();
        loop {
            match reader.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => {
                    #[cfg(windows)]
                    if greeting.len() < 4 {
                        greeting.extend_from_slice(&bytes[..n.min(4 - greeting.len())]);
                        if greeting.len() == 4 {
                            let _ = ready.send(greeting == b"\x1b[6n");
                        }
                    }
                    if sink.send_blocking(Output::Data(bytes[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
    #[cfg(windows)]
    if let Ok(true) = handshake.recv_timeout(Duration::from_secs(3)) {
        if let Err(error) = writer.write_all(b"\x1b[1;1R").and_then(|_| writer.flush()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.to_string());
        }
    }
    let result = loop {
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(Input::Bytes(bytes)) => {
                if let Err(error) = writer.write_all(&bytes).and_then(|_| writer.flush()) {
                    break Err(error.to_string());
                }
            }
            Ok(Input::Resize(rows, cols)) => {
                if let Err(error) = pair.master.resize(dimensions(rows, cols)) {
                    break Err(error.to_string());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Err("Session closed".into()),
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.to_string()),
            Ok(None) => {}
            Err(error) => break Err(error.to_string()),
        }
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    drop(writer);
    drop(pair.master);
    if result.is_ok() {
        let _ = drain.join();
    }
    result
}

pub(super) struct Terminal {
    grid: Grid,
    focus: FocusHandle,
    input: SyncSender<Input>,
    parser: vt100::Parser,
    scroll_on_input: bool,
    update_shortcut: String,
    block_cursor: bool,
    note: Option<String>,
    marked: String,
    selection: Range<usize>,
    _reader: gpui::Task<()>,
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Terminal {
    pub(super) fn new(path: PathBuf, settings: &Preferences, cx: &mut Context<Self>) -> Self {
        let (input, events) = start(path, settings.terminal_powershell);
        let reader = cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                let Some(view) = this.upgrade() else { break };
                view.update(cx, |terminal, cx| {
                    for event in std::iter::once(first).chain(std::iter::from_fn(|| events.try_recv().ok()).take(15)) {
                        match event {
                            Output::Data(bytes) => terminal.parser.process(&bytes),
                            Output::Closed(message) => terminal.note = Some(message),
                        }
                    }
                    cx.notify();
                });
                drop(view);
                cx.background_executor().timer(Duration::from_millis(12)).await;
            }
        });
        Self {
            grid: Grid::measure(&ui::console_face(cx), cx),
            focus: cx.focus_handle(),
            input,
            parser: vt100::Parser::new(ROWS, COLS, usize::from(settings.terminal_scrollback)),
            scroll_on_input: settings.terminal_scroll_on_input,
            update_shortcut: settings.keymap.shortcut("menu.update").unwrap_or_default().to_owned(),
            block_cursor: settings.terminal_block_cursor,
            note: None,
            marked: String::new(),
            selection: 0..0,
            _reader: reader,
        }
    }

    pub(super) fn apply_preferences(&mut self, settings: &Preferences, cx: &mut Context<Self>) {
        self.scroll_on_input = settings.terminal_scroll_on_input;
        self.update_shortcut = settings.keymap.shortcut("menu.update").unwrap_or_default().to_owned();
        self.block_cursor = settings.terminal_block_cursor;
        cx.notify();
    }

    pub(super) fn exited(&self) -> bool {
        self.note.is_some()
    }

    pub(super) fn write(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if !bytes.is_empty() && self.input.try_send(Input::Bytes(bytes.to_vec())).is_ok() {
            if self.scroll_on_input {
                self.parser.screen_mut().set_scrollback(0);
            }
            cx.notify();
        }
    }

    fn resize(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let (rows, cols) = self.grid.dimensions(bounds);
        if self.parser.screen().size() != (rows, cols) && self.input.try_send(Input::Resize(rows, cols)).is_ok() {
            self.parser.screen_mut().set_size(rows, cols);
            cx.notify();
        }
    }

    fn scroll(&mut self, delta: isize, cx: &mut Context<Self>) {
        let offset = self.parser.screen().scrollback().saturating_add_signed(delta);
        self.parser.screen_mut().set_scrollback(offset);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if key == "f2"
            || rebased_core::keymap::chord(mods.secondary(cx), mods.alt, mods.shift, key).as_deref() == Some(self.update_shortcut.as_str())
        {
            return;
        }
        cx.stop_propagation();
        if !self.marked.is_empty() {
            return;
        }
        if (mods.control && mods.shift || mods.platform) && key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.write(text.replace(['\r', '\n', '\x1b'], " ").as_bytes(), cx);
            }
        } else if mods.shift && matches!(key, "pageup" | "pagedown") {
            let page = self.parser.screen().size().0 as isize;
            self.scroll(if key == "pageup" { page } else { -page }, cx);
        } else if mods.control && key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() {
            self.write(&[key.as_bytes()[0] & 31], cx);
        } else if let Some(bytes) = special_key(key, self.parser.screen().application_cursor()) {
            self.write(bytes, cx);
        } else {
            return;
        }
        window.prevent_default();
    }
}

fn special_key(key: &str, application: bool) -> Option<&'static [u8]> {
    Some(match key {
        "enter" => b"\r",
        "backspace" => b"\x7f",
        "tab" => b"\t",
        "escape" => b"\x1b",
        "up" if application => b"\x1bOA",
        "down" if application => b"\x1bOB",
        "right" if application => b"\x1bOC",
        "left" if application => b"\x1bOD",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "delete" => b"\x1b[3~",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        _ => return None,
    })
}

fn ansi(color: vt100::Color, fallback: u32, base: &[u32; 16]) -> u32 {
    let rgb = |r: u8, g: u8, b: u8| u32::from_be_bytes([0, r, g, b]);
    match color {
        vt100::Color::Default => fallback,
        vt100::Color::Rgb(r, g, b) => rgb(r, g, b),
        vt100::Color::Idx(index) => match index {
            0..=15 => base[index as usize],
            16..=231 => {
                let channel = |i: u8| [0, 95, 135, 175, 215, 255][i as usize];
                let n = index - 16;
                rgb(channel(n / 36), channel(n / 6 % 6), channel(n % 6))
            }
            _ => {
                let v = 8 + (index - 232) * 10;
                rgb(v, v, v)
            }
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CellStyle {
    fg: u32,
    bg: u32,
    bold: bool,
    italic: bool,
    underline: bool,
}

struct TextRun {
    style: CellStyle,
    cells: u16,
    text: String,
}

fn styled_row(screen: &vt100::Screen, row: u16, colors: Console) -> Vec<TextRun> {
    let mut runs: Vec<TextRun> = Vec::new();
    for col in 0..screen.size().1 {
        let Some(cell) = screen.cell(row, col) else { continue };
        if cell.is_wide_continuation() {
            continue;
        }
        let mut fg = ansi(cell.fgcolor(), colors.fg, &colors.ansi);
        let mut bg = ansi(cell.bgcolor(), colors.bg, &colors.ansi);
        if cell.inverse() {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.dim() {
            fg = ((fg & 0xfefefe) + (bg & 0xfefefe)) >> 1;
        }
        let style = CellStyle {
            fg,
            bg,
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
        };
        if runs.last().is_none_or(|last| last.style != style) {
            runs.push(TextRun {
                style,
                cells: 0,
                text: String::new(),
            });
        }
        let run = runs.last_mut().unwrap();
        run.cells += if cell.is_wide() { 2 } else { 1 };
        run.text.push_str(if cell.has_contents() { cell.contents() } else { " " });
    }
    if let Some(last) = runs.last_mut() {
        if last.style.bg == colors.bg && !last.style.underline {
            last.text.truncate(last.text.trim_end_matches(' ').len());
        }
    }
    runs
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        let face = ui::console_face(cx);
        let grid = Grid::measure(&face, cx);
        self.grid = grid;
        let screen = self.parser.screen();
        let (row, col) = screen.cursor_position();
        let colors = ui::console();
        let lines = (0..screen.size().0).map(|row| {
            let runs = styled_row(screen, row, colors);
            div()
                .h(px(grid.line))
                .flex()
                .flex_row()
                .flex_none()
                .whitespace_nowrap()
                .children(runs.into_iter().map(|run| {
                    let style = run.style;
                    div()
                        .flex_none()
                        .h(px(grid.line))
                        .w(px(f32::from(run.cells) * grid.cell))
                        .text_color(rgb(style.fg))
                        .bg(rgb(style.bg))
                        .when(style.bold, |d| d.font_weight(gpui::FontWeight::BOLD))
                        .when(style.italic, |d| d.italic())
                        .when(style.underline, |d| d.underline())
                        .child(run.text)
                }))
        });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .font_family(face.family)
            .font_features(ui::font_features(face.ligatures))
            .text_size(px(face.size as f32))
            .line_height(px(grid.line))
            .text_color(rgb(colors.fg))
            .bg(rgb(colors.bg))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let lines = f32::from(e.delta.pixel_delta(px(grid.line)).y) / grid.line;
                this.scroll(if lines > 0. { lines.ceil() } else { lines.floor() } as isize, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(Self::key))
            .children(lines)
            .when(
                self.focus.is_focused(window) && !screen.hide_cursor() && screen.scrollback() == 0 && !self.exited(),
                |view| {
                    view.child(
                        div()
                            .absolute()
                            .left(px(col as f32 * grid.cell))
                            .top(px(row as f32 * grid.line))
                            .h(px(grid.line))
                            .when(self.block_cursor && self.marked.is_empty(), |cursor| {
                                cursor.w(px(grid.cell)).bg(gpui::rgba((colors.fg << 8) | 0x88))
                            })
                            .when(!self.block_cursor || !self.marked.is_empty(), |cursor| {
                                cursor.border_l_1().border_color(rgb(colors.fg))
                            })
                            .when(!self.marked.is_empty(), |v| v.bg(rgb(ui::selection())).child(self.marked.clone())),
                    )
                },
            )
            .when_some(self.note.clone(), |view, note| {
                view.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .bg(rgb(ui::panel()))
                        .text_color(rgb(ui::muted()))
                        .child(note),
                )
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                        let size = entity.read(cx).parser.screen().size();
                        if size != grid.dimensions(bounds) {
                            window.on_next_frame(move |_, cx| entity.update(cx, |this, cx| this.resize(bounds, cx)));
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }
}

impl EntityInputHandler for Terminal {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<_> = self.marked.encode_utf16().collect();
        let text = String::from_utf16(units.get(range.clone())?).ok()?;
        *adjusted = Some(range);
        Some(text)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.selection.clone(),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked.clear();
        self.selection = 0..0;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.unmark_text(window, cx);
        self.write(text.as_bytes(), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = text.to_owned();
        let end = text.encode_utf16().count();
        self.selection = selection.unwrap_or(end..end);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (row, col) = self.parser.screen().cursor_position();
        Some(self.grid.cursor(bounds, row, col))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_grid_geometry_drives_terminal_resize_and_input_method_placement() {
        let small = Grid { line: 16., cell: 7.5 };
        let large = Grid { line: 24., cell: 11.25 };
        let panel = Bounds::new(point(px(4.), px(20.)), size(px(825.), px(400.)));
        assert_eq!(small.dimensions(panel), (25, 110));
        assert_eq!(large.dimensions(panel), (16, 73));
        let cursor = large.cursor(panel, 2, 8);
        assert_eq!(cursor.origin, point(px(94.), px(68.)));
        assert_eq!(cursor.size, size(px(11.25), px(24.)));
    }

    #[test]
    fn m5_render_ansi_runs_keep_wide_cells_and_blank_backgrounds() {
        let mut parser = vt100::Parser::new(2, 12, 0);
        parser.process("\x1b[1;3;4;38;5;196;48;2;1;2;3m中a \x1b[7mb\x1b[0m".as_bytes());
        let runs = styled_row(
            parser.screen(),
            0,
            Console {
                fg: 0xffffff,
                bg: 0,
                ansi: Console::BASE,
            },
        );
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].cells, 4);
        assert_eq!(runs[0].text, "中a ");
        assert_eq!(runs[0].style.fg, 0xff0000);
        assert_eq!(runs[0].style.bg, 0x010203);
        assert!(runs[0].style.bold && runs[0].style.italic && runs[0].style.underline);
        assert_eq!(runs[1].style.fg, 0x010203);
        assert_eq!(runs[1].style.bg, 0xff0000);
        assert_eq!(runs[2].style.fg, 0xffffff);
        assert_eq!(ansi(vt100::Color::Idx(255), 0, &Console::BASE), 0xeeeeee);
        assert_eq!(ansi(vt100::Color::Idx(16), 0xffffff, &Console::BASE), 0);
    }

    #[test]
    fn m5_console_colors_affect_default_ansi_and_inverse_runs() {
        let mut parser = vt100::Parser::new(1, 12, 0);
        parser.process(b"A\x1b[32;104mB\x1b[7mC\x1b[0mD");
        let mut colors = Console {
            fg: 0x332211,
            bg: 0x112233,
            ansi: Console::BASE,
        };
        colors.ansi[2] = 0x116655;
        colors.ansi[12] = 0x221144;
        let runs = styled_row(parser.screen(), 0, colors);
        assert_eq!(
            runs.iter().map(|r| (r.style.fg, r.style.bg)).collect::<Vec<_>>(),
            [
                (colors.fg, colors.bg),
                (0x116655, 0x221144),
                (0x221144, 0x116655),
                (colors.fg, colors.bg)
            ]
        );
    }

    #[test]
    fn terminal_decodes_split_utf8_and_redraws_progress() {
        let mut parser = vt100::Parser::new(3, 30, 2);
        for byte in "old\r\x1b[K\x1b[32m新进度\x1b[0m".as_bytes() {
            parser.process(&[*byte]);
        }
        assert_eq!(parser.screen().contents(), "新进度");
        parser.process(b"\r\n1\r\n2\r\n3\r\n4\r\n5");
        parser.screen_mut().set_scrollback(100);
        assert_eq!(parser.screen().scrollback(), 2);
        assert_eq!(parser.screen().contents(), "1\n2\n3");
        assert_eq!(special_key("up", true), Some(&b"\x1bOA"[..]));
        assert_eq!(special_key("up", false), Some(&b"\x1b[A"[..]));
    }

    #[test]
    fn interactive_shell_keeps_state_and_accepts_resize() {
        let (tx, rx) = start(std::env::temp_dir(), false);
        tx.send(Input::Resize(10, 100)).unwrap();
        #[cfg(windows)]
        let commands = ["set RIVET_PTY_TEST=kept\r", "echo result-%RIVET_PTY_TEST%\r"];
        #[cfg(unix)]
        let commands = ["RIVET_PTY_TEST=kept\r", "echo result-$RIVET_PTY_TEST\r"];
        for command in commands {
            tx.send(Input::Bytes(command.as_bytes().to_vec())).unwrap();
        }
        let mut parser = vt100::Parser::new(10, 100, 20);
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < deadline {
            match rx.try_recv() {
                Ok(Output::Data(bytes)) => parser.process(&bytes),
                Ok(Output::Closed(error)) => panic!("{error}"),
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
            if parser.screen().contents().contains("result-kept") {
                tx.send(Input::Bytes(b"exit\r".to_vec())).unwrap();
                return;
            }
        }
        panic!(
            "PTY did not return the session variable. Visible rows: {:?}",
            parser.screen().contents()
        );
    }
}
