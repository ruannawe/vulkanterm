use crate::AppState;
use smithay_client_toolkit::{
    delegate_keyboard, delegate_seat,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        Capability, SeatHandler, SeatState,
    },
};
use vt_shell::{kitty, Accept};
use wayland_client::{
    protocol::{wl_keyboard::WlKeyboard, wl_seat::WlSeat, wl_surface::WlSurface},
    Connection, Proxy, QueueHandle,
};
use xkbcommon::xkb;

#[derive(Default)]
pub struct KeyLayout {
    map: Option<xkb::Keymap>,
    group: u32,
    non_latin: bool,
}

impl KeyLayout {
    fn shortcut(&self, event: &KeyEvent, mods: Modifiers) -> Keysym {
        if !mods.ctrl {
            return event.keysym;
        }
        let Some(physical) = physical_key(event.raw_code) else {
            return event.keysym;
        };
        let Some(ch) = event.keysym.key_char() else {
            return event.keysym;
        };
        // Prefer logical shortcuts on Latin layouts (including Dvorak).
        // A non-Latin group can still put ASCII punctuation on a letter key.
        if ch.is_ascii() && !self.non_latin {
            return event.keysym;
        }
        Keysym::from_char(if mods.shift {
            physical.to_ascii_uppercase()
        } else {
            physical
        })
    }

    fn set_group(&mut self, group: u32) {
        self.group = group;
        // Inspect the active XKB group only when it changes. Virtual keyboards
        // can expose sparse keymaps with no letter keys at all.
        let mut letters = (16..=53)
            .filter_map(|raw| self.unshifted(raw))
            .filter(|ch| ch.is_alphabetic())
            .peekable();
        let non_latin = letters.peek().is_some() && !letters.any(|ch| ch.is_ascii());
        self.non_latin = non_latin;
    }

