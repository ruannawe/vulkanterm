//! Desktop notification requests: OSC 9, OSC 777 and Kitty's OSC 99 protocol.
//! https://sw.kovidgoyal.net/kitty/desktop-notifications/
use std::mem::take;

const TEXT: usize = 1024;
const PAYLOAD: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Always,
    Unfocused,
    Invisible,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// Chosen by the program. Empty when it did not provide one.
    pub id: String,
    pub title: String,
    pub body: String,
    pub app: String,
    pub category: String,
    pub icons: Vec<String>,
    pub buttons: Vec<String>,
    pub sound: String,
    pub urgency: u8,
    /// Milliseconds. -1 leaves it to the desktop and 0 never expires.
    pub timeout: i32,
    pub when: When,
    pub focus: bool,
    pub report: bool,
    pub report_close: bool,
}

impl Default for Notification {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            body: String::new(),
            app: String::new(),
            category: String::new(),
            icons: vec![],
            buttons: vec![],
            sound: String::new(),
            urgency: 1,
            timeout: -1,
            when: When::Always,
            focus: true,
            report: false,
            report_close: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Show(Box<Notification>),
    Close(String),
    /// List the notifications of this pane that are still on screen.
    Alive(String),
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Payload {
    #[default]
    Title,
    Body,
    Buttons,
    Unsupported,
}

/// A notification may arrive in several chunks, with base64 split anywhere.
#[derive(Default)]
struct Draft {
    note: Notification,
    kind: Payload,
    data: Vec<u8>,
    bits: (u32, u8),
}

impl Draft {
    fn push(&mut self, kind: Payload, encoded: bool, payload: &[u8]) {
        if self.kind != kind {
            self.commit();
            self.kind = kind;
        }
        let room = PAYLOAD.saturating_sub(self.data.len());
        if encoded {
            decode(payload, &mut self.bits, &mut self.data);
            self.data.truncate(PAYLOAD);
        } else {
            self.data.extend(payload.iter().take(room));
        }
    }

    fn commit(&mut self) {
        self.bits = (0, 0);
        let data = take(&mut self.data);
        let text = String::from_utf8_lossy(&data);
        let note = &mut self.note;
        match self.kind {
            Payload::Title => append(&mut note.title, &text),
            Payload::Body => append(&mut note.body, &text),
            Payload::Buttons => {
                let labels = text.split('\u{2028}').map(|s| clean(s, 256));
                note.buttons.extend(labels.filter(|s| !s.is_empty()));
                note.buttons.truncate(8);
            }
            Payload::Unsupported => {}
        }
    }
}

#[derive(Default)]
pub struct Notifications {
    pub queue: Vec<Request>,
    draft: Option<Draft>,
}

impl Notifications {
    /// Returns the text that summarizes the notification in the footer.
    pub fn show(&mut self, mut note: Notification) -> Option<String> {
        if note.title.trim().is_empty() {
            note.title = take(&mut note.body);
        }
        if note.title.trim().is_empty() {
            return None;
        }
        let text = if note.body.is_empty() {
            &note.title
        } else {
            &note.body
        };
        let summary = clean(&text.replace('\n', " "), 256);
        self.push(Request::Show(Box::new(note)));
        Some(summary)
    }

    fn push(&mut self, request: Request) {
        // A program that floods the terminal cannot grow this without bound.
        if self.queue.len() < 64 {
            self.queue.push(request);
        }
    }

    pub fn osc99(
        &mut self,
        metadata: &[u8],
        payload: &[u8],
        replies: &mut Vec<u8>,
    ) -> Option<String> {
        let metadata = String::from_utf8_lossy(metadata);
        let keys = || metadata.split(':').filter_map(|part| part.split_once('='));
        let last = |key: &str| {
            keys()
                .filter(|(k, _)| *k == key)
                .map(|(_, v)| v)
                .next_back()
        };
        let id: String = last("i")
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "-_+.".contains(*c))
            .take(512)
            .collect();
        let kind = match last("p").unwrap_or("title") {
            "title" => Payload::Title,
            "body" => Payload::Body,
            "buttons" => Payload::Buttons,
            "?" => {
                let id = if id.is_empty() { "0" } else { &id };
                replies.extend(
                    format!(
                        "\x1b]99;i={id}:p=?;a=focus,report:o=always,unfocused,invisible:u=0,1,2\
                         :p=title,body,?,close,alive,buttons:c=1:w=1:s=system,silent\x1b\\"
                    )
                    .bytes(),
                );
                return None;
            }
            "close" | "alive" if id.is_empty() => return None,
            "close" => {
                self.push(Request::Close(id));
                return None;
            }
            "alive" => {
                self.push(Request::Alive(id));
                return None;
            }
            _ => Payload::Unsupported,
        };
        let mut draft = self
            .draft
            .take()
            .filter(|draft| draft.note.id == id)
            .unwrap_or_default();
        draft.note.id = id;
        for (key, value) in keys() {
            draft.note.set(key, value);
        }
        draft.push(kind, last("e") == Some("1"), payload);
        if last("d") == Some("0") {
            self.draft = Some(draft);
            return None;
        }
        draft.commit();
        self.show(draft.note)
    }
}

