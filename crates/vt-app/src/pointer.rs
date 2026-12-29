use crate::AppState;
use smithay_client_toolkit::{
    delegate_pointer, delegate_shm,
    reexports::calloop::timer::{TimeoutAction, Timer},
    seat::pointer::{
        AxisScroll, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, BTN_LEFT,
        BTN_MIDDLE,
    },
    shell::WaylandSurface,
    shm::{Shm, ShmHandler},
};
use std::time::Duration;
use wayland_client::{protocol::wl_pointer::WlPointer, Connection, QueueHandle};

// Row numbers span the entire retained buffer, independent of the viewport.
type Position = (usize, u16);

#[derive(Default, Clone, Copy, PartialEq)]
enum Grain {
    #[default]
    Cell,
    Word,
    Line,
}

fn span(
    screen: &vt_shell::Screen,
    row: u16,
    col: u16,
    grain: Grain,
    start: u16,
) -> Option<(u16, u16)> {
    let last = screen.size().1 - 1;
    let class = |mut c| {
        if c > start
            && screen
                .cell(row, c)
                .is_some_and(|v| v.is_wide_continuation())
        {
            c -= 1;
        }
        match screen
            .cell(row, c)
            .and_then(|v| v.contents().chars().next())
        {
            None | Some(' ') => 0,
            Some(ch) if ch.is_alphanumeric() || "_-./~+:@".contains(ch) => 1,
            _ => 2,
        }
    };
    let mut lo = col.max(start);
    let mut hi = lo;
    match grain {
        Grain::Cell => {}
        Grain::Word => {
            let target = class(lo);
            while lo > start && class(lo - 1) == target {
                lo -= 1;
            }
            while hi < last && class(hi + 1) == target {
                hi += 1;
            }
        }
        Grain::Line => {
            lo = (start..=last).find(|&c| class(c) != 0)?;
            hi = (lo..=last).rev().find(|&c| class(c) != 0)?;
        }
    }
    Some((lo, hi))
}

#[derive(Default)]
pub struct Selection {
    anchor: Option<Position>,
    keyboard: bool,
    grain: Grain,
    span_end: Option<Position>,
    reversed: bool,
    dock_anchor: Option<Position>,
    range: Option<(Position, Position)>,
    /// What the mouse selected, even if the program later writes over it.
    text: Option<String>,
}

impl Selection {
    fn dragging(&self) -> bool {
        self.anchor.is_some() && !self.keyboard
    }
    pub fn copyable(&self) -> bool {
        self.present() || self.text.is_some()
    }
    /// The selected rows are gone. Keep the text, so it can still be copied.
    pub fn detach(&mut self) {
        *self = Self {
            text: self.text.take(),
            ..Self::default()
        };
    }
    /// Stop highlighting rows that no longer show the selected text.
    pub fn check(&mut self, screen: &vt_shell::Screen) {
        const ROWS: usize = 1000; // Keeps the comparison cheap while output streams.
        if let (Some(text), Some((a, b))) = (&self.text, self.range) {
            if b.0 - a.0 < ROWS && screen.selection_text(a, b).as_ref() != Some(text) {
                self.detach();
            }
        }
    }
    pub fn present(&self) -> bool {
        self.range.is_some()
    }
    fn all(screen: &vt_shell::Screen) -> Self {
        let start = (*screen.retained_rows().start(), 0);
        let end = (screen.content_end_row(), screen.size().1 - 1);
        Self {
            range: Some((start, end)),
            ..Default::default()
        }
    }

    fn reveal_delta(&self, top: usize, height: usize) -> isize {
        let Some(((start, _), (end, _))) = self.range else {
            return 0;
        };
        let bottom = top + height - 1;
        if end < top {
            (top - end) as isize
        } else if start > bottom {
            -((start - bottom) as isize)
        } else {
            0
        }
    }

    fn fixed_edge(&self) -> Option<Position> {
        self.range
            .map(|(lo, hi)| if self.reversed { hi } else { lo })
    }

    pub fn arm_dock(&mut self, s: &vt_shell::Screen) -> bool {
        if self.present() && self.dock_anchor.is_none() {
            return false;
        }
        self.text = None;
        let (row, col) = s.cursor_position();
        let Some(start) = s.input_start(row) else {
            return false;
        };
        if !s.is_prompt(row) || s.scrollback() != 0 || s.row_wrapped(row) || col < start {
            return false;
        }
        self.dock_anchor
            .get_or_insert((s.viewport_index() + usize::from(row), col));
        true
    }

