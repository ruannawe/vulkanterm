//! Window controls and transient panels use logical Wayland coordinates.
//! The terminal font and its cell grid are independent of the interface font.
use crate::{
    grid::{rgb, Grid},
    themes, AppState,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use vt_atlas::{AtlasError, Cell, TextBatch};
use vt_ui::OverlayMode;
type Color = [u8; 3];
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t).round() as u8)
}
fn fit(text: &str, px: i32) -> String {
    let mut left = px.max(0) / 8;
    let mut out = String::new();
    for c in text
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
    {
        left -= c.width().unwrap_or(1) as i32;
        if left < 0 {
            if out.pop().is_some() {
                out.push('…')
            }
            break;
        }
        out.push(c);
    }
    out
}
fn footer_path(path: &str, cols: usize) -> (String, String) {
    if cols == 0 {
        return Default::default();
    }
    let path = path.trim_end_matches('/');
    if path.is_empty() {
        return (String::new(), "/".into());
    }
    let start = path.rfind('/').map_or(0, |i| i + 1);
    if path.width() <= cols {
        return (path[..start].into(), path[start..].into());
    }
    let prefix = if path.starts_with("~/") && cols > 2 {
        "~…"
    } else {
        "…"
    };
    let mut left = cols - prefix.width();
    let mut cut = path.len();
    for (i, c) in path.char_indices().rev() {
        let Some(rest) = left.checked_sub(c.width().unwrap_or(1)) else {
            break;
        };
        left = rest;
        cut = i;
    }
    let split = start.max(cut);
    (
        format!("{prefix}{}", &path[cut..split]),
        path[split..].into(),
    )
}

#[test]
fn footer_keeps_the_directory_and_respects_wide_cells() {
    for (path, cols, parent, name) in [
        ("~", 4, "", "~"),
        ("/", 3, "", "/"),
        ("~/prj", 5, "~/", "prj"),
        ("~/projects/界面", 6, "~…", "界面"),
        ("/var/log", 4, "…", "log"),
        ("~/abc", 0, "", ""),
        ("/tmp", 1, "…", ""),
    ] {
        assert_eq!(footer_path(path, cols), (parent.into(), name.into()));
    }
}

