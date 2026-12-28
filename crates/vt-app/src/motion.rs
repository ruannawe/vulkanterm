use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Motion {
    pub delete_mode: String,
    pub keypress: String,
    pub status_bar_animation: String,
    pub feed_lift: String,
    pub cursor_motion: String,
    pub duration: u64,
    pub reduce_motion: String,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            delete_mode: "shatter".into(),
            keypress: "rise".into(),
            status_bar_animation: "on".into(),
            feed_lift: "smooth".into(),
            cursor_motion: "ease".into(),
            duration: 240,
            reduce_motion: "system".into(),
        }
    }
}
pub const KEYS: &[&str] = &[
    "off", "fade", "rise", "pop", "extrude", "heat", "echo", "drop", "ink", "squeeze",
];
pub const ERASE: &[&str] = &[
    "off", "iris", "undertow", "echo", "bleed", "unravel", "recede", "sublime", "shatter",
];
pub const CURSORS: &[&str] = &[
    "off", "ease", "spring", "smear", "squash", "phosphor", "arc",
];
pub const LIFT: &[&str] = &["off", "smooth", "spring"];
pub const REDUCE: &[&str] = &["off", "on", "system"];
pub const SWITCH: &[&str] = &["off", "on"];

// Sample the desktop outside the frame loop. The portal is optional on minimal Wayland setups.
pub fn system_reduced() -> bool {
    static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCED.get_or_init(|| {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            if let Ok(out) = std::process::Command::new("busctl")
                .args([
                    "--user",
                    "--timeout=150ms",
                    "call",
                    "org.freedesktop.portal.Desktop",
                    "/org/freedesktop/portal/desktop",
                    "org.freedesktop.portal.Settings",
                    "ReadOne",
                    "ss",
                    "org.gnome.desktop.interface",
                    "enable-animations",
                ])
                .output()
            {
                if out.status.success() {
                    return String::from_utf8_lossy(&out.stdout)
                        .trim_end()
                        .ends_with("false");
                }
            }
        }
        let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
            })
        else {
            return false;
        };
        ["kdeglobals", "gtk-4.0/settings.ini", "gtk-3.0/settings.ini"]
            .iter()
            .any(|file| {
                std::fs::read_to_string(dir.join(file)).is_ok_and(|ini| {
                    ini.lines().any(|line| {
                        let Some((key, value)) = line.split_once('=') else {
                            return false;
                        };
                        match key.trim() {
                            "AnimationDurationFactor" => value.trim().parse::<f32>() == Ok(0.),
                            "gtk-enable-animations" => {
                                value.trim() == "0" || value.trim().eq_ignore_ascii_case("false")
                            }
                            _ => false,
                        }
                    })
                })
            })
    })
}

type Point = (i32, i32);

