//! PTY session, VT screen and shell integration.
mod colors;
mod completion;
mod history;
mod integration;
pub mod kitty;
pub mod notify;
pub use colors::{Colors, Palette};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::time::{Duration, Instant};
use std::{
    io::{self, Read, Write},
    sync::{
        mpsc::{self, TrySendError},
        Arc, Mutex,
    },
    thread,
};
pub use vt100::{Color, MouseProtocolEncoding, MouseProtocolMode, Screen};

const SYNC_TIMEOUT: Duration = Duration::from_millis(150);
struct Presentation {
    until: Instant,
    screen: Screen,
    colors: Colors,
    status: Status,
}

/// Text that a program asked to copy with OSC 52, limited to 1 MiB each.
#[derive(Default)]
pub struct Copies {
    pub clipboard: Option<String>,
    pub primary: Option<String>,
}
const COPY_LIMIT: usize = 1024 * 1024;

#[derive(Default)]
struct Hooks {
    keyboards: [kitty::Stack; 2],
    held: Option<Box<Presentation>>,
    colors: Colors,
    title: Option<String>,
    replies: Vec<u8>,
    notifications: notify::Notifications,
    copies: Copies,
    focus_events: bool,
    status: Status,
    started: Option<std::time::Instant>,
}
impl Hooks {
    fn notify(&mut self, note: notify::Notification) {
        if let Some(text) = self.notifications.show(note) {
            self.status.notice = text;
        }
    }
}
#[derive(Default, Debug, Clone)]
pub struct Status {
    pub directory: String,
    pub command: String,
    pub prompts: u64,
    pub editing: bool,
    /// The shell requested another line via its secondary prompt.
    pub continuation: bool,
    pub completed: usize,
    pub progress: Option<u8>,
    pub notice: String,
    pub title: String,
}
impl vt100::Callbacks for Hooks {
    fn hard_reset(&mut self) {
        self.keyboards = Default::default();
        self.focus_events = false;
    }
    fn synchronized_output(&mut self, screen: &Screen, enabled: bool) {
        if !enabled {
            self.held = None;
        } else if self.held.is_none() {
            self.held = Some(Box::new(Presentation {
                until: Instant::now() + SYNC_TIMEOUT,
                screen: screen.presentation_snapshot(),
                colors: self.colors.clone(),
                status: self.status.clone(),
            }));
        }
    }