    pub fn move_end(
        &mut self,
        s: &vt_shell::Screen,
        key: smithay_client_toolkit::seat::keyboard::Keysym,
    ) {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        let (_, cols) = s.size();
        let rows = s.retained_rows();
        let (r, c) = s.cursor_position();
        let a = self
            .anchor
            .or_else(|| self.fixed_edge())
            .unwrap_or((s.viewport_index() + usize::from(r), c.min(cols - 1)));
        let mut pos = self
            .range
            .map_or(a, |(lo, hi)| if a == lo { hi } else { lo });
        match key {
            Keysym::Left => pos.1 = pos.1.saturating_sub(1),
            Keysym::Right => pos.1 = (pos.1 + 1).min(cols - 1),
            Keysym::Up => pos.0 = pos.0.saturating_sub(1).max(*rows.start()),
            _ => pos.0 = (pos.0 + 1).min(*rows.end()),
        }
        self.keyboard = true;
        self.anchor = Some(a);
        self.extend(pos);
    }
    pub fn prune(&mut self, screen: &vt_shell::Screen) {
        if let Some((line, anchor)) = self.dock_anchor {
            let (row, col) = screen.cursor_position();
            if screen.scrollback() == 0 {
                if !screen.is_prompt(row)
                    || screen.viewport_index() + usize::from(row) != line
                    || screen
                        .input_start(row)
                        .is_none_or(|start| start > anchor.min(col))
                    || screen.row_wrapped(row)
                {
                    *self = Self::default();
                    return;
                }
                self.range =
                    (anchor != col).then(|| ((line, anchor.min(col)), (line, anchor.max(col) - 1)));
                self.reversed = col < anchor;
            }
        }
        let rows = screen.retained_rows();
        if self.anchor.is_some_and(|a| !rows.contains(&a.0))
            || self
                .range
                .is_some_and(|(a, b)| !rows.contains(&a.0) || !rows.contains(&b.0))
        {
            self.detach();
        }
    }
    pub fn resize(
        &mut self,
        session: &mut vt_shell::Session,
        rows: u16,
        cols: u16,
    ) -> std::io::Result<()> {
        let mut marks = [
            self.range.map(|r| r.0),
            self.range.map(|r| r.1),
            self.anchor,
            self.span_end,
            self.dock_anchor,
        ];
        session.resize_marked(rows, cols, &mut marks)?;
        self.range = marks[0].zip(marks[1]);
        self.anchor = marks[2];
        self.span_end = marks[3];
        self.dock_anchor = marks[4];
        Ok(())
    }
    pub fn contains(&self, pos: Position) -> bool {
        self.range.is_some_and(|(a, b)| a <= pos && pos <= b)
    }

    pub fn text(&self, screen: &vt_shell::Screen) -> Option<String> {
        if self.text.is_some() {
            return self.text.clone();
        }
        let (a, b) = self.range?;
        screen.selection_text(a, b)
    }

    fn extend(&mut self, pos: Position) -> bool {
        let Some(a) = self.anchor else { return false };
        self.reversed = pos < a;
        let next = Some((a.min(pos), a.max(pos)));
        if self.range == next {
            return false;
        }
        self.range = next;
        self.text = None;
        true
    }
}

fn wheel_arrows(screen: &vt_shell::Screen, delta: isize) -> Option<Vec<u8>> {
    if !screen.alternate_screen()
        || !screen.alternate_scroll()
        || screen.mouse_protocol_mode() != vt_shell::MouseProtocolMode::None
        || delta == 0
    {
        return None;
    }
    let prefix = if screen.application_cursor() {
        b'O'
    } else {
        b'['
    };
    let direction = if delta > 0 { b'A' } else { b'B' };
    // Bound a single compositor event even for an extreme touchpad delta.
    Some([0x1b, prefix, direction].repeat(delta.unsigned_abs().min(64)))
}

#[derive(Default)]
pub struct Wheel(f64);
impl Wheel {
    fn rows(&mut self, axis: AxisScroll, row_height: f64) -> isize {
        if axis.discrete != 0 {
            self.0 = 0.0;
            return -(axis.discrete as isize) * 3;
        }
        self.0 -= axis.absolute / row_height;
        let rows = self.0.trunc() as isize;
        self.0 = if axis.stop { 0.0 } else { self.0.fract() };
        rows
    }
}

