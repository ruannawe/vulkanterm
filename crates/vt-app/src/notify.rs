//! Desktop notifications over the session bus, without helper programs.
//! https://specifications.freedesktop.org/notification-spec/latest/
use crate::AppState;
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    delegate_activation,
    reexports::calloop::{channel, LoopHandle},
    shell::WaylandSurface,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
    time::{Duration, Instant},
};
use vt_shell::notify::{Notification, Request, When};
use zbus::{
    blocking::{connection::Builder, Proxy},
    zvariant::Value,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

enum Job {
    Request(usize, Request),
    Signal(Signal),
    /// The session bus went away. The next notification connects again.
    Lost,
}
enum Signal {
    Token(u32, String),
    Action(u32, String),
    Closed(u32),
}

/// What the terminal must do after the user or the desktop acts on a notification.
struct Event {
    pane: usize,
    focus: Option<String>,
    reply: Option<String>,
}

/// Starts its threads and the bus connection with the first notification.
#[derive(Default)]
pub struct Notifier(Option<SyncSender<Job>>);

impl Notifier {
    fn send(&mut self, handle: &LoopHandle<'static, AppState>, pane: usize, request: Request) {
        if self.0.is_none() {
            match start(handle) {
                Ok(jobs) => self.0 = Some(jobs),
                Err(err) => return tracing::warn!("notifications: {err}"),
            }
        }
        // Never block the interface on a slow notification service.
        if self
            .0
            .as_ref()
            .unwrap()
            .try_send(Job::Request(pane, request))
            .is_err()
        {
            tracing::warn!("notifications: queue full");
        }
    }
}

fn start(handle: &LoopHandle<'static, AppState>) -> std::io::Result<SyncSender<Job>> {
    let (events, source) = channel::channel();
    let (jobs, queue) = sync_channel(64);
    let worker = Worker {
        jobs: jobs.clone(),
        events,
        server: None,
        live: vec![],
    };
    std::thread::Builder::new()
        .name("notifications".into())
        .spawn(move || worker.run(queue))?;
    handle
        .insert_source(source, |event, _, app| {
            if let channel::Event::Msg(event) = event {
                app.notification_event(event);
            }
        })
        .map_err(|err| std::io::Error::other(err.error))?;
    Ok(jobs)
}

struct Server {
    proxy: Proxy<'static>,
    markup: bool,
    actions: bool,
}

impl Server {
    fn connect(timeout: Duration) -> zbus::Result<Self> {
        let bus = Builder::session()?.method_timeout(timeout).build()?;
        let proxy = Proxy::new(&bus, NAME, PATH, NAME)?;
        let capabilities: Vec<String> = proxy.call("GetCapabilities", &())?;
        let has = |name: &str| capabilities.iter().any(|c| c == name);
        Ok(Self {
            markup: has("body-markup"),
            actions: has("actions"),
            proxy,
        })
    }

    fn notify(&self, note: &Notification, replaces: u32) -> zbus::Result<u32> {
        let app = if note.app.is_empty() {
            "VulkanTerm"
        } else {
            &note.app
        };
        let body = if self.markup {
            escape(&note.body)
        } else {
            note.body.clone()
        };
        let numbers: Vec<_> = (1..=note.buttons.len()).map(|n| n.to_string()).collect();
        let mut actions = vec![];
        if self.actions {
            actions.extend(["default", "Open"]);
            for (number, label) in numbers.iter().zip(&note.buttons) {
                actions.extend([number.as_str(), label]);
            }
        }
        let mut hints = HashMap::from([
            ("urgency", Value::from(note.urgency)),
            ("desktop-entry", Value::from("vulkanterm")),
        ]);
        if !note.category.is_empty() {
            hints.insert("category", Value::from(&note.category));
        }
        match &*note.sound {
            "" | "system" => {}
            "silent" => {
                hints.insert("suppress-sound", Value::from(true));
            }
            name => {
                hints.insert("sound-name", Value::from(standard(name).unwrap_or(name)));
            }
        }
        self.proxy.call(
            "Notify",
            &(
                app,
                replaces,
                icon(note),
                &note.title,
                body,
                actions,
                hints,
                note.timeout,
            ),
        )
    }
}

struct Live {
    server_id: u32,
    pane: usize,
    id: String,
    token: String,
    focus: bool,
    report: bool,
    report_close: bool,
    expires: Option<Instant>,
}

impl Live {
    fn reply(&self, rest: &str) -> String {
        let id = if self.id.is_empty() { "0" } else { &self.id };
        format!("\x1b]99;i={id}{rest}\x1b\\")
    }
}

/// Owns every notification on screen. Signals arrive through the same queue as
/// requests, so a click is never handled before its notification is recorded.
struct Worker {
    jobs: SyncSender<Job>,
    events: channel::Sender<Event>,
    server: Option<Server>,
    live: Vec<Live>,
}

impl Worker {
    fn run(mut self, queue: Receiver<Job>) {
        loop {
            let next = self.live.iter().filter_map(|n| n.expires).min();
            let job = match next {
                Some(at) => queue.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match job {
                Ok(Job::Request(pane, request)) => {
                    if let Err(err) = self.request(pane, request) {
                        tracing::warn!("notifications: {err}");
                    }
                }
                Ok(Job::Signal(signal)) => self.signal(signal),
                Ok(Job::Lost) => {
                    self.server = None;
                    self.live.clear();
                }
                Err(RecvTimeoutError::Timeout) => self.expire(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn connect(&mut self) -> zbus::Result<&Server> {
        if self.server.is_none() {
            let server = Server::connect(Duration::from_secs(5))?;
            let signals = server.proxy.receive_all_signals()?;
            let jobs = self.jobs.clone();
            std::thread::Builder::new()
                .name("notify-signals".into())
                .spawn(move || {
                    for message in signals {
                        let header = message.header();
                        let body = message.body();
                        let signal = match header.member().map(|m| m.as_str()) {
                            Some("ActivationToken") => body
                                .deserialize()
                                .map(|(id, token)| Signal::Token(id, token)),
                            Some("ActionInvoked") => {
                                body.deserialize().map(|(id, key)| Signal::Action(id, key))
                            }
                            Some("NotificationClosed") => body
                                .deserialize::<(u32, u32)>()
                                .map(|(id, _)| Signal::Closed(id)),
                            _ => continue,
                        };
                        if let Ok(signal) = signal {
                            if jobs.send(Job::Signal(signal)).is_err() {
                                return;
                            }
                        }
                    }
                    let _ = jobs.send(Job::Lost);
                })
                .map_err(|err| zbus::Error::Failure(err.to_string()))?;
            self.server = Some(server);
        }
        Ok(self.server.as_ref().unwrap())
    }

    fn find(&self, pane: usize, id: &str) -> Option<usize> {
        let same = |n: &Live| !id.is_empty() && n.pane == pane && n.id == id;
        self.live.iter().position(same)
    }

    fn request(&mut self, pane: usize, request: Request) -> zbus::Result<()> {
        match request {
            Request::Show(note) => {
                let old = self.find(pane, &note.id);
                let replaces = old.map_or(0, |i| self.live[i].server_id);
                let server_id = self.connect()?.notify(&note, replaces)?;
                self.live
                    .retain(|n| n.server_id != server_id && n.server_id != replaces);
                if self.live.len() >= 128 {
                    self.live.remove(0);
                }
                self.live.push(Live {
                    server_id,
                    pane,
                    token: String::new(),
                    focus: note.focus,
                    report: note.report,
                    report_close: note.report_close,
                    expires: u64::try_from(note.timeout)
                        .ok()
                        .filter(|&ms| ms > 0)
                        .map(|ms| Instant::now() + Duration::from_millis(ms)),
                    id: note.id,
                });
            }
            Request::Close(id) => {
                if let Some(i) = self.find(pane, &id) {
                    self.close(i);
                }
            }
            Request::Alive(id) => {
                let ids: Vec<_> = self
                    .live
                    .iter()
                    .filter(|n| n.pane == pane && !n.id.is_empty())
                    .map(|n| n.id.as_str())
                    .collect();
                let reply = format!("\x1b]99;i={id}:p=alive;{}\x1b\\", ids.join(","));
                self.emit(pane, None, Some(reply));
            }
        }
        Ok(())
    }

    /// The service confirms with NotificationClosed. Without it, answer right away.
    fn close(&mut self, index: usize) {
        let id = self.live[index].server_id;
        let closed = self
            .server
            .as_ref()
            .is_some_and(|s| s.proxy.call::<_, _, ()>("CloseNotification", &id).is_ok());
        if !closed {
            self.signal(Signal::Closed(id));
        }
    }

    fn expire(&mut self) {
        let now = Instant::now();
        while let Some(i) = self
            .live
            .iter()
            .position(|n| n.expires.is_some_and(|at| at <= now))
        {
            self.live[i].expires = None;
            self.close(i);
        }
    }

    fn signal(&mut self, signal: Signal) {
        let (Signal::Token(id, _) | Signal::Action(id, _) | Signal::Closed(id)) = signal;
        // The bus also announces notifications from other programs.
        let Some(i) = self.live.iter().position(|n| n.server_id == id) else {
            return;
        };
        match signal {
            Signal::Token(_, token) => self.live[i].token = token,
            Signal::Action(_, key) => {
                let note = &mut self.live[i];
                let button = key.parse::<u8>().map_or(String::new(), |n| n.to_string());
                let token = std::mem::take(&mut note.token);
                let focus = note.focus.then_some(token);
                let reply = note.report.then(|| note.reply(&format!(";{button}")));
                self.emit(self.live[i].pane, focus, reply);
            }
            Signal::Closed(_) => {
                let note = self.live.remove(i);
                if note.report_close {
                    self.emit(note.pane, None, Some(note.reply(":p=close;")));
                }
            }
        }
    }

    fn emit(&self, pane: usize, focus: Option<String>, reply: Option<String>) {
        if focus.is_some() || reply.is_some() {
            let _ = self.events.send(Event { pane, focus, reply });
        }
    }
}

/// Used when the program fails to start from a desktop launcher.
pub fn report_failure(text: &str) {
    let result = Server::connect(Duration::from_secs(2)).and_then(|server| {
        let note = Notification {
            title: "VulkanTerm".into(),
            body: text.into(),
            ..Default::default()
        };
        server.notify(&note, 0)
    });
    if let Err(err) = result {
        tracing::debug!("notifications: {err}");
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn standard(name: &str) -> Option<&'static str> {
    Some(match name {
        "error" => "dialog-error",
        "warn" | "warning" => "dialog-warning",
        "info" => "dialog-information",
        "question" => "dialog-question",
        "help" => "system-help",
        "file-manager" => "system-file-manager",
        "system-monitor" => "utilities-system-monitor",
        "text-editor" => "utilities-text-editor",
        _ => return None,
    })
}

/// Services on NixOS may not search the user's profile, so prefer absolute paths.
fn icon(note: &Notification) -> String {
    for name in &note.icons {
        if let Some(name) = standard(name) {
            return name.into();
        }
        if let Some(path) = find_icon(name) {
            return path;
        }
    }
    find_icon(&note.app)
        .or_else(|| find_icon("vulkanterm"))
        .unwrap_or_else(|| "vulkanterm".into())
}

fn find_icon(name: &str) -> Option<String> {
    if name.is_empty() || name.starts_with('.') || name.contains('/') {
        return None;
    }
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("share")));
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")));
    let system = std::env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let dirs = installed
        .into_iter()
        .chain(home)
        .chain(std::env::split_paths(&system))
        .filter(|dir| dir.is_absolute());
    for dir in dirs {
        for size in [
            "256x256", "128x128", "scalable", "512x512", "64x64", "48x48",
        ] {
            for extension in ["png", "svg"] {
                let path = dir.join(format!("icons/hicolor/{size}/apps/{name}.{extension}"));
                if path.is_file() {
                    return path.into_os_string().into_string().ok();
                }
            }
        }
    }
    None
}

impl AppState {
    pub fn notify(&mut self, pane: usize, requests: Vec<Request>) {
        for request in requests {
            if let Request::Show(note) = &request {
                let focused = self.cursor.focused && self.ws.id() == pane;
                let hidden = match note.when {
                    When::Always => false,
                    When::Unfocused => focused,
                    When::Invisible => focused || (self.window_visible() && self.ws.shows(pane)),
                };
                if hidden {
                    continue;
                }
            }
            self.notifier.send(&self.handle, pane, request);
        }
    }

    fn window_visible(&self) -> bool {
        use wayland_client::Proxy;
        // Older compositors never say that a window is hidden.
        if self.window.xdg_toplevel().version() >= 6 {
            !self.suspended
        } else {
            self.cursor.focused
        }
    }

    fn notification_event(&mut self, event: Event) {
        if let Some(token) = event.focus {
            if self.reveal_pane(event.pane) {
                self.request_activation(token);
            }
        }
        if let Some(reply) = event.reply {
            let pane = if event.pane == self.ws.id() {
                Some(&mut self.active)
            } else {
                self.ws.hidden.get_mut(&event.pane)
            };
            if let Some(session) = pane.and_then(|p| p.session.as_mut()) {
                if let Err(err) = session.send(reply.as_bytes()) {
                    tracing::warn!("PTY input: {err}");
                }
            }
        }
    }

    fn request_activation(&self, token: String) {
        let Some(activation) = &self.activation else {
            return;
        };
        let surface = self.window.wl_surface();
        if token.is_empty() {
            // Let the compositor decide, usually by marking the window as urgent.
            let request = RequestData {
                app_id: Some("vulkanterm".into()),
                seat_and_serial: None,
                surface: Some(surface.clone()),
            };
            activation.request_token(&self.qh, request);
        } else {
            activation.activate::<Self>(surface, token);
        }
    }

    /// Report focus changes, including tab and pane switches, to the programs involved.
    pub fn sync_focus(&mut self) {
        let target = self.cursor.focused.then(|| self.ws.id());
        if self.focus_target == target {
            return;
        }
        let old = std::mem::replace(&mut self.focus_target, target);
        for (id, focused) in [(old, false), (target, true)] {
            let pane = match id {
                Some(id) if id == self.ws.id() => &mut self.active,
                Some(id) => match self.ws.hidden.get_mut(&id) {
                    Some(pane) => pane,
                    None => continue,
                },
                None => continue,
            };
            if let Some(session) = &mut pane.session {
                session.report_focus(focused);
            }
        }
    }
}

impl ActivationHandler for AppState {
    type RequestData = RequestData;
    fn new_token(&mut self, token: String, _: &RequestData) {
        if let Some(activation) = &self.activation {
            activation.activate::<Self>(self.window.wl_surface(), token);
        }
    }
}
delegate_activation!(AppState);

pub fn bind_activation(
    globals: &wayland_client::globals::GlobalList,
    qh: &wayland_client::QueueHandle<AppState>,
) -> Option<ActivationState> {
    ActivationState::bind(globals, qh).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_text_is_never_markup() {
        assert_eq!(escape("a <b>&amp; c"), "a &lt;b&gt;&amp;amp; c");
    }

    #[test]
    fn icon_names_cannot_point_to_arbitrary_files() {
        for name in ["", "../x", "/etc/passwd", "a/b", ".."] {
            assert_eq!(find_icon(name), None, "{name:?}");
        }
        let note = Notification {
            icons: vec!["no-such-icon".into(), "warn".into()],
            ..Default::default()
        };
        assert_eq!(icon(&note), "dialog-warning");
    }
}
