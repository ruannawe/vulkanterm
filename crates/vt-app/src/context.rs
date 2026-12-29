//! The terminal menu opens only after application mouse reporting gets first refusal.
use crate::AppState;
use smithay_client_toolkit::seat::{
    keyboard::Keysym,
    pointer::{PointerEventKind, BTN_LEFT},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Copy,
    Paste,
    Right,
    Left,
    Down,
    Up,
    Clear,
}
use Action::*;

pub const ITEMS: [(Action, &str, &str); 7] = [
    (Copy, "Copy", "Ctrl+Shift+C"),
    (Paste, "Paste", "Ctrl+Shift+V"),
    (Right, "Split Right", "Ctrl+Shift+D"),
    (Left, "Split Left", ""),
    (Down, "Split Down", "Ctrl+Shift+E"),
    (Up, "Split Up", ""),
    (Clear, "Clear Buffer", "Ctrl+Shift+K"),
];

pub struct Menu {
    pub x: i32,
    pub y: i32,
    pub pitch: i32,
    pub hover: Option<Action>,
    serial: u32,
}

impl Menu {
    pub const WIDTH: i32 = 252;
    pub fn new(x: i32, y: i32, w: i32, h: i32, serial: u32) -> Self {
        let pitch = ((h - 36) / 7).clamp(1, 30);
        Self {
            x: x.clamp(4, (w - Self::WIDTH - 4).max(4)),
            y: y.clamp(4, (h - 7 * pitch - 32).max(4)),
            pitch,
            hover: None,
            serial,
        }
    }
    pub fn height(&self) -> i32 {
        self.pitch * 7 + 28
    }
    pub fn row(&self, index: usize) -> i32 {
        self.y
            + 6
            + self.pitch * index as i32
            + 8 * i32::from(index >= 2)
            + 8 * i32::from(index >= 6)
    }
    fn hit(&self, x: i32, y: i32) -> Option<Action> {
        if !(self.x + 4..self.x + Self::WIDTH - 4).contains(&x) {
            return None;
        }
        ITEMS.iter().enumerate().find_map(|(i, (action, _, _))| {
            let top = self.row(i);
            (top..top + self.pitch).contains(&y).then_some(*action)
        })
    }
}

impl AppState {
    pub fn menu_enabled(&self, action: Action) -> bool {
        match action {
            Copy => {
                self.active.selection.copyable()
                    && self.clipboard.manager.is_some()
                    && self.clipboard.device.is_some()
            }
            Paste => !self.active.exited && self.clipboard.has_text(),
            Clear => self
                .active
                .session
                .as_ref()
                .is_some_and(|s| !s.screen().alternate_screen()),
            _ => true,
        }
    }
    pub fn clear_buffer(&mut self) {
        if let Some(s) = &mut self.active.session {
            if s.screen().alternate_screen() {
                return;
            }
            s.clear_buffer();
            self.clear_selection();
            self.effects = Default::default();
            self.scroll_slide = Default::default();
            self.cursor.reset();
            self.invalidate_grid();
        }
    }
    fn finish_menu(&mut self, action: Option<Action>, serial: u32) {
        self.context = None;
        self.invalidate_grid();
        match action.filter(|a| self.menu_enabled(*a)) {
            Some(Copy) => {
                self.copy_selection(serial);
            }
            Some(Paste) => self.request_paste(),
            Some(Right) => self.open_pane(Some(true)),
            Some(Left) => self.open_side(Some(true), true),
            Some(Down) => self.open_pane(Some(false)),
            Some(Up) => self.open_side(Some(false), true),
            Some(Clear) => self.clear_buffer(),
            None => {}
        }
    }
    pub fn menu_pointer(&mut self, x: i32, y: i32, event: &PointerEventKind) {
        use PointerEventKind::*;
        let Some(menu) = &mut self.context else {
            return;
        };
        let hit = menu.hit(x, y);
        match event {
            Press { button, serial, .. } => {
                self.finish_menu(if *button == BTN_LEFT { hit } else { None }, *serial)
            }
            Motion { .. } | Leave { .. } | Enter { .. } => {
                let next = if matches!(event, Leave { .. }) {
                    None
                } else {
                    hit
                };
                if menu.hover != next {
                    menu.hover = next;
                    self.invalidate_grid()
                }
            }
            _ => {}
        }
    }
    pub fn menu_key(&mut self, key: Keysym) {
        let Some(menu) = &self.context else { return };
        match key {
            Keysym::Escape => self.finish_menu(None, 0),
            Keysym::Return | Keysym::KP_Enter => self.finish_menu(menu.hover, menu.serial),
            Keysym::Up | Keysym::Down => {
                let n = ITEMS.len();
                let down = key == Keysym::Down;
                let start = ITEMS
                    .iter()
                    .position(|(a, _, _)| Some(*a) == menu.hover)
                    .unwrap_or(if down { n - 1 } else { 0 });
                let next = (1..=n)
                    .map(|i| ITEMS[(start + if down { i } else { n - i }) % n].0)
                    .find(|a| self.menu_enabled(*a));
                self.context.as_mut().unwrap().hover = next;
                self.invalidate_grid();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_fits_near_edges_and_separators_are_inert() {
        for (w, h) in [(320, 220), (800, 480)] {
            let menu = Menu::new(w - 1, h - 1, w, h, 0);
            assert!(menu.x + Menu::WIDTH <= w && menu.y + menu.height() <= h);
            for (i, (action, _, _)) in ITEMS.iter().enumerate() {
                assert_eq!(
                    menu.hit(menu.x + 10, menu.row(i) + menu.pitch / 2),
                    Some(*action)
                );
            }
            assert_eq!(menu.hit(menu.x + 10, menu.row(2) - 1), None);
            assert_eq!(menu.hit(menu.x - 1, menu.row(6)), None);
        }
    }
}