impl AppState {
    pub fn invalidate_grid(&mut self) {
        self.batch = None;
        self.dirty = true;
    }

    pub fn select_all(&mut self) {
        if let Some(session) = &self.active.session {
            self.active.selection = Selection::all(session.screen());
            self.invalidate_grid();
        }
    }

    pub fn scroll_to_selection(&mut self) {
        if let Some(session) = &self.active.session {
            let screen = session.screen();
            // A pinned prompt takes the last visible row while reading history.
            let grid = self.grid();
            let Some((_, area)) = self
                .ws
                .layout(grid.area())
                .into_iter()
                .find(|(id, _)| *id == self.ws.id())
            else {
                return;
            };
            let view = grid.view(area, session, self.window_pixels());
            let pinned = view.dock.is_some() && screen.scrollback() > 0;
            let height = usize::from(screen.size().0) - usize::from(pinned);
            let delta = self
                .active
                .selection
                .reveal_delta(screen.viewport_index(), height.max(1));
            if delta != 0 {
                self.scroll_history(delta);
            }
        }
    }

    pub fn clear_selection(&mut self) {
        if self.active.selection.range.is_some() {
            self.invalidate_grid();
        }
        self.active.selection = Selection::default();
    }

    /// Scroll while a selection is held past the top (positive) or bottom edge.
    fn autoscroll(&mut self, position: (f64, f64), rows: isize) {
        if self.autoscroll.is_some() || rows != 0 {
            let running = self.autoscroll.replace((position, rows)).is_some();
            if running {
                return;
            }
            const STEP: Duration = Duration::from_millis(30);
            let timer = self
                .handle
                .insert_source(Timer::from_duration(STEP), |_, _, state| {
                    let offset = |state: &Self| {
                        let session = state.active.session.as_ref();
                        session.map(|s| s.screen().scrollback())
                    };
                    let selecting = state.active.selection.dragging();
                    if let Some((position, rows)) = state.autoscroll.filter(|_| selecting) {
                        let before = offset(state);
                        state.scroll_history(rows);
                        if before != offset(state) {
                            state.pointer_event(position, &PointerEventKind::Motion { time: 0 });
                            return TimeoutAction::ToDuration(STEP);
                        }
                    }
                    state.autoscroll = None;
                    TimeoutAction::Drop
                });
            if let Err(err) = timer {
                self.autoscroll = None;
                tracing::warn!("selection scroll: {}", err.error);
            }
        }
    }

    pub fn scroll_history(&mut self, delta: isize) {
        let Some(session) = &mut self.active.session else {
            return;
        };
        let before = session.screen().scrollback();
        session.scroll(delta);
        if before != session.screen().scrollback() {
            self.invalidate_grid();
        }
    }