struct Ui<'a> {
    batch: &'a mut TextBatch,
    input: Option<crate::ime::Rect>,
    labels: Vec<(String, i32, i32, Color)>,
    scale: f32,
    fg: Color,
    dim: Color,
    line: Color,
    accent: Color,
    panel: Color,
}
impl Ui<'_> {
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    fn rect(&mut self, [x, y, w, h]: [i32; 4], radius: i32, c: Color, alpha: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        let size = |n: i32| n.clamp(1, 65535) as u16;
        self.batch.panel(
            (self.px(x), self.px(y)),
            (
                size(self.px(x + w) - self.px(x)),
                size(self.px(y + h) - self.px(y)),
            ),
            self.px(radius) as u16,
            c,
            alpha,
        )
    }
    fn text(&mut self, x: i32, center: i32, w: i32, text: &str, c: Color) {
        let label = fit(text, w);
        if !label.is_empty() {
            self.labels.push((
                label,
                self.px(x),
                self.px(center) - ((13. * self.scale * 1.4).ceil() as i32 / 2),
                c,
            ));
        }
    }
    fn field(&mut self, x: i32, y: i32, width: i32, text: &str, preview: &crate::ime::Preedit) {
        let reserve = (8 * preview.text.width() as i32 + 8).min(width);
        let mut available = width - reserve;
        let start = text
            .char_indices()
            .rev()
            .find_map(|(i, c)| {
                available -= 8 * c.width().unwrap_or(1) as i32;
                (available < 0).then_some(i + c.len_utf8())
            })
            .unwrap_or(0);
        let visible = &text[start..];
        self.text(x, y, width, visible, self.fg);
        let end = x + 8 * visible.width() as i32;
        self.input = Some([end, y - 10, 8, 20]);
        if preview.text.is_empty() {
            self.text(end, y, 8, "▏", self.fg);
        }
    }
    fn preedit(
        &mut self,
        [x, y, _, height]: crate::ime::Rect,
        preview: &crate::ime::Preedit,
        w: i32,
        h: i32,
    ) {
        let width = (preview.text.width() as i32 * 8 + 4).min(w).max(4);
        let x = x.min(w - width).max(0);
        let y = (y + height / 2 - 10).min(h - 20).max(0);
        self.rect([x, y, width, 20], 0, self.panel, 255);
        if let Some((a, b)) = preview.cursor {
            let pos = |col: usize| (2 + col as i32 * 8).min(width - 2);
            self.rect(
                [
                    x + pos(a.min(b)),
                    y + 1,
                    (pos(a.max(b)) - pos(a.min(b))).max(1),
                    17,
                ],
                0,
                self.accent,
                if a == b { 255 } else { 90 },
            );
        }
        self.text(x + 2, y + 10, width - 4, &preview.text, self.fg);
        self.rect([x, y + 19, width, 1], 0, self.accent, 255);
    }
    fn card(&mut self, [x, y, w, h]: [i32; 4]) {
        for i in (1..=6).rev() {
            self.rect([x - i, y + 3 - i, w + i * 2, h + i * 2], 12 + i, [0; 3], 17);
        }
        self.rect([x, y, w, h], 12, self.line, 255);
        self.rect([x + 1, y + 1, w - 2, h - 2], 11, self.panel, 255);
    }
    fn preferences(&mut self, app: &AppState, s: &crate::settings::Settings) {
        use crate::settings::{nav_height, Layout, GROUPS};
        let layout = s.layout(app);
        let Layout {
            x,
            y,
            w,
            h,
            side,
            first,
            rows,
        } = layout;
        self.labels.clear();
        self.rect(
            [0, 0, app.logical_width as i32, app.logical_height as i32],
            0,
            [0; 3],
            158,
        );
        self.card([x, y, w, h]);
        self.rect(
            [x + side, y + 1, w - side - 1, h - 2],
            11,
            mix(self.panel, self.fg, 0.018),
            255,
        );
        self.rect([x + side, y, 1, h], 0, self.line, 255);
        self.text(x + 14, y + 24, side - 20, "Settings", self.fg);
        self.text(
            x + side + 16,
            y + 24,
            w - side - 80,
            GROUPS[s.group],
            self.fg,
        );
        self.text(x + w - 44, y + 24, 40, "Esc", self.dim);
        let pitch = nav_height(h);
        for (i, name) in GROUPS.iter().enumerate() {
            let top = y + 50 + pitch * i as i32;
            if s.group == i {
                self.rect(
                    [x + 7, top, side - 14, pitch - 3],
                    7,
                    mix(self.panel, self.fg, 0.08),
                    255,
                );
                self.rect([x + 9, top + 6, 3, pitch - 15], 1, self.accent, 255);
            }
            self.text(
                x + 18,
                top + pitch / 2,
                side - 24,
                name,
                if i == s.group { self.accent } else { self.dim },
            );
        }
        let span = (w - side - 24).clamp(70, 196);
        for (i, row) in s.options(app, 1).iter().enumerate().skip(first).take(rows) {
            if s.group == 1 && layout.has_chips() {
                let top = y + layout.row_top(i);
                let center = top + 20;
                if i == s.index {
                    self.rect(
                        [
                            x + side + 6,
                            top,
                            w - side - 12,
                            layout.row_top(i + 1) - layout.row_top(i) - 1,
                        ],
                        6,
                        mix(self.panel, self.accent, 0.075),
                        255,
                    );
                }
                self.text(
                    x + side + 16,
                    center,
                    138,
                    row.name,
                    if i == s.index { self.accent } else { self.fg },
                );
                if let Some((_, key, _)) = &row.change {
                    if *key == "duration" {
                        let start = x + side + 155;
                        let width = w - side - 245;
                        let progress = width * app.motion.duration as i32 / 600;
                        self.rect([start, center - 2, width, 4], 2, self.line, 255);
                        if progress > 0 {
                            self.rect([start, center - 2, progress, 4], 2, self.accent, 255);
                        }
                        self.rect([start + progress - 5, center - 5, 10, 10], 5, self.fg, 255);
                        self.text(x + w - 76, center, 68, &row.label, self.fg);
                    }
                    for c in layout.chips(i, key) {
                        let active = row.label == c.value;
                        let color = if active { self.accent } else { self.dim };
                        self.rect(
                            [x + c.x, y + c.y, c.width, 22],
                            6,
                            mix(self.panel, color, if active { 0.18 } else { 0.08 }),
                            255,
                        );
                        self.text(x + c.x + 7, y + c.y + 11, c.width - 12, c.value, color);
                    }
                }
                continue;
            }
            let top = y + 54 + (i - first) as i32 * 40;
            let selected = i == s.index;
            let narrow = w - side < 410;
            let left = x + w - span - 12;
            if selected {
                self.rect(
                    [x + side + 6, top, w - side - 12, 39],
                    6,
                    mix(self.panel, self.accent, 0.08),
                    255,
                );
            }
            self.text(
                x + side + 16,
                top + if narrow { 10 } else { 20 },
                if narrow {
                    w - side - 32
                } else {
                    w - side - span - 40
                },
                row.name,
                self.fg,
            );
            let cy = top + if narrow { 29 } else { 20 };
            if row.change.is_some() {
                let col = if selected { self.accent } else { self.dim };
                self.rect(
                    [left, cy - 10, span, 20],
                    5,
                    mix(self.panel, col, 0.10),
                    255,
                );
                self.text(left + 8, cy, 16, "‹", col);
                self.text(left + span - 16, cy, 16, "›", col);
            }
            self.text(
                left + 24,
                cy,
                span - 44,
                &row.label,
                if selected { self.accent } else { self.dim },
            );
        }
        self.rect(
            [x + side + 12, y + h - 40, w - side - 24, 1],
            0,
            self.line,
            255,
        );
        self.text(
            x + side + 16,
            y + h - 20,
            w - side - 24,
            if s.failed {
                "Could not save settings.toml"
            } else {
                "Tab  Section    ↑ ↓  Item    ← →  Change and save"
            },
            if s.failed { [230, 107, 86] } else { self.dim },
        );
    }
    fn overlay(&mut self, app: &AppState, w: i32, h: i32) {
        if let Some(menu) = &app.context {
            use crate::context::{Menu, ITEMS};
            let (x, w) = (menu.x, Menu::WIDTH);
            self.card([x, menu.y, w, menu.height()]);
            for (i, (action, name, shortcut)) in ITEMS.into_iter().enumerate() {
                let top = menu.row(i);
                let y = top + menu.pitch / 2;
                if i == 2 || i == 6 {
                    self.rect([x + 10, top - 4, w - 20, 1], 0, self.line, 255);
                }
                let enabled = app.menu_enabled(action);
                if enabled && menu.hover == Some(action) {
                    self.rect(
                        [x + 5, top, w - 10, menu.pitch],
                        6,
                        mix(self.panel, self.accent, 0.18),
                        255,
                    );
                }
                let disabled = mix(self.panel, self.fg, 0.35);
                self.text(
                    x + 14,
                    y,
                    w - 132,
                    name,
                    if enabled { self.fg } else { disabled },
                );
                self.text(
                    x + w - 111,
                    y,
                    106,
                    shortcut,
                    if enabled { self.dim } else { disabled },
                );
            }
            return;
        }
        if let Some(s) = &app.settings {
            self.preferences(app, s);
            return;
        }
        let o = &app.active.overlay;
        let modal = app.ws.dialog().is_some() || o.mode == OverlayMode::CommandPalette;
        if modal {
            self.rect([0, 0, w, h], 0, [0, 0, 0], 116);
        }
        if let Some(s) = app.ws.dialog() {
            let width = (w - 24).min(500);
            let x = (w - width) / 2;
            self.card([x, 54, width, 66]);
            if app.ws.rename.is_some() {
                self.field(x + 18, 87, width - 36, &s, &app.ime.preview);
            } else {
                self.text(x + 18, 87, width - 36, &s, self.fg);
            }
        } else if let Some(p) = &app.picker {
            let width = (w - 28).min(470);
            let x = (w - width) / 2;
            let y = (h / 5).min(84);
            self.card([x, y, width, 138]);
            let name = themes::THEMES[p.index].0.replace('-', " ");
            self.text(x + 18, y + 24, width - 116, &name, self.fg);
            self.text(
                x + width - 80,
                y + 24,
                72,
                &format!("{:02} / 36", p.index + 1),
                self.dim,
            );
            let pitch = (width - 32) / 8;
            for (i, c) in themes::THEMES[p.index].1.iter().enumerate() {
                let left = x + 18 + pitch * i as i32;
                self.rect([left, y + 47, pitch - 5, 38], 6, self.line, 255);
                self.rect([left + 1, y + 48, pitch - 7, 36], 5, themes::color(*c), 255);
            }
            self.text(
                x + 18,
                y + 111,
                width - 32,
                if p.failed {
                    "Could not save theme"
                } else {
                    "← →  Theme     Enter  Save     Esc  Cancel"
                },
                self.dim,
            );
        } else if o.mode == OverlayMode::FindInScrollback {
            let width = (w - 28).min(310);
            let x = w - width - 14;
            let y = app.header_height() + 12;
            self.card([x, y, width, 80]);
            let count = o.counter();
            self.field(x + 15, y + 23, width - 138, &o.query, &app.ime.preview);
            self.text(x + width - 120, y + 23, 110, &count, self.accent);
            self.rect([x + 12, y + 41, width - 24, 1], 0, self.line, 255);
            for (i, (flag, label)) in o.flags().into_iter().zip(["Aa", " .*", " ab "]).enumerate() {
                let left = x + 12 + i as i32 * 40;
                if flag {
                    self.rect(
                        [left, y + 48, 36, 24],
                        5,
                        mix(self.panel, self.accent, 0.15),
                        255,
                    );
                }
                self.text(
                    left + 6,
                    y + 60,
                    34,
                    label,
                    if flag { self.accent } else { self.dim },
                );
            }
            self.text(x + width - 122, y + 60, 112, "↑  ↓    Esc", self.dim);
        } else if o.mode == OverlayMode::CommandPalette {
            let entries: Vec<_> = o.entries().collect();
            let Palette {
                x,
                y,
                width,
                height,
                start,
                n,
            } = Palette::layout(app);
            self.card([x, y, width, height]);
            self.text(x + 19, y + 26, 20, "❯", self.accent);
            if o.query.is_empty() && app.ime.preview.text.is_empty() {
                self.input = Some([x + 43, y + 16, 8, 20]);
                self.text(x + 43, y + 26, width - 110, "Search commands…", self.dim);
            } else {
                self.field(x + 43, y + 26, width - 110, &o.query, &app.ime.preview);
            }
            self.text(x + width - 52, y + 26, 42, "Esc", self.dim);
            self.rect([x + 1, y + 51, width - 2, 1], 0, self.line, 255);
            if entries.is_empty() {
                self.text(x + 22, y + 76, width - 44, "No matching commands", self.dim);
            }
            for (j, action) in entries.iter().enumerate().skip(start).take(n) {
                let top = y + 58 + (j - start) as i32 * 36;
                let selected = j == o.index;
                if selected {
                    self.rect(
                        [x + 8, top, width - 16, 34],
                        7,
                        mix(self.panel, self.accent, 0.13),
                        255,
                    );
                    self.rect([x + 9, top + 7, 3, 20], 2, self.accent, 255);
                }
                let (name, key) = action.split_once("   ").unwrap_or((action, ""));
                self.text(
                    x + 23,
                    top + 17,
                    width - 150,
                    name,
                    if selected { self.accent } else { self.fg },
                );
                if !key.is_empty() && width > 320 {
                    self.text(x + width - 124, top + 17, 116, key, self.dim);
                }
            }
            self.text(
                x + 20,
                y + height - 17,
                width - 40,
                &format!("{} actions     ↑ ↓  Navigate     Enter  Run", entries.len()),
                self.dim,
            );
        }
    }
}