    fn osc_color(&mut self, _: &mut Screen, params: &[&[u8]], bel: bool) {
        self.colors.osc(params, bel, &mut self.replies);
    }
    // Reading the clipboard is not supported: any program, even a remote one, could spy on it.
    fn copy_to_clipboard(&mut self, _: &mut Screen, target: &[u8], data: &[u8]) {
        if data.len() > COPY_LIMIT.div_ceil(3) * 4 {
            return;
        }
        let mut bytes = Vec::with_capacity(data.len() / 4 * 3);
        notify::decode(data, &mut (0, 0), &mut bytes);
        let Some(text) = String::from_utf8(bytes).ok().filter(|t| !t.is_empty()) else {
            return;
        };
        if target.contains(&b'p') {
            self.copies.primary = Some(text.clone());
        }
        if target.is_empty() || target.iter().any(|c| b"cs".contains(c)) {
            self.copies.clipboard = Some(text);
        }
    }
    fn audible_bell(&mut self, _: &mut Screen) {
        self.status.notice = "BEL".into();
    }
    fn unhandled_osc(&mut self, screen: &mut Screen, params: &[&[u8]]) {
        let clean = |s: &[u8]| {
            String::from_utf8_lossy(s)
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect::<String>()
        };
        match params {
            [b"7", path] => {
                self.status.directory = clean(path).trim_start_matches("file://").to_owned()
            }
            [b"133", b"C", ..] => {
                self.status.editing = false;
                self.status.continuation = false;
                self.started.get_or_insert_with(std::time::Instant::now);
                self.status.command = "Running".into();
            }
            [b"133", b"D", rest @ ..] => {
                if self.started.is_some() {
                    self.status.completed += 1;
                }
                let code = rest.first().map(|s| clean(s)).unwrap_or_default();
                if let Some(t) = self.started {
                    screen.finish_prompt(
                        code == "0",
                        t.elapsed().as_millis().min(u32::MAX as u128) as u32,
                    );
                }
                let duration = self
                    .started
                    .take()
                    .map(|t| format!(" {:.2}s", t.elapsed().as_secs_f32()))
                    .unwrap_or_default();
                self.status.command = format!("Exit {code}{duration}");
            }
            [b"133", b"A", ..] => {
                self.status.editing = true;
                self.status.continuation = false;
                self.status.prompts += 1;
                screen.mark_prompt();
                self.status.notice.clear();
            }
            [b"133", b"B", b"k=s", ..] => {
                self.status.continuation = true;
                screen.mark_continuation();
            }
            [b"133", b"B", ..] => screen.mark_input(),
            [b"9", b"4", b"0", ..] => self.status.progress = None,
            [b"9", b"4", _, percent, ..] => {
                self.status.progress = clean(percent).parse::<u8>().ok().filter(|&n| n <= 100)
            }
            [b"9", message @ ..] => {
                let title = notify::clean(&String::from_utf8_lossy(&message.join(&b';')), 1024);
                self.notify(notify::Notification {
                    title,
                    ..Default::default()
                });
            }
            [b"777", b"notify", title, body @ ..] => {
                let text = |s: &[u8]| notify::clean(&String::from_utf8_lossy(s), 1024);
                let (title, body) = (text(title), text(&body.join(&b';')));
                self.notify(notify::Notification {
                    title,
                    body,
                    ..Default::default()
                });
            }
            [b"99", metadata, payload @ ..] => {
                let payload = payload.join(&b';');
                if let Some(text) = self
                    .notifications
                    .osc99(metadata, &payload, &mut self.replies)
                {
                    self.status.notice = text;
                }
            }
            _ => {}
        }
    }
    fn set_window_title(&mut self, _: &mut Screen, title: &[u8]) {
        self.title = Some(
            String::from_utf8_lossy(title)
                .chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect(),
        );
    }
    fn unhandled_csi(
        &mut self,
        s: &mut Screen,
        i: Option<u8>,
        j: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        if c == 'u' && j.is_none() {
            let stack = &mut self.keyboards[usize::from(s.alternate_screen())];
            match i {
                Some(b'?') if matches!(params, [] | [&[0]]) => self
                    .replies
                    .extend(format!("\x1b[?{}u", stack.flags()).bytes()),
                Some(op @ (b'>' | b'<' | b'=')) => stack.update(op, params),
                _ => {}
            }
            return;
        }
        if i == Some(b'?') && j.is_none() && matches!(c, 'h' | 'l') {
            if params.contains(&&[1004][..]) {
                self.focus_events = c == 'h';
            }
            return;
        }
        if i == Some(b'?') && j == Some(b'$') && c == 'p' && matches!(params, [&[2026]]) {
            self.replies.extend(if self.held.is_some() {
                b"\x1b[?2026;1$y"
            } else {
                b"\x1b[?2026;2$y"
            });
            return;
        }
        if i == Some(b'?') && j == Some(b'$') && c == 'p' && matches!(params, [&[1007]]) {
            self.replies.extend(if s.alternate_scroll() {
                b"\x1b[?1007;1$y"
            } else {
                b"\x1b[?1007;2$y"
            });
            return;
        }
        // Fish uses primary device attributes as the end of its capability probe.
        if i.is_none() && j.is_none() && c == 'c' && matches!(params, [] | [&[0]]) {
            self.replies.extend(b"\x1b[?1;2c");
            return;
        }
        if i.is_some() || j.is_some() || c != 'n' {
            return;
        }
        match params {
            [&[5]] => self.replies.extend(b"\x1b[0n"),
            [&[6]] => {
                let (r, col) = s.reported_cursor_position();
                self.replies
                    .extend(format!("\x1b[{};{}R", r + 1, col + 1).bytes());
            }
            _ => {}
        }
    }
}

/// Keep large pastes off the Wayland thread. Coalesce writes while the shell is busy.
struct Input {
    pending: Arc<Mutex<Vec<u8>>>,
    wake: mpsc::SyncSender<()>,
}

impl Input {
    fn new(mut writer: Box<dyn Write + Send>) -> io::Result<Self> {
        let pending = Arc::new(Mutex::new(Vec::<u8>::new()));
        let queue = Arc::clone(&pending);
        let (wake, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("pty-write".into())
            .spawn(move || {
                let mut buffer = Vec::new();
                while rx.recv().is_ok() {
                    std::mem::swap(&mut buffer, &mut *queue.lock().unwrap());
                    if writer.write_all(&buffer).is_err() {
                        break;
                    }
                    buffer.clear();
                    if buffer.capacity() > 65536 {
                        buffer = Vec::new();
                    }
                }
            })?;
        Ok(Self { pending, wake })
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        let mut pending = self.pending.lock().unwrap();
        if pending.len() + bytes.len() > 2 * 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "PTY input queue full",
            ));
        }
        pending.extend_from_slice(bytes);
        match self.wake.try_send(()) {
            Ok(()) | Err(TrySendError::Full(())) => Ok(()),
            Err(TrySendError::Disconnected(())) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}

pub enum PtyEvent {
    Data(Vec<u8>),
    Eof,
}

pub struct Session {
    history: Option<history::History>,
    _hooks: Option<tempfile::TempDir>,
    master: Box<dyn MasterPty + Send>,
    input: Input,
    child: Box<dyn Child + Send + Sync>,
    parser: vt100::Parser<Hooks>,
}

fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: cols.max(2),
        ..Default::default()
    }
}

