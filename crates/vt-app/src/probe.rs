//! Only built for the opt-in headless test. Never schedule work after the burst.
use std::time::Instant;

pub struct Probe {
    pub pending: Option<String>,
    shown: Option<String>,
    saved_frame: Option<crate::chrome::Frame>,
    pub check_caret: bool,
    pub ready: bool,
    pub enter_serial: Option<u32>,
    remaining: usize,
    start: Instant,
    scroll_pending: bool,
    vttest: Option<Vec<u8>>,
    vttest_page: usize,
    page_ready: bool,
}

impl Probe {
    pub fn from_env() -> Option<Self> {
        Some(Self {
            pending: None,
            shown: None,
            saved_frame: None,
            check_caret: false,
            ready: false,
            enter_serial: None,
            remaining: std::env::var("VT_E2E_REDRAWS").ok()?.parse().ok()?,
            start: Instant::now(),
            scroll_pending: false,
            vttest: None,
            vttest_page: 0,
            page_ready: false,
        })
    }

    // vttest repeats identical pages. Synchronize on each new PTY prompt,
    // including prompts split across reads, independently of frame callbacks.
    pub fn vttest_output(&mut self, bytes: &[u8]) {
        let Some(tail) = &mut self.vttest else {
            return;
        };
        tail.extend_from_slice(bytes);
        if [
            b"Push <RETURN>".as_slice(),
            b"Enter choice number (0 - 12): ",
            b"Enter choice number (0 - 7): ",
        ]
        .iter()
        .any(|p| tail.windows(p.len()).any(|w| w == *p))
        {
            self.page_ready = true;
            self.ready = true;
            tail.clear();
        } else {
            tail.drain(..tail.len().saturating_sub(32));
        }
    }

