//! One text input per keyboard seat. Only committed text reaches the PTY.
use crate::AppState;
use smithay_client_toolkit::shell::WaylandSurface;
use unicode_width::UnicodeWidthStr;
use vt_ui::OverlayMode;
use wayland_client::{
    delegate_noop, globals::GlobalList, protocol::wl_seat::WlSeat, Connection, Dispatch,
    QueueHandle,
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3 as Manager,
    zwp_text_input_v3::{ContentHint, ContentPurpose, Event, ZwpTextInputV3 as Input},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Terminal,
    Find,
    Palette,
    Rename,
}
type Target = (usize, Field);
pub type Rect = [i32; 4];

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    pub cursor: Option<(usize, usize)>,
}
impl Preedit {
    fn new(text: String, begin: i32, end: i32) -> Self {
        let columns = |offset: i32| text.get(..usize::try_from(offset).ok()?).map(str::width);
        let cursor = columns(begin).zip(columns(end));
        Self { text, cursor }
    }
}

#[derive(Default)]
struct Pending {
    preview: Preedit,
    commit: String,
    before: usize,
}

#[derive(Default)]
pub struct Ime {
    manager: Option<Manager>,
    input: Option<Input>,
    entered: bool,
    target: Option<Target>,
    serial: u32,
    enabled_at: u32,
    last_rect: Option<Rect>,
    surrounding: Option<String>,
    pending: Pending,
    pub preview: Preedit,
    pub rect: Option<Rect>,
}

impl Ime {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<AppState>) -> Self {
        Self {
            manager: globals.bind(qh, 1..=1, ()).ok(),
            ..Default::default()
        }
    }
    pub fn attach(&mut self, seat: &WlSeat, qh: &QueueHandle<AppState>) {
        if let Some(manager) = &self.manager {
            self.input = Some(manager.get_text_input(seat, qh, ()));
        }
    }
    pub fn detach(&mut self) {
        if let Some(input) = self.input.take() {
            input.destroy();
        }
        *self = Self {
            manager: self.manager.take(),
            ..Default::default()
        };
    }
    fn reset(&mut self) {
        self.target = None;
        self.pending = Pending::default();
        self.preview = Preedit::default();
        self.last_rect = None;
        self.surrounding = None;
    }
    fn commit(&mut self) {
        if let Some(input) = &self.input {
            input.commit();
            self.serial = self.serial.wrapping_add(1);
        }
    }
    fn focus(&mut self, target: Option<Target>) {
        if self.target == target {
            return;
        }
        if self.last_rect.is_some() {
            if let Some(input) = &self.input {
                input.disable();
                self.commit();
            }
        }
        self.reset();
        self.target = target;
    }
    fn sync(&mut self, text: Option<&str>) {
        let (Some((_, field)), Some(input)) = (self.target, &self.input) else {
            return;
        };
        let enable = self.last_rect.is_none();
        let Some(rect) = self.rect else { return };
        if enable {
            input.enable();
            let purpose = if field == Field::Terminal {
                ContentPurpose::Terminal
            } else {
                ContentPurpose::Normal
            };
            input.set_content_type(ContentHint::None, purpose);
        }
        // Never export terminal contents, including password prompts.
        if let Some(text) = text.filter(|s| Some(*s) != self.surrounding.as_deref()) {
            let end = text.len() as i32;
            input.set_surrounding_text(text.to_owned(), end, end);
            self.surrounding = Some(text.to_owned());
        } else if self.last_rect == Some(rect) {
            return;
        }
        if self.last_rect != Some(rect) {
            let [x, y, w, h] = rect;
            input.set_cursor_rectangle(x, y, w, h);
            self.last_rect = Some(rect);
        }
        self.commit();
        if enable {
            self.enabled_at = self.serial;
        }
    }
}

fn delete_before(s: &mut String, bytes: usize) {
    if let Some(i) = s
        .len()
        .checked_sub(bytes)
        .filter(|&i| s.is_char_boundary(i))
    {
        s.truncate(i);
    }
}