    #[cfg(feature = "e2e")]
    pub fn test_group(group: u32) -> Self {
        let map = xkb::Keymap::new_from_names(
            &xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            "evdev",
            "pc105",
            "us,ru,br",
            "",
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .unwrap();
        let mut layout = Self {
            map: Some(map),
            ..Default::default()
        };
        layout.set_group(group);
        layout
    }

    #[cfg(feature = "e2e")]
    pub fn test_char(&self, raw: u32) -> char {
        self.unshifted(raw).unwrap()
    }

    fn unshifted(&self, raw: u32) -> Option<char> {
        // Wayland reports evdev codes. XKB reserves the first eight slots.
        self.map
            .as_ref()?
            .key_get_syms_by_level(xkb::Keycode::new(raw.checked_add(8)?), self.group, 0)
            .first()?
            .key_char()
            .filter(|c| !c.is_control())
    }
}

// Physical US identities used for shortcuts when the active layout differs.
fn physical_key(raw: u32) -> Option<char> {
    let (start, row) = match raw {
        2..=13 => (2, "1234567890-="),
        16..=27 => (16, "qwertyuiop[]"),
        30..=41 => (30, "asdfghjkl;'`"),
        43..=53 => (43, "\\zxcvbnm,./"),
        _ => return None,
    };
    row.chars().nth((raw - start) as usize)
}

// Size change requested by a zoom shortcut. Zero restores the configured size.
// US layouts type Ctrl++ as Ctrl+Shift+=, so Shift is optional. Plain Ctrl+_
// stays with the program because AZERTY has an unshifted underscore.
fn font_step(key: Keysym, mods: Modifiers) -> Option<f32> {
    if !mods.ctrl || mods.alt || mods.logo {
        return None;
    }
    match key {
        Keysym::plus | Keysym::equal | Keysym::KP_Add => Some(1.),
        Keysym::minus | Keysym::KP_Subtract => Some(-1.),
        Keysym::underscore if mods.shift => Some(-1.),
        Keysym::_0 | Keysym::KP_0 => Some(0.),
        _ => None,
    }
}

fn kitty_key(event: &KeyEvent, mods: Modifiers, flags: u8, layout: &KeyLayout) -> Option<Vec<u8>> {
    use std::fmt::Write;
    if flags == 0 {
        return None;
    }
    let modifier = 1
        + u8::from(mods.shift)
        + 2 * u8::from(mods.alt)
        + 4 * u8::from(mods.ctrl)
        + 8 * u8::from(mods.logo);
    let disambiguate = flags & kitty::DISAMBIGUATE != 0;
    let special = match event.keysym {
        Keysym::Escape => Some(27),
        Keysym::Return | Keysym::KP_Enter => Some(13),
        Keysym::Tab | Keysym::ISO_Left_Tab => Some(9),
        Keysym::BackSpace => Some(127),
        _ => None,
    };
    if let Some(code) = special {
        return (modifier != 1 || (code == 27 && disambiguate))
            .then(|| format!("\x1b[{code};{modifier}u").into_bytes());
    }
    if !disambiguate || !(mods.ctrl || mods.alt || mods.logo) {
        return None;
    }
    // XKB may already have converted Ctrl+letter to a C0 byte. Use the
    // keysym for its printable identity, keeping composed text intact.
    let ch = event.keysym.key_char().filter(|c| !c.is_control())?;
    if let Some(text) = event.utf8.as_deref() {
        let mut chars = text.chars();
        if chars.next().is_some_and(|c| !c.is_control() && c != ch) || chars.next().is_some() {
            return None;
        }
    }
    let main = layout
        .unshifted(event.raw_code)
        .unwrap_or_else(|| ch.to_lowercase().next().unwrap_or(ch));
    let mut seq = format!("\x1b[{}", main as u32);
    if flags & kitty::ALTERNATE != 0 {
        let shifted = mods.shift && ch != main;
        if shifted {
            write!(seq, ":{}", ch as u32).unwrap();
        }
        if let Some(base) = physical_key(event.raw_code).filter(|&k| k != main && k != ch) {
            if !shifted {
                seq.push(':');
            }
            write!(seq, ":{}", base as u32).unwrap();
        }
    }
    write!(seq, ";{modifier}").unwrap();
    if flags & kitty::TEXT != 0 {
        write!(seq, ";{}", ch as u32).unwrap();
    }
    seq.push('u');
    Some(seq.into_bytes())
}

fn encode(key: Keysym, text: Option<&str>, mods: Modifiers, application: bool) -> Vec<u8> {
    let cursor = match key {
        Keysym::Up => "A",
        Keysym::Down => "B",
        Keysym::Right => "C",
        Keysym::Left => "D",
        Keysym::Home => "H",
        Keysym::End => "F",
        _ => "",
    };
    if !cursor.is_empty() {
        let modifier = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
        return if modifier != 1 {
            format!("\x1b[1;{modifier}{cursor}")
        } else if application {
            format!("\x1bO{cursor}")
        } else {
            format!("\x1b[{cursor}")
        }
        .into_bytes();
    }
    let seq = match key {
        Keysym::Return | Keysym::KP_Enter => "\r",
        Keysym::Tab => "\t",
        Keysym::ISO_Left_Tab => "\x1b[Z",
        Keysym::Escape => "\x1b",
        Keysym::BackSpace => "\x7f",
        Keysym::Insert => "\x1b[2~",
        Keysym::Delete => "\x1b[3~",
        Keysym::Page_Up => "\x1b[5~",
        Keysym::Page_Down => "\x1b[6~",
        Keysym::F1 => "\x1bOP",
        Keysym::F2 => "\x1bOQ",
        Keysym::F3 => "\x1bOR",
        Keysym::F4 => "\x1bOS",
        Keysym::F5 => "\x1b[15~",
        Keysym::F6 => "\x1b[17~",
        Keysym::F7 => "\x1b[18~",
        Keysym::F8 => "\x1b[19~",
        Keysym::F9 => "\x1b[20~",
        Keysym::F10 => "\x1b[21~",
        Keysym::F11 => "\x1b[23~",
        Keysym::F12 => "\x1b[24~",
        _ => text.unwrap_or_default(),
    };
    let mut bytes = seq.as_bytes().to_vec();
    if mods.ctrl {
        let control = match key.key_char() {
            Some(ch) if ch.is_ascii_alphabetic() => Some(ch as u8 & 31),
            Some('@' | ' ' | '2') => Some(0),
            Some('[' | '{' | '3') => Some(27),
            Some('\\' | '|' | '4') => Some(28),
            Some(']' | '}' | '5') => Some(29),
            Some('^' | '~' | '6') => Some(30),
            Some('_' | '/' | '7') => Some(31),
            Some('?' | '8') => Some(127),
            _ => None,
        };
        if let Some(byte) = control {
            bytes = vec![byte];
        }
    }
    if mods.alt && !bytes.is_empty() {
        bytes.insert(0, 27);
    }
    bytes
}

/// The keys Metalterm accepts a suggestion with. Tab stays with the shell.
fn accept_key(key: Keysym, mods: Modifiers) -> Option<Accept> {
    if mods.shift || mods.logo {
        return None;
    }
    match (key, mods.ctrl, mods.alt) {
        (Keysym::Right, false, false) => Some(Accept::Right),
        (Keysym::End, false, false) => Some(Accept::End),
        (Keysym::e | Keysym::E, true, false) => Some(Accept::CtrlE),
        (Keysym::Right, false, true) => Some(Accept::Word),
        _ => None,
    }
}

/// The spaces before the next word and the word itself.
fn next_word(text: &str) -> &str {
    let word = text.len() - text.trim_start().len();
    let end = text[word..].find(char::is_whitespace);
    &text[..end.map_or(text.len(), |n| word + n)]
}

impl AppState {
    /// What `key` inserts of the suggestion on screen, if it is still current.
    fn accepted_suggestion(&mut self, key: Accept) -> Option<String> {
        if !self.shell.input_dock
            || self.active.selection.present()
            || !self.ime.preview.text.is_empty()
        {
            return None;
        }
        let session = self.active.session.as_ref()?;
        if !session.accepts(key) {
            return None;
        }
        let (id, suffix) = self.suggestion.take()?;
        if id != self.ws.id() || session.suggestion() != Some(suffix.as_str()) {
            return None;
        }
        Some(match key {
            Accept::Word => next_word(&suffix).to_owned(),
            _ => suffix,
        })
    }