    pub fn submitted(
        &mut self,
        session: &vt_shell::Session,
        maximized: bool,
        suggestion: Option<&str>,
    ) {
        if let Some(suffix) = suggestion {
            match suffix {
                "ash list" => eprintln!("history before catalog"),
                "ild" => eprintln!("catalog preview"),
                "FIRST" => eprintln!("shared first"),
                "SECOND" => eprintln!("shared second"),
                "ção > accepted" => eprintln!("history seed"),
                " > rejected" => eprintln!("history reject"),
                " > recent" => eprintln!("history recent"),
                " recent" => eprintln!("word accepted"),
                _ => {}
            }
        }
        let screen = session.display_screen();
        if session.sync_deadline().is_some() {
            let live = session.screen().contents();
            if live == "SYNC_PARTIAL" || live == "SYNC_TIMEOUT" {
                assert_eq!(screen.contents(), "SYNC_BASE");
                assert_eq!(session.colors().background, Some([18, 52, 86]));
                eprintln!("held {live}");
            }
        }
        if self.page_ready {
            let (rows, cols) = screen.size();
            let lines = screen.rows(0, cols).collect::<Vec<_>>().join("|");
            eprintln!("vttest {} {rows}x{cols} {lines}", self.vttest_page);
            self.vttest_page += 1;
            self.page_ready = false;
        }
        let title = &session.status().title;
        if title.starts_with("resize-") || title == "ssh-ready" {
            let (rows, cols) = screen.size();
            let state = if maximized { "max" } else { "normal" };
            eprintln!("{title} {state} {rows} {cols}");
        }
        self.shown = self.pending.take();
        eprintln!("submitted");
        if self.remaining == 0 {
            let contents = screen.contents();
            let status = session.display_status();
            if contents.contains("i-search)`antigo'") || contents.contains("bck-i-search: antigo") {
                eprintln!("search drawn");
            }
            if status.editing && status.continuation {
                let (row, _) = screen.cursor_position();
                if let Some(start) = screen.input_start(row) {
                    let line = screen
                        .rows(start, screen.size().1 - start)
                        .nth(row as usize)
                        .unwrap();
                    if matches!(line.as_str(), "" | "  beta") {
                        eprintln!("secondary {} [{line}]", status.prompts);
                    }
                }
            } else if status.editing && screen.input_start(screen.cursor_position().0).is_some() {
                eprintln!("primary ready {}", status.prompts);
                let (r, c) = screen.cursor_position();
                let start = screen.input_start(r).unwrap();
                let typed = screen.contents_between(r, start, r, c);
                if typed == "printf a"
                    && screen
                        .cell(r, start)
                        .is_some_and(|v| v.fgcolor() == vt_shell::Color::Idx(2))
                {
                    eprintln!("highlighted {}", status.prompts);
                }
                if !contents.contains("i-search")
                    && contents.trim_end().ends_with("test> printf antigo > older")
                {
                    eprintln!("search accepted");
                }
                if typed == "a_single_long_word_to_delete" {
                    eprintln!("word typed");
                }
                if typed == "docker compose build" {
                    eprintln!("catalog accepted");
                }
                if typed == "printf a" {
                    eprintln!("history prefix");
                    if screen
                        .contents_between(r, start, r, screen.size().1)
                        .trim_end()
                        == "printf ação > accepted"
                    {
                        eprintln!("plugin preview");
                    }
                }
                if typed == "printf alt > custom" {
                    eprintln!("custom right");
                }
                if typed == "printf live > recent" {
                    eprintln!("end accepted");
                }
                if typed == "printf ação > accepted" {
                    eprintln!("history accepted");
                }
            }
            if screen.alternate_screen() {
                if let Some(first @ ("LESS_001" | "LESS_004" | "VIM_START" | "TMUX_READY")) =
                    contents.lines().next()
                {
                    eprintln!("alternate {first}");
                }
            } else if contents.lines().any(|line| line == "PRIMARY_BUFFER") {
                for marker in ["LESS_OK", "VIM_OK", "TMUX_OK"] {
                    if contents.lines().any(|line| line == marker) {
                        eprintln!("restored {marker}");
                    }
                }
            }
            if screen.hyperlink(0, 0) == Some("https://example.org") {
                eprintln!("explicit link");
            }
            for line in contents.lines() {
                if matches!(
                    line,
                    "TAB_OK"
                        | "Ready."
                        | "10 42"
                        | "22 42"
                        | "FULL:22 85"
                        | "END_ZERO"
                        | "END_FULL"
                        | "END_MOTION"
                        | "SSH_MISSING"
                        | "SSH_FALLBACK"
                        | "SSH_DONE"
                        | "VTTEST_DONE"
                        | "OSC_READY"
                        | "OSC_RESET"
                        | "SYNC_PARTIAL"
                        | "SYNC_TIMEOUT"
                        | "SYNC_FINAL"
                        | "SYNC_EXIT"
                        | "LAYOUT_READY"
                        | "LAYOUT_DONE"
                        | "SELECT_READY"
                        | "SELECT_DONE"
                ) {
                    eprintln!("pty {line}");
                }
            }
            self.scroll_pending = contents.lines().any(|line| line == "10000");
            if contents.lines().any(|line| line == "vulkanterm") {
                eprintln!("paste echoed");
            }
        }
    }

    pub fn callback(&mut self) -> bool {
        eprintln!("callback {}", self.start.elapsed().as_micros());
        if let Some(name) = self.shown.take() {
            eprintln!("shown {name}");
        }
        if self.scroll_pending {
            eprintln!("scroll complete");
            self.scroll_pending = false;
        }
        if self.remaining == 0 {
            return false;
        }
        self.remaining -= 1;
        true
    }
}

