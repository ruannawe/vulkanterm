pub const DISAMBIGUATE: u8 = 1;
pub const ALTERNATE: u8 = 4;
pub const TEXT: u8 = 16;
const SUPPORTED: u8 = DISAMBIGUATE | ALTERNATE | TEXT;

#[derive(Default)]
pub(super) struct Stack(Vec<u8>);
impl Stack {
    pub(super) fn flags(&self) -> u8 {
        self.0.last().copied().unwrap_or_default()
    }
    pub(super) fn update(&mut self, op: u8, params: &[&[u16]]) {
        let (value, mode) = match params {
            [] => (0, 1),
            [&[value]] => (value, 1),
            [&[value], &[mode]] if op == b'=' => (value, mode),
            _ => return,
        };
        let bits = value as u8 & SUPPORTED;
        match op {
            b'>' => {
                if self.0.len() == 8 {
                    self.0.remove(0);
                }
                self.0.push(bits);
            }
            b'<' => self
                .0
                .truncate(self.0.len().saturating_sub(value.max(1) as usize)),
            b'=' => {
                if self.0.is_empty() {
                    self.0.push(0);
                }
                let top = self.0.last_mut().unwrap();
                *top = match mode {
                    2 => *top | bits,
                    3 => *top & !bits,
                    _ => bits,
                };
            }
            _ => {}
        }
    }
}

#[test]
fn stacks_follow_the_live_screen_and_reset_on_ris() {
    let mut p = vt100::Parser::new_with_callbacks(3, 24, 0, super::Hooks::default());
    for byte in b"\x1b[?u\x1b[>31u\x1b[?u\x1b[>1u\x1b[=4;2u\x1b[?u\x1b[=1;3u\x1b[?u\x1b[<u\x1b[?u" {
        p.process(&[*byte]);
    }
    assert_eq!(
        p.callbacks().replies,
        b"\x1b[?0u\x1b[?21u\x1b[?5u\x1b[?4u\x1b[?21u"
    );
    p.callbacks_mut().replies.clear();
    p.process(b"\x1b[?1049h\x1b[?u\x1b[=1u\x1b[?1049l\x1b[?u\x1b[?1049h\x1b[?u\x1bc\x1b[?u\x1b[?1049h\x1b[?u");
    assert_eq!(
        p.callbacks().replies,
        b"\x1b[?0u\x1b[?21u\x1b[?1u\x1b[?0u\x1b[?0u"
    );
    for n in 0..=8 {
        p.process(format!("\x1b[>{n}u").as_bytes());
    }
    p.process(b"\x1b[<7u\x1b[?u\x1b[<99u\x1b[?u");
    assert!(p.callbacks().replies.ends_with(b"\x1b[?1u\x1b[?0u"));
}
