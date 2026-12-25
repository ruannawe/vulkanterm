use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Motion {
    pub smooth_scrolling: bool,
    pub delete_mode: String,
    pub keypress: String,
    pub buffer_lift: String,
    pub cursor_motion: String,
    pub duration: u64,
    pub reduce_motion: String,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            smooth_scrolling: true,
            delete_mode: "shatter".into(),
            keypress: "rise".into(),
            buffer_lift: "smooth".into(),
            cursor_motion: "ease".into(),
            duration: 240,
            reduce_motion: "off".into(),
        }
    }
}
type Point = (i32, i32);

#[derive(Default)]
pub struct Cursor {
    pub focused: bool,
    editing: bool,
    last: Option<Point>,
    transition: Option<(Point, Point, Instant)>,
}
impl Cursor {
    pub fn running(&self) -> bool {
        self.transition.is_some()
    }
    // A key can produce several PTY reads, with compositor callbacks between
    // them. Keep the caret locked to the grid until navigation or submission.
    pub fn input(&mut self, bytes: &[u8]) {
        self.editing = matches!(bytes, [8 | 9 | 21 | 23 | 127] | b"\x1b[3~")
            || bytes.starts_with(b"\x1b[200~")
            || bytes.first().is_some_and(|b| *b >= 32);
    }
    pub fn reset(&mut self) {
        self.editing = false;
        self.transition = None;
        self.last = None;
    }
    pub fn sample(&mut self, target: Point, motion: &Motion, now: Instant) -> Point {
        if !self.focused
            || motion.reduce_motion == "on"
            || motion.cursor_motion == "off"
            || motion.duration == 0
        {
            self.reset();
            return target;
        }
        if self.editing {
            self.transition = None;
            self.last = Some(target);
            return target;
        }
        let prev = self.last.unwrap_or(target);
        if self.transition.map_or(prev, |(_, to, _)| to) != target {
            self.transition = Some((prev, target, now));
        }
        let mut pos = target;
        if let Some((from, to, start)) = self.transition {
            let t = now.duration_since(start).as_secs_f32()
                / Duration::from_millis(motion.duration).as_secs_f32();
            if t >= 1. {
                self.transition = None;
            } else {
                let mix = |a: i32, b: i32| b + ((a - b) as f32 * (1. - t).powi(3)).round() as i32;
                pos = (mix(from.0, to.0), mix(from.1, to.1));
            }
        }
        self.last = Some(pos);
        pos
    }
}
#[test]
fn stops_at_deadline_or_reduced_motion() {
    let mut c = Cursor {
        focused: true,
        ..Default::default()
    };
    let mut m = Motion {
        cursor_motion: "ease".into(),
        ..Default::default()
    };
    let t = Instant::now();
    c.sample((1, 1), &m, t);
    assert_eq!(c.sample((100, 100), &m, t), (1, 1));
    assert!(c.running());
    assert_eq!(
        c.sample((100, 100), &m, t + Duration::from_millis(240)),
        (100, 100)
    );
    assert!(!c.running());
    m.reduce_motion = "on".into();
    assert_eq!(c.sample((200, 200), &m, t), (200, 200));
    assert!(!c.running());
}

#[test]
fn edits_snap_even_during_navigation_and_across_split_echoes() {
    let mut cursor = Cursor {
        focused: true,
        ..Default::default()
    };
    let motion = Motion::default();
    let now = Instant::now();
    cursor.sample((10, 20), &motion, now);
    cursor.input(b"\x1b[C");
    assert_eq!(cursor.sample((19, 20), &motion, now), (10, 20));
    assert!(cursor.running());
    cursor.input(b"ab");
    for x in [19, 28, 37] {
        assert_eq!(cursor.sample((x, 20), &motion, now), (x, 20));
        assert!(!cursor.running());
    }
    for (bytes, point) in [
        ("界".as_bytes(), (55, 20)),
        (b"x", (10, 37)),
        (b"\x7f", (55, 20)),
        (b"\x17", (10, 20)),
    ] {
        cursor.input(bytes);
        assert_eq!(cursor.sample(point, &motion, now), point);
        assert!(!cursor.running());
    }
    cursor.input(b"\x1b[D");
    assert_eq!(cursor.sample((1, 20), &motion, now), (10, 20));
    assert!(cursor.running());
}

