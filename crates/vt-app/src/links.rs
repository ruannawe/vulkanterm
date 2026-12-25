use vt_shell::Screen;
#[derive(PartialEq, Debug)]
pub struct Link {
    pub pane: usize,
    pub row: u16,
    pub first: u16,
    pub last: u16,
    pub url: String,
}
fn web_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.is_empty()
        && !rest.starts_with(['/', '?', '#'])
        && url.len() <= 2048
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}
impl Link {
    pub fn at(s: &Screen, pane: usize, (row, col): (u16, u16)) -> Option<Self> {
        let width = s.size().1;
        let (mut first, mut last) = (col, col);
        let url = if let Some(url) = s.hyperlink(row, col) {
            while first > 0 && s.hyperlink(row, first - 1) == Some(url) {
                first -= 1
            }
            while last + 1 < width && s.hyperlink(row, last + 1) == Some(url) {
                last += 1
            }
            url.to_owned()
        } else {
            let token = |i| {
                s.cell(row, i).is_some_and(|c| {
                    !c.contents().trim().is_empty()
                        && !matches!(c.contents(), "<" | ">" | "\"" | "'")
                })
            };
            if !token(col) {
                return None;
            }
            while first > 0 && token(first - 1) {
                first -= 1
            }
            while last + 1 < width && token(last + 1) {
                last += 1
            }
            let text = s.contents_between(row, first, row, last + 1);
            let cleaned = text.trim_end_matches(['.', ',', ')', ']']);
            last = last.saturating_sub((text.len() - cleaned.len()) as u16);
            if col > last {
                return None;
            }
            cleaned.to_owned()
        };
        web_url(&url).then_some(Self {
            pane,
            row,
            first,
            last,
            url,
        })
    }
    pub fn open(&self) {
        let url = self.url.clone();
        std::thread::spawn(move || {
            if let Err(e) = std::process::Command::new("xdg-open").arg(url).status() {
                tracing::warn!("xdg-open: {e}")
            }
        });
    }
}
#[test]
fn detects_only_http_and_keeps_explicit_target_on_resize() {
    let mut p = vt100::Parser::new(5, 40, 10);
    p.process(
        b"https://example.org. file:///tmp/a\r\n\x1b]8;;https://example.com\x07hello\x1b]8;;\x07",
    );
    assert_eq!(
        Link::at(p.screen(), 0, (0, 3)).unwrap().url,
        "https://example.org"
    );
    assert!(Link::at(p.screen(), 0, (0, 23)).is_none());
    p.screen_mut().reflow(5, 25, &mut []);
    assert_eq!(
        Link::at(p.screen(), 0, (2, 1)).unwrap().url,
        "https://example.com"
    );
    p.process(b"\rxxxxx");
    assert!(Link::at(p.screen(), 0, (2, 1)).is_none());
}
