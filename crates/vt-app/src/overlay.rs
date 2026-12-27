use crate::AppState;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use unicode_width::UnicodeWidthStr;
use vt_ui::OverlayMode::{self, CommandPalette, FindInScrollback};

const ACTIONS: &[&str] = &[
    "Find   Ctrl+Shift+F",
    "Scroll to top   Shift+Home",
    "Scroll to bottom   Shift+End",
    "Increase font size   Ctrl++",
    "Decrease font size   Ctrl+-",
    "Themes",
    "New tab   Ctrl+Shift+T",
    "Split right   Ctrl+Shift+D",
    "Split down   Ctrl+Shift+E",
    "Toggle tab bar   Ctrl+Shift+B",
    "Split left",
    "Split up",
    "Settings   Ctrl+,",
    "Select all   Ctrl+Shift+A",
    "Scroll to selection   Ctrl+Shift+J",
    "Clear buffer   Ctrl+Shift+K",
    "Reset font size   Ctrl+0",
    "Equalize splits   Ctrl+Shift+G",
];

#[derive(Default)]
pub struct Overlay {
    pub mode: OverlayMode,
    pub query: String,
    pub index: usize,
    regex: bool,
    case: bool,
    word: bool,
    invalid: bool,
    hits: Vec<(isize, usize, usize)>,
}

fn fuzzy(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    let mut chars = name.chars();
    query.to_lowercase().chars().all(|q| chars.any(|c| c == q))
}

impl Overlay {
    fn actions(&self) -> impl Iterator<Item = usize> + '_ {
        (0..ACTIONS.len()).filter(|&i| fuzzy(ACTIONS[i].split("   ").next().unwrap(), &self.query))
    }
    pub fn entries(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.actions().map(|i| ACTIONS[i])
    }
    pub fn flags(&self) -> [bool; 3] {
        [self.case, self.regex, self.word]
    }
    pub fn counter(&self) -> String {
        if self.invalid {
            "Invalid regex".into()
        } else {
            format!(
                "{}/{}",
                self.index + usize::from(!self.hits.is_empty()),
                self.hits.len()
            )
        }
    }
    pub fn highlight(&self, row: isize, col: usize) -> bool {
        self.hits
            .get(self.index)
            .is_some_and(|&(r, a, b)| r == row && a <= col && col < b)
    }
    fn search(&mut self, session: &mut vt_shell::Session) {
        self.hits.clear();
        self.invalid = false;
        if self.query.is_empty() {
            return;
        }
        let mut expr = if self.regex {
            self.query.clone()
        } else {
            regex_syntax::escape(&self.query)
        };
        if self.word {
            expr = format!(r"\b(?:{expr})\b")
        }
        if !self.case {
            expr.insert_str(0, "(?i)")
        }
        let Ok(re) = regex_automata::meta::Regex::builder()
            .configure(regex_automata::meta::Regex::config().nfa_size_limit(Some(2 << 20)))
            .build(&expr)
        else {
            self.invalid = true;
            return;
        };
        session.visit_rows(|row, line| {
            let mut start = 0;
            let mut col = 0;
            for m in re.find_iter(line) {
                if m.is_empty() {
                    continue;
                }
                col += line[start..m.start()].width();
                let end = col + line[m.range()].width();
                self.hits.push((row, col, end));
                if self.hits.len() >= 100000 {
                    return false;
                }
                start = m.end();
                col = end;
            }
            true
        });
        self.hits.reverse();
    }
}