    pub fn pointer_event(&mut self, position: (f64, f64), kind: &PointerEventKind) {
        if self.ws.confirm || self.ws.rename.is_some() || self.picker.is_some() {
            return;
        }
        use PointerEventKind::*;
        if self.hover.take().is_some() {
            self.invalidate_grid();
        }
        let (x, y) = (position.0 as i32, position.1 as i32);
        if self.context.is_some() {
            return self.menu_pointer(x, y, kind);
        }
        if self.settings.is_some() {
            if matches!(
                kind,
                Press {
                    button: BTN_LEFT,
                    ..
                }
            ) {
                self.settings_click(x, y);
            }
            return;
        }
        if self.active.overlay.mode != vt_ui::OverlayMode::None {
            if matches!(
                kind,
                Press {
                    button: BTN_LEFT,
                    ..
                }
            ) {
                self.click_overlay(x, y);
            }
            return;
        }
        if let Press {
            button: BTN_LEFT,
            serial,
            ..
        } = kind
        {
            if !self.frame.maximized {
                use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge::*;
                let dx = self.logical_width as i32 - x;
                let dy = self.logical_height as i32 - y;
                let edge = match (x < 4, dx <= 4, y < 4, dy <= 4) {
                    (true, _, true, _) => TopLeft,
                    (true, _, _, true) => BottomLeft,
                    (_, true, true, _) => TopRight,
                    (_, true, _, true) => BottomRight,
                    (true, _, _, _) => Left,
                    (_, true, _, _) => Right,
                    (_, _, true, _) => Top,
                    (_, _, _, true) => Bottom,
                    _ => None,
                };
                if edge != None {
                    if let Some((seat, _)) = &self.pointer {
                        self.window.resize(seat, *serial, edge);
                    }
                    return;
                }
            }
        }
        let grid = self.grid();
        let mut pos = grid.hit(position);
        if self.ws.dragging() {
            let end = matches!(kind, Release { .. } | Leave { .. });
            self.ws.drag(grid.area(), pos, end);
            self.invalidate_grid();
            return;
        }
        // Follow a selection anywhere, so releasing the button always finishes it.
        let selecting = self.active.selection.dragging()
            && matches!(
                kind,
                Motion { .. }
                    | Release {
                        button: BTN_LEFT,
                        ..
                    }
            );
        if !selecting && position.1 < self.header_height() as f64 {
            if let Press {
                button: BTN_LEFT,
                serial,
                ..
            } = kind
            {
                self.click_header(x, *serial);
            }
            return;
        }
        if position.1 >= self.logical_height as f64 - crate::grid::FOOTER as f64
            && !selecting
            && !matches!(kind, Release { .. } | Leave { .. })
        {
            return;
        }
        let current = self.ws.id();
        let Some((id, area)) = self.ws.layout(grid.area()).into_iter().find(|(id, a)| {
            if selecting {
                return *id == current;
            }
            pos.1 >= a.x && pos.1 < a.x + a.w && pos.0 >= a.y && pos.0 < a.y + a.h
        }) else {
            if matches!(
                kind,
                Press {
                    button: BTN_LEFT,
                    ..
                }
            ) {
                self.ws.start_drag(pos);
            }
            return;
        };
        if id != self.ws.id() {
            if matches!(kind, Press { .. }) {
                self.focus_pane(id)
            } else {
                return;
            }
        }
        pos.0 = pos.0.saturating_sub(area.y);
        pos.1 = pos.1.saturating_sub(area.x);
        let Some(session) = &self.active.session else {
            return;
        };
        let screen = session.screen();
        let view = grid.view(area, session, self.window_pixels());
        let area = view.area;
        let py = (position.1 * grid.scale as f64) as i32;
        let footer = view.bounds[3] - (crate::grid::FOOTER as f32 * grid.scale) as i32;
        if py >= footer && !selecting && !matches!(kind, Release { .. } | Leave { .. }) {
            return;
        }
        if view.dock.is_some()
            && screen.scrollback() > 0
            && py >= view.rule
            && matches!(
                kind,
                Press {
                    button: BTN_LEFT,
                    ..
                }
            )
        {
            self.scroll_history(isize::MIN);
            return;
        }
        pos.0 = view.hit(py);
        pos.1 = (((position.0 * grid.scale as f64) as i32 - view.left).div_euclid(view.cell)
            + view.shift(screen, pos.0))
        .clamp(0, area.w as i32 - 1) as u16;
        if screen.size() != (area.h, area.w) {
            return;
        }
        if screen
            .cell(pos.0, pos.1)
            .is_some_and(|c| c.is_wide_continuation())
        {
            pos.1 = pos.1.saturating_sub(1);
        }
        if self.mods.ctrl
            && !selecting
            && screen.mouse_protocol_mode() == vt_shell::MouseProtocolMode::None
            && matches!(
                kind,
                Motion { .. }
                    | Press {
                        button: BTN_LEFT,
                        ..
                    }
            )
        {
            if let Some(link) = crate::links::Link::at(screen, id, pos) {
                if matches!(kind, Press { .. }) {
                    link.open()
                }
                self.hover = Some(link);
                self.invalidate_grid();
                return;
            }
        }
        use vt_shell::{MouseProtocolEncoding as E, MouseProtocolMode as M};
        let mode = screen.mouse_protocol_mode();
        if !self.mods.shift && !selecting && mode != M::None {
            let mut pressed = false;
            let (button, release) = match kind {
                Press { button, .. } => {
                    let b = match *button {
                        BTN_LEFT => 0,
                        0x112 => 1,
                        0x111 => 2,
                        _ => return,
                    };
                    self.mouse_button = Some(b);
                    pressed = true;
                    (b, false)
                }
                Release { .. } => {
                    let Some(b) = self.mouse_button.take() else {
                        return;
                    };
                    if mode == M::Press {
                        return;
                    }
                    (b, true)
                }
                Motion { .. }
                    if mode == M::AnyMotion
                        || (mode == M::ButtonMotion && self.mouse_button.is_some()) =>
                {
                    (32 + self.mouse_button.unwrap_or(3), false)
                }
                Axis { vertical, .. } if vertical.absolute != 0.0 || vertical.discrete != 0 => (
                    if vertical.absolute < 0.0 || vertical.discrete < 0 {
                        64
                    } else {
                        65
                    },
                    false,
                ),
                _ => return,
            };
            let flags = u8::from(self.mods.ctrl) * 16 + u8::from(self.mods.alt) * 8;
            let (x, y) = if screen.pixel_mouse() {
                grid.relative_pixels(area, position)
            } else {
                (pos.1 + 1, pos.0 + 1)
            };
            let bytes = match screen.mouse_protocol_encoding() {
                enc if enc == E::Sgr || screen.pixel_mouse() => format!(
                    "\x1b[<{};{x};{y}{}",
                    button + flags,
                    if release { 'm' } else { 'M' }
                )
                .into_bytes(),
                _ if x <= 223 && y <= 223 => vec![
                    27,
                    91,
                    77,
                    32 + flags + if release { 3 } else { button },
                    32 + x as u8,
                    32 + y as u8,
                ],
                _ => return,
            };
            let _ = self.active.session.as_mut().unwrap().send(&bytes);
            if pressed {
                self.clear_selection();
            }
            return;
        }
        if let Press {
            button: 0x111,
            serial,
            ..
        } = kind
        {
            self.active.selection.anchor = None;
            self.context = Some(crate::context::Menu::new(
                x,
                y,
                self.logical_width as i32,
                self.logical_height as i32,
                *serial,
            ));
            self.invalidate_grid();
            return;
        }
        if let Press {
            button: BTN_MIDDLE, ..
        } = kind
        {
            return self.paste_primary();
        }
        let start = if screen.is_prompt(pos.0) {
            view.input(screen, pos.0)
        } else {
            screen.input_start(pos.0)
        }
        .unwrap_or(0)
        .min(area.w - 1);
        let mark = (
            screen.viewport_index() + usize::from(pos.0),
            pos.1.max(start),
        );
        match kind {
            Press {
                button: BTN_LEFT,
                time,
                ..
            } => {
                if self.mods.shift {
                    if let Some(a) = self.active.selection.fixed_edge() {
                        self.clicks = None;
                        self.active.selection = Selection {
                            anchor: Some(a),
                            ..Default::default()
                        };
                        self.active.selection.extend(mark);
                        self.invalidate_grid();
                        return;
                    }
                }
                let n = match self.clicks {
                    Some((last, p, n)) if p == pos && time.wrapping_sub(last) < 400 => n % 3 + 1,
                    _ => 1,
                };
                self.clicks = Some((*time, pos, n));
                if n > 1 {
                    let grain = if n == 2 { Grain::Word } else { Grain::Line };
                    self.active.selection =
                        if let Some((lo, hi)) = span(screen, pos.0, pos.1, grain, start) {
                            let a = (mark.0, lo);
                            let b = (mark.0, hi);
                            Selection {
                                anchor: Some(a),
                                span_end: Some(b),
                                grain,
                                range: Some((a, b)),
                                ..Default::default()
                            }
                        } else {
                            Selection::default()
                        };
                    self.invalidate_grid();
                    return;
                }
                self.clear_selection();
                self.active.selection.anchor = Some(mark);
            }
            Motion { .. }
            | Release {
                button: BTN_LEFT, ..
            } if selecting => {
                let sel = &mut self.active.selection;
                let before = sel.range;
                if let (Some(a), Some(b)) = (sel.anchor, sel.span_end) {
                    if let Some((lo, hi)) = span(screen, pos.0, pos.1, sel.grain, start) {
                        let head = (mark.0, lo);
                        sel.reversed = head < a;
                        sel.range = Some((a.min(head), b.max((mark.0, hi))));
                        sel.text = None;
                    }
                } else if sel.anchor != Some(mark) || sel.range.is_some() {
                    sel.extend(mark);
                }
                let changed = before != sel.range;
                if let Release { serial, .. } = kind {
                    sel.anchor = None;
                    sel.span_end = None;
                    let text = sel.text(screen).filter(|t| !t.is_empty());
                    sel.text.clone_from(&text);
                    if let Some(text) = text {
                        self.set_primary(text.into(), *serial);
                    }
                } else if !screen.alternate_screen() {
                    let bottom = view.dock.map_or(footer, |_| view.rule);
                    let distance = if py < view.bounds[1] {
                        view.bounds[1] - py
                    } else {
                        (bottom - 1 - py).min(0)
                    };
                    let rows = distance / view.pitch + distance.signum();
                    self.autoscroll(position, rows as isize);
                }
                if changed {
                    self.invalidate_grid();
                }
            }
            Axis { vertical, .. } => {
                let delta = self.wheel.rows(*vertical, grid.logical_row_height());
                if screen.alternate_screen() {
                    if !self.mods.shift {
                        if let Some(keys) = wheel_arrows(screen, delta) {
                            self.send_input(&keys);
                        }
                    }
                    return;
                }
                if delta != 0 {
                    let before = screen.scrollback();
                    self.scroll_history(delta);
                    if self.scroll.smooth
                        && self.motion.enabled()
                        && self.active.session.as_ref().unwrap().screen().scrollback() != before
                    {
                        self.scroll_slide.start(
                            -delta.signum() as i32 * (view.pitch / 2).min((6. * grid.scale) as i32),
                        );
                    }
                }
            }
            Leave { .. } => {
                self.active.selection.anchor = None;
                self.wheel = Wheel::default();
            }
            _ => {}
        }
    }
}

