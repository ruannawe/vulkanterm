//! Desktop notifications against a test service on a private bus and compositor.
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Arc, Mutex},
    thread::sleep,
    time::{Duration, Instant},
};
use zbus::zvariant::{OwnedValue, Value};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait<T>(label: &str, mut poll: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(8), "timeout: {label}");
        sleep(Duration::from_millis(10));
    }
}

#[derive(Debug)]
struct Call {
    app: String,
    replaces: u32,
    icon: String,
    title: String,
    body: String,
    actions: Vec<String>,
    hints: HashMap<String, OwnedValue>,
    timeout: i32,
    id: u32,
}
#[derive(Clone, Default)]
struct Service {
    calls: Arc<Mutex<Vec<Call>>>,
    closed: Arc<Mutex<Vec<u32>>>,
    last: Arc<Mutex<u32>>,
}
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Service {
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["body", "body-markup", "actions"]
    }
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app: String,
        replaces: u32,
        icon: String,
        title: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        timeout: i32,
    ) -> u32 {
        let id = if replaces > 0 {
            replaces
        } else {
            let mut last = self.last.lock().unwrap();
            *last += 1;
            *last
        };
        self.calls.lock().unwrap().push(Call {
            app,
            replaces,
            icon,
            title,
            body,
            actions,
            hints,
            timeout,
            id,
        });
        id
    }
    fn close_notification(&self, id: u32) {
        self.closed.lock().unwrap().push(id);
    }
}

/// What the program in a pane received, and a way to make it write to the terminal.
struct Pane(PathBuf, usize);
impl Pane {
    fn open(root: &Path, number: usize) -> Self {
        let dir = root.join(format!("pane{number}"));
        wait("pane", || dir.join("ready").exists().then_some(()));
        Self(dir, 0)
    }
    fn print(&self, text: &str) {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .open(self.0.join("output"))
            .unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    fn expect(&mut self, text: &str) {
        let received = || fs::read(self.0.join("input")).unwrap_or_default();
        let start = Instant::now();
        loop {
            let all = received();
            let new = &all[self.1.min(all.len())..];
            if new == text.as_bytes() {
                self.1 = all.len();
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8) && text.as_bytes().starts_with(new),
                "expected {text:?}, received {:?}",
                String::from_utf8_lossy(new)
            );
            sleep(Duration::from_millis(10));
        }
    }
}

