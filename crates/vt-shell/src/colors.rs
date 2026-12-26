//! OSC colors belong to a PTY. Queries and the grid share the same lookup.
use std::io::Write;
pub type Rgb = [u8; 3];

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
}

#[derive(Default, Clone)]
pub struct Colors {
    pub(crate) base: Palette,
    ansi: [Option<Rgb>; 16],
    pub foreground: Option<Rgb>,
    pub background: Option<Rgb>,
    pub cursor: Option<Rgb>,
}

fn index(bytes: &[u8]) -> Option<u8> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn parse(spec: &[u8]) -> Option<Rgb> {
    let text = std::str::from_utf8(spec).ok()?;
    if let Some(hex) = text.strip_prefix('#') {
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        return Some([r, g, b]);
    }
    let mut parts = text.strip_prefix("rgb:")?.split('/');
    let mut rgb = [0; 3];
    for channel in &mut rgb {
        let s = parts.next()?;
        if !(1..=4).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *channel = if s.len() == 1 {
            u8::from_str_radix(s, 16).ok()? * 17
        } else {
            u8::from_str_radix(&s[..2], 16).ok()?
        };
    }
    parts.next().is_none().then_some(rgb)
}

fn reply(out: &mut Vec<u8>, code: u8, idx: Option<u8>, [r, g, b]: Rgb, bel: bool) {
    write!(out, "\x1b]{code};").unwrap();
    if let Some(i) = idx {
        write!(out, "{i};").unwrap();
    }
    write!(out, "rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}").unwrap();
    out.extend_from_slice(if bel { b"\x07" } else { b"\x1b\\" });
}

impl Colors {
    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi[i as usize].unwrap_or(self.base.ansi[i as usize]),
            16..=231 => {
                let n = i - 16;
                [n / 36, n / 6 % 6, n % 6].map(|v| if v == 0 { 0 } else { 55 + 40 * v })
            }
            _ => [8 + (i - 232) * 10; 3],
        }
    }
    pub(crate) fn osc(&mut self, params: &[&[u8]], bel: bool, out: &mut Vec<u8>) {
        let Some((&kind, args)) = params.split_first() else {
            return;
        };
        match kind {
            b"4" => {
                for pair in args.chunks_exact(2) {
                    let Some(i) = index(pair[0]) else { continue };
                    if pair[1] == b"?" {
                        reply(out, 4, Some(i), self.indexed(i), bel);
                    } else if let Some(slot) = self.ansi.get_mut(i as usize) {
                        if let Some(color) = parse(pair[1]) {
                            *slot = Some(color);
                        }
                    }
                }
            }
            b"104" if args.is_empty() => self.ansi.fill(None),
            b"104" => {
                for arg in args {
                    if let Some(slot) = index(arg).and_then(|i| self.ansi.get_mut(i as usize)) {
                        *slot = None;
                    }
                }
            }
            b"110" => self.foreground = None,
            b"111" => self.background = None,
            b"112" => self.cursor = None,
            b"10" | b"11" | b"12" => {
                let Some(&spec) = args.first() else { return };
                let (code, slot, default) = match kind {
                    b"10" => (10, &mut self.foreground, self.base.foreground),
                    b"11" => (11, &mut self.background, self.base.background),
                    _ => (12, &mut self.cursor, self.base.cursor),
                };
                if spec == b"?" {
                    reply(out, code, None, slot.unwrap_or(default), bel);
                } else if let Some(color) = parse(spec) {
                    *slot = Some(color);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Hooks;
    #[test]
    fn queries_follow_overrides_and_match_terminators() {
        let mut p = vt100::Parser::new_with_callbacks(5, 20, 0, Hooks::default());
        for b in
            b"\x1b]4;1;#abcDEF;1;?;196;?;255;?;256;?\x07\x1b]11;rgb:f/12a/abcd\x1b\\\x1b]11;?\x1b\\"
        {
            p.process(&[*b]);
        }
        assert_eq!(p.callbacks().replies,b"\x1b]4;1;rgb:abab/cdcd/efef\x07\x1b]4;196;rgb:ffff/0000/0000\x07\x1b]4;255;rgb:eeee/eeee/eeee\x07\x1b]11;rgb:ffff/1212/abab\x1b\\");
    }
    #[test]
    fn invalid_specs_and_fixed_indices_do_not_change_colors() {
        let mut c = Colors::default();
        let mut out = vec![];
        c.osc(
            &[b"4", b"1", b"#abcdef", b"196", b"#123456"],
            true,
            &mut out,
        );
        for bad in [
            "#abc",
            "#é1234",
            "rgb:/a/b",
            "rgb:1/2/3/4",
            "rgb:12345/1/1",
            "rgb:1g/2/3",
        ] {
            c.osc(&[b"4", b"1", bad.as_bytes()], true, &mut out);
        }
        assert_eq!(c.indexed(1), [171, 205, 239]);
        assert_eq!(c.indexed(196), [255, 0, 0]);
        assert!(out.is_empty());
    }
    #[test]
    fn selective_resets_use_current_theme_and_survive_terminal_reset() {
        let mut p = vt100::Parser::new_with_callbacks(4, 20, 0, Hooks::default());
        p.process(b"\x1b]4;1;#ffffff;2;#123456\x07\x1b]10;#abcdef\x07\x1b]11;#112233\x07\x1b]12;#445566\x07\x1bc");
        p.callbacks_mut().colors.base.ansi[1] = [42; 3];
        p.callbacks_mut().colors.base.foreground = [16; 3];
        p.process(b"\x1b]104;1;999\x07\x1b]110\x07\x1b]10;?\x07");
        let c = &p.callbacks().colors;
        assert_eq!(c.indexed(1), [42; 3]);
        assert_eq!(c.indexed(2), [18, 52, 86]);
        assert_eq!(c.background, Some([17, 34, 51]));
        assert_eq!(c.cursor, Some([68, 85, 102]));
        assert_eq!(p.callbacks().replies, b"\x1b]10;rgb:1010/1010/1010\x07");
        p.process(b"\x1b]104\x07\x1b]111\x07\x1b]112\x07");
        let c = &p.callbacks().colors;
        assert_eq!(c.indexed(2), [0; 3]);
        assert_eq!((c.foreground, c.background, c.cursor), (None, None, None));
    }
}