impl PointerHandler for AppState {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if let PointerEventKind::Press { serial, .. }
            | PointerEventKind::Release { serial, .. } = event.kind
            {
                self.clipboard.serial = serial;
            }
            if &event.surface != self.window.wl_surface() {
                continue;
            }
            if matches!(
                event.kind,
                PointerEventKind::Enter { .. }
                    | PointerEventKind::Motion { .. }
                    | PointerEventKind::Leave { .. }
            ) {
                if matches!(event.kind, PointerEventKind::Enter { .. }) {
                    self.pointer_icon = None;
                }
                let header = event.position.1 < self.header_height() as f64
                    && !matches!(event.kind, PointerEventKind::Leave { .. });
                let hover = if header && self.context.is_none() {
                    self.header_button(event.position.0 as i32)
                } else {
                    None
                };
                let changed = self.header_hover != hover;
                if changed {
                    self.header_hover = hover;
                    self.invalidate_grid();
                }
                let icon = if hover.is_some() {
                    CursorIcon::Pointer
                } else if header || self.context.is_some() {
                    CursorIcon::Default
                } else {
                    CursorIcon::Text
                };
                if !matches!(event.kind, PointerEventKind::Leave { .. })
                    && self.pointer_icon != Some(icon)
                {
                    self.pointer_icon = Some(icon);
                    if let Some((_, pointer)) = &mut self.pointer {
                        let _ = pointer.set_cursor(conn, icon);
                    }
                }
            }
            self.pointer_event(event.position, &event.kind);
        }
    }
}
impl ShmHandler for AppState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
delegate_pointer!(AppState);
delegate_shm!(AppState);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_all_skips_unused_rows_but_keeps_the_cursor_line() {
        let mut p = vt100::Parser::new(6, 12, 10);
        p.process(b"first\r\nsecond\r\n");
        let selected = || Selection::all(p.screen()).text(p.screen()).unwrap();
        assert_eq!(selected(), "first\nsecond\n");
        p.process(b"third\x1b[H");
        assert_eq!(
            Selection::all(p.screen()).text(p.screen()).unwrap(),
            "first\nsecond\nthird"
        );
    }

    #[test]
    fn select_all_uses_retained_rows_even_when_scrolled() {
        let mut p = vt100::Parser::new(2, 12, 1);
        p.process("gone\r\nfirst\r\n\r\n界".as_bytes());
        p.screen_mut().set_scrollback(1);
        assert_eq!(
            Selection::all(p.screen()).text(p.screen()).unwrap(),
            "first\n\n界"
        );
        assert_eq!(p.screen().scrollback(), 1);
    }

    #[test]
    fn reveal_only_moves_to_the_nearest_hidden_edge() {
        let mut selection = Selection::default();
        assert_eq!(selection.reveal_delta(0, 5), 0);
        selection.range = Some(((10, 1), (20, 2)));
        for (top, delta) in [(0, -6), (6, 0), (15, 0), (20, 0), (25, 5)] {
            assert_eq!(selection.reveal_delta(top, 5), delta);
        }
    }

    #[test]
    fn word_and_line_bounds_follow_terminal_tokens() {
        let mut p = vt100::Parser::new(3, 40, 0);
        p.process("  (user@host:/tmp/界.txt)   \r\n  ".as_bytes());
        let s = p.screen();
        let (a, b) = span(s, 0, 19, Grain::Word, 0).unwrap();
        assert_eq!(
            s.selection_text((0, a), (0, b)).unwrap(),
            "user@host:/tmp/界.txt"
        );
        assert_eq!(span(s, 0, 2, Grain::Word, 0), Some((2, 2)));
        assert_eq!(span(s, 0, 0, Grain::Line, 0), Some((2, b + 1)));
        assert_eq!(span(s, 1, 0, Grain::Line, 0), None);
    }

    #[test]
    fn selection_tracks_scrolling() {
        let mut p = vt100::Parser::new(3, 10, 20);
        p.process(b"a\r\nb\r\nc");
        let mut sel = Selection {
            anchor: None,
            keyboard: false,
            range: Some(((1, 0), (1, 0))),
            ..Default::default()
        };
        p.process(b"\r\nd");
        sel.prune(p.screen());
        assert_eq!(sel.text(p.screen()).as_deref(), Some("b"));
        p.screen_mut().set_scrollback(1);
        sel.prune(p.screen());
        assert!(sel.contains((1, 0)));
    }
    #[test]
    fn selection_survives_scrolling_until_history_is_evicted() {
        let mut p = vt100::Parser::new(2, 8, 3);
        p.process(b"one\r\ntwo\r\nthree\r\nfour");
        let mut sel = Selection {
            anchor: Some((3, 3)),
            ..Default::default()
        };
        p.screen_mut().set_scrollback(2);
        sel.extend((0, 1));
        for offset in [0, 1, 2] {
            p.screen_mut().set_scrollback(offset);
            assert_eq!(sel.text(p.screen()).unwrap(), "ne\ntwo\nthree\nfour");
            assert_eq!(p.screen().scrollback(), offset);
        }
        p.process(b"\r\nfive");
        sel.prune(p.screen());
        assert!(sel.range.is_some());
        p.process(b"\r\nsix");
        sel.prune(p.screen());
        assert!(sel.range.is_none());
    }

    #[test]
    fn reverse_drag_preserves_wrapping_and_wide_characters() {
        let mut parser = vt100::Parser::new(4, 5, 0);
        parser.process("abcdeFG\r\n界!".as_bytes());
        let mut selection = Selection {
            anchor: Some((2, 0)),
            keyboard: false,
            range: None,
            ..Default::default()
        };
        assert!(selection.extend((0, 2)));
        assert_eq!(selection.text(parser.screen()).unwrap(), "cdeFG\n界");
        assert!(selection.contains((1, 4)));
        assert!(!selection.contains((2, 2)));
        assert!(!selection.extend((0, 2)));
    }
    #[test]
    fn alternate_wheel_obeys_application_modes() {
        let mut parser = vt100::Parser::new(4, 10, 10);
        assert!(wheel_arrows(parser.screen(), 1).is_none());
        parser.process(b"\x1b[?1049h");
        assert_eq!(wheel_arrows(parser.screen(), 2).unwrap(), b"\x1b[A\x1b[A");
        parser.process(b"\x1b[?1h");
        assert_eq!(wheel_arrows(parser.screen(), -1).unwrap(), b"\x1bOB");
        parser.process(b"\x1b[?1002;1006h");
        assert!(wheel_arrows(parser.screen(), 1).is_none());
        parser.process(b"\x1b[?1002;1007l");
        assert!(wheel_arrows(parser.screen(), 1).is_none());
        parser.process(b"\x1b[?1007h");
        assert_eq!(wheel_arrows(parser.screen(), 1).unwrap(), b"\x1bOA");
        parser.process(b"\x1b[?1049l");
        assert!(wheel_arrows(parser.screen(), -1).is_none());
    }

    #[test]
    fn touchpad_combines_fractional_steps() {
        let mut wheel = Wheel::default();
        let step = AxisScroll {
            absolute: -8.0,
            ..Default::default()
        };
        assert_eq!(wheel.rows(step, 16.0), 0);
        assert_eq!(wheel.rows(step, 16.0), 1);
        assert_eq!(
            wheel.rows(
                AxisScroll {
                    discrete: 1,
                    absolute: 10.0,
                    stop: false
                },
                16.0
            ),
            -3
        );
    }
}