impl AppState {
    fn text_target(&self) -> Option<Target> {
        if !self.ime.entered
            || self.ws.confirm
            || self.context.is_some()
            || self.settings.is_some()
            || self.picker.is_some()
        {
            return None;
        }
        let field = if self.ws.rename.is_some() {
            Field::Rename
        } else {
            match self.active.overlay.mode {
                OverlayMode::FindInScrollback => Field::Find,
                OverlayMode::CommandPalette => Field::Palette,
                OverlayMode::None if self.active.exited => return None,
                OverlayMode::None => Field::Terminal,
            }
        };
        Some((self.ws.id(), field))
    }

    pub fn sync_ime_focus(&mut self) {
        let target = self.text_target();
        if target != self.ime.target {
            self.ime.focus(target);
            self.invalidate_grid();
        }
    }
    pub fn sync_ime_rect(&mut self) {
        let text = match self.ime.target {
            Some((_, Field::Rename)) => self.ws.rename.as_deref(),
            Some((_, Field::Find | Field::Palette)) => Some(self.active.overlay.query.as_str()),
            _ => None,
        };
        self.ime.sync(text);
    }
    fn apply_ime(&mut self, serial: u32) {
        let edits = std::mem::take(&mut self.ime.pending);
        let Some(target) = self.text_target() else {
            return;
        };
        // Cursor updates may be newer than done. Only reject batches from a
        // previous focus, e.g. a late composition after switching panes.
        if self.ime.last_rect.is_none()
            || self.ime.target != Some(target)
            || serial.wrapping_sub(self.ime.enabled_at) > i32::MAX as u32
        {
            return;
        }
        if self.ime.preview != edits.preview {
            self.ime.preview = edits.preview;
            self.invalidate_grid();
        }
        if edits.commit.is_empty() && edits.before == 0 {
            return;
        }
        match target.1 {
            Field::Terminal => {
                if !edits.commit.is_empty() {
                    self.send_input(edits.commit.as_bytes());
                }
            }
            Field::Find | Field::Palette => {
                delete_before(&mut self.active.overlay.query, edits.before);
                self.overlay_text(&edits.commit);
            }
            Field::Rename => {
                let name = self.ws.rename.as_mut().unwrap();
                delete_before(name, edits.before);
                name.extend(
                    edits
                        .commit
                        .chars()
                        .take(32usize.saturating_sub(name.chars().count())),
                );
                self.invalidate_grid();
            }
        }
    }
}

delegate_noop!(AppState: ignore Manager);
impl Dispatch<Input, ()> for AppState {
    fn event(
        app: &mut Self,
        input: &Input,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if app.ime.input.as_ref() != Some(input) {
            return;
        }
        match event {
            Event::Enter { surface } if &surface == app.window.wl_surface() => {
                app.ime.entered = true;
                app.ime.reset();
                app.invalidate_grid();
            }
            Event::Leave { .. } => {
                app.ime.entered = false;
                app.ime.reset();
                app.invalidate_grid();
            }
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                app.ime.pending.preview =
                    Preedit::new(text.unwrap_or_default(), cursor_begin, cursor_end);
            }
            Event::CommitString { text } => {
                app.ime.pending.commit = text
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect();
            }
            Event::DeleteSurroundingText { before_length, .. } => {
                app.ime.pending.before = before_length as usize;
            }
            Event::Done { serial } => app.apply_ime(serial),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preedit_uses_byte_offsets_and_display_columns() {
        let cursor = |a, b| Preedit::new("a界é".into(), a, b).cursor;
        assert_eq!(cursor(1, 4), Some((1, 3)));
        assert_eq!(cursor(6, 4), Some((4, 3)));
        assert_eq!(cursor(-1, -1), None);
        assert_eq!(cursor(2, 4), None);
        assert_eq!(cursor(6, 7), None);
    }

    #[test]
    fn surrounding_deletion_requires_a_valid_utf8_suffix() {
        let mut s = String::from("ação");
        delete_before(&mut s, 2);
        delete_before(&mut s, usize::MAX);
        assert_eq!(s, "ação");
        delete_before(&mut s, 3);
        assert_eq!(s, "aç");
    }
}