use crate::grid::View;
use vt_shell::Screen;

struct Echo {
    row: u16,
    col: u16,
    erase: bool,
    old: String,
    at: Instant,
}
struct Burst {
    point: Point,
    at: Instant,
    seed: u32,
}
#[derive(Default)]
pub struct Effects {
    pending: Option<Echo>,
    bursts: std::collections::VecDeque<Burst>,
    arrivals: Vec<(Point, Instant)>,
    serial: u32,
    lift: Option<Instant>,
    prompt: Option<u64>,
    pub active: bool,
}
impl Motion {
    pub fn enabled(&self) -> bool {
        self.duration > 0 && self.reduce_motion != "on"
    }
}
impl Effects {
    // Only a corresponding PTY echo may start an effect. Never retain typed bytes.
    pub fn expect(&mut self, s: &Screen, bytes: &[u8]) {
        self.pending = None;
        if s.alternate_screen() || s.hide_cursor() || s.scrollback() != 0 {
            return;
        }
        let erase = bytes == [127] || bytes == [8];
        if !erase
            && !std::str::from_utf8(bytes)
                .is_ok_and(|t| t.chars().count() == 1 && !t.chars().next().unwrap().is_control())
        {
            return;
        }
        let (row, col) = s.cursor_position();
        let mut c = if erase {
            let Some(c) = col.checked_sub(1) else { return };
            c
        } else {
            col
        };
        if s.cell(row, c)
            .is_some_and(|cell| cell.is_wide_continuation())
        {
            c = c.saturating_sub(1);
        }
        let Some(old) = s.cell(row, c) else { return };
        self.pending = Some(Echo {
            row,
            col: c,
            erase,
            old: old.contents().to_owned(),
            at: Instant::now(),
        });
    }
    pub fn update(&mut self, s: &Screen, view: View, prompts: u64, m: &Motion, now: Instant) {
        if !m.enabled() || s.alternate_screen() || s.scrollback() != 0 {
            *self = Self::default();
            return;
        }
        if self.prompt.replace(prompts).is_some_and(|n| n != prompts)
            && view.dock.is_some()
            && m.buffer_lift == "smooth"
        {
            self.lift = Some(now);
        }
        if let Some(e) = self.pending.take() {
            let (r, c) = s.cursor_position();
            if r == e.row && now.duration_since(e.at) < Duration::from_millis(400) {
                let point = view.display(s, r, e.col);
                let current = s.cell(r, e.col).map_or("", |cell| cell.contents());
                if e.erase && c == e.col && !e.old.trim().is_empty() && m.delete_mode == "shatter" {
                    if self.bursts.len() >= 68 {
                        self.bursts.pop_front();
                    }
                    self.serial = self.serial.wrapping_add(1);
                    self.bursts.push_back(Burst {
                        point,
                        at: now,
                        seed: self.serial,
                    });
                } else if !e.erase
                    && c > e.col
                    && c - e.col <= 2
                    && !current.trim().is_empty()
                    && current != e.old
                    && m.keypress == "rise"
                {
                    self.arrivals.push((point, now));
                } else if current == e.old && c == e.col + u16::from(e.erase) {
                    self.pending = Some(e);
                }
            }
        }
        let age = |at| now.duration_since(at).as_secs_f32() * 240. / m.duration as f32;
        self.bursts.retain(|g| age(g.at) < 0.76);
        self.arrivals.retain(|(_, at)| age(*at) < 0.16);
        if self.lift.is_some_and(|at| age(at) >= 0.24) {
            self.lift = None;
        }
        self.active = !self.bursts.is_empty() || !self.arrivals.is_empty() || self.lift.is_some();
    }
    pub fn offset(&self, point: Point, history: bool, pitch: i32, m: &Motion, now: Instant) -> i32 {
        let ease = |at, span: f32| {
            (1. - now.duration_since(at).as_secs_f32() * 240. / m.duration.max(1) as f32 / span)
                .max(0.)
                .powi(3)
        };
        let lift = if history {
            self.lift.map_or(0., |at| 0.45 * ease(at, 0.24))
        } else {
            0.
        };
        let rise = self
            .arrivals
            .iter()
            .rev()
            .find(|(p, _)| *p == point)
            .map_or(0., |(_, at)| 0.28 * ease(*at, 0.16));
        ((lift + rise) * pitch as f32).round() as i32
    }
    pub fn draw(
        &self,
        particles: &mut Vec<(Point, u16, u8)>,
        view: View,
        scale: f32,
        duration: u64,
        now: Instant,
    ) {
        for burst in &self.bursts {
            let t = now.duration_since(burst.at).as_secs_f32() * 240. / duration.max(1) as f32;
            let (x, y) = burst.point;
            let mut seed = burst.seed;

            let mut unit = || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 8) as f32 / 16777216.
            };
            for _ in 0..14 {
                let (u, v, speed, life, size) = (unit(), unit(), unit(), unit(), unit());
                let dx = u * view.cell as f32 + (speed - 0.5) * 34. * scale * t;
                let dy = v * view.pitch as f32 + scale * ((-8. - 34. * size) * t + 26. * t * t);
                let side = ((1. + 1.6 * size) * scale).round().max(1.) as u16;
                let a = (255. * (0.7 + 0.4 * life - 1.45 * t).max(0.).powi(2)) as u8;
                let p = (x + dx.round() as i32, y + dy.round() as i32);
                let [l, top, r, b] = view.bounds;
                if a > 0
                    && p.0 >= l
                    && p.0 + side as i32 <= r
                    && p.1 >= top
                    && p.1 + side as i32 <= b
                {
                    particles.push((p, side, a));
                }
            }
        }
    }
}
/// Short, compositor-paced offsets. The PTY and focus always update immediately.
#[derive(Default)]
pub struct Slide(Option<(Instant, i32)>);
impl Slide {
    pub fn start(&mut self, delta: i32) {
        self.0 = Some((Instant::now(), delta));
    }
    pub fn running(&self) -> bool {
        self.0.is_some()
    }
    pub fn sample(&mut self, m: &Motion, now: Instant) -> i32 {
        let Some((start, distance)) = self.0 else {
            return 0;
        };
        let t = now.duration_since(start).as_secs_f32() * 1000. / m.duration.max(1) as f32;
        let offset = (distance as f32 * (1. - t).max(0.).powi(3)).round() as i32;
        if !m.enabled() || offset == 0 {
            self.0 = None;
            return 0;
        }
        offset
    }
}
#[cfg(test)]
mod editing_tests {
    use super::*;
    fn view() -> View {
        View {
            area: crate::workspace::Area {
                x: 0,
                y: 0,
                w: 40,
                h: 10,
            },
            bounds: [0, 0, 400, 240],
            integrated: true,
            dock: Some(0),
            rule: 160,
            input_y: 176,
            first: 0,
            left: 16,
            pitch: 17,
            cell: 9,
        }
    }
    #[test]
    fn deletion_needs_echo_and_expires() {
        let mut p = vt100::Parser::new(10, 40, 0);
        let mut fx = Effects::default();
        let m = Motion::default();
        p.process(b"abc");
        fx.expect(p.screen(), &[127]);
        fx.update(p.screen(), view(), 1, &m, Instant::now());
        assert!(!fx.active);
        p.process(b"\x08 \x08");
        let now = Instant::now();
        fx.update(p.screen(), view(), 1, &m, now);
        assert_eq!(fx.bursts.len(), 1);
        let mut particles = Vec::new();
        fx.draw(&mut particles, view(), 1., 240, now);
        assert_eq!(particles.len(), 14);
        fx.update(p.screen(), view(), 1, &m, now + Duration::from_millis(800));
        assert!(!fx.active);
    }
    #[test]
    fn word_and_reduced_motion_skip_shatter() {
        let mut p = vt100::Parser::new(10, 40, 0);
        let mut fx = Effects::default();
        for (key, mode) in [(23, "off"), (127, "on")] {
            p.process(b"w");
            fx.expect(p.screen(), &[key]);
            p.process(b"\x08 \x08");
            fx.update(
                p.screen(),
                view(),
                1,
                &Motion {
                    reduce_motion: mode.into(),
                    ..Default::default()
                },
                Instant::now(),
            );
            assert!(!fx.active);
        }
    }
}