    pub fn send_input(&mut self, bytes: &[u8]) {
        if self.active.exited || bytes.is_empty() {
            return;
        }
        self.suggestion = None;
        self.clear_selection();
        self.scroll_history(isize::MIN);
        if let Some(session) = &mut self.active.session {
            if self.motion.enabled() {
                self.effects.expect(session.screen(), bytes);
            }
            if let Err(err) = session.send(bytes) {
                tracing::warn!("PTY input: {err}");
            } else {
                self.cursor.input(bytes);
            }
        }
    }

    /// Without a selection here, let a program that can tell Ctrl+Shift+C from
    /// Ctrl+C copy its own.
    fn forward_copy(&mut self, event: &KeyEvent) {
        if self.settings.is_some() || self.active.overlay.mode != vt_ui::OverlayMode::None {
            return;
        }
        let Some(session) = &self.active.session else {
            return;
        };
        if let Some(bytes) = kitty_key(event, self.mods, session.kitty_flags(), &self.key_layout) {
            self.send_input(&bytes);
        }
    }

    pub fn key(&mut self, mut event: KeyEvent) {
        let original = event.keysym;
        event.keysym = self.key_layout.shortcut(&event, self.mods);
        if self.context.is_some() {
            return self.menu_key(event.keysym);
        }
        if let Some(step) = font_step(event.keysym, self.mods) {
            return self.zoom_font(step);
        }
        if self.settings_key(event.keysym)
            || self.theme_key(event.keysym)
            || self.workspace_key(event.keysym, event.utf8.as_deref())
            || self.overlay_key(&event)
        {
            return;
        }
        if self.mods.ctrl && self.mods.shift && !self.mods.alt {
            match event.keysym {
                Keysym::A | Keysym::a => return self.select_all(),
                Keysym::J | Keysym::j => return self.scroll_to_selection(),
                Keysym::K | Keysym::k => return self.clear_buffer(),
                _ => {}
            }
        }
        if self.mods.shift && matches!(event.keysym, Keysym::Home | Keysym::End) {
            self.scroll_history(if event.keysym == Keysym::Home {
                isize::MAX
            } else {
                isize::MIN
            });
            return;
        }
        // Clipboard shortcuts are handled only on press, never on key repeat.
        if self.mods.ctrl
            && self.mods.shift
            && matches!(event.keysym, Keysym::C | Keysym::c | Keysym::V | Keysym::v)
        {
            return;
        }
        if let Some(accept) = accept_key(event.keysym, self.mods) {
            if let Some(text) = self.accepted_suggestion(accept) {
                return self.paste_text(&text);
            }
        }
        let Some(session) = self.active.session.as_mut() else {
            return;
        };
        if self.mods.ctrl && self.mods.shift && matches!(event.keysym, Keysym::Up | Keysym::Down) {
            session.jump_prompt(event.keysym == Keysym::Up);
            self.clear_selection();
            self.invalidate_grid();
            return;
        }
        if self.mods.shift
            && !self.mods.ctrl
            && !self.mods.logo
            && matches!(
                event.keysym,
                Keysym::Left | Keysym::Right | Keysym::Up | Keysym::Down
            )
            && !session.screen().alternate_screen()
        {
            if matches!(event.keysym, Keysym::Left | Keysym::Right)
                && self.shell.input_dock
                && session.status().editing
                && !session.status().continuation
                && self.active.selection.arm_dock(session.screen())
            {
                let bytes = encode(
                    event.keysym,
                    None,
                    Modifiers {
                        shift: false,
                        ..self.mods
                    },
                    session.screen().application_cursor(),
                );
                if let Err(err) = session.send(&bytes) {
                    tracing::warn!("PTY input: {err}");
                }
                return;
            }
            if !self.mods.alt && self.active.selection.present() {
                self.active
                    .selection
                    .move_end(session.screen(), event.keysym);
                self.invalidate_grid();
                return;
            }
        }
        if self.mods.shift && matches!(event.keysym, Keysym::Page_Up | Keysym::Page_Down) {
            let rows = isize::try_from(session.screen().size().0).unwrap();
            self.scroll_history(if event.keysym == Keysym::Page_Up {
                rows
            } else {
                -rows
            });

            return;
        }
        let shortcut = event.keysym;
        event.keysym = original;
        if let Some(bytes) = kitty_key(&event, self.mods, session.kitty_flags(), &self.key_layout) {
            return self.send_input(&bytes);
        }
        let bytes = encode(
            shortcut,
            event.utf8.as_deref(),
            self.mods,
            session.screen().application_cursor(),
        );
        self.send_input(&bytes);
    }
}

impl SeatHandler for AppState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor_state.create_surface(qh);
            match self.seat_state.get_pointer_with_theme(
                qh,
                &seat,
                self.shm.wl_shm(),
                surface,
                Default::default(),
            ) {
                Ok(p) => self.pointer = Some((seat.clone(), p)),
                Err(err) => tracing::warn!("pointer unavailable: {err}"),
            }
        }
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            if let Some(manager) = &self.clipboard.manager {
                self.clipboard.device = Some(manager.get_data_device(qh, &seat));
            }
            if let Some(manager) = &self.clipboard.primary_manager {
                self.clipboard.primary_device = Some(manager.get_selection_device(qh, &seat));
            }
            match self.seat_state.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.handle.clone(),
                Box::new(|state, _, event| {
                    let shortcut = state.mods.ctrl
                        && (state.mods.shift
                            || matches!(event.keysym, Keysym::Page_Up | Keysym::Page_Down))
                        && font_step(event.keysym, state.mods).is_none();
                    if !state.ws.confirm && !shortcut {
                        state.key(event)
                    }
                }),
            ) {
                Ok(keyboard) => {
                    self.ime.attach(&seat, qh);
                    self.keyboard = Some((seat, keyboard))
                }
                Err(err) => tracing::error!("keyboard unavailable: {err}"),
            }
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Pointer && self.pointer.as_ref().is_some_and(|(s, _)| s == &seat) {
            self.pointer = None;
            self.clear_selection();
        }
        if cap == Capability::Keyboard && self.keyboard.as_ref().is_some_and(|(s, _)| s == &seat) {
            self.clipboard.device = None;
            self.clipboard.primary_device = None;
            self.ime.detach();
            self.key_layout = Default::default();
            self.invalidate_grid();
            let (_, kb) = self.keyboard.take().unwrap();
            if kb.version() >= 3 {
                kb.release();
            }
            self.mods = Modifiers::default();
        }
    }
    fn remove_seat(&mut self, c: &Connection, q: &QueueHandle<Self>, s: WlSeat) {
        self.remove_capability(c, q, s.clone(), Capability::Pointer);
        self.remove_capability(c, q, s, Capability::Keyboard);
    }
}
impl KeyboardHandler for AppState {
    fn update_keymap(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        keymap: smithay_client_toolkit::seat::keyboard::Keymap<'_>,
    ) {
        self.key_layout.map = xkb::Keymap::new_from_string(
            &xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
            keymap.as_string(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        );
        self.key_layout.set_group(self.key_layout.group);
    }
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        serial: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.cursor.focused = true;
        self.clipboard.serial = serial;
        #[cfg(feature = "e2e")]
        if let Some(probe) = &mut self.probe {
            probe.enter_serial = Some(serial);
        }
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
    ) {
        if self.context.take().is_some() {
            self.invalidate_grid();
        }
        self.cursor.focused = false;
        if self.cursor.running() {
            self.invalidate_grid();
        }
        self.cursor.reset();
        self.mods = Modifiers::default();
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.clipboard.serial = serial;
        if self.mods.ctrl
            && self.mods.shift
            && self.context.is_none()
            && self.picker.is_none()
            && !self.ws.confirm
            && self.ws.rename.is_none()
        {
            match self.key_layout.shortcut(&event, self.mods) {
                Keysym::C | Keysym::c => {
                    if !self.copy_selection(serial) {
                        self.forward_copy(&event);
                    }
                    return;
                }
                Keysym::V | Keysym::v => return self.request_paste(),
                _ => {}
            }
        }
        self.key(event);
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        mods: Modifiers,
        layout: u32,
    ) {
        if !mods.ctrl && self.hover.take().is_some() {
            self.invalidate_grid();
        }
        self.mods = mods;
        if self.key_layout.group != layout {
            self.key_layout.set_group(layout);
        }
    }
}
delegate_seat!(AppState);
delegate_keyboard!(AppState);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ctrl_uses_logical_latin_keys_and_physical_non_latin_keys() {
        let mods = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let layout = KeyLayout::default();
        let mut event = KeyEvent {
            time: 0,
            raw_code: 46,
            keysym: Keysym::j,
            utf8: None,
        };
        assert_eq!(layout.shortcut(&event, mods), Keysym::j);
        event.keysym = Keysym::from_char('с');
        assert_eq!(layout.shortcut(&event, mods), Keysym::c);
        assert_eq!(layout.shortcut(&event, Modifiers::default()), event.keysym);
        for (ch, byte) in [
            ('2', 0),
            ('3', 27),
            ('4', 28),
            ('5', 29),
            ('6', 30),
            ('/', 31),
            ('8', 127),
        ] {
            assert_eq!(encode(Keysym::from_char(ch), None, mods, false), [byte]);
        }
    }

    #[test]
    fn zoom_shortcuts_accept_shift_and_keypad() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let shift = Modifiers {
            shift: true,
            ..ctrl
        };
        for (key, mods, step) in [
            (Keysym::equal, ctrl, Some(1.)),
            (Keysym::plus, ctrl, Some(1.)),
            (Keysym::plus, shift, Some(1.)),
            (Keysym::KP_Add, ctrl, Some(1.)),
            (Keysym::minus, ctrl, Some(-1.)),
            (Keysym::underscore, shift, Some(-1.)),
            (Keysym::underscore, ctrl, None),
            (Keysym::KP_Subtract, ctrl, Some(-1.)),
            (Keysym::_0, ctrl, Some(0.)),
            (Keysym::plus, Modifiers::default(), None),
            (Keysym::plus, Modifiers { alt: true, ..ctrl }, None),
        ] {
            assert_eq!(font_step(key, mods), step, "{key:?} {mods:?}");
        }
    }

    #[test]
    fn encodes_terminal_keys() {
        let plain = Modifiers::default();
        assert_eq!(
            encode(
                Keysym::c,
                Some("c"),
                Modifiers {
                    ctrl: true,
                    ..plain
                },
                false
            ),
            [3]
        );
        assert_eq!(encode(Keysym::Up, None, plain, true), b"\x1bOA");
        assert_eq!(encode(Keysym::Left, None, plain, false), b"\x1b[D");
        assert_eq!(encode(Keysym::Return, None, plain, false), b"\r");
        assert_eq!(
            encode(Keysym::eacute, Some("é"), plain, false),
            "é".as_bytes()
        );
    }

    #[test]
    fn kitty_uses_layout_and_physical_identity_and_keeps_composed_text() {
        let layout = KeyLayout::default();
        let flags = kitty::DISAMBIGUATE | kitty::ALTERNATE | kitty::TEXT;
        let mut event = KeyEvent {
            raw_code: 46,
            time: 0,
            keysym: Keysym::from_char('с'),
            utf8: Some("с".into()),
        };
        let mut mods = Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let encode = |e: &KeyEvent, m| kitty_key(e, m, flags, &layout);
        assert_eq!(encode(&event, mods).unwrap(), b"\x1b[1089::99;5;1089u");
        mods.shift = true;
        event.keysym = Keysym::C;
        event.utf8 = Some("\x03".into());
        assert_eq!(encode(&event, mods).unwrap(), b"\x1b[99:67;6;67u");
        event.utf8 = Some("C\u{327}".into());
        assert_eq!(encode(&event, mods), None);
        event.keysym = Keysym::Return;
        assert_eq!(kitty_key(&event, mods, 0, &layout), None);
        assert_eq!(encode(&event, Modifiers::default()), None);
        assert_eq!(encode(&event, mods).unwrap(), b"\x1b[13;6u");
    }

    #[test]
    fn suggestions_are_accepted_like_metalterm() {
        let mods = |ctrl, alt, shift| Modifiers {
            ctrl,
            alt,
            shift,
            ..Default::default()
        };
        let none = mods(false, false, false);
        assert!(accept_key(Keysym::Right, none) == Some(Accept::Right));
        assert!(accept_key(Keysym::End, none) == Some(Accept::End));
        assert!(accept_key(Keysym::e, mods(true, false, false)) == Some(Accept::CtrlE));
        assert!(accept_key(Keysym::Right, mods(false, true, false)) == Some(Accept::Word));
        for (key, mods) in [
            (Keysym::Tab, none),
            (Keysym::e, none),
            (Keysym::Right, mods(true, false, false)),
            (Keysym::Right, mods(false, false, true)),
            (Keysym::End, mods(false, false, true)),
        ] {
            assert!(accept_key(key, mods).is_none());
        }
        assert_eq!(next_word(" > recent"), " >");
        assert_eq!(next_word("ção > b"), "ção");
        assert_eq!(next_word("atus"), "atus");
    }
}