impl Session {
    pub fn set_palette(&mut self, palette: Palette) {
        self.parser.callbacks_mut().colors.base = palette;
    }
    pub fn kitty_flags(&self) -> u8 {
        self.parser.callbacks().keyboards[usize::from(self.screen().alternate_screen())].flags()
    }
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.parser.callbacks().held.as_ref().map(|p| p.until)
    }
    pub fn end_sync(&mut self) {
        self.parser.callbacks_mut().held = None;
    }
    pub fn display_screen(&self) -> &Screen {
        self.parser
            .callbacks()
            .held
            .as_ref()
            .map_or_else(|| self.screen(), |p| &p.screen)
    }
    pub fn display_status(&self) -> &Status {
        self.parser
            .callbacks()
            .held
            .as_ref()
            .map_or_else(|| self.status(), |p| &p.status)
    }
    pub fn colors(&self) -> &Colors {
        let hooks = self.parser.callbacks();
        hooks.held.as_ref().map_or(&hooks.colors, |p| &p.colors)
    }

    pub fn spawn(
        shell: &std::ffi::OsStr,
        rows: u16,
        cols: u16,
        output: impl FnMut(PtyEvent) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        Self::spawn_with_history(shell, rows, cols, 10000, output)
    }
    pub fn spawn_with_history(
        shell: &std::ffi::OsStr,
        rows: u16,
        cols: u16,
        history: usize,
        output: impl FnMut(PtyEvent) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        Self::spawn_in(
            shell,
            rows,
            cols,
            history,
            &std::env::current_dir()?,
            output,
        )
    }
    pub fn cwd(&self) -> Option<std::path::PathBuf> {
        let path = std::fs::read_link(format!("/proc/{}/cwd", self.child.process_id()?)).ok()?;
        path.is_dir().then_some(path)
    }
    pub fn busy(&self) -> bool {
        matches!((self.master.process_group_leader(),self.child.process_id()),(Some(p),Some(id)) if p>0 && p as u32!=id)
    }
    pub fn pid(&self) -> Option<u32> {
        self.child.process_id()
    }
    pub fn spawn_in(
        shell: &std::ffi::OsStr,
        rows: u16,
        cols: u16,
        history: usize,
        dir: &std::path::Path,
        mut output: impl FnMut(PtyEvent) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let dimensions = size(rows, cols);
        let pair = native_pty_system()
            .openpty(dimensions)
            .map_err(io::Error::other)?;
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(dir);
        let suggestions = history::History::new(shell, &mut cmd);
        let hooks = integration::prepare(shell, &mut cmd)?;

        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env_remove("COLUMNS");
        cmd.env_remove("LINES");
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let input = Input::new(pair.master.take_writer().map_err(io::Error::other)?)?;
        let child = pair.slave.spawn_command(cmd).map_err(io::Error::other)?;
        drop(pair.slave);
        let session = Self {
            _hooks: hooks,
            history: suggestions,
            master: pair.master,
            input,
            child,
            parser: vt100::Parser::new_with_callbacks(
                dimensions.rows,
                dimensions.cols,
                history.min(50000),
                Hooks::default(),
            ),
        };
        thread::Builder::new()
            .name("pty-read".into())
            .spawn(move || {
                let mut buf = [0u8; 16384];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if !output(PtyEvent::Data(buf[..n].to_vec())) {
                                return;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                // Dropping a bounded sender alone may leave calloop asleep.
                output(PtyEvent::Eof);
            })?;
        Ok(session)
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> io::Result<()> {
        self.resize_marked(rows, cols, &mut [])
    }
    pub fn clear_buffer(&mut self) {
        self.parser.screen_mut().clear_buffer();
    }
    pub fn limit_history(&mut self, limit: usize) {
        self.parser.screen_mut().limit_history(limit.min(50000));
    }
    pub fn resize_marked(
        &mut self,
        rows: u16,
        cols: u16,
        marks: &mut [Option<(usize, u16)>],
    ) -> io::Result<()> {
        let next = size(rows, cols);
        if self.screen().size() != (next.rows, next.cols) {
            self.master.resize(next).map_err(io::Error::other)?;
            self.parser.screen_mut().reflow(next.rows, next.cols, marks);
        }
        Ok(())
    }

    pub fn jump_prompt(&mut self, older: bool) {
        self.parser.screen_mut().jump_prompt(older);
    }
    pub fn scroll(&mut self, delta: isize) {
        let offset = self.screen().scrollback().saturating_add_signed(delta);
        self.parser.screen_mut().set_scrollback(offset);
    }
    pub fn process(&mut self, bytes: &[u8]) {
        if self.sync_deadline().is_some_and(|t| Instant::now() >= t) {
            self.end_sync();
        }
        let before = self.status().prompts;
        self.parser.process(bytes);
        if before != self.status().prompts {
            if let Some(history) = &mut self.history {
                history.refresh();
            }
        }
        let hooks = self.parser.callbacks_mut();
        if !hooks.replies.is_empty() {
            let _ = self.input.send(&hooks.replies);
            hooks.replies.clear();
        }
    }
    /// Match a completed echo, never a partial line, application or continuation.
    pub fn suggestion(&self) -> Option<&str> {
        let history = self.history.as_ref()?;
        let s = self.screen();
        let status = self.status();
        if !status.editing
            || status.continuation
            || self.sync_deadline().is_some()
            || s.alternate_screen()
            || s.scrollback() != 0
            || s.hide_cursor()
            || !s.bracketed_paste()
        {
            return None;
        }
        let (r, c) = s.cursor_position();
        let start = s.input_start(r)?;
        if c <= start
            || c >= s.size().1
            || s.row_wrapped(r)
            || !s.is_prompt(r)
            || (c..s.size().1).any(|i| {
                s.cell(r, i)
                    .is_some_and(|v| v.has_contents() && !v.contents().trim().is_empty())
            })
        {
            return None;
        }
        let prefix = s.contents_between(r, start, r, c);
        let suffix = history.suffix(&prefix, || self.cwd())?;
        (!self.busy()).then_some(suffix)
    }

    pub fn take_title(&mut self) -> Option<String> {
        let hooks = self.parser.callbacks_mut();
        let title = hooks.title.take()?;
        hooks.status.title.clone_from(&title);
        Some(title)
    }
    pub fn take_notifications(&mut self) -> Vec<notify::Request> {
        std::mem::take(&mut self.parser.callbacks_mut().notifications.queue)
    }
    /// The user is typing, so they have seen the notice in the footer.
    /// Returns whether there was one.
    pub fn dismiss_notice(&mut self) -> bool {
        !std::mem::take(&mut self.parser.callbacks_mut().status.notice).is_empty()
    }
    pub fn take_copies(&mut self) -> Copies {
        std::mem::take(&mut self.parser.callbacks_mut().copies)
    }
    /// Tell programs that asked for it (DECSET 1004) whether they have keyboard focus.
    pub fn report_focus(&mut self, focused: bool) {
        if self.parser.callbacks().focus_events {
            let _ = self.input.send(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }
    pub fn status(&self) -> &Status {
        &self.parser.callbacks().status
    }
    /// Page through physical rows once, keeping coordinates relative to the live viewport.
    pub fn visit_rows(&mut self, mut visit: impl FnMut(isize, &str) -> bool) {
        let s = self.parser.screen_mut();
        let original = s.scrollback();
        let (rows, cols) = s.size();
        s.set_scrollback(usize::MAX);
        'pages: loop {
            let offset = s.scrollback();
            let take = if offset == 0 {
                rows as usize
            } else {
                offset.min(rows as usize)
            };
            for (i, line) in s.rows(0, cols).take(take).enumerate() {
                if !visit(i as isize - offset as isize, &line) {
                    break 'pages;
                }
            }
            if offset == 0 {
                break;
            }
            s.set_scrollback(offset - take);
        }
        s.set_scrollback(original);
    }
    pub fn screen(&self) -> &Screen {
        self.parser.screen()
    }
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.input.send(bytes)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scrollback_keeps_recent_rows_and_returns_to_live_output() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Session::spawn("/bin/sh".as_ref(), 8, 40, move |b| tx.send(b).is_ok()).unwrap();
        s.send(b"seq 10000; exit\r").unwrap();
        while let PtyEvent::Data(chunk) =
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap()
        {
            s.process(&chunk);
        }
        assert!(s.screen().contents().lines().any(|line| line == "10000"));
        s.scroll(10000);
        assert!(s.screen().scrollback() >= 9990);
        assert!(!s.screen().contents().lines().any(|l| l == "10000"));
        s.scroll(isize::MIN);
        assert!(s.screen().contents().contains("10000"));
    }

    #[test]
    fn reflow_restores_cjk_and_selection() {
        let mut p = vt100::Parser::new(6, 16, 100);
        p.process("abc界def界ghijk".as_bytes());
        let before = p.screen().contents();
        let pos = p.screen().cursor_position();
        let mut marks = [Some((0, 3)), Some((0, 8))];
        p.screen_mut().reflow(6, 4, &mut marks);
        assert_eq!(p.screen().contents(), before);
        assert_eq!(marks[0], Some((1, 0)));
        p.screen_mut().reflow(6, 16, &mut marks);
        assert_eq!(p.screen().contents(), before);
        assert_eq!(p.screen().cursor_position(), pos);
        assert_eq!(marks, [Some((0, 3)), Some((0, 8))]);
    }
    #[test]
    fn narrowing_a_full_screen_program_does_not_split_a_wide_character() {
        let mut p = vt100::Parser::new(2, 7, 5);
        p.process("\x1b[?1049h\x1b[1;1H~漢".as_bytes());
        p.screen_mut().reflow(6, 2, &mut []);
        assert!(!p.screen().cell(0, 1).unwrap().is_wide());
        p.process(b"\x1b[1;2HQ");
        assert_eq!(p.screen().contents(), "~Q");
    }

    #[test]
    fn history_survives_a_resize_inside_a_scroll_region() {
        let mut p = vt100::Parser::new(3, 5, 10);
        p.process(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\x1b[1;2r");
        p.screen_mut().reflow(3, 9, &mut []);
        p.process(b"\x1b[r");
        p.screen_mut().reflow(3, 7, &mut []);
        p.screen_mut().set_scrollback(usize::MAX);
        assert!(p.screen().contents().starts_with("one\ntwo\nthree"));
    }

    #[test]
    fn every_character_advances_by_its_width() {
        use unicode_width::UnicodeWidthChar;
        let mut p = vt100::Parser::new(1, 4, 0);
        for c in ('\u{a0}'..=char::MAX).filter(|&c| c != '\u{fffd}') {
            p.process(b"\rx");
            p.process(c.encode_utf8(&mut [0; 4]).as_bytes());
            let width = c.width().unwrap_or(1).min(2) as u16;
            assert_eq!(p.screen().cursor_position(), (0, 1 + width), "{c:?}");
            if width > 0 {
                let cell = p.screen().cell(0, 1).unwrap();
                assert_eq!(cell.contents(), c.encode_utf8(&mut [0; 4]));
                assert_eq!(cell.is_wide(), width == 2);
            }
        }
    }

    #[test]
    fn overwriting_half_of_a_wide_character_removes_the_other_half() {
        let mut p = vt100::Parser::new(1, 6, 0);
        for (input, expected) in [
            ("漢字\x1b[1;2Ha", " a字"),
            ("\x1b[2J\x1b[H漢字\x1b[1;1Ha", "a 字"),
            ("\x1b[2J\x1b[H漢字\x1b[1;2H界", " 界"),
            ("\x1b[2J\x1b[H漢字\x1b[1;1H界", "界字"),
            ("\x1b[2J\x1b[Hé\u{301}ab\x1b[1;1Hz", "zab"),
        ] {
            p.process(input.as_bytes());
            assert_eq!(p.screen().contents(), expected, "{input:?}");
        }
    }

    #[test]
    fn recycled_history_rows_start_blank() {
        let mut p = vt100::Parser::new(2, 8, 2);
        p.process(b"\x1b[41m\x1b]8;;http://a\x07link\x1b]8;;\x07\x1b[m");
        for _ in 0..8 {
            p.process(b"\r\n");
        }
        for offset in 0..=2 {
            p.screen_mut().set_scrollback(offset);
            for (row, col) in (0..2).flat_map(|r| (0..8).map(move |c| (r, c))) {
                let cell = p.screen().cell(row, col).unwrap();
                assert!(!cell.has_contents() && cell.bgcolor() == vt100::Color::Default);
                assert_eq!(p.screen().hyperlink(row, col), None);
            }
        }
    }

    #[test]
    fn a_single_row_pane_wraps_into_history() {
        for limit in [0, 10] {
            let mut p = vt100::Parser::new(3, 20, limit);
            p.screen_mut().reflow(1, 4, &mut []);
            p.process("abc界xyZ".as_bytes());
            assert_eq!(p.screen().contents(), "Z");
            if limit > 0 {
                p.screen_mut().reflow(3, 20, &mut []);
                assert_eq!(p.screen().contents(), "abc界xyZ");
            }
        }
    }

    #[test]
    fn resize_between_utf8_fragments_preserves_live_output_and_selection() {
        let mut p = vt100::Parser::new(8, 60, 10000);
        p.process(b"selected text\r\n");
        let mut marks = [Some((0, 0)), Some((0, 12))];
        let mut expected = String::from("selected text\n");
        for (i, cols) in (18..=64).chain((18..64).rev()).enumerate() {
            let line = format!("{i:03} abcdefghijklmnopqrstuvwxyz界0123456789");
            let split = line.find('界').unwrap() + 1;
            p.process(&line.as_bytes()[..split]);
            p.screen_mut().reflow(6 + cols % 5, cols, &mut marks);
            p.process(&line.as_bytes()[split..]);
            p.process(b"\r\n");
            expected.push_str(&line);
            expected.push('\n');
            let screen = p.screen();
            assert_eq!(screen.cursor_position().1, 0);
            let selected = screen.selection_text(marks[0].unwrap(), marks[1].unwrap());
            assert_eq!(selected.as_deref(), Some("selected text"));
        }
        p.process(b"done");
        expected.push_str("done");
        let screen = p.screen();
        let end = screen.content_end_row();
        let actual = screen.selection_text((0, 0), (end, 3)).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(screen.cursor_position().1, 4);
    }

    #[test]
    fn reflow_anchors_scrolled_view_and_limits() {
        let mut p = vt100::Parser::new(4, 12, 10000);
        for n in 0..10000 {
            p.process(format!("{n:04} ABCD\r\n").as_bytes());
        }
        p.screen_mut().set_scrollback(40);
        let head = p.screen().contents()[..4].to_owned();
        for cols in [5, 15, 6, 12] {
            p.screen_mut().reflow(4, cols, &mut []);
            assert!(p.screen().contents().starts_with(&head));
        }
        p.screen_mut().limit_history(0);
        p.screen_mut().set_scrollback(10000);
        assert_eq!(p.screen().scrollback(), 0);
        assert!(p.screen().contents().contains("9999"));
    }
    #[test]
    fn clear_keeps_prompt_and_leaves_alternate_screen_alone() {
        let mut p = vt100::Parser::new(3, 20, 10);
        p.process(b"old\r\n1\r\n$ echo x\r\noutput\x1b[2;5H");
        p.screen_mut().set_scrollback(1);
        p.screen_mut().clear_buffer();
        assert_eq!(p.screen().contents(), "$ echo x");
        assert_eq!(p.screen().cursor_position(), (0, 4));
        p.screen_mut().set_scrollback(10);
        assert_eq!(p.screen().scrollback(), 0);
        p.process(b"\x1b[?1049h\x1b[Heditor\r\nsecond");
        p.screen_mut().clear_buffer();
        assert_eq!(p.screen().contents(), "editor\nsecond");
    }

    #[test]
    fn reflow_tracks_both_ends_outside_viewport() {
        let mut p = vt100::Parser::new(2, 10, 30);
        p.process("start界abc\r\nsecond\r\nthird\r\nlast界".as_bytes());
        p.screen_mut().set_scrollback(1);
        let mut marks = [Some((0, 2)), Some((3, 4))];
        for cols in [4, 15, 3, 10] {
            p.screen_mut().reflow(2, cols, &mut marks);
            let text = p
                .screen()
                .selection_text(marks[0].unwrap(), marks[1].unwrap());
            assert_eq!(text.as_deref(), Some("art界abc\nsecond\nthird\nlast界"));
        }
        p.screen_mut().limit_history(0);
        assert!(p
            .screen()
            .selection_text(marks[0].unwrap(), marks[1].unwrap())
            .is_none());
    }

    #[test]
    fn continuation_is_one_command_across_reflow() {
        let mut p = vt100::Parser::new_with_callbacks(6, 30, 100, Hooks::default());
        p.process(b"\x1b]133;A\x07$ \x1b]133;B\x07one\r\nmore> \x1b]133;B;");
        p.process(b"k=s\x07  second\r\nmore> \x1b]133;B;k=s\x07last");
        assert!(p.callbacks().status.continuation);
        assert_eq!(p.callbacks().status.prompts, 1);
        assert!(!p.screen().is_prompt(1));
        assert!(p.screen().live_input().is_none());
        let mut marks = [Some((0, 2)), Some((2, 9))];
        for width in [30, 10, 30] {
            p.screen_mut().reflow(6, width, &mut marks);
            assert_eq!(
                p.screen()
                    .selection_text(marks[0].unwrap(), marks[1].unwrap())
                    .unwrap(),
                "one\n  second\nlast"
            );
        }
        p.process(b"\r\n\x1b]133;C\x07more> output");
        assert!(!p.callbacks().status.continuation);
        p.process(b"\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(p.callbacks().status.prompts, 2);
        assert!(p.screen().live_input().is_some());
        assert!(p
            .screen()
            .selection_text(
                marks[0].unwrap(),
                (
                    p.screen().viewport_index() + usize::from(p.screen().cursor_position().0),
                    1
                )
            )
            .unwrap()
            .contains("more> output"));
    }

    #[test]
    fn readline_search_uncovers_the_prompt_row() {
        // Bytes sent by Bash 5.3 for Ctrl+R, "al", and each way of leaving the search.
        const PROMPT: &str = "\x1b[1;32m[\x1b]0;t\x07nawe@nixos:~/prj]$\x1b[0m \x1b]133;B\x07";
        const SEARCH: &str = "\r(reverse-i-search)`': \x1b[K\x08\x08\x08a': ls -l\x1b[7ma\x1b[27m /tmp\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08l': echo \x1b[7mal\x1b[27mpha one\x08\x08\x08\x08\x08\x08\x08\x08\x08";
        let start = "[nawe@nixos:~/prj]$ ".len() as u16;
        let begin = || {
            let mut p = vt100::Parser::new_with_callbacks(6, 80, 100, Hooks::default());
            p.process(format!("\x1b]133;A\x07\r\n{PROMPT}").as_bytes());
            assert_eq!(p.screen().input_start(1), Some(start));
            p
        };
        let line = |p: &vt100::Parser<Hooks>| p.screen().rows(0, 80).nth(1).unwrap();

        for leave in [
            format!("\r\x1b[4P{PROMPT}echo al"),
            format!("\r\x1b[16P{PROMPT}xy"),
        ] {
            let mut p = begin();
            p.process(SEARCH.as_bytes());
            assert_eq!(line(&p), "(reverse-i-search)`al': echo alpha one");
            assert_eq!(p.screen().input_start(1), None);
            assert!(p.screen().is_prompt(1), "the input row stays docked");
            p.screen_mut().reflow(6, 60, &mut []);
            assert_eq!(p.screen().input_start(1), None);
            p.process(leave.as_bytes());
            assert_eq!(p.screen().input_start(1), Some(start));
        }

        // Alt+3 shows a repeat count in place of the prompt.
        let mut p = begin();
        p.process(b"xy\r\x1b[11P(arg: 3) ");
        assert_eq!(p.screen().input_start(1), None);

        // Moving over the prompt or repainting the same text keeps the boundary.
        let mut p = begin();
        p.process(b"xy\r\x1b[31m[nawe@nixos:~/prj]$ ");
        assert_eq!(p.screen().input_start(1), Some(start));
        p.screen_mut().reflow(6, 40, &mut []);
        assert_eq!(p.screen().input_start(1), Some(start));
    }

    #[test]
    fn prompt_marks_survive_reflow() {
        let mut p = vt100::Parser::new_with_callbacks(3, 20, 100, Hooks::default());
        p.process(b"\x1b]133;A\x07one\r\n1234567890\r\n\x1b]133;A\x07two\r\n3\r\n4\r\n5");
        p.screen_mut().reflow(3, 5, &mut []);
        for (older, expected) in [(true, "two"), (true, "one"), (false, "two")] {
            p.screen_mut().jump_prompt(older);
            assert!(
                p.screen().contents().starts_with(expected),
                "{expected} {:?} offset {}",
                p.screen().contents(),
                p.screen().scrollback()
            );
            assert!(p.screen().is_prompt(0));
        }
    }
    #[test]
    fn progress_is_not_a_notification() {
        let mut p = vt100::Parser::new_with_callbacks(5, 20, 0, Hooks::default());
        p.process(b"\x1b]7;file:///tmp\x07\x1b]133;C\x07\x1b]9;hello\x07\x1b]9;4;1;42\x07\x1b]133;D;1\x07");
        let st = &p.callbacks().status;
        assert_eq!(st.notice, "hello");
        assert_eq!(st.progress, Some(42));
        assert_eq!(st.directory, "/tmp");
        assert!(st.command.starts_with("Exit 1 "));
        let queue = std::mem::take(&mut p.callbacks_mut().notifications.queue);
        assert!(matches!(&queue[..], [notify::Request::Show(n)] if n.title == "hello"));

        p.process(b"\x1b]777;notify;Build;done; 2 warnings\x1b\\\x1b]9;a;b\x07\x1b]777;precmd\x07");
        let shown: Vec<_> = p
            .callbacks()
            .notifications
            .queue
            .iter()
            .map(|r| match r {
                notify::Request::Show(n) => (n.title.as_str(), n.body.as_str()),
                r => panic!("{r:?}"),
            })
            .collect();
        assert_eq!(shown, [("Build", "done; 2 warnings"), ("a;b", "")]);
    }
    #[test]
    fn programs_copy_text_but_never_read_it() {
        let mut p = vt100::Parser::new_with_callbacks(5, 20, 0, Hooks::default());
        let mut copy = |target: &str, data: &str| {
            p.process(format!("\x1b]52;{target};{data}\x1b\\").as_bytes());
            assert!(p.callbacks().replies.is_empty());
            let copies = std::mem::take(&mut p.callbacks_mut().copies);
            (copies.clipboard, copies.primary)
        };
        let text = || Some("cópia".to_owned());
        for target in ["", "c", "s0"] {
            assert_eq!(copy(target, "Y8OzcGlh"), (text(), None));
        }
        assert_eq!(copy("p", "Y8OzcGlh"), (None, text()));
        assert_eq!(copy("pc", "Y8OzcGlh"), (text(), text()));
        // Queries, empty text, invalid UTF-8 and text over the limit.
        let long = "AAAA".repeat(COPY_LIMIT.div_ceil(3) + 1);
        for data in ["?", "", "/w==", &long] {
            assert_eq!(copy("c", data), (None, None));
        }
    }
    #[test]
    fn alternate_scroll_can_be_queried_disabled_and_reset() {
        for reset in [b"\x1b[!p".as_slice(), b"\x1bc"] {
            let mut p = vt100::Parser::new_with_callbacks(5, 20, 0, Hooks::default());
            for b in b"\x1b[?1007$p\x1b[?1007l\x1b[?1007$p" {
                p.process(&[*b]);
            }
            assert_eq!(p.callbacks().replies, b"\x1b[?1007;1$y\x1b[?1007;2$y");
            assert!(!p.screen().alternate_scroll());
            p.process(reset);
            assert!(p.screen().alternate_scroll());
        }
    }

    #[test]
    fn cursor_reports_follow_the_active_origin_without_moving_the_cursor() {
        let mut p = vt100::Parser::new_with_callbacks(24, 80, 0, Hooks::default());
        for byte in b"\x1b[4;18r\x1b[6n\x1b[?6h\x1b[5;1f\x1b[6n" {
            p.process(&[*byte]);
        }
        assert_eq!(p.screen().cursor_position(), (7, 0));
        assert_eq!(p.callbacks().replies, b"\x1b[1;1R\x1b[5;1R");
        p.process(b"\x1b[99;99H!\x1b[6n\x1b[?6l\x1b[6n");
        assert_eq!(
            p.callbacks().replies,
            b"\x1b[1;1R\x1b[5;1R\x1b[15;80R\x1b[1;1R"
        );
    }

    #[test]
    fn backspace_and_cursor_left_cancel_pending_wrap() {
        for left in [b"\x08".as_slice(), b"\x1b[D"] {
            let mut p = vt100::Parser::new(2, 4, 0);
            p.process(b"abcd");
            p.process(left);
            p.process(b"XY");
            assert_eq!(p.screen().contents(), "abXY");
        }
    }

    #[test]
    fn alignment_and_index_controls_respect_the_screen_edges() {
        let mut p = vt100::Parser::new(3, 4, 10);
        p.process(b"old\r\nabc\r\ndef\r\nghi\x1b[2;3r\x1b[?6h\x1b#8");
        assert_eq!(p.screen().cursor_position(), (0, 0));
        assert_eq!(p.screen().contents(), "EEEE\nEEEE\nEEEE");
        p.process(b"A\x1bDB\x1bEC");
        assert_eq!(p.screen().contents(), "AEEE\nEBEE\nCEEE");
        p.process(b"\x1b[H1234\x1bDX");
        assert_eq!(p.screen().contents(), "1234\nEBEX\nCEEE");
        p.screen_mut().set_scrollback(1);
        assert_eq!(p.screen().rows(0, 4).next().unwrap(), "old");
    }

    #[test]
    fn sync_keeps_live_queries_and_freezes_only_presentation() {
        let mut p = vt100::Parser::new_with_callbacks(3, 24, 100, Hooks::default());
        for byte in b"old\x1b[?2026$p\x1b[?25;2026h\rnew\x1b[6n\x1b[?2026$p" {
            p.process(&[*byte]);
        }
        let held = p.callbacks().held.as_ref().unwrap();
        assert_eq!(held.screen.contents(), "old");
        assert_eq!(p.screen().contents(), "new");
        assert_eq!(
            p.callbacks().replies,
            b"\x1b[?2026;2$y\x1b[1;4R\x1b[?2026;1$y"
        );
        let until = held.until;
        p.process(b"\x1b[?2026h!\x1b]11;#ff0000\x07");
        let held = p.callbacks().held.as_ref().unwrap();
        assert_eq!(held.until, until);
        assert_eq!(held.colors.background, None);
        p.process(b"\x1b[?2026l");
        assert!(p.callbacks().held.is_none());
        assert_eq!(p.screen().contents(), "new!");
        assert_eq!(p.callbacks().colors.background, Some([255, 0, 0]));
    }

    #[test]
    fn sync_resets_and_preserves_scrolled_view_and_alternate_screen() {
        let mut p = vt100::Parser::new_with_callbacks(3, 12, 100, Hooks::default());
        for n in 0..80 {
            p.process(format!("{n}\r\n").as_bytes());
        }
        p.screen_mut().set_scrollback(49);
        let before = p.screen().contents();
        let first = p.screen().viewport_index();
        p.process(b"\x1b[?2026h\x1b[?1049halternate");
        let held = &p.callbacks().held.as_ref().unwrap().screen;
        assert_eq!(held.contents(), before);
        assert_eq!(held.viewport_index(), first);
        assert!(!held.alternate_screen());
        p.process(b"\x1b[!p");
        assert!(p.callbacks().held.is_none());
        p.process(b"\x1b[?2026h\x1b[?1049l");
        let held = &p.callbacks().held.as_ref().unwrap().screen;
        assert!(held.alternate_screen());
        assert_eq!(held.contents(), "alternate");
        p.process(b"\x1bc");
        assert!(p.callbacks().held.is_none());
    }

    #[test]
    fn callbacks_handle_fragmented_queries() {
        let mut p = vt100::Parser::new_with_callbacks(5, 20, 0, Hooks::default());
        for b in b"abc\x1b[6n\x1b]2;hello\x07\x1b[5n" {
            p.process(&[*b]);
        }
        assert_eq!(p.callbacks().title.as_deref(), Some("hello"));
        p.process(b"\x1b[0c\x1b[c\x1b[?1;2c");
        assert_eq!(
            p.callbacks().replies,
            b"\x1b[1;4R\x1b[0n\x1b[?1;2c\x1b[?1;2c"
        );
    }
    #[test]
    fn interactive_shell_resizes_and_reports_output() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s =
            Session::spawn("/bin/sh".as_ref(), 24, 80, move |b| tx.send(b).is_ok()).unwrap();
        s.resize(15, 60).unwrap();
        s.send(b"printf '\\033[2J\\033[H\\033[31m%s\\033[0m ' test; stty size; exit\r")
            .unwrap();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(PtyEvent::Data(chunk)) => s.process(&chunk),
                Ok(PtyEvent::Eof) => break,
                Err(e) => panic!("{e}"),
            }
        }
        assert_eq!(s.screen().size(), (15, 60));
        assert!(
            s.screen().contents().contains("test 15 60"),
            "{:?}",
            s.screen().contents()
        );
        assert_eq!(s.screen().cell(0, 0).unwrap().fgcolor(), Color::Idx(1));
    }
}
