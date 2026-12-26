//! Preferences share the theme picker's atomic TOML writer and config watcher.
use crate::{config::config_path, themes, AppState};
use smithay_client_toolkit::seat::keyboard::Keysym;
use toml_edit::Value;

pub const GROUPS: [&str; 5] = ["Appearance", "Motion", "Shell", "Keys", "Renderer"];
pub struct Row {
    pub name: &'static str,
    pub label: String,
    pub change: Option<(&'static str, &'static str, Value)>,
}
#[derive(Default)]
pub struct Settings {
    pub group: usize,
    pub index: usize,
    pub failed: bool,
}
pub struct Layout {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub side: i32,
    pub first: usize,
    pub rows: usize,
}
impl Settings {
    pub fn layout(&self, app: &AppState) -> Layout {
        let (width, height) = (app.logical_width as i32, app.logical_height as i32);
        let w = (width - 16).min(870);
        let h = (height - 16).min(548);
        let (x, y) = ((width - w) / 2, (height - h) / 2);
        let rows = ((h - 102) / 40).max(1) as usize;
        Layout {
            x,
            y,
            w,
            h,
            side: (w / 4).clamp(94, 196),
            rows,
            first: (self.index + 1).saturating_sub(rows),
        }
    }
    pub fn options(&self, a: &AppState, dir: i64) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |name, label: String, change| {
            rows.push(Row {
                name,
                label,
                change,
            })
        };
        let flag = |b| if b { "On" } else { "Off" }.to_string();
        let mode = |v: &str, on: &str| Value::from(if v == "off" { on } else { "off" }.to_string());
        let m = &a.motion;
        match self.group {
            0 => {
                let idx = a.theme().unwrap_or(21);
                let next = (idx as i64 + dir).rem_euclid(themes::THEMES.len() as i64) as usize;
                add(
                    "Theme",
                    a.theme().map_or("Custom", |i| themes::THEMES[i].0).into(),
                    Some(("appearance", "theme", themes::THEMES[next].0.into())),
                );
                add(
                    "Text size",
                    format!("{} px", a.typography.font_size),
                    Some((
                        "typography",
                        "font_size",
                        ((a.typography.font_size as f64 + dir as f64 * 0.5).clamp(6., 128.)).into(),
                    )),
                );
                add(
                    "Line height",
                    format!("{:.2}×", a.typography.line_height),
                    Some((
                        "typography",
                        "line_height",
                        (((a.typography.line_height * 100.).round() as i64 + dir * 5)
                            .clamp(100, 140) as f64
                            / 100.)
                            .into(),
                    )),
                );
                let cursors = ["bar", "block", "underline"];
                let pos = cursors
                    .iter()
                    .position(|v| *v == a.typography.cursor)
                    .unwrap_or(0);
                add(
                    "Cursor",
                    a.typography.cursor.clone(),
                    Some((
                        "typography",
                        "cursor",
                        cursors[(pos as i64 + dir).rem_euclid(3) as usize].into(),
                    )),
                );
                add(
                    "Always show tabs",
                    flag(a.ws.always),
                    Some(("window", "always_show_tabs", (!a.ws.always).into())),
                );
                add(
                    "Command gutter",
                    flag(a.gutter),
                    Some(("appearance", "command_gutter", (!a.gutter).into())),
                );
                add(
                    "Opacity",
                    format!("{:.0}%", a.background.a * 100.),
                    Some((
                        "window",
                        "opacity",
                        (((a.background.a * 100.).round() as i64 + dir * 5).clamp(5, 100) as f64
                            / 100.)
                            .into(),
                    )),
                );
            }
            1 => {
                for (name, key, v, on) in [
                    ("Feed lift", "feed_lift", &m.feed_lift, "smooth"),
                    ("Keypress", "keypress", &m.keypress, "rise"),
                    ("Erase", "delete_mode", &m.delete_mode, "shatter"),
                    ("Cursor", "cursor_motion", &m.cursor_motion, "ease"),
                    ("Reduce motion", "reduce_motion", &m.reduce_motion, "on"),
                ] {
                    add(name, v.clone(), Some(("motion", key, mode(v, on))));
                }
                add(
                    "Smooth scrolling",
                    flag(a.scroll.smooth),
                    Some(("scroll", "smooth", (!a.scroll.smooth).into())),
                );
                add(
                    "Speed",
                    format!("{} ms", m.duration),
                    Some((
                        "motion",
                        "duration",
                        (m.duration as i64 + 20 * dir).clamp(0, 600).into(),
                    )),
                );
            }
            2 => {
                add(
                    "Input dock",
                    flag(a.shell.input_dock),
                    Some(("shell", "input_dock", (!a.shell.input_dock).into())),
                );
                add(
                    "Shell",
                    if a.shell.command.is_empty() {
                        "$SHELL".into()
                    } else {
                        a.shell.command.clone()
                    },
                    None,
                );
                add(
                    "Scrollback",
                    a.shell.scrollback.to_string(),
                    Some((
                        "shell",
                        "scrollback",
                        (a.shell.scrollback as i64 + dir * 1000)
                            .clamp(0, 50000)
                            .into(),
                    )),
                );
                add(
                    "Git status",
                    flag(a.shell.git_status),
                    Some(("shell", "git_status", (!a.shell.git_status).into())),
                );
                add(
                    "Close on exit",
                    flag(a.close_on_exit),
                    Some(("window", "close_on_exit", (!a.close_on_exit).into())),
                );
                let vals = ["never", "running", "always"];
                let i = vals.iter().position(|v| *v == a.confirm_close).unwrap_or(1);
                add(
                    "Confirm close",
                    a.confirm_close.clone(),
                    Some((
                        "window",
                        "confirm_close",
                        vals[(i as i64 + dir).rem_euclid(3) as usize].into(),
                    )),
                );
            }
            3 => {
                for (name, key) in [
                    ("New tab", "Ctrl+Shift+T"),
                    ("Split right", "Ctrl+Shift+D"),
                    ("Split down", "Ctrl+Shift+E"),
                    ("Next pane", "Ctrl+Shift+Tab"),
                    ("Zoom pane", "Ctrl+Shift+Z"),
                    ("Find", "Ctrl+Shift+F"),
                    ("Command palette", "Ctrl+Shift+P"),
                    ("Settings", "Ctrl+,"),
                    ("Close pane", "Ctrl+Shift+W"),
                ] {
                    add(name, key.into(), None);
                }
            }
            _ => {
                let extent = a.physical_extent();
                add("API", "Vulkan".into(), None);
                add("Window", "Wayland".into(), None);
                add(
                    "Surface",
                    format!("{} × {} px", extent.width, extent.height),
                    None,
                );
                add("Scale", format!("{:.2}×", a.grid().scale), None);
                add("Font", a.typography.family.clone(), None);
            }
        }
        rows
    }
}
impl AppState {
    pub fn settings_key(&mut self, k: Keysym) -> bool {
        if self.settings.is_none() {
            if self.mods.ctrl
                && k == Keysym::comma
                && self.ws.dialog().is_none()
                && self.picker.is_none()
                && self.active.overlay.mode == vt_ui::OverlayMode::None
            {
                self.settings = Some(Settings::default());
                self.invalidate_grid();
                return true;
            }
            return false;
        }
        let mut s = self.settings.take().unwrap();
        let dir = if matches!(k, Keysym::Left | Keysym::Up | Keysym::ISO_Left_Tab) {
            -1
        } else {
            1
        };
        match k {
            Keysym::Escape => {
                self.invalidate_grid();
                return true;
            }
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                s.group = (s.group as i64 + dir).rem_euclid(GROUPS.len() as i64) as usize;
                s.index = 0;
            }
            Keysym::Up | Keysym::Down => {
                s.index =
                    (s.index as i64 + dir).rem_euclid(s.options(self, dir).len() as i64) as usize
            }
            Keysym::Left | Keysym::Right | Keysym::Return => {
                if let Some((group, key, value)) = s.options(self, dir).remove(s.index).change {
                    s.failed = config_path().is_none_or(|path| {
                        themes::write_setting(&path, group, key, value).is_err()
                    });
                }
            }
            _ => {}
        }
        self.settings = Some(s);
        self.invalidate_grid();
        true
    }
    pub fn settings_click(&mut self, x: i32, y: i32) {
        let l = self.settings.as_ref().unwrap().layout(self);
        let (x, y) = (x - l.x, y - l.y);
        if x < 0 || y < 0 || x >= l.w || y >= l.h || (x >= l.w - 54 && y < 44) {
            self.settings_key(Keysym::Escape);
            return;
        }
        let len = self.settings.as_ref().unwrap().options(self, 1).len();
        let s = self.settings.as_mut().unwrap();
        if y >= 50 && x < l.side {
            let group = ((y - 50) / nav_height(l.h)) as usize;
            if group < GROUPS.len() {
                s.group = group;
                s.index = 0;
            }
        } else if y >= 54 && x >= l.side {
            let i = ((y - 54) / 40) as usize;
            if i < l.rows && l.first + i < len {
                s.index = l.first + i;
                let start = l.w - (l.w - l.side - 24).clamp(70, 196) - 12;
                if x >= start {
                    self.settings_key(if x < start + 32 {
                        Keysym::Left
                    } else {
                        Keysym::Right
                    });
                }
            }
        }
        self.invalidate_grid();
    }
}
pub fn nav_height(h: i32) -> i32 {
    ((h - 56) / 5).clamp(1, 38)
}