struct Palette {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    start: usize,
    n: usize,
}
impl Palette {
    fn layout(app: &AppState) -> Self {
        let o = &app.active.overlay;
        let (w, h) = (app.logical_width as i32, app.logical_height as i32);
        let width = (w - 40).min(640);
        let x = (w - width) / 2;
        let y = (h / 6).min(72);
        let n = ((h - y - 126) / 36).clamp(1, 9) as usize;
        let start = (o.index + 1).saturating_sub(n);
        let rows = n.min(o.entries().count().max(1)) as i32;
        Self {
            x,
            y,
            width,
            height: rows * 36 + 96,
            start,
            n,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Frame {
    client: bool,
    pub maximized: bool,
    minimize: bool,
    maximize: bool,
}
impl Frame {
    #[cfg(feature = "e2e")]
    pub fn client_preview() -> Self {
        Self {
            client: true,
            minimize: true,
            maximize: true,
            maximized: false,
        }
    }

    pub fn from_configure(c: &smithay_client_toolkit::shell::xdg::window::WindowConfigure) -> Self {
        use smithay_client_toolkit::{
            reexports::csd_frame::WindowManagerCapabilities as Caps,
            shell::xdg::window::DecorationMode,
        };
        Self {
            client: c.decoration_mode == DecorationMode::Client && !c.is_fullscreen(),
            maximized: c.is_maximized(),
            minimize: c.capabilities.contains(Caps::MINIMIZE),
            maximize: c.capabilities.contains(Caps::MAXIMIZE),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    New,
    Commands,
    Settings,
    Minimize,
    Maximize,
    Close,
}
const START: i32 = 8;
const BUTTON: i32 = 34;
struct Tabs {
    first: usize,
    count: usize,
    width: i32,
    buttons: Vec<(Button, i32)>,
    right: i32,
}
impl Tabs {
    fn layout(app: &AppState) -> Self {
        Self::new(
            app.logical_width as i32,
            app.frame,
            if app.ws.bar() { app.ws.tab_count() } else { 0 },
            app.ws.current_tab(),
        )
    }
    fn new(w: i32, frame: Frame, total: usize, active: usize) -> Self {
        let mut right = w - 6;
        let mut buttons = Vec::with_capacity(6);
        if frame.client {
            for (id, visible) in [
                (Button::Close, true),
                (Button::Maximize, frame.maximize),
                (Button::Minimize, frame.minimize),
            ] {
                if visible {
                    right -= BUTTON;
                    buttons.push((id, right));
                }
            }
            right -= 10;
        }
        for id in [Button::Settings, Button::Commands] {
            right -= BUTTON;
            buttons.push((id, right));
        }
        let room = (right - START - BUTTON - 4).max(1);
        let count = total.min((room / 120).max(1) as usize);
        let width = (room / count.max(1) as i32).min(180);
        let first = (active + 1).saturating_sub(count);
        buttons.push((Button::New, START + count as i32 * width));
        Self {
            first,
            count,
            width,
            buttons,
            right,
        }
    }
    fn button(&self, x: i32) -> Option<Button> {
        self.buttons
            .iter()
            .find(|(_, l)| (*l..*l + BUTTON).contains(&x))
            .map(|(b, _)| *b)
    }
}
impl Ui<'_> {
    fn button(&mut self, id: Button, x: i32, y: i32, hover: bool, top: Color, maximized: bool) {
        let bg = if hover {
            mix(
                top,
                if id == Button::Close {
                    [220, 65, 65]
                } else {
                    self.fg
                },
                if id == Button::Close { 0.85 } else { 0.12 },
            )
        } else {
            top
        };
        if hover {
            self.rect([x - 15, y - 14, 30, 28], 7, bg, 255);
        }
        let ink = if hover && id == Button::Close {
            [255; 3]
        } else if hover || id == Button::Settings {
            self.fg
        } else {
            self.dim
        };
        match id {
            Button::New => {
                self.rect([x - 7, y - 1, 14, 2], 1, ink, 255);
                self.rect([x - 1, y - 7, 2, 14], 1, ink, 255);
            }
            Button::Commands => {
                for offset in [-6, 0, 6] {
                    self.rect([x + offset - 2, y - 2, 4, 4], 2, ink, 255);
                }
            }
            Button::Settings => {
                // Fixed logical geometry keeps the icon independent of font fallback.
                for (dx, dy) in [
                    (0, -8),
                    (6, -6),
                    (8, 0),
                    (6, 6),
                    (0, 8),
                    (-6, 6),
                    (-8, 0),
                    (-6, -6),
                ] {
                    self.rect([x + dx - 2, y + dy - 2, 4, 4], 1, ink, 255);
                }
                self.rect([x - 8, y - 8, 16, 16], 8, ink, 255);
                self.rect([x - 6, y - 6, 12, 12], 6, bg, 255);
                self.rect([x - 4, y - 4, 8, 8], 4, ink, 255);
                self.rect([x - 2, y - 2, 4, 4], 2, bg, 255);
            }
            Button::Minimize => self.rect([x - 6, y + 4, 12, 2], 1, ink, 255),
            Button::Maximize => {
                let d = if maximized { 2 } else { 0 };
                for off in [d, -d] {
                    self.rect([x - 6 + off, y - 6 - off, 12, 12], 2, ink, 255);
                    self.rect([x - 4 + off, y - 4 - off, 8, 8], 1, bg, 255);
                    if !maximized {
                        break;
                    }
                }
            }
            Button::Close => {
                for d in -5..=5 {
                    self.rect([x + d - 1, y + d - 1, 2, 2], 1, ink, 255);
                    self.rect([x + d - 1, y - d - 1, 2, 2], 1, ink, 255);
                }
            }
        }
    }
}
impl AppState {
    pub fn header_height(&self) -> i32 {
        if self.ws.bar() {
            45
        } else {
            34
        }
    }
    pub fn click_overlay(&mut self, x: i32, y: i32) {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        let (key, alt) = match self.active.overlay.mode {
            OverlayMode::None => return,
            OverlayMode::CommandPalette => {
                let p = Palette::layout(self);
                let (dx, dy) = (x - p.x, y - p.y);
                if !(0..p.width).contains(&dx)
                    || !(0..p.height).contains(&dy)
                    || (dy < 52 && dx >= p.width - 60)
                {
                    (Keysym::Escape, false)
                } else if dy >= 58 && dy < p.height - 38 {
                    let index = p.start + ((dy - 58) / 36) as usize;
                    if index >= self.active.overlay.entries().count() {
                        return;
                    }
                    self.active.overlay.index = index;
                    (Keysym::Return, false)
                } else {
                    return;
                }
            }
            OverlayMode::FindInScrollback => {
                let right = self.logical_width as i32 - 14;
                let left = right - (right - 14).min(310);
                let dy = y - self.header_height() - 12;
                if !(left..right).contains(&x) || !(0..80).contains(&dy) {
                    (Keysym::Escape, false)
                } else if !(43..77).contains(&dy) {
                    return;
                } else if (left + 10..left + 130).contains(&x) {
                    (
                        [Keysym::c, Keysym::r, Keysym::w][((x - left - 10) / 40) as usize],
                        true,
                    )
                } else {
                    match right - x {
                        101..=130 => (Keysym::Up, false),
                        74..=100 => (Keysym::Down, false),
                        15..=65 => (Keysym::Escape, false),
                        _ => return,
                    }
                }
            }
        };
        self.overlay_input(key, None, alt, false);
    }
    pub fn header_button(&self, x: i32) -> Option<Button> {
        Tabs::layout(self).button(x)
    }
    #[cfg(feature = "e2e")]
    pub fn button_center(&self, id: Button) -> f64 {
        (Tabs::layout(self)
            .buttons
            .iter()
            .find(|(btn, _)| *btn == id)
            .unwrap()
            .1
            + BUTTON / 2) as f64
    }
    pub fn click_header(&mut self, x: i32, serial: u32) {
        let tabs = Tabs::layout(self);
        match tabs.button(x) {
            Some(Button::Close) => self.request_exit(),
            Some(Button::Minimize) => self.window.set_minimized(),
            Some(Button::Maximize) => self.toggle_maximized(),
            Some(Button::Settings) => {
                self.settings = Some(Default::default());
                self.invalidate_grid();
            }
            Some(Button::Commands) => self.show_overlay(OverlayMode::CommandPalette),
            Some(Button::New) => self.open_pane(None),
            None if (START..START + tabs.count as i32 * tabs.width).contains(&x) => {
                self.focus_tab(tabs.first + ((x - START) / tabs.width) as usize)
            }
            None => {
                if let Some((seat, _)) = &self.pointer {
                    self.window.move_(seat, serial)
                }
            }
        }
    }
    pub fn paint_chrome(&mut self, grid: Grid, batch: &mut TextBatch) -> Result<(), AtlasError> {
        let bg = rgb(self.background);
        let fg = rgb(self.foreground);
        let theme = self.theme();
        let role = |idx: usize, fallback| {
            theme.map_or(fallback, |i| themes::color(themes::THEMES[i].1[idx]))
        };
        let mut ui = Ui {
            batch,
            labels: vec![],
            input: None,
            scale: grid.scale,
            fg,
            dim: mix(bg, fg, 0.68),
            line: mix(bg, fg, 0.15),
            accent: role(3, [255, 180, 110]),
            panel: mix(bg, fg, 0.08),
        };
        let w = self.logical_width as i32;
        let h = self.logical_height as i32;
        let header = self.header_height();
        let top = mix(bg, fg, 0.045);
        ui.rect([0, 0, w, header], 0, top, 255);
        ui.rect([0, header - 1, w, 1], 0, ui.line, 255);
        let tabs = Tabs::layout(self);
        if tabs.count == 0 && self.frame.client {
            let status = self.active.session.as_ref().unwrap().display_status();
            let title = if status.title.is_empty() {
                &self.title
            } else {
                &status.title
            };
            let room = tabs.right - START - BUTTON - 16;
            let label = fit(title, room);
            let x = ((w - label.chars().count() as i32 * 8) / 2)
                .min(tabs.right - 8 - label.chars().count() as i32 * 8);
            ui.text(x, header / 2, room, &label, ui.dim);
        }
        let slide = self
            .tab_slide
            .sample(&self.motion, std::time::Instant::now());
        for j in 0..tabs.count {
            let i = tabs.first + j;
            let (pane_id, name, activity) = self.ws.tab_info(i);
            let active = i == self.ws.current_tab();
            let left = START + j as i32 * tabs.width;
            let width = tabs.width - 3;
            if active {
                let fill = mix(bg, fg, 0.105);
                ui.rect([left, 10, width, 35], 10, fill, 255);
                ui.rect([left, 30, width, 14], 0, fill, 255);
                ui.rect([left + slide, 43, width, 2], 0, ui.accent, 255);
            }
            let color = if active {
                ui.accent
            } else if activity {
                role(7, [143, 168, 150])
            } else {
                ui.dim
            };
            ui.rect([left + 14, 24, 6, 6], 3, color, 255);
            let tab_pane = if pane_id == self.ws.id() {
                &self.active
            } else {
                &self.ws.hidden[&pane_id]
            };
            let tab_status = tab_pane.session.as_ref().unwrap().display_status();
            let fallback = if !tab_status.title.is_empty() {
                tab_status.title.clone()
            } else {
                std::path::Path::new(&tab_status.directory)
                    .file_name()
                    .map_or_else(
                        || format!("Shell {}", i + 1),
                        |n| n.to_string_lossy().into_owned(),
                    )
            };
            ui.text(
                left + 30,
                27,
                width - 39,
                if name.is_empty() { &fallback } else { name },
                if active { fg } else { ui.dim },
            );
        }
        let cy = header / 2;
        for &(id, left) in &tabs.buttons {
            if id == Button::Settings && self.frame.client {
                ui.rect([left + BUTTON + 5, cy - 8, 1, 16], 0, ui.line, 255);
            }
            ui.button(
                id,
                left + BUTTON / 2,
                cy,
                self.header_hover == Some(id),
                top,
                self.frame.maximized,
            );
        }
        let now = std::time::Instant::now();
        let pixels = self.window_pixels();
        self.footer_active = false;
        for (id, raw) in self.ws.layout(grid.area()) {
            let focused = id == self.ws.id();
            let pane = if focused {
                &mut self.active
            } else {
                self.ws.hidden.get_mut(&id).unwrap()
            };
            let s = pane.session.as_ref().unwrap();
            let status = s.display_status();
            let view = grid.view(raw, s, pixels);
            let logical = |n: i32| (n as f32 / grid.scale).round() as i32;
            let [left, _, end, h] = view.bounds.map(logical);
            let w = end - left;
            let dim = ui.dim;
            if !focused {
                ui.dim = mix(bg, fg, 0.38);
            }
            for r in 0..view.area.h {
                if let Some((ok, ms)) = s.display_screen().prompt_result(r) {
                    if ms >= 1000
                        && view.area.w > 16
                        && (view.area.w - 14..view.area.w).all(|c| {
                            s.display_screen()
                                .cell(r, c)
                                .is_none_or(|cell| !cell.has_contents())
                        })
                    {
                        let y = logical(view.origin(r, 0).1 + view.pitch / 2);
                        ui.text(
                            end - 105,
                            y,
                            96,
                            &format!("{} {:.1}s", if ok { "✓" } else { "×" }, ms as f32 / 1000.),
                            ui.dim,
                        );
                    }
                }
            }
            let footer = h - crate::grid::FOOTER;
            let baseline = footer + crate::grid::FOOTER / 2;
            ui.rect(
                [left, footer, w, crate::grid::FOOTER],
                0,
                mix(bg, [0; 3], 0.16),
                255,
            );
            ui.rect([left, footer, w, 1], 0, ui.line, 255);
            if left > 0 {
                ui.rect(
                    [left, footer, 1, crate::grid::FOOTER],
                    0,
                    mix(bg, fg, 0.08),
                    255,
                );
            }
            let mut path = if status.directory.is_empty() {
                self.start_dir.clone()
            } else {
                status.directory.clone()
            };
            if let Some(home) = std::env::var_os("HOME") {
                if let Ok(tail) = std::path::Path::new(&path).strip_prefix(home) {
                    path = if tail.as_os_str().is_empty() {
                        "~".into()
                    } else {
                        std::path::Path::new("~")
                            .join(tail)
                            .to_string_lossy()
                            .into_owned()
                    };
                }
            }
            let screen = s.display_screen();
            let message = if pane.exited {
                "Session ended · Ctrl+Shift+W".into()
            } else if screen.scrollback() > 0 {
                format!("↑ {}", screen.scrollback())
            } else if let Some(n) = status.progress {
                format!("{n}%")
            } else if !status.notice.is_empty() {
                status.notice.clone()
            } else if !status.command.is_empty() && view.dock.is_none() {
                status.command.clone()
            } else if view.dock.is_some() {
                String::new()
            } else {
                format!("{} × {}", screen.size().1, screen.size().0)
            };
            let message = fit(&message, w / 2);
            let right = w - 16 - message.chars().count() as i32 * 8;
            if let Some(link) = self.hover.as_ref().filter(|l| l.pane == id) {
                ui.text(left + 16, baseline, w - 32, &link.url, ui.accent);
            } else {
                let budget = (right - 38).max(0);
                let path_w = if pane.repo.is_empty() {
                    budget
                } else {
                    budget / 2
                };
                let (parent, name) = footer_path(&path, (path_w / 8) as usize);
                let path_t = pane.footer.path.sample(&path, 320., &self.motion, now);
                let repo_t = pane.footer.repo.sample(&pane.repo, 380., &self.motion, now);
                let msg_t = pane
                    .footer
                    .message
                    .sample(&message, 380., &self.motion, now);
                self.footer_active |= path_t < 1. || repo_t < 1. || msg_t < 1.;
                let start = left + 18 - ((1. - path_t) * 10.).round() as i32;
                let name_x = start + parent.width() as i32 * 8;
                ui.text(
                    start,
                    baseline,
                    path_w,
                    &parent,
                    mix(bg, fg, path_t * if focused { 0.40 } else { 0.26 }),
                );
                ui.text(
                    name_x,
                    baseline,
                    path_w,
                    &name,
                    mix(bg, fg, path_t * if focused { 0.76 } else { 0.50 }),
                );
                if !pane.repo.is_empty() {
                    let x = name_x + name.width() as i32 * 8 + 14;
                    ui.rect([x, baseline - 6, 1, 12], 0, ui.line, 255);
                    ui.text(
                        x + 14,
                        baseline + ((1. - repo_t) * 6.).round() as i32,
                        left + right - x - 22,
                        &pane.repo,
                        mix(bg, role(7, [143, 168, 150]), repo_t),
                    );
                }
                if msg_t < 1. {
                    let old = pane.footer.message.previous();
                    let width = (old.width() as i32 * 8).min(w - right - 16);
                    ui.text(
                        left + w - 16 - width,
                        baseline - (msg_t * 7.).round() as i32,
                        width,
                        old,
                        mix(bg, ui.dim, 1. - msg_t),
                    );
                }
                ui.text(
                    left + right,
                    baseline + ((1. - msg_t) * 7.).round() as i32,
                    w - right,
                    &message,
                    mix(
                        bg,
                        if message.starts_with("Exit 0") {
                            role(7, [143, 168, 150])
                        } else if message.starts_with("Exit ") {
                            role(6, [212, 130, 111])
                        } else {
                            ui.dim
                        },
                        msg_t,
                    ),
                );
            }
            ui.dim = dim;
        }
        ui.overlay(self, w, h);
        if let Some(rect) = ui.input {
            self.ime.rect = Some(rect);
        }
        if let Some(rect) = self.ime.rect.filter(|_| !self.ime.preview.text.is_empty()) {
            ui.preedit(rect, &self.ime.preview, w, h);
        }
        let layer = self.engine.layout_cells(
            ui.labels.iter().map(|(text, x, y, c)| Cell {
                motion: Default::default(),
                text,
                x: *x,
                y: *y,
                tint: Some(*c),
            }),
            "monospace",
            13. * grid.scale,
        )?;
        ui.batch.append_layer(layer);
        Ok(())
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    #[test]
    fn controls_fit_in_both_decoration_modes() {
        for client in [false, true] {
            for w in [320, 800, 1600] {
                for n in [0, 1, 2, 32] {
                    let layout = Tabs::new(
                        w,
                        Frame {
                            client,
                            minimize: true,
                            maximize: true,
                            maximized: false,
                        },
                        n,
                        n.saturating_sub(1),
                    );
                    assert_eq!(
                        layout.button(w - 23),
                        Some(if client {
                            Button::Close
                        } else {
                            Button::Settings
                        })
                    );
                    for &(id, left) in &layout.buttons {
                        assert!(
                            left >= START + layout.count as i32 * layout.width
                                && left + BUTTON <= w
                        );
                        for x in left..left + BUTTON {
                            assert_eq!(layout.button(x), Some(id));
                        }
                    }
                }
            }
        }
    }
}
