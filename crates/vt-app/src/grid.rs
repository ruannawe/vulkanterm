use crate::{themes, workspace::Area, AppState};
use vt_shell::Session;
pub const FOOTER: i32 = 34;

#[derive(Clone, Copy)]
pub struct View {
    pub area: Area,
    pub integrated: bool,
    pub bounds: [i32; 4],
    pub dock: Option<u16>,
    pub rule: i32,
    pub first: i32,
    pub input_y: i32,
    pub left: i32,
    pub pitch: i32,
    pub cell: i32,
}
impl View {
    pub fn origin(self, r: u16, c: u16) -> (i32, i32) {
        (
            self.left + c as i32 * self.cell,
            if self.dock == Some(r) {
                self.input_y
            } else {
                self.first + r as i32 * self.pitch
            },
        )
    }
    pub fn input(self, s: &vt_shell::Screen, r: u16) -> Option<u16> {
        if !self.integrated || !s.is_prompt(r) {
            return None;
        }
        let start = s.input_start(r)?;
        if start >= self.area.w || s.row_wrapped(r) {
            return None;
        }
        // An empty PS1 still needs room for the chevron and a space.
        if start < 2
            && (self.area.w < 4
                || (self.area.w - 2..self.area.w)
                    .any(|c| s.cell(r, c).is_some_and(|v| v.has_contents()))
                || (s.cursor_position().0 == r && s.cursor_position().1 >= self.area.w - 2))
        {
            return None;
        }
        Some(start)
    }
    pub fn shift(self, s: &vt_shell::Screen, r: u16) -> i32 {
        self.input(s, r).map_or(0, |start| start as i32 - 2)
    }
    pub fn display(self, s: &vt_shell::Screen, r: u16, c: u16) -> (i32, i32) {
        self.origin(r, (c as i32 - self.shift(s, r)).max(0) as u16)
    }
    pub fn hit(self, y: i32) -> u16 {
        if let Some(r) = self.dock {
            if y >= self.rule {
                return r;
            }
            return ((y - self.first) / self.pitch).clamp(0, r.saturating_sub(1) as i32) as u16;
        }
        ((y - self.first) / self.pitch).clamp(0, self.area.h as i32 - 1) as u16
    }
}
use vt_atlas::{Cell, TextBatch};
use vt_gpu::RgbaColor;
use vt_shell::Color;