#[derive(Default)]
pub struct Cursor {
    pub focused: bool,
    pub cell: i32,
    pub pitch: i32,
    pub trail: Vec<(Point, u8)>,
    pub stretch: f32,
    pub vertical: bool,
    editing: bool,
    word: bool,
    restart: bool,
    last: Option<Point>,
    transition: Option<(Point, Point, Instant)>,
}
impl Cursor {
    #[cfg(feature = "e2e")]
    pub fn drawn(&self) -> Option<Point> {
        self.last
    }
    #[cfg(feature = "e2e")]
    pub fn easing_word(&self) -> bool {
        self.word && self.running()
    }
    pub fn running(&self) -> bool {
        self.transition.is_some()
    }
    // A key can produce several PTY reads, with compositor callbacks between
    // them. Keep the caret locked to the grid until navigation or submission.
    pub fn input(&mut self, bytes: &[u8]) {
        let word = bytes == [23];
        // Readline may answer with nothing, for example when the line is already empty.
        // Keep the movement running until the next frame picks it up from where it is.
        self.restart |= word && !self.word;
        self.word = word;
        self.editing = matches!(bytes, [8 | 9 | 21 | 23 | 127] | b"\x1b[3~")
            || bytes.starts_with(b"\x1b[200~")
            || bytes.first().is_some_and(|b| *b >= 32);
    }
    pub fn reset(&mut self) {
        self.word = false;
        self.restart = false;
        self.editing = false;
        self.transition = None;
        self.last = None;
        self.trail.clear();
        self.stretch = 1.;
    }
    pub fn sample(&mut self, target: Point, dock: bool, motion: &Motion, now: Instant) -> Point {
        if !self.focused || !motion.enabled() || motion.cursor_motion == "off" {
            self.reset();
            return target;
        }
        self.trail.clear();
        self.stretch = 1.;
        let prev = self.last.unwrap_or(target);
        if std::mem::take(&mut self.restart) {
            self.transition = None;
        }
        // Only animate a confirmed backwards word deletion in the input dock.
        if self.transition.is_none() {
            self.word &= dock && prev.1 == target.1 && prev.0 >= target.0;
        }
        if self.editing && !self.word {
            self.transition = None;
            self.last = Some(target);
            return target;
        }
        if self.transition.map_or(prev, |(_, to, _)| to) != target {
            self.transition = Some((prev, target, now));
        }
        let mut pos = target;
        if let Some((from, to, start)) = self.transition {
            let t = now.duration_since(start).as_secs_f32()
                / Duration::from_millis(motion.duration).as_secs_f32();
            if self.word && motion.cursor_motion == "ease" {
                // The recording closes ~43% of the remaining distance per 60 Hz frame.
                let age = t * 0.24;
                let dx = ((from.0 - to.0) as f32 * (-34. * age).exp()).round() as i32;
                if age >= 0.18 || dx == 0 {
                    self.word = false;
                    self.transition = None;
                } else {
                    pos.0 += dx;
                    #[cfg(feature = "e2e")]
                    eprintln!(
                        "word motion {} {dx} {}",
                        now.duration_since(start).as_secs_f32(),
                        from.0 - to.0
                    );
                }
            } else {
                let style = motion.cursor_motion.as_str();
                let dx = (from.0 - to.0) as f32;
                let dy = (from.1 - to.1) as f32;
                let cols = dx.abs() / self.cell.max(1) as f32;
                let spring = style == "spring" && cols >= 3.;
                let duration = match style {
                    "phosphor" => 0.60,
                    "smear" => 0.32,
                    _ if spring => 0.44,
                    _ => 0.24,
                };
                let age = t * 0.24;
                if age >= duration {
                    self.transition = None;
                    self.word = false;
                } else {
                    let chase = |age: f32| {
                        let rem = if age >= 0.24 { 0. } else { (-34. * age).exp() };
                        (
                            to.0 + (dx * rem).round() as i32,
                            to.1 + (dy * rem).round() as i32,
                        )
                    };
                    pos = chase(age);
                    match style {
                        "spring" if spring => {
                            // Closed form of the reference damped spring, k=520 and c=30.
                            let omega = 295_f32.sqrt();
                            let (sin, cos) = (omega * age).sin_cos();
                            let rem = (-15. * age).exp() * (cos + 15. / omega * sin);
                            pos = (
                                to.0 + (dx * rem).round() as i32,
                                to.1 + (dy * rem).round() as i32,
                            );
                        }
                        "arc" if cols > 6. => {
                            let progress = 1. - (-34. * age).exp();
                            pos.1 -= ((progress * std::f32::consts::PI).sin()
                                * 0.35
                                * self.pitch as f32)
                                .round() as i32;
                        }
                        "squash" => {
                            let speed = 34.
                                * (-34. * age).exp()
                                * cols.max(dy.abs() / self.pitch.max(1) as f32);
                            self.stretch = 1. + speed * 8.4 / 900.;
                            self.vertical = dy.abs() > dx.abs();
                        }
                        "smear" | "phosphor" => {
                            let smear = style == "smear";
                            let step = if smear { 0.0167 * 1.4 } else { 0.0167 };
                            for k in 1..=if smear { 6 } else { 24 } {
                                let past = age - k as f32 * step;
                                if past < 0. {
                                    break;
                                }
                                let p = chase(past);
                                if p == pos || self.trail.last().is_some_and(|(last, _)| *last == p)
                                {
                                    continue;
                                }
                                let a = if smear {
                                    0.55 * (1. - k as f32 / 7.)
                                } else {
                                    0.86_f32.powi(k)
                                };
                                self.trail.push((p, (a * 255.) as u8));
                            }
                        }
                        _ => {}
                    }
                }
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
    c.sample((1, 1), false, &m, t);
    assert_eq!(c.sample((100, 100), false, &m, t), (1, 1));
    assert!(c.running());
    assert_eq!(
        c.sample((100, 100), false, &m, t + Duration::from_millis(240)),
        (100, 100)
    );
    assert!(!c.running());
    m.reduce_motion = "on".into();
    assert_eq!(c.sample((200, 200), false, &m, t), (200, 200));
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
    cursor.sample((10, 20), false, &motion, now);
    cursor.input(b"\x1b[C");
    assert_eq!(cursor.sample((19, 20), false, &motion, now), (10, 20));
    assert!(cursor.running());
    cursor.input(b"ab");
    for x in [19, 28, 37] {
        assert_eq!(cursor.sample((x, 20), false, &motion, now), (x, 20));
        assert!(!cursor.running());
    }
    for (bytes, point) in [
        ("界".as_bytes(), (55, 20)),
        (b"x", (10, 37)),
        (b"\x7f", (55, 20)),
        (b"\x17", (10, 20)),
    ] {
        cursor.input(bytes);
        assert_eq!(cursor.sample(point, false, &motion, now), point);
        assert!(!cursor.running());
    }
    cursor.input(b"\x1b[D");
    assert_eq!(cursor.sample((1, 20), false, &motion, now), (10, 20));
    assert!(cursor.running());
}

#[test]
fn word_deletion_eases_only_in_dock_and_yields_to_typing() {
    let mut c = Cursor {
        focused: true,
        ..Default::default()
    };
    let m = Motion::default();
    let now = Instant::now();
    c.sample((88, 0), true, &m, now);
    c.input(&[23]);
    for (ms, x) in [(0, 88), (17, 49), (33, 29), (50, 16), (180, 0)] {
        assert_eq!(
            c.sample((0, 0), true, &m, now + Duration::from_millis(ms)),
            (x, 0)
        );
    }
    assert!(!c.running());
    c.input(b"abc");
    c.sample((27, 0), true, &m, now);
    c.input(&[23]);
    assert_eq!(c.sample((0, 0), true, &m, now), (27, 0));
    c.input(b"x");
    assert_eq!(c.sample((9, 0), true, &m, now), (9, 0));
    assert!(!c.running());
}

#[test]
fn repeated_word_deletion_without_an_echo_finishes_the_movement() {
    let m = Motion::default();
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    // Readline sends nothing back when there is no word left to delete.
    let mut c = Cursor {
        focused: true,
        ..Default::default()
    };
    c.sample((88, 0), true, &m, now);
    c.input(&[23]);
    c.sample((0, 0), true, &m, now);
    let middle = c.sample((0, 0), true, &m, at(17)).0;
    assert!(0 < middle && middle < 88);
    c.input(&[23]);
    assert!(c.running(), "the frame loop stops here otherwise");
    let next = c.sample((0, 0), true, &m, at(33)).0;
    assert!(next < middle, "a held key must not restart the movement");
    assert_eq!(c.sample((0, 0), true, &m, at(200)), (0, 0));
    assert!(!c.running());

    // The same key while the cursor is still moving for another reason.
    c.input(b"\x1b[C");
    c.sample((90, 0), true, &m, at(300));
    c.input(b"\x01");
    c.sample((0, 0), true, &m, at(317));
    c.input(&[23]);
    assert!(c.running());
    for ms in [334, 600] {
        c.sample((0, 0), true, &m, at(ms));
    }
    assert_eq!(c.sample((0, 0), true, &m, at(601)), (0, 0));
    assert!(!c.running());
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
// Positions correspond to the Motion selector and motion.glsl.
const KEY_MS: [u16; 10] = [0, 110, 150, 150, 150, 460, 220, 190, 180, 160];
const ERASE_MS: [u16; 9] = [0, 230, 260, 300, 200, 340, 320, 420, 760];
#[derive(Clone, Copy)]
struct Animation {
    at: Instant,
    mode: u8,
    span: f32,
}
impl Animation {
    fn new(at: Instant, name: &str, choices: &[&str], times: &[u16], speed: u64) -> Self {
        let idx = choices.iter().position(|v| *v == name).unwrap_or(0);
        // Shatter timing was calibrated directly at 240 ms against the recording.
        let base = if name == "shatter" { 240. } else { 260. };
        Self {
            at,
            mode: idx as u8,
            span: times[idx] as f32 * speed as f32 / (1000. * base),
        }
    }
    fn phase(self, now: Instant) -> f32 {
        now.duration_since(self.at).as_secs_f32() / self.span.max(f32::EPSILON)
    }
}
fn bezier(t: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
    let t = t.clamp(0., 1.);
    let mut u = t;
    let cubic = |x1, x2, u: f32| 3. * (1. - u) * u * ((1. - u) * x1 + u * x2) + u * u * u;
    for _ in 0..4 {
        let v = 1. - u;
        let dx = 3. * (v * v * x1 + 2. * v * u * (x2 - x1) + u * u * (1. - x2));
        u = (u - (cubic(x1, x2, u) - t) / dx.max(1e-6)).clamp(0., 1.);
    }
    cubic(y1, y2, u)
}
struct Burst {
    point: Point,
    anim: Animation,
    seed: u32,
    glyph: Option<(u16, u16, String)>,
}
#[derive(Default)]
pub struct Effects {
    pending: Option<Echo>,
    bursts: std::collections::VecDeque<Burst>,
    arrivals: Vec<(Point, Animation)>,
    serial: u32,
    lift: Option<Instant>,
    prompt: Option<u64>,
    pub active: bool,
}
impl Motion {
    fn lift_span(&self) -> f32 {
        let ms = if self.feed_lift == "spring" {
            400.
        } else {
            250.
        };
        ms * self.duration.max(1) as f32 / 260000.
    }
    pub fn enabled(&self) -> bool {
        self.duration > 0
            && self.reduce_motion != "on"
            && !(self.reduce_motion == "system" && system_reduced())
    }
}
impl Effects {
    // Only a corresponding PTY echo may start an effect. Never retain typed bytes.
    pub fn expect(&mut self, s: &Screen, bytes: &[u8]) {
        self.pending = None;
        if !matches!(bytes, [127 | 8]) {
            for burst in &mut self.bursts {
                burst.glyph = None;
            }
        }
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
        let changed = self.prompt.replace(prompts).is_some_and(|n| n != prompts);
        if changed {
            self.pending = None;
            self.bursts.clear();
            self.arrivals.clear();
        }
        if changed && view.dock.is_some() && m.feed_lift != "off" {
            self.lift = Some(now);
        }
        if let Some(e) = self.pending.take() {
            let (r, c) = s.cursor_position();
            if r == e.row && now.duration_since(e.at) < Duration::from_millis(400) {
                let point = view.display(s, r, e.col);
                let current = s.cell(r, e.col).map_or("", |cell| cell.contents());
                if e.erase && c == e.col && !e.old.trim().is_empty() && m.delete_mode != "off" {
                    if self.bursts.len() >= 68 {
                        self.bursts.pop_front();
                    }
                    self.serial = self.serial.wrapping_add(1);
                    self.arrivals.retain(|(p, _)| *p != point);
                    self.bursts.push_back(Burst {
                        point,
                        anim: Animation::new(now, &m.delete_mode, ERASE, &ERASE_MS, m.duration),
                        seed: self.serial,
                        glyph: (current.trim().is_empty()
                            && (view.dock == Some(r)
                                || (view.dock.is_none()
                                    && s.is_prompt(r)
                                    && s.input_start(r).is_some_and(|start| e.col >= start))))
                        .then_some((r, e.col, e.old)),
                    });
                } else if !e.erase
                    && c > e.col
                    && c - e.col <= 2
                    && !current.trim().is_empty()
                    && current != e.old
                    && m.keypress != "off"
                {
                    if self.arrivals.len() == 8 {
                        self.arrivals.remove(0);
                    }
                    self.arrivals.push((
                        point,
                        Animation::new(now, &m.keypress, KEYS, &KEY_MS, m.duration),
                    ));
                } else if current == e.old && c == e.col + u16::from(e.erase) {
                    self.pending = Some(e);
                }
            }
        }
        self.bursts.retain(|b| b.anim.phase(now) < 1.);
        self.arrivals.retain(|(_, a)| a.phase(now) < 1.);
        if self
            .lift
            .is_some_and(|at| now.duration_since(at).as_secs_f32() >= m.lift_span())
        {
            self.lift = None;
        }
        self.active = !self.bursts.is_empty() || !self.arrivals.is_empty() || self.lift.is_some();
    }
    pub fn lift_offset(&self, pitch: i32, m: &Motion, now: Instant) -> i32 {
        let Some(at) = self.lift else { return 0 };
        let curve = if m.feed_lift == "spring" {
            [0.18, 1.5, 0.36, 1.]
        } else {
            [0.22, 0.9, 0.24, 1.]
        };
        let t = now.duration_since(at).as_secs_f32() / m.lift_span();
        ((1. - bezier(t, curve)) * pitch as f32).round() as i32
    }
    pub fn keypress(&self, point: Point, view: View, now: Instant) -> vt_atlas::GlyphMotion {
        let Some((_, a)) = self.arrivals.iter().rev().find(|(p, _)| *p == point) else {
            return Default::default();
        };
        vt_atlas::GlyphMotion {
            mode: a.mode,
            piece: 0,
            phase: (a.phase(now) * 65535.) as u16,
            cell: view.cell as u16,
            pitch: view.pitch as u16,
        }
    }
    pub fn erasing(&self) -> bool {
        self.bursts.iter().any(|b| b.glyph.is_some())
    }
    pub fn ghosts<'a>(
        &'a self,
        s: &'a Screen,
        view: View,
        scale: f32,
        duration: u64,
        now: Instant,
    ) -> impl Iterator<Item = (Point, &'a str, f32, vt_atlas::GlyphMotion)> {
        self.bursts.iter().filter_map(move |burst| {
            let &(row, col, ref glyph) = burst.glyph.as_ref()?;
            let (x, y) = burst.point;
            if view.display(s, row, col) != (x, y)
                || !s.cell(row, col)?.contents().trim().is_empty()
            {
                return None;
            }
            if burst.anim.mode != 8 {
                return Some((
                    (x, y),
                    glyph.as_str(),
                    1.,
                    vt_atlas::GlyphMotion {
                        mode: 10 + burst.anim.mode,
                        piece: 0,
                        phase: (burst.anim.phase(now) * 65535.) as u16,
                        cell: (scale * 256.) as u16,
                        pitch: view.pitch as u16,
                    },
                ));
            }
            let age =
                now.duration_since(burst.anim.at).as_secs_f32() * 240. / duration.max(1) as f32;
            if age >= 0.70 {
                return None;
            }
            let t = ((age - 0.15) / 0.55).max(0.);
            let alpha = 1. - t * t * (3. - 2. * t);
            #[cfg(feature = "e2e")]
            eprintln!(
                "erase sample {} {alpha}",
                now.duration_since(burst.anim.at).as_secs_f32()
            );
            Some((
                (x, y - (6. * scale * age).round() as i32),
                glyph.as_str(),
                alpha,
                Default::default(),
            ))
        })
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
            let t = now.duration_since(burst.anim.at).as_secs_f32() * 240. / duration.max(1) as f32;
            let (x, y) = burst.point;
            if burst.anim.mode != 8 {
                let q = burst.anim.phase(now);
                if burst.anim.mode == 1 && q > 0.48 {
                    let a = (255. * (1. - q)) as u8;
                    particles.push((
                        (x + view.cell / 2, y + view.pitch / 2),
                        scale.ceil() as u16,
                        a,
                    ));
                } else if burst.anim.mode == 7 {
                    for k in 0..4 {
                        let p = (
                            x + view.cell * k / 4,
                            y + (view.pitch as f32 * (1. - q) - q * scale * (k + 1) as f32 * 3.)
                                as i32,
                        );
                        if p.1 >= view.bounds[1] {
                            particles.push((p, scale.ceil() as u16, (255. * (1. - q)) as u8));
                        }
                    }
                }
                continue;
            }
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
/// Each pane owns its own labels so switching panes cannot animate another session's path.
#[derive(Default)]
pub struct Footer {
    pub path: StatusField,
    pub repo: StatusField,
    pub message: StatusField,
}

#[derive(Default)]
pub struct StatusField {
    current: Option<String>,
    previous: String,
    start: Option<Instant>,
}
impl StatusField {
    pub fn sample(&mut self, text: &str, span_ms: f32, motion: &Motion, now: Instant) -> f32 {
        if self.current.as_deref() != Some(text) {
            if let Some(old) = self.current.replace(text.to_owned()) {
                self.previous = old;
                self.start = Some(now);
            }
        }
        if let Some(start) = self.start {
            if motion.status_bar_animation == "on" && motion.enabled() {
                let t = now.duration_since(start).as_secs_f32() * 260000.
                    / (span_ms * motion.duration as f32);
                if t < 1. {
                    return bezier(t, [0.22, 0.9, 0.24, 1.]);
                }
            }
            self.start = None;
            self.previous.clear();
        }
        1.
    }
    pub fn previous(&self) -> &str {
        &self.previous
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
    fn all_glyph_modes_follow_echo_and_expire() {
        for (i, &key) in KEYS.iter().enumerate() {
            let mut p = vt100::Parser::new(10, 40, 0);
            let mut fx = Effects::default();
            let m = Motion {
                keypress: key.into(),
                delete_mode: ERASE[i % ERASE.len()].into(),
                reduce_motion: "off".into(),
                ..Default::default()
            };
            fx.expect(p.screen(), b"a");
            p.process(b"a");
            let now = Instant::now();
            fx.update(p.screen(), view(), 1, &m, now);
            let point = view().display(p.screen(), 0, 0);
            assert_eq!(fx.keypress(point, view(), now).mode, i as u8);
            fx.expect(p.screen(), &[127]);
            p.process(b"\x08 \x08");
            let now = Instant::now();
            fx.update(p.screen(), view(), 1, &m, now);
            assert_eq!(fx.erasing(), m.delete_mode != "off");
            if let Some(b) = fx.bursts.front() {
                assert_eq!(b.anim.mode as usize, i % ERASE.len());
            }
            fx.update(p.screen(), view(), 1, &m, now + Duration::from_secs(1));
            assert!(!fx.active);
        }
    }
    #[test]
    fn cursor_styles_settle_and_leave_no_trail() {
        for &style in CURSORS {
            let mut c = Cursor {
                focused: true,
                cell: 9,
                pitch: 17,
                ..Default::default()
            };
            let m = Motion {
                cursor_motion: style.into(),
                reduce_motion: "off".into(),
                ..Default::default()
            };
            let now = Instant::now();
            c.sample((18, 32), true, &m, now);
            let end = (108, 32);
            c.sample(end, true, &m, now);
            let pos = c.sample(end, true, &m, now + Duration::from_millis(32));
            match style {
                "arc" => assert!(pos.1 < 32),
                "smear" | "phosphor" => assert!(!c.trail.is_empty()),
                "squash" => assert!(c.stretch > 1.),
                "spring" => {
                    assert!(c.sample(end, true, &m, now + Duration::from_millis(160)).0 > 108)
                }
                "off" => assert_eq!(pos, end),
                _ => assert!(pos.0 < 108),
            }
            assert_eq!(c.sample(end, true, &m, now + Duration::from_secs(1)), end);
            assert!(!c.running() && c.trail.is_empty());
        }
    }
    #[test]
    fn status_transitions_only_on_change() {
        let mut f = StatusField::default();
        let mut m = Motion {
            reduce_motion: "off".into(),
            ..Default::default()
        };
        let t = Instant::now();
        assert_eq!(f.sample("a", 150., &m, t), 1.);
        assert!(f.sample("b", 150., &m, t) < 1.);
        assert_eq!(f.previous(), "a");
        assert_eq!(f.sample("b", 150., &m, t + Duration::from_millis(200)), 1.);
        m.status_bar_animation = "off".into();
        assert_eq!(f.sample("c", 150., &m, t), 1.);
        assert!(f.previous().is_empty());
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
        let ghost = |ms| {
            fx.ghosts(p.screen(), view(), 1., 240, now + Duration::from_millis(ms))
                .next()
        };
        assert_eq!(ghost(0).unwrap().1, "c");
        assert!((0.15..0.20).contains(&ghost(550).unwrap().2));
        assert!(ghost(710).is_none());
        fx.expect(p.screen(), b"x");
        assert!(fx.ghosts(p.screen(), view(), 1., 240, now).next().is_none());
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