#[test]
#[ignore = "requires Sway, dbus-daemon, wtype and Vulkan"]
fn desktop_notifications() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let address = format!("unix:path={}", root.join("bus").display());
    fs::write(
        root.join("bus.conf"),
        format!(
            r#"<busconfig><type>session</type><listen>{address}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#
        ),
    )
    .unwrap();
    let sway_socket = root.join("sway.sock");
    let cmd = |exe: &str| {
        let mut c = Command::new(exe);
        for key in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"] {
            c.env_remove(key);
        }
        for key in ["CONFIG", "CACHE", "DATA", "STATE"] {
            c.env_remove(format!("XDG_{key}_HOME"));
        }
        c.current_dir(root)
            .env("HOME", root)
            .env("XDG_RUNTIME_DIR", root)
            .env("XDG_DATA_DIRS", root.join("share"))
            .env("SWAYSOCK", &sway_socket)
            .env("DBUS_SESSION_BUS_ADDRESS", &address)
            .env("SHELL", root.join("shell"))
            .env("RUST_LOG", "warn");
        c
    };
    let icons = root.join("share/icons/hicolor/scalable/apps");
    fs::create_dir_all(&icons).unwrap();
    fs::write(icons.join("vulkanterm.svg"), "").unwrap();
    fs::write(icons.join("mail.svg"), "").unwrap();

    // Record input and copy everything from a pipe to the terminal.
    fs::write(
        root.join("shell"),
        format!(
            r#"#!/bin/sh
cd '{}'
n=1; while ! mkdir pane$n 2>/dev/null; do n=$((n + 1)); done; cd pane$n
stty raw -echo
mkfifo output
(while :; do cat output; done) &
: > ready
exec cat > input
"#,
            root.display()
        ),
    )
    .unwrap();
    fs::set_permissions(root.join("shell"), fs::Permissions::from_mode(0o755)).unwrap();

    let _bus = Process(
        cmd("dbus-daemon")
            .args(["--nofork", "--config-file"])
            .arg(root.join("bus.conf"))
            .spawn()
            .unwrap(),
    );
    wait("bus", || UnixStream::connect(root.join("bus")).ok());
    let service = Service::default();
    let bus = zbus::blocking::connection::Builder::address(address.as_str())
        .unwrap()
        .serve_at(PATH, service.clone())
        .unwrap()
        .name(NAME)
        .unwrap()
        .build()
        .unwrap();
    let next = || wait("notification", || service.calls.lock().unwrap().pop());
    let action = |id: u32, key: &str| {
        bus.emit_signal(None::<&str>, PATH, NAME, "ActionInvoked", &(id, key))
            .unwrap()
    };
    let closed = |id: u32| {
        bus.emit_signal(None::<&str>, PATH, NAME, "NotificationClosed", &(id, 2u32))
            .unwrap()
    };

    fs::write(
        root.join("sway.conf"),
        "output * mode 800x480\nseat seat0 fallback true\nxwayland disable\nfocus_on_window_activation focus\n",
    )
    .unwrap();
    let _sway = Process(
        cmd("sway")
            .env("WLR_BACKENDS", "headless")
            .env("WLR_RENDERER", "gles2")
            .arg("-c")
            .arg(root.join("sway.conf"))
            .spawn()
            .unwrap(),
    );
    let socket = wait("compositor", || {
        let entries = fs::read_dir(root).unwrap().flatten().map(|e| e.path());
        entries.into_iter().find(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with("wayland-")
                && p.extension().is_none()
                && UnixStream::connect(p).is_ok()
        })
    });
    let client = |exe: &str| {
        let mut c = cmd(exe);
        c.env("WAYLAND_DISPLAY", &socket);
        c
    };
    let _keyboard = Process(client("wtype").args(["-s", "60000"]).spawn().unwrap());
    let workspace = |name: &str| {
        let status = client("swaymsg").args(["-q", "workspace", name]).status();
        assert!(status.unwrap().success());
    };
    let _terminal = Process(client(env!("CARGO_BIN_EXE_vulkanterm")).spawn().unwrap());
    let mut pane = Pane::open(root, 1);

    // Programs that ask for it learn when the window loses and regains focus.
    sleep(Duration::from_millis(300));
    pane.print("\x1b[?1004h\x1b]99;i=q:p=alive;\x1b\\");
    pane.expect("\x1b]99;i=q:p=alive;\x1b\\");
    workspace("2");
    pane.expect("\x1b[O");
    workspace("1");
    pane.expect("\x1b[I");

    // The two simple formats. Text is never interpreted as markup.
    pane.print("\x1b]9;Tests passed; 2 skipped\x07");
    let call = next();
    assert_eq!(
        (&*call.app, &*call.title),
        ("VulkanTerm", "Tests passed; 2 skipped")
    );
    assert_eq!((call.replaces, &*call.body, call.timeout), (0, "", -1));
    assert_eq!(call.actions, ["default", "Open"]);
    assert_eq!(call.icon, icons.join("vulkanterm.svg").to_str().unwrap());
    assert_eq!(*call.hints["desktop-entry"], Value::from("vulkanterm"));
    pane.print("\x1b]777;notify;Build;<b>1 & 2</b>\x1b\\");
    let call = next();
    assert_eq!(call.title, "Build");
    assert_eq!(call.body, "&lt;b&gt;1 &amp; 2&lt;/b&gt;");

    // The Kitty protocol, sent in pieces and then updated in place.
    pane.print("\x1b]99;i=q:p=?;\x1b\\");
    pane.expect(
        "\x1b]99;i=q:p=?;a=focus,report:o=always,unfocused,invisible:u=0,1,2\
         :p=title,body,?,close,alive,buttons:c=1:w=1:s=system,silent\x1b\\",
    );
    pane.print("\x1b]99;i=a:d=0:u=2:c=1:a=report:f=bWFpbA==;New ma");
    pane.print(
        "il\x1b\\\x1b]99;i=a:d=0:p=body;Hello\x1b\\\x1b]99;i=a:p=buttons;Read\u{2028}Later\x1b\\",
    );
    let first = next();
    assert_eq!(
        (&*first.app, &*first.title, &*first.body),
        ("mail", "New mail", "Hello")
    );
    assert_eq!(
        first.actions,
        ["default", "Open", "1", "Read", "2", "Later"]
    );
    assert_eq!(*first.hints["urgency"], Value::from(2u8));
    assert_eq!(first.icon, icons.join("mail.svg").to_str().unwrap());
    pane.print("\x1b]99;i=a:c=1:a=report;Two new mails\x1b\\");
    let second = next();
    assert_eq!((second.replaces, second.id), (first.id, first.id));

    // Conditional notifications stay quiet while the user is looking at the pane.
    pane.print("\x1b]99;o=unfocused;quiet\x1b\\\x1b]99;o=invisible;quiet\x1b\\\x1b]99;i=b:s=c2lsZW50;b\x1b\\");
    let b = next();
    assert_eq!(b.title, "b");
    assert_eq!(*b.hints["suppress-sound"], Value::from(true));
    assert!(service.calls.lock().unwrap().is_empty());
    pane.print("\x1b]99;i=q:p=alive;\x1b\\");
    pane.expect("\x1b]99;i=q:p=alive;a,b\x1b\\");

    // Another program's notification does nothing here.
    action(9999, "default");
    action(first.id, "2");
    pane.expect("\x1b]99;i=a;2\x1b\\");
    closed(first.id);
    pane.expect("\x1b]99;i=a:p=close;\x1b\\");

    // Closing and expiring go through the service.
    pane.print("\x1b]99;i=b:p=close;\x1b\\\x1b]99;w=200;brief\x1b\\");
    let brief = next();
    assert_eq!(brief.timeout, 200);
    wait("expiry", || {
        (*service.closed.lock().unwrap() == [b.id, brief.id]).then_some(())
    });

    // Without a token from the service the compositor only marks the window as urgent.
    workspace("2");
    pane.expect("\x1b[O");
    pane.print("\x1b]99;o=invisible;Come back\x1b\\");
    action(next().id, "default");
    wait("urgent window", || {
        let tree = client("swaymsg")
            .args(["-t", "get_tree", "-r"])
            .output()
            .unwrap();
        let tree: serde_json::Value = serde_json::from_slice(&tree.stdout).unwrap();
        fn urgent(node: &serde_json::Value) -> bool {
            (node["app_id"] == "vulkanterm" && node["urgent"] == true)
                || node["nodes"]
                    .as_array()
                    .is_some_and(|n| n.iter().any(urgent))
        }
        urgent(&tree).then_some(())
    });
    // With one, clicking brings the window back.
    let token = root.join("token");
    let exec = format!(
        "exec printf %s $XDG_ACTIVATION_TOKEN > '{}'",
        token.display()
    );
    assert!(client("swaymsg")
        .args(["-q", &exec])
        .status()
        .unwrap()
        .success());
    let token = wait("activation token", || {
        fs::read_to_string(&token).ok().filter(|t| !t.is_empty())
    });
    pane.print("\x1b]99;o=invisible;Come back\x1b\\");
    let call = next();
    bus.emit_signal(
        None::<&str>,
        PATH,
        NAME,
        "ActivationToken",
        &(call.id, token),
    )
    .unwrap();
    action(call.id, "default");
    pane.expect("\x1b[I");

    // A click also returns to the tab that sent the notification.
    let keys = ["-M", "ctrl", "-M", "shift", "-k", "t"];
    assert!(client("wtype").args(keys).status().unwrap().success());
    let mut other = Pane::open(root, 2);
    other.print("\x1b[?1004h");
    pane.expect("\x1b[O");
    pane.print("\x1b]99;o=invisible;From the first tab\x1b\\");
    action(next().id, "default");
    pane.expect("\x1b[I");
    other.expect("\x1b[O");

    // The next notification reaches a service that was restarted.
    bus.release_name(NAME).unwrap();
    let restarted = Service::default();
    let _new = zbus::blocking::connection::Builder::address(address.as_str())
        .unwrap()
        .serve_at(PATH, restarted.clone())
        .unwrap()
        .name(NAME)
        .unwrap()
        .build()
        .unwrap();
    pane.print("\x1b]99;a=report;After restart\x1b\\");
    let call = wait("restarted service", || {
        restarted.calls.lock().unwrap().pop()
    });
    _new.emit_signal(
        None::<&str>,
        PATH,
        NAME,
        "ActionInvoked",
        &(call.id, "default"),
    )
    .unwrap();
    pane.expect("\x1b]99;i=0;\x1b\\");
}