impl AppState {
    pub fn overlay_text(&mut self, text: &str) {
        self.active.overlay.query.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .take(512usize.saturating_sub(self.active.overlay.query.chars().count())),
        );
        self.refresh_overlay();
    }
    fn refresh_overlay(&mut self) {
        self.active.overlay.index = 0;
        if self.active.overlay.mode == FindInScrollback {
            if let Some(session) = &mut self.active.session {
                self.active.overlay.search(session);
            }
        }
        self.show_hit();
    }
    fn show_hit(&mut self) {
        if let Some(&(r, _, _)) = self.active.overlay.hits.get(self.active.overlay.index) {
            self.scroll_history(isize::MIN);
            self.scroll_history((-r).max(0));
        }
        self.invalidate_grid();
    }
    pub fn show_overlay(&mut self, mode: OverlayMode) {
        self.active.overlay = Overlay {
            mode,
            ..Default::default()
        };
        if mode == FindInScrollback {
            if let Some(text) = self
                .active
                .session
                .as_ref()
                .and_then(|s| self.active.selection.text(s.screen()))
            {
                self.overlay_text(&text)
            }
        }
        self.invalidate_grid();
    }
    pub fn overlay_key(&mut self, event: &KeyEvent) -> bool {
        let k = event.keysym;
        if self.mods.ctrl
            && self.mods.shift
            && matches!(k, Keysym::F | Keysym::f | Keysym::P | Keysym::p)
        {
            let mode = if matches!(k, Keysym::F | Keysym::f) {
                FindInScrollback
            } else {
                CommandPalette
            };
            self.show_overlay(mode);
            return true;
        }
        if self.active.overlay.mode == OverlayMode::None {
            return false;
        }
        self.overlay_input(k, event.utf8.as_deref(), self.mods.alt, self.mods.shift);
        true
    }
    pub fn overlay_input(&mut self, k: Keysym, text: Option<&str>, alt: bool, reverse: bool) {
        match k {
            Keysym::Escape => {
                self.active.overlay = Overlay::default();
                self.invalidate_grid();
            }
            Keysym::Return if self.active.overlay.mode == CommandPalette => {
                let action = self.active.overlay.actions().nth(self.active.overlay.index);
                self.active.overlay = Overlay::default();
                match action {
                    Some(0) => self.show_overlay(FindInScrollback),
                    Some(1) => self.scroll_history(isize::MAX),
                    Some(2) => self.scroll_history(isize::MIN),
                    Some(3) => self.zoom_font(1.),
                    Some(4) => self.zoom_font(-1.),
                    Some(5) => {
                        self.picker = Some(crate::themes::Picker {
                            index: self.saved_theme.unwrap_or(21),
                            failed: false,
                        });
                        self.apply_colors();
                    }
                    Some(6) => self.open_pane(None),
                    Some(7) => self.open_pane(Some(true)),
                    Some(8) => self.open_pane(Some(false)),
                    Some(9) => self.ws.toggle_bar(),
                    Some(10) => self.open_side(Some(true), true),
                    Some(11) => self.open_side(Some(false), true),
                    Some(12) => self.settings = Some(Default::default()),
                    Some(13) => self.select_all(),
                    Some(14) => self.scroll_to_selection(),
                    Some(15) => self.clear_buffer(),
                    Some(16) => self.zoom_font(0.),
                    Some(17) => self.ws.equalize(),
                    _ => {}
                }
                self.invalidate_grid();
            }
            Keysym::Up | Keysym::Down | Keysym::Return => {
                let n = if self.active.overlay.mode == CommandPalette {
                    self.active.overlay.actions().count()
                } else {
                    self.active.overlay.hits.len()
                };
                if n > 0 {
                    self.active.overlay.index = (self.active.overlay.index
                        + if k == Keysym::Up || reverse { n - 1 } else { 1 })
                        % n;
                    self.show_hit();
                }
            }
            Keysym::BackSpace => {
                self.active.overlay.query.pop();
                self.refresh_overlay();
            }
            Keysym::r | Keysym::c | Keysym::w if alt => {
                let o = &mut self.active.overlay;
                match k {
                    Keysym::r => o.regex = !o.regex,
                    Keysym::c => o.case = !o.case,
                    _ => o.word = !o.word,
                }
                self.refresh_overlay();
            }
            _ if !self.mods.ctrl && !self.mods.alt => {
                if let Some(t) = text {
                    self.overlay_text(t)
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_history() {
        let mut s = vt_shell::Session::spawn("/bin/sh".as_ref(), 3, 25, |_| true).unwrap();
        s.process("界abc abc\r\nABCD\r\n3\r\n4\r\n5".as_bytes());
        let mut o = Overlay {
            query: "abc".into(),
            ..Default::default()
        };
        o.search(&mut s);
        assert_eq!(o.hits.len(), 3);
        assert_eq!(o.hits.last(), Some(&(-2, 2, 5)));
        o.word = true;
        o.search(&mut s);
        assert_eq!(o.hits.len(), 1);
        o.regex = true;
        o.query = "(".into();
        o.search(&mut s);
        assert!(o.invalid);
        assert_eq!(s.screen().scrollback(), 0);
    }
}
