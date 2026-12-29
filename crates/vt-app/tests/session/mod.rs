//! A private headless Sway session shared by the graphical tests.
use std::{
    fs,
    io::Write,
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

pub struct Process(pub Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn wait<T>(label: &str, mut poll: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(8), "timeout: {label}");
        sleep(Duration::from_millis(10));
    }
}

pub struct Session {
    pub socket: PathBuf,
    // Dropped in this order, so the compositor stops before its directory goes away.
    _processes: [Process; 2],
    dir: tempfile::TempDir,
}

impl Session {
    pub fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // Record input and copy everything from a pipe to the terminal.
        fs::write(
            root.join("shell"),
            format!(
                r#"#!/bin/sh
start=$PWD
cd '{}'
n=1; while ! mkdir pane$n 2>/dev/null; do n=$((n + 1)); done; cd pane$n
stty raw -echo
mkfifo output
(while :; do cat output; done) &
echo "$start" > start
: > ready
exec cat > input
"#,
                root.display()
            ),
        )
        .unwrap();
        fs::set_permissions(root.join("shell"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            root.join("sway.conf"),
            "output * mode 800x480\nseat seat0 fallback true\ndefault_border none\n\
             xwayland disable\nfocus_on_window_activation focus\n",
        )
        .unwrap();
        let sway = Process(
            command(root, "sway")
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
        let keyboard = Process(
            command(root, "wtype")
                .env("WAYLAND_DISPLAY", &socket)
                .args(["-s", "60000"])
                .spawn()
                .unwrap(),
        );
        Self {
            socket,
            _processes: [keyboard, sway],
            dir,
        }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn client(&self, program: &str) -> Command {
        let mut command = command(self.root(), program);
        command.env("WAYLAND_DISPLAY", &self.socket);
        command
    }

    pub fn terminal(&self) -> Process {
        Process(
            self.client(env!("CARGO_BIN_EXE_vulkanterm"))
                .spawn()
                .unwrap(),
        )
    }

    pub fn keys(&self, args: &[&str]) {
        assert!(self.client("wtype").args(args).status().unwrap().success());
    }
}

/// Runs a program that cannot see the session of whoever runs the test.
pub fn command(root: &Path, program: &str) -> Command {
    let mut c = Command::new(program);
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
        .env("SWAYSOCK", root.join("sway.sock"))
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}", root.join("bus").display()),
        )
        .env("SHELL", root.join("shell"))
        .env("RUST_LOG", "warn");
    c
}

/// What the program in a pane received, and a way to make it write to the terminal.
pub struct Pane(PathBuf, usize);
impl Pane {
    pub fn open(session: &Session, number: usize) -> Self {
        let dir = session.root().join(format!("pane{number}"));
        wait("pane", || dir.join("ready").exists().then_some(()));
        Self(dir, 0)
    }
    pub fn print(&self, text: &str) {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .open(self.0.join("output"))
            .unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    pub fn expect(&mut self, text: &str) {
        let start = Instant::now();
        loop {
            let all = fs::read(self.0.join("input")).unwrap_or_default();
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