impl Notification {
    fn set(&mut self, key: &str, value: &str) {
        let text = || {
            let mut data = vec![];
            decode(value.as_bytes(), &mut (0, 0), &mut data);
            clean(&String::from_utf8_lossy(&data), 256)
        };
        match key {
            "a" => {
                for action in value.split(',') {
                    let enabled = !action.starts_with('-');
                    match action.trim_start_matches(['+', '-']) {
                        "focus" => self.focus = enabled,
                        "report" => self.report = enabled,
                        _ => {}
                    }
                }
            }
            "o" => match value {
                "always" => self.when = When::Always,
                "unfocused" => self.when = When::Unfocused,
                "invisible" => self.when = When::Invisible,
                _ => {}
            },
            "u" => {
                if let Some(level) = value.parse().ok().filter(|&n| n <= 2) {
                    self.urgency = level;
                }
            }
            "w" => {
                if let Ok(ms) = value.parse::<i32>() {
                    self.timeout = ms.max(-1);
                }
            }
            "c" => self.report_close = value != "0",
            "f" => self.app = text(),
            "s" => self.sound = text(),
            "t" if self.category.is_empty() => self.category = text(),
            "n" if self.icons.len() < 8 => self.icons.push(text()),
            _ => {}
        }
    }
}

fn append(target: &mut String, text: &str) {
    let room = TEXT.saturating_sub(target.chars().count());
    target.push_str(&clean(text, room));
}

pub fn clean(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|&c| c == '\n' || !c.is_control())
        .take(limit)
        .collect()
}

pub(crate) fn decode(input: &[u8], (acc, bits): &mut (u32, u8), out: &mut Vec<u8>) {
    for &b in input {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                (*acc, *bits) = (0, 0);
                continue;
            }
            _ => continue,
        };
        *acc = (*acc << 6 | u32::from(value)) & 0xffff;
        *bits += 6;
        if *bits >= 8 {
            *bits -= 8;
            out.push((*acc >> *bits) as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(n: &mut Notifications, chunks: &[(&str, &str)]) -> Vec<Request> {
        for (meta, payload) in chunks {
            n.osc99(meta.as_bytes(), payload.as_bytes(), &mut vec![]);
        }
        take(&mut n.queue)
    }
    fn shown(requests: Vec<Request>) -> Notification {
        match <[Request; 1]>::try_from(requests) {
            Ok([Request::Show(note)]) => *note,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn chunks_share_an_identifier_and_keep_their_metadata() {
        let mut n = Notifications::default();
        let note = shown(feed(
            &mut n,
            &[
                ("i=a!1:d=0:u=2:a=-focus,report:c=1:w=500", "Olá "),
                ("i=a1:d=0", "mundo"),
                ("i=a1:d=0:p=body:e=1", "Y29ycG"),
                ("i=a1:d=0:p=body:e=1", "8="),
                ("i=a1:p=buttons:o=unfocused", "Sim\u{2028}Não"),
            ],
        ));
        assert_eq!(
            note,
            Notification {
                id: "a1".into(),
                title: "Olá mundo".into(),
                body: "corpo".into(),
                buttons: vec!["Sim".into(), "Não".into()],
                urgency: 2,
                timeout: 500,
                when: When::Unfocused,
                focus: false,
                report: true,
                report_close: true,
                ..Default::default()
            }
        );
        // An unfinished notification never leaks into another one.
        let note = shown(feed(&mut n, &[("i=x:d=0", "lost"), ("i=y", "kept")]));
        assert_eq!((&*note.id, &*note.title), ("y", "kept"));
        assert!(note.focus && !note.report);
    }

    #[test]
    fn names_are_encoded_and_a_lone_body_becomes_the_title() {
        let note = shown(feed(
            &mut Notifications::default(),
            &[(
                "p=body:f=YXBw:n=ZXJyb3I=:n=YXBw:t=aW0=:s=c2lsZW50:z=1:bad",
                "text\x07",
            )],
        ));
        assert_eq!((&*note.title, &*note.body), ("text", ""));
        assert_eq!((&*note.app, &*note.category), ("app", "im"));
        assert_eq!(note.icons, ["error", "app"]);
        assert_eq!(note.sound, "silent");
    }

    #[test]
    fn control_requests_and_empty_messages_show_nothing() {
        let mut n = Notifications::default();
        assert_eq!(
            feed(
                &mut n,
                &[
                    ("i=a:p=close", ""),
                    ("p=close", ""),
                    ("i=b:p=alive", ""),
                    ("i=c", " "),
                    ("i=d:p=icon:e=1", "AAAA"),
                ]
            ),
            [Request::Close("a".into()), Request::Alive("b".into())]
        );
        let mut replies = vec![];
        n.osc99(b"i=q:p=?", b"", &mut replies);
        let reply = String::from_utf8(replies).unwrap();
        assert!(reply.starts_with("\x1b]99;i=q:p=?;a=focus,report:"));
        assert!(reply.ends_with("\x1b\\") && n.queue.is_empty());
        for _ in 0..1000 {
            n.osc99(b"", b"flood", &mut vec![]);
        }
        assert_eq!(n.queue.len(), 64);
    }

    #[test]
    fn long_payloads_are_limited() {
        let long = "é".repeat(PAYLOAD);
        let mut n = Notifications::default();
        let note = shown(feed(&mut n, &[("i=a:d=0", &long), ("i=a", &long)]));
        assert_eq!(note.title.chars().count(), TEXT);
    }
}