pub(crate) fn rgb(c: RgbaColor) -> [u8; 3] {
    [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
}

impl AppState {
    pub fn terminal_palette(&self) -> vt_shell::Palette {
        const ANSI: [u32; 16] = [
            0x171b24, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xd8dee9,
            0x596375, 0xff8088, 0xbae8a1, 0xffdf94, 0x92caff, 0xdfa6d8, 0x9eeef0, 0xffffff,
        ];
        let theme = self.theme();
        let foreground = rgb(self.foreground);
        vt_shell::Palette {
            foreground,
            background: rgb(self.background),
            cursor: if self.typography.cursor == "block" {
                foreground
            } else {
                theme.map_or(foreground, |i| themes::color(themes::THEMES[i].1[3]))
            },
            ansi: std::array::from_fn(|n| {
                theme.map_or_else(|| themes::color(ANSI[n]), |i| themes::ansi(i, n as u8))
            }),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Grid {
    pub rows: u16,
    pub cols: u16,
    width: u16,
    height: u16,
    padding: i32,
    top: i32,
    pixels: f32,
    pub scale: f32,
    dock_enabled: bool,
}

impl Grid {
    pub fn view(self, mut a: Area, s: &Session, extent: (i32, i32)) -> View {
        let px = |n: f32| (n * self.scale).round() as i32;
        let (cw, ch) = (self.width as i32, self.height as i32);
        let left = self.padding + a.x as i32 * cw;
        let top = self.top + a.y as i32 * ch;
        let x = if a.x == 0 { 0 } else { left - cw / 2 };
        let y = if a.y == 0 {
            self.top - px(10.)
        } else {
            top - ch / 2
        };
        let right = if a.x + a.w == self.cols {
            extent.0
        } else {
            left + a.w as i32 * cw + cw - cw / 2
        };
        let bottom = if a.y + a.h == self.rows {
            extent.1
        } else {
            top + a.h as i32 * ch + ch - ch / 2
        };
        let screen = s.display_screen();
        let integrated = self.dock_enabled
            && s.display_status().prompts > 0
            && !screen.alternate_screen()
            && screen.mouse_protocol_mode() == vt_shell::MouseProtocolMode::None;
        let footer = bottom - px(FOOTER as f32);
        let rule = footer - (px(48.)).max(ch + px(10.));
        let has_room = integrated && rule - top >= ch;
        // Use the same inset at inner pane edges as at the window border.
        let left = if has_room && a.x > 0 && a.w >= 8 {
            let inset = (self.padding - cw / 2).max(0);
            a.w = a.w.saturating_sub(((inset + cw - 1) / cw) as u16).max(2);
            left + inset
        } else {
            left
        };
        let reserve = if has_room { rule + ch - px(4.) } else { footer };
        a.h = a.h.min(((reserve - top) / ch).max(1) as u16);
        let r = screen.cursor_position().0;
        let editing = has_room && s.display_status().editing && !s.display_status().continuation;
        let dock = (editing
            && screen.scrollback() == 0
            && r < a.h
            && screen.is_prompt(r)
            && !screen.row_wrapped(r)
            && (r + 1..a.h).all(|row| {
                (0..a.w).all(|c| screen.cell(row, c).is_none_or(|cell| !cell.has_contents()))
            }))
        .then_some(r);
        let dock = if editing && screen.scrollback() > 0 && screen.live_input().is_some() {
            Some(a.h - 1)
        } else {
            dock
        };
        let first = dock.map_or(top, |row| rule - px(4.) - row as i32 * ch);
        View {
            area: a,
            integrated: has_room,
            bounds: [x, y, right, bottom],
            dock,
            rule,
            first,
            input_y: rule + (footer - rule - ch) / 2,
            left,
            pitch: ch,
            cell: cw,
        }
    }
    pub fn area(self) -> crate::workspace::Area {
        crate::workspace::Area {
            x: 0,
            y: 0,
            w: self.cols,
            h: self.rows,
        }
    }
    pub fn relative_pixels(self, area: crate::workspace::Area, pos: (f64, f64)) -> (u16, u16) {
        let pixel = |v: f64, base: u16, pitch: u16, count: u16| {
            ((v * self.scale as f64 - self.padding as f64 - base as f64 * pitch as f64).floor()
                as u16)
                .saturating_add(1)
                .min(count.saturating_mul(pitch))
        };
        (
            pixel(pos.0, area.x, self.width, area.w),
            pixel(
                pos.1 - (self.top - self.padding) as f64 / self.scale as f64,
                area.y,
                self.height,
                area.h,
            ),
        )
    }
    pub fn hit(self, (x, y): (f64, f64)) -> (u16, u16) {
        let axis = |pos: f64, pitch: u16, count: u16| {
            let pixel = pos * self.scale as f64 - self.padding as f64;
            ((pixel / pitch as f64).floor() as u16).min(count - 1)
        };
        (
            axis(
                y - (self.top - self.padding) as f64 / self.scale as f64,
                self.height,
                self.rows,
            ),
            axis(x, self.width, self.cols),
        )
    }
    pub fn logical_row_height(self) -> f64 {
        self.height as f64 / self.scale as f64
    }
}

impl AppState {
    pub fn window_pixels(&self) -> (i32, i32) {
        let e = self.physical_extent();
        (e.width as i32, e.height as i32)
    }
    pub fn font_size(&self) -> f32 {
        self.typography.font_size + self.font_zoom
    }
    pub fn zoom_font(&mut self, step: f32) {
        self.font_zoom = if step == 0. {
            0.
        } else {
            (self.font_size() + step).clamp(6., 128.) - self.typography.font_size
        };
        self.invalidate_grid();
    }
    pub fn grid(&self) -> Grid {
        let factor = if self.viewport.is_some() {
            self.scale_120 as f32 / crate::FRACTIONAL_SCALE_DENOM as f32
        } else {
            self.integer_scale as f32
        };
        let pixels = (self.font_size() * factor).clamp(6.0, 128.0);
        let width = (pixels * 0.61).round() as u16;
        let height = (pixels * self.typography.line_height).ceil() as u16;
        let extent = self.physical_extent();
        let padding = (16.0 * factor).round() as u32;
        let top = ((self.header_height() + 10) as f32 * factor).round() as u32;
        let cols =
            (extent.width.saturating_sub(2 * padding) / u32::from(width)).clamp(2, 1024) as u16;
        let rows = (extent
            .height
            .saturating_sub(top + ((FOOTER + 10) as f32 * factor).round() as u32)
            / u32::from(height))
        .clamp(1, 512) as u16;
        Grid {
            rows,
            cols,
            width,
            height,
            padding: padding as i32,
            top: top as i32,
            pixels,
            scale: factor,
            dock_enabled: self.shell.input_dock,
        }
    }

    pub fn draw_grid(&mut self, grid: Grid) -> Result<TextBatch, vt_atlas::AtlasError> {
        let theme = self.theme();
        let role = |idx: usize, default: [u8; 3]| {
            theme.map_or(default, |i| themes::color(themes::THEMES[i].1[idx]))
        };
        let mut pane_backgrounds = Vec::new();
        self.suggestion = None;
        let mut ink = Vec::new();
        let mut fills = Vec::new();
        let mut lines = Vec::new();

        let now = std::time::Instant::now();
        let scroll = self.scroll_slide.sample(&self.motion, now);
        let mut particles = Vec::new();
        let mut ghost_view = None;
        let mut placeholder = false;

        let mut cursor = None;
        let mut separators = vec![];
        for (id, area) in self.ws.layout(grid.area()) {
            let focused = id == self.ws.id();
            let pane = if focused {
                &self.active
            } else {
                &self.ws.hidden[&id]
            };
            let session = pane.session.as_ref().unwrap();
            let screen = session.display_screen();
            let colors = session.colors();
            let foreground = colors.foreground.unwrap_or(rgb(self.foreground));
            let background = colors.background.unwrap_or(rgb(self.background));
            let resolve = |color| match color {
                Color::Default => None,
                Color::Idx(i) => Some(colors.indexed(i)),
                Color::Rgb(r, g, b) => Some([r, g, b]),
            };
            let mut view = grid.view(area, session, self.window_pixels());
            if focused {
                view.first += scroll;
            }
            let area = view.area;
            if focused {
                self.effects.update(
                    screen,
                    view,
                    session.display_status().prompts,
                    &self.motion,
                    now,
                );
            }
            if focused && view.dock.is_some() {
                view.first += self.effects.lift_offset(view.pitch, &self.motion, now);
            }
            let origin = |r, c: u16| view.display(screen, r, c);
            let [x, y, right, bottom] = view.bounds;
            let cursor_color = colors.cursor.filter(|_| view.dock.is_none());
            if focused && !pane.exited && !screen.hide_cursor() && screen.scrollback() == 0 {
                let (r, c) = screen.cursor_position();
                let target = origin(r, c.min(area.w - 1));
                self.cursor.cell = view.cell;
                self.cursor.pitch = view.pitch;
                let drawn = self
                    .cursor
                    .sample(target, view.dock == Some(r), &self.motion, now);
                cursor = Some((target, cursor_color, drawn, view.bounds));
            }
            if let Some(color) = colors.background {
                let height = bottom - y - (FOOTER as f32 * grid.scale).round() as i32;
                if height > 0 {
                    pane_backgrounds.push((x, y, (right - x) as u16, height as u16, color));
                }
            }
            let line = crate::chrome::mix(rgb(self.background), rgb(self.foreground), 0.08);
            let stroke = grid.scale.round().max(1.) as u16;
            if area.x > 0 {
                separators.push((x, y, stroke, (bottom - y) as u16, line));
            }
            if area.y > 0 {
                separators.push((x, y, (right - x) as u16, stroke, line));
            }
            if view.dock.is_some() {
                separators.push((
                    x,
                    view.rule,
                    (right - x) as u16,
                    1,
                    crate::chrome::mix(rgb(self.background), rgb(self.foreground), 0.06),
                ));
            }
            for r in 0..area.h {
                if view.dock.is_some_and(|d| r > d) {
                    break;
                }
                if view.dock == Some(r) && screen.scrollback() > 0 {
                    if let Some((start, row)) = screen.live_input() {
                        let y = view.input_y;
                        ink.push(Cell {
                            motion: Default::default(),
                            text: "❯",
                            x: view.left,
                            y,
                            tint: Some(role(3, [255, 180, 110])),
                        });
                        for col in start..area.w {
                            let c = col - start + 2;
                            if c >= area.w {
                                break;
                            }
                            if let Some(cell) = row
                                .get(col)
                                .filter(|cell| cell.has_contents() && !cell.is_wide_continuation())
                            {
                                ink.push(Cell {
                                    motion: Default::default(),
                                    text: cell.contents(),
                                    x: view.origin(r, c).0,
                                    y,
                                    tint: Some(role(2, [117, 114, 107])),
                                });
                            }
                        }
                    }
                    break;
                }
                let input = view.input(screen, r);
                let shift = input.map_or(0, |n| n as i32 - 2);
                let origin = |r, c: u16| view.origin(r, (c as i32 - shift).max(0) as u16);
                if let Some(start) = input {
                    let (x, y) = view.origin(r, 0);
                    let outcome = screen.prompt_result(r);
                    let color = match outcome {
                        Some((true, _)) => role(7, [143, 168, 150]),
                        Some((false, _)) => role(6, [212, 130, 111]),
                        _ => role(3, [255, 180, 110]),
                    };
                    ink.push(Cell {
                        motion: Default::default(),
                        text: "❯",
                        x,
                        y,
                        tint: Some(color),
                    });
                    if focused
                        && view.dock == Some(r)
                        && !pane.exited
                        && !pane.selection.present()
                        && self.ime.preview.text.is_empty()
                        && pane.overlay.mode == vt_ui::OverlayMode::None
                    {
                        if let Some(suffix) = session.suggestion() {
                            use unicode_width::UnicodeWidthStr;
                            let col = screen.cursor_position().1;
                            // Never accept an invisible tail beyond the pane edge.
                            let remaining = area.w.saturating_sub((col - start).saturating_add(2));
                            if suffix.width() <= usize::from(remaining) {
                                ink.push(Cell {
                                    motion: Default::default(),
                                    text: suffix,
                                    x: origin(r, col).0,
                                    y,
                                    tint: Some(crate::chrome::mix(background, foreground, 0.46)),
                                });
                                self.suggestion = Some((id, suffix.to_owned()));
                            }
                        }
                    }
                    if view.dock == Some(r)
                        && screen.cursor_position().1 == start
                        && !(focused && self.effects.erasing())
                        && start + 21 < area.w
                        && (start..area.w)
                            .all(|c| screen.cell(r, c).is_none_or(|cell| !cell.has_contents()))
                    {
                        placeholder |= focused;
                        ink.push(Cell {
                            motion: Default::default(),
                            text: "Type a command…",
                            x: origin(r, start + 1).0,
                            y,
                            tint: Some(crate::chrome::mix(
                                rgb(self.background),
                                rgb(self.foreground),
                                0.22,
                            )),
                        });
                    }
                }
                if self.gutter && screen.is_prompt(r) {
                    let (x, y) = origin(r, 0);
                    separators.push((x - 4, y, 2, grid.height, role(3, [130, 184, 240])));
                }

                for c in input.unwrap_or(0)..area.w {
                    let Some(cell) = screen.cell(r, c) else {
                        continue;
                    };
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let (x, y) = origin(r, c);
                    let width = if cell.is_wide() {
                        grid.width * 2
                    } else {
                        grid.width
                    };
                    let mut fg = resolve(match cell.fgcolor() {
                        Color::Idx(i @ 0..=7) if cell.bold() => Color::Idx(i + 8),
                        other => other,
                    });
                    fg = fg.or(colors.foreground);
                    let mut bg = resolve(cell.bgcolor());
                    if cell.inverse() {
                        (fg, bg) = (
                            Some(bg.unwrap_or(background)),
                            Some(fg.unwrap_or(foreground)),
                        );
                    }
                    if pane
                        .overlay
                        .highlight(r as isize - screen.scrollback() as isize, c as usize)
                    {
                        fg = Some([10, 20, 30]);
                        bg = Some(role(5, [247, 192, 88]));
                    }
                    if pane
                        .selection
                        .contains((screen.viewport_index() + usize::from(r), c))
                    {
                        fg = Some(rgb(self.foreground));
                        bg = Some(if theme.is_some() {
                            crate::chrome::mix(rgb(self.background), role(3, [255, 180, 110]), 0.28)
                        } else {
                            [54, 91, 147]
                        });
                    }
                    if focused
                        && !pane.exited
                        && self.typography.cursor == "block"
                        && !self.cursor.running()
                        && !screen.hide_cursor()
                        && screen.scrollback() == 0
                        && screen.cursor_position() == (r, c)
                    {
                        fg = Some(background);
                        bg = Some(cursor_color.unwrap_or(rgb(self.foreground)));
                    }
                    if let Some(color) = bg {
                        fills.push((x, y, width, color));
                    }
                    let hover = self.hover.as_ref().is_some_and(|link| {
                        link.pane == id && link.row == r && (link.first..=link.last).contains(&c)
                    });
                    if hover {
                        fg = Some(role(4, [148, 203, 250]));
                    }
                    if cell.underline() || hover {
                        lines.push((x, y + grid.height as i32 - 2, width, fg));
                    }
                    if cell.has_contents() {
                        let motion = if focused && self.effects.active {
                            self.effects.keypress((x, y), view, now)
                        } else {
                            Default::default()
                        };
                        #[cfg(feature = "e2e")]
                        if motion.mode != 0 {
                            eprintln!(
                                "glyph key {} {}",
                                self.motion.keypress, self.motion.delete_mode
                            );
                        }
                        if motion.mode == 6 {
                            ink.push(Cell {
                                motion: Default::default(),
                                text: cell.contents(),
                                x,
                                y,
                                tint: fg,
                            });
                        }
                        ink.push(Cell {
                            motion,
                            text: cell.contents(),
                            x,
                            y,
                            tint: if focused {
                                fg
                            } else {
                                Some(crate::chrome::mix(
                                    background,
                                    fg.unwrap_or(foreground),
                                    0.54,
                                ))
                            },
                        });
                    }
                }
            }

            if focused && self.effects.active {
                if !placeholder && self.suggestion.is_none() && self.ime.preview.text.is_empty() {
                    ghost_view = Some((view, background, foreground));
                }
                self.effects
                    .draw(&mut particles, view, grid.scale, self.motion.duration, now);
            }
            if focused && !pane.exited {
                let (r, c) = screen.cursor_position();
                let point = origin(r, c.min(area.w - 1));
                let logical = |n: i32| (n as f32 / grid.scale).round() as i32;
                self.ime.rect = Some([
                    logical(point.0),
                    logical(point.1),
                    logical(grid.width.into()).max(1),
                    logical(grid.height.into()).max(1),
                ]);
            }
        }
        let screen = self.active.session.as_ref().unwrap().display_screen();
        if let Some((view, background, foreground)) = ghost_view {
            for ((x, y), text, alpha, motion) in
                self.effects
                    .ghosts(screen, view, grid.scale, self.motion.duration, now)
            {
                #[cfg(feature = "e2e")]
                if motion.mode != 0 {
                    eprintln!(
                        "glyph erase {} {}",
                        self.motion.keypress, self.motion.delete_mode
                    );
                }
                let count = match motion.mode {
                    13 => 3,
                    15 => 6,
                    17 => 7,
                    _ => 1,
                };
                for piece in 0..count {
                    ink.push(Cell {
                        motion: vt_atlas::GlyphMotion { piece, ..motion },
                        x,
                        y,
                        text,
                        tint: Some(crate::chrome::mix(background, foreground, alpha)),
                    });
                }
            }
        }
        let mut batch = self
            .engine
            .layout_cells(ink, &self.typography.family, grid.pixels)?;
        let extent = self.physical_extent();
        batch.backgrounds(|batch| {
            if let Some(i @ 0..=20) = theme {
                batch.material(
                    extent.width.min(65535) as u16,
                    extent.height.min(65535) as u16,
                    [
                        i as u8,
                        (self.material.grain * 100.) as u8,
                        (self.material.sheen * 100.) as u8,
                    ],
                );
            }
            for (x, y, w, h, color) in pane_backgrounds {
                batch.rectangle(x, y, w, h, Some(color));
            }
            for (x, y, width, color) in fills {
                batch.rectangle(x, y, width, grid.height, Some(color));
            }
        });
        if screen.scrollback() > 0 {
            batch.rectangle(
                grid.padding + grid.cols as i32 * grid.width as i32,
                grid.top,
                3,
                grid.height,
                Some(role(3, [255, 180, 110])),
            );
        }
        for (x, y, width, tint) in lines {
            batch.rectangle(x, y, width, 1, tint);
        }

        for (x, y, w, h, color) in separators {
            batch.rectangle(x, y, w, h, Some(color));
        }
        for (point, side, alpha) in particles {
            batch.panel(point, (side, side), 0, rgb(self.foreground), alpha);
        }
        if cursor.is_none() {
            self.cursor.reset();
        }
        if let Some((_point, override_color, (x, y), [l, top, r, b])) = cursor {
            #[cfg(feature = "e2e")]
            if self.probe.as_ref().is_some_and(|p| p.check_caret) && !self.cursor.easing_word() {
                assert_eq!((x, y), _point, "caret lagged behind the PTY edit");
                eprintln!("caret aligned {}", screen.cursor_position().1);
            }
            let cursor_tint = override_color.or_else(|| theme.map(|_| role(3, [255, 180, 110])));
            let block = self.typography.cursor == "block";
            let (cw, ch, shift) = match self.typography.cursor.as_str() {
                "underline" => (grid.width, 2, grid.height as i32 - 2),
                "block" => (grid.width, grid.height, 0),
                _ => ((grid.width / 5).max(2), grid.height, 0),
            };
            let tint = cursor_tint.unwrap_or(rgb(self.foreground));
            for &((tx, ty), alpha) in &self.cursor.trail {
                if tx >= l
                    && tx + i32::from(cw) <= r
                    && ty >= top
                    && ty + shift + i32::from(ch) <= b
                {
                    batch.panel((tx, ty + shift), (cw, ch), 0, tint, alpha);
                }
            }
            if !block || self.cursor.running() {
                let s = self.cursor.stretch.clamp(1., if block { 1.9 } else { 1.3 });
                let sx = if self.cursor.vertical { 1. / s } else { s };
                let width = (cw as f32 * sx).round().max(1.) as u16;
                let height = (ch as f32 / sx).round().max(1.) as u16;
                let x = (x + (cw as i32 - width as i32) / 2).clamp(l, (r - width as i32).max(l));
                let y = (y + shift + (ch as i32 - height as i32) / 2)
                    .clamp(top, (b - height as i32).max(top));
                if block {
                    batch.panel((x, y), (width, height), 0, tint, 175);
                } else {
                    batch.rectangle(x, y, width, height, cursor_tint);
                }
            }
        }
        self.paint_chrome(grid, &mut batch)?;
        Ok(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_hit_test_clamps_to_grid() {
        let grid = Grid {
            rows: 20,
            cols: 80,
            width: 15,
            height: 34,
            padding: 12,
            top: 46,
            pixels: 24.0,
            scale: 1.5,
            dock_enabled: true,
        };
        assert_eq!(grid.hit((18., 54.)), (1, 1));
        assert_eq!(grid.hit((-1., 0.)), (0, 0));
        assert_eq!(grid.hit((900., 500.)), (19, 79));
    }

    #[test]
    fn ansi_cube_and_grayscale() {
        let colors = vt_shell::Colors::default();
        assert_eq!(colors.indexed(196), [255, 0, 0]);
        assert_eq!(colors.indexed(255), [238; 3]);
    }
}