impl crate::AppState {
    fn probe_context(&mut self) {
        use smithay_client_toolkit::seat::pointer::PointerEventKind as Event;
        let serial = self.probe.as_ref().unwrap().enter_serial.unwrap();
        self.pointer_event(
            (470., 132.),
            &Event::Press {
                button: 0x111,
                time: 1200,
                serial,
            },
        );
        self.pointer_event(
            (470., 132.),
            &Event::Release {
                button: 0x111,
                time: 1201,
                serial,
            },
        );
        assert!(self.context.is_some());
    }
    fn probe_click(&mut self, pos: (f64, f64)) {
        use smithay_client_toolkit::seat::pointer::{PointerEventKind as E, BTN_LEFT};
        let serial = self.probe.as_ref().unwrap().enter_serial.unwrap();
        self.pointer_event(
            pos,
            &E::Press {
                time: 0,
                button: BTN_LEFT,
                serial,
            },
        );
        self.pointer_event(
            pos,
            &E::Release {
                time: 1,
                button: BTN_LEFT,
                serial,
            },
        );
    }
    fn test_pointer_command(&mut self, command: &str) {
        use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
        use smithay_client_toolkit::seat::pointer::{
            AxisScroll, PointerEventKind as Event, BTN_LEFT,
        };
        let key = |keysym| KeyEvent {
            time: 0,
            raw_code: 0,
            keysym,
            utf8: None,
        };
        match command {
            "catalog-history" => self.send_input(b"git st"),
            "catalog-nested" => self.send_input(b"docker compose bu"),
            "shared-first" => self.send_input(b"echo VT_A_"),
            "shared-second" => self.send_input(b"echo VT_B_"),
            "reload-check" => {
                let grid = self.grid();
                let session = self.active.session.as_ref().unwrap();
                let screen = session.screen();
                let view = grid.view(
                    self.ws.layout(grid.area())[0].1,
                    session,
                    self.window_pixels(),
                );
                let (r, c) = screen.cursor_position();
                assert_eq!(view.dock, Some(r));
                assert_eq!(screen.contents_between(r, 0, r, c), "reload> printf a");
                assert_eq!(session.status().completed, 3);
                eprintln!("reload dock verified");
            }
            "history-start" => self.send_input(b"printf a"),
            "history-reject" => self.send_input(b"echo SKIP"),
            "history-recent" => self.send_input(b"printf live"),
            "history-right" => self.key(key(Keysym::Right)),
            "history-end" => self.key(key(Keysym::End)),
            "history-ctrl-e" => {
                self.mods.ctrl = true;
                self.key(key(Keysym::e));
                self.mods = Default::default();
            }
            "history-word" => {
                self.mods.alt = true;
                self.key(key(Keysym::Right));
                self.mods = Default::default();
            }
            "history-external" => {
                assert!(self.suggestion.is_none());
                self.key(key(Keysym::Right));
            }
            "history-enter" => self.key(key(Keysym::Return)),
            "history-clear" => self.send_input(&[3]),
            "word-type" => self.send_input(b"a_single_long_word_to_delete"),
            "word-delete" => self.send_input(&[23]),
            "word-settled" => {
                let grid = self.grid();
                let screen = self.active.session.as_ref().unwrap().screen();
                let area = self.ws.layout(grid.area())[0].1;
                let session = self.active.session.as_ref().unwrap();
                let view = grid.view(area, session, self.window_pixels());
                let (r, c) = screen.cursor_position();
                assert_eq!(self.cursor.drawn(), Some(view.display(screen, r, c)));
                eprintln!("word settled");
            }
            "search-start" => self.send_input(b"\x12antigo"),
            "search-check" | "search-accepted" => {
                let grid = self.grid();
                let session = self.active.session.as_ref().unwrap();
                let screen = session.screen();
                let area = self.ws.layout(grid.area())[0].1;
                let view = grid.view(area, session, self.window_pixels());
                let (r, c) = screen.cursor_position();
                if command == "search-check" {
                    // Bash replaces the prompt, so nothing on the row may stay hidden.
                    // Zsh keeps it and shows the search on the line below.
                    let line = screen.rows(0, screen.size().1).nth(r.into()).unwrap();
                    if line.starts_with("(reverse-i-search)") {
                        assert_eq!(view.input(screen, r), None);
                        assert_eq!(view.display(screen, r, c), view.origin(r, c));
                    } else {
                        assert_eq!(view.input(screen, r), Some("test> ".len() as u16));
                    }
                } else {
                    assert_eq!(view.input(screen, r), Some("test> ".len() as u16));
                }
                eprintln!("{command} verified");
            }
            "multi-cancel" => self.send_input(&[3]),
            "multi-edit" => {
                self.send_input(b"  betX");
                self.key(key(Keysym::BackSpace));
                self.key(KeyEvent {
                    utf8: Some("a".into()),
                    ..key(Keysym::a)
                });
            }
            "multi-check" | "multi-restored" => {
                let grid = self.grid();
                let session = self.active.session.as_ref().unwrap();
                let screen = session.screen();
                let view = grid.view(
                    self.ws.layout(grid.area())[0].1,
                    session,
                    self.window_pixels(),
                );
                let (r, c) = screen.cursor_position();
                if command == "multi-restored" {
                    assert_eq!(view.dock, Some(r));
                    eprintln!("dock restored {}", session.status().prompts);
                    return;
                }
                assert!(view.dock.is_none());
                assert!(!screen.is_prompt(r));
                let point = |row, col| {
                    let (x, y) = view.display(screen, row, col);
                    (
                        (x + view.cell / 2) as f64 / grid.scale as f64,
                        (y + view.pitch / 2) as f64 / grid.scale as f64,
                    )
                };
                let start = point(r - 1, screen.input_start(r - 1).unwrap());
                let end = point(r, c - 1);
                self.pointer_event(
                    start,
                    &Event::Press {
                        time: 1,
                        button: BTN_LEFT,
                        serial: 0,
                    },
                );
                self.pointer_event(
                    end,
                    &Event::Release {
                        time: 2,
                        button: BTN_LEFT,
                        serial: 0,
                    },
                );
                let screen = self.active.session.as_ref().unwrap().screen();
                assert_eq!(
                    self.active.selection.text(screen).as_deref(),
                    Some("printf '%s' 'alpha\n  beta")
                );
                self.copy_selection(self.probe.as_ref().unwrap().enter_serial.unwrap());
                eprintln!("multi selection verified");
            }
            "select-grains" => {
                let grid = self.grid();
                let session = self.active.session.as_ref().unwrap();
                let view = grid.view(
                    self.ws.layout(grid.area())[0].1,
                    session,
                    self.window_pixels(),
                );
                let dock = view.dock.unwrap();
                let point = |row, col| {
                    let (x, y) = view.origin(row, col);
                    (
                        (x + view.cell / 2) as f64 / grid.scale as f64,
                        (y + view.pitch / 2) as f64 / grid.scale as f64,
                    )
                };
                let mut time = 0;
                let mut gesture = |state: &mut Self, clicks: u32, from, to| {
                    time += 500;
                    for i in 1..=clicks {
                        state.pointer_event(
                            from,
                            &Event::Press {
                                time,
                                button: BTN_LEFT,
                                serial: 0,
                            },
                        );
                        let end = if i == clicks { to } else { from };
                        state.pointer_event(end, &Event::Motion { time: time + 1 });
                        state.pointer_event(
                            end,
                            &Event::Release {
                                time: time + 2,
                                button: BTN_LEFT,
                                serial: 0,
                            },
                        );
                        time += 30;
                    }
                };
                let check = |state: &Self, expected: &str| {
                    assert_eq!(
                        state
                            .active
                            .selection
                            .text(state.active.session.as_ref().unwrap().screen())
                            .as_deref(),
                        Some(expected)
                    );
                };
                gesture(self, 2, point(0, 3), point(0, 3));
                check(self, "/tmp/a-b");
                gesture(self, 2, point(0, 3), point(0, 13));
                check(self, "/tmp/a-b, beta");
                gesture(self, 2, point(0, 13), point(0, 3));
                check(self, "/tmp/a-b, beta");
                self.mods.shift = true;
                self.key(key(Keysym::Right));
                check(self, "tmp/a-b, beta");
                gesture(self, 1, point(0, 5), point(0, 5));
                check(self, "a-b, beta");
                self.mods.shift = false;
                gesture(self, 3, point(1, 4), point(0, 6));
                check(self, "/tmp/a-b, beta\n  second");
                gesture(self, 3, point(dock, 3), point(dock, 3));
                check(self, "echo hello");
                self.clear_selection();
                self.mods.shift = true;
                self.key(key(Keysym::Left));
                self.mods.shift = false;
                eprintln!("selection gestures verified");
            }
            "select-caret" => {
                let screen = self.active.session.as_ref().unwrap().screen();
                assert_eq!(self.active.selection.text(screen).as_deref(), Some("lo"));
                eprintln!("dock caret verified");
                self.send_input(b"\r");
            }
            "layouts" => {
                let old = std::mem::replace(
                    &mut self.key_layout,
                    crate::keyboard::KeyLayout::test_group(1),
                );
                for (raw_code, expected, ctrl) in [
                    (46, 'с', true),
                    (32, 'в', true),
                    (26, 'х', true),
                    (46, 'с', false),
                    (39, 'ç', false),
                ] {
                    if expected == 'ç' {
                        self.key_layout = crate::keyboard::KeyLayout::test_group(2);
                    }
                    let ch = self.key_layout.test_char(raw_code);
                    assert_eq!(ch, expected);
                    self.mods.ctrl = ctrl;
                    self.key(KeyEvent {
                        raw_code,
                        keysym: Keysym::from_char(ch),
                        utf8: Some(ch.to_string()),
                        time: 0,
                    });
                }
                self.key_layout = old;
            }
            "hover" => {
                self.mods.ctrl = true;
                self.pointer_event((20., 54.), &Event::Motion { time: 1 });
                let link = self.hover.as_ref().unwrap();
                assert_eq!(link.url, "https://example.org");
                assert_eq!((link.first, link.last), (0, 3));
                self.mods = Default::default();
                self.pointer_event((20., 54.), &Event::Motion { time: 2 });
                assert!(self.hover.is_none());
                eprintln!("link checked");
            }
            "right" => self.open_pane(Some(true)),
            "below" => self.open_pane(Some(false)),
            "settings" => {
                self.probe_click((self.button_center(crate::chrome::Button::Settings), 17.));
                self.key(key(Keysym::Tab));
                self.key(key(Keysym::Down));
                self.key(key(Keysym::Down));
                self.key(key(Keysym::Down));
                assert_eq!(self.settings.as_ref().unwrap().group, 1);
                eprintln!("settings open");
            }
            "choose-keypress" | "choose-speed" => {
                let layout = self.settings.as_ref().unwrap().layout(self);
                let (x, y) = if command == "choose-keypress" {
                    let chip = layout
                        .chips(1, "keypress")
                        .into_iter()
                        .find(|chip| chip.value == "squeeze")
                        .unwrap();
                    (chip.x + 5, chip.y + 10)
                } else {
                    (
                        (layout.side + 155 + layout.w - 90) / 2,
                        layout.row_top(6) + 20,
                    )
                };
                self.probe_click(((layout.x + x) as f64, (layout.y + y) as f64));
            }
            "toggle-erase" => {
                self.key(key(Keysym::Up));
                self.key(key(Keysym::Up));
                self.key(key(Keysym::Up));
                self.key(key(Keysym::Right));
                self.key(key(Keysym::Escape));
            }
            "context" => {
                self.probe_context();
                self.pointer_event((490., 220.), &Event::Motion { time: 1202 });
                assert_eq!(
                    self.context.as_ref().unwrap().hover,
                    Some(crate::context::Action::Right)
                );
                eprintln!("context open");
            }
            "clear-buffer" => {
                self.probe_context();
                self.key(key(Keysym::Up));
                assert_eq!(
                    self.context.as_ref().unwrap().hover,
                    Some(crate::context::Action::Clear)
                );
                self.key(key(Keysym::Return));
                assert!(self.context.is_none());
                let screen = self.active.session.as_ref().unwrap().screen();
                assert_eq!(screen.cursor_position().0, 0);
                assert_eq!(screen.retained_rows().count(), usize::from(screen.size().0));
                eprintln!("buffer cleared");
            }
            "server-frame" => {
                self.key(key(Keysym::Escape));
                assert!(self.context.is_none());
                self.probe.as_mut().unwrap().saved_frame = Some(self.frame);
                self.frame = Default::default();
                self.invalidate_grid();
                eprintln!("server layout");
            }
            "client-frame" => {
                self.frame = crate::chrome::Frame::client_preview();
                self.invalidate_grid();
                eprintln!("client layout");
            }
            "actions" => {
                self.frame = self.probe.as_mut().unwrap().saved_frame.take().unwrap();
                self.invalidate_grid();
                self.probe_click((self.button_center(crate::chrome::Button::Commands), 17.));
                eprintln!("actions open");
            }
            "theme" => {
                self.key(key(Keysym::Escape));
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::P));
                self.mods = Default::default();
                self.paste_text("Themes");
                self.key(key(Keysym::Return));
                assert_eq!(self.theme(), Some(21));
                self.key(key(Keysym::Left));
                assert_eq!(self.theme(), Some(20));
                eprintln!("preview material");
            }
            "save" => {
                self.key(key(Keysym::Return));
                assert_eq!(self.saved_theme, Some(20));
                eprintln!("theme saved");
            }
            name if name.starts_with("capture ") => {
                self.probe.as_mut().unwrap().pending = Some(name[8..].to_string());
                self.dirty = true;
            }
            "close" => {
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::W));
                self.mods = Default::default();
                assert!(self.ws.confirm);
                self.key(key(Keysym::Return));
            }
            "type" => {
                self.probe.as_mut().unwrap().check_caret = true;
                self.send_input(b"echo Hello testing sample");
            }
            "letter" => self.send_input(b"w"),
            "backspace" => self.key(key(Keysym::BackSpace)),
            "word" => {
                self.mods.ctrl = true;
                self.key(key(Keysym::w));
                self.mods = Default::default();
            }
            "clear-line" => {
                self.probe.as_mut().unwrap().check_caret = false;
                self.send_input(&[21]);
            }
            "shell" => self.open_pane(None),
            "zero" => {
                self.scroll_history(isize::MAX);
                assert_eq!(
                    self.active.session.as_ref().unwrap().screen().scrollback(),
                    0
                );
                eprintln!("no history");
            }
            "full" => {
                self.scroll_history(isize::MAX);
                assert_eq!(
                    self.active.session.as_ref().unwrap().screen().scrollback(),
                    50000
                );
                eprintln!("full history");
            }
            "tabs" => {
                assert!(!self.ws.bar());
                let first = self.active.session.as_ref().unwrap().pid();
                self.probe_click((self.button_center(crate::chrome::Button::New), 17.));
                assert!(self.ws.bar());
                assert_ne!(first, self.active.session.as_ref().unwrap().pid());
                self.send_input(b"echo TAB_OK\r");
            }
            "split" => {
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::D));
                self.key(key(Keysym::E));
                self.mods = Default::default();
                assert_eq!(self.ws.layout(self.grid().area()).len(), 3);
                self.send_input(b"stty size\r");
            }
            "drag" => {
                let serial = self.probe.as_ref().unwrap().enter_serial.unwrap();
                self.pointer_event(
                    (608., 250.),
                    &Event::Press {
                        time: 0,
                        button: BTN_LEFT,
                        serial,
                    },
                );
                assert!(self.ws.dragging());
                self.pointer_event((608., 175.), &Event::Motion { time: 1 });
                self.pointer_event(
                    (608., 175.),
                    &Event::Release {
                        time: 2,
                        button: BTN_LEFT,
                        serial,
                    },
                );
                let layout = self.ws.layout(self.grid().area());
                assert_eq!(layout.last().unwrap().1.h, 14);
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::G));
                self.mods = Default::default();
                assert_eq!(self.ws.layout(self.grid().area()).last().unwrap().1.h, 10);
                eprintln!("drag restored");
            }
            "cancel" => {
                self.request_exit();
                assert!(self.ws.confirm);
                self.key(key(Keysym::Escape));
                assert!(!self.exit && !self.ws.confirm);
                eprintln!("cancelled");
            }
            "original" => {
                assert!(!self.ws.bar());
                assert_eq!(self.ws.id(), 0);
                assert!(self
                    .active
                    .session
                    .as_ref()
                    .unwrap()
                    .screen()
                    .contents()
                    .contains("10000"));
                eprintln!("original restored");
            }
            "search" => {
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::F));
                self.mods = Default::default();
                self.paste_text("5432");
                assert!(self.active.overlay.counter() == "1/1");
                assert!(self.active.session.as_ref().unwrap().screen().scrollback() > 4000);
                eprintln!("search hit");
            }
            "palette" => {
                self.probe_click((500., 106.));
                assert!(self.active.overlay.flags()[0]);
                self.probe_click((738., 106.));
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::P));
                self.mods = Default::default();
                self.paste_text("btm");
                self.probe_click((120., 145.));
                assert_eq!(
                    self.active.session.as_ref().unwrap().screen().scrollback(),
                    0
                );
                eprintln!("palette live");
            }

            "select-history" => {
                // A config reload can change the font before the next frame.
                self.prepare_grid().unwrap();
                let serial = self.probe.as_ref().unwrap().enter_serial.unwrap();
                let last: usize = self
                    .active
                    .session
                    .as_ref()
                    .unwrap()
                    .screen()
                    .contents()
                    .lines()
                    .next()
                    .unwrap()
                    .trim()
                    .parse()
                    .unwrap();
                self.pointer_event(
                    (65., 54.),
                    &Event::Press {
                        time: 500,
                        button: BTN_LEFT,
                        serial,
                    },
                );
                self.scroll_history(45);
                self.pointer_event((18., 54.), &Event::Motion { time: 501 });
                self.pointer_event(
                    (18., 54.),
                    &Event::Release {
                        time: 502,
                        button: BTN_LEFT,
                        serial,
                    },
                );
                let expected = (last - 45..=last)
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                for delta in [-22, isize::MIN] {
                    self.scroll_history(delta);
                    let screen = self.active.session.as_ref().unwrap().screen();
                    assert_eq!(self.active.selection.text(screen).unwrap(), expected);
                }
                let session = self.active.session.as_mut().unwrap();
                let (rows, cols) = session.screen().size();
                for width in [cols / 2, cols] {
                    self.active.selection.resize(session, rows, width).unwrap();
                    assert_eq!(
                        self.active.selection.text(session.screen()).unwrap(),
                        expected
                    );
                }
                self.copy_selection(serial);
                self.scroll_history(100);
                self.mods.ctrl = true;
                self.mods.shift = true;
                self.key(key(Keysym::J));
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(screen.scrollback() < 100);
                assert!(screen.contents().contains(&(last - 45).to_string()));
                assert_eq!(self.active.selection.text(screen).unwrap(), expected);
                let offset = screen.scrollback();
                self.key(key(Keysym::A));
                self.mods = Default::default();
                let screen = self.active.session.as_ref().unwrap().screen();
                assert_eq!(screen.scrollback(), offset);
                let all = self.active.selection.text(screen).unwrap();
                assert!(all.contains("\n1\n2\n3\n"));
                assert!(all.contains("\n9999\n10000"));
                self.clear_selection();
                eprintln!("history selection verified");
            }
            "top" => {
                self.scroll_history(isize::MAX);
                assert!(self.active.session.as_ref().unwrap().screen().scrollback() > 9900);
                eprintln!("deep history");
            }
            "bottom" => {
                self.scroll_history(isize::MIN);
                assert!(self
                    .active
                    .session
                    .as_ref()
                    .unwrap()
                    .screen()
                    .contents()
                    .contains("10000"));
                eprintln!("live restored");
            }
            "select" => {
                let serial = self
                    .probe
                    .as_ref()
                    .unwrap()
                    .enter_serial
                    .expect("Weston keyboard focus");
                self.pointer_event(
                    (18., 54.),
                    &Event::Press {
                        time: 0,
                        button: BTN_LEFT,
                        serial,
                    },
                );
                self.pointer_event((111., 54.), &Event::Motion { time: 1 });
                self.pointer_event(
                    (111., 54.),
                    &Event::Release {
                        time: 2,
                        button: BTN_LEFT,
                        serial,
                    },
                );
                self.probe_context();
                assert!(self.menu_enabled(crate::context::Action::Copy));
                self.probe_click((500., 152.));
            }
            "paste" => {
                self.probe_context();
                assert!(self.menu_enabled(crate::context::Action::Paste));
                self.probe_click((500., 182.));
            }
            "vttest" => self.probe.as_mut().unwrap().vttest = Some(Default::default()),
            "ssh-up" => {
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(screen.alternate_screen() && screen.application_cursor());
                assert_eq!(
                    screen.cell(0, 0).unwrap().fgcolor(),
                    vt_shell::Color::Idx(196)
                );
                self.key(key(Keysym::Up));
            }
            "ssh-restored" => {
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(!screen.alternate_screen() && !screen.application_cursor());
                assert!(screen.contents().lines().any(|line| line == "SSH_PRIMARY"));
                eprintln!("ssh restored");
            }
            "resize-anchor" => {
                self.scroll_history(isize::MAX);
                self.pointer_event(
                    (17., 50.),
                    &Event::Press {
                        time: 50,
                        button: BTN_LEFT,
                        serial: 0,
                    },
                );
                self.pointer_event(
                    (64., 50.),
                    &Event::Release {
                        time: 51,
                        button: BTN_LEFT,
                        serial: 0,
                    },
                );
                let screen = self.active.session.as_ref().unwrap().screen();
                assert_eq!(
                    self.active.selection.text(screen).as_deref(),
                    Some("ANCHOR")
                );
                eprintln!("anchor selected");
            }
            "resize-next" => self.active.session.as_mut().unwrap().send(b"\r").unwrap(),
            "resize-toggle" => self.toggle_maximized(),
            "resize-check" => {
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(screen.contents().starts_with("ANCHOR\n"));
                assert_eq!(
                    self.active.selection.text(screen).as_deref(),
                    Some("ANCHOR")
                );
                let (rows, cols) = screen.size();
                assert_eq!(screen.cursor_position(), (rows - 1, 4));
                let range = screen.retained_rows();
                let text = screen
                    .selection_text((*range.start(), 0), (*range.end(), cols - 1))
                    .unwrap();
                let mut lines = text.lines();
                assert_eq!(lines.next(), Some("ANCHOR"));
                for i in 1..=100 {
                    assert_eq!(lines.next().unwrap(), i.to_string());
                }
                for i in 1..=10000 {
                    let expected = format!("{i:05}-0123456789012345678901234567890123456789界abcdefghijklmnopqrstuvwxyz");
                    assert_eq!(lines.next().unwrap(), expected);
                }
                assert_eq!(lines.next(), Some("TAIL"));
                assert_eq!(lines.next(), None);
                eprintln!("resize verified");
            }
            "after-tui" => {
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(!screen.alternate_screen());
                assert_eq!(
                    screen.mouse_protocol_mode(),
                    vt_shell::MouseProtocolMode::None
                );
                self.test_pointer_command("up");
                assert_eq!(
                    self.active.session.as_ref().unwrap().screen().scrollback(),
                    3
                );
                self.test_pointer_command("down");
                assert_eq!(
                    self.active.session.as_ref().unwrap().screen().scrollback(),
                    0
                );
                self.select_all();
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(self
                    .active
                    .selection
                    .text(screen)
                    .unwrap()
                    .contains("PRIMARY_BUFFER"));
                self.clear_selection();
                eprintln!("local scroll restored");
            }
            "quit-less" => {
                let screen = self.active.session.as_ref().unwrap().screen();
                assert!(screen.alternate_screen());
                assert_eq!(screen.contents().lines().next(), Some("LESS_001"));
                self.send_input(b"q");
            }
            "vim-edit" => {
                self.send_input(b"A");
                self.key(key(Keysym::Left));
                self.send_input(b"X");
                self.key(key(Keysym::Escape));
                self.send_input(b":wq");
                self.key(key(Keysym::Return));
            }
            "up" | "down" => {
                let discrete = if command == "up" { -1 } else { 1 };
                self.pointer_event(
                    (18., 54.),
                    &Event::Axis {
                        time: 0,
                        horizontal: Default::default(),
                        vertical: AxisScroll {
                            discrete,
                            ..Default::default()
                        },
                        source: None,
                    },
                );
                if self
                    .active
                    .session
                    .as_ref()
                    .unwrap()
                    .screen()
                    .alternate_screen()
                {
                    eprintln!("wheel sent {command}");
                    return;
                }
                eprintln!(
                    "history offset {}",
                    self.active.session.as_ref().unwrap().screen().scrollback()
                );
            }
            _ => panic!("unknown test command"),
        }
    }

    /// Exercise the same encoding and PTY write path as keyboard input.
    pub fn inject_test_input(&mut self) -> std::io::Result<()> {
        use smithay_client_toolkit::reexports::calloop::channel;
        use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
        let (tx, rx) = channel::sync_channel(4);
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        self.handle
            .insert_source(rx, |event, _, state| {
                if let channel::Event::Msg(line) = event {
                    if let Some(command) = line.strip_prefix("@probe:") {
                        state.test_pointer_command(command);
                        return;
                    }
                    for ch in line.chars().chain(['\n']) {
                        state.key(KeyEvent {
                            time: 0,
                            raw_code: 0,
                            keysym: if ch == '\n' {
                                Keysym::Return
                            } else {
                                Keysym::from_char(ch)
                            },
                            utf8: Some(ch.to_string()),
                        });
                    }
                }
            })
            .map_err(|e| std::io::Error::other(e.error))?;
        Ok(())
    }
}
