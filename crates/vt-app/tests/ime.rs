//! A test input method connected exclusively to a private headless compositor.
use std::{
    fs,
    os::unix::net::UnixStream,
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat::WlSeat},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as Manager,
    zwp_input_method_v2::{Event, ZwpInputMethodV2 as Method},
};
#[derive(Default)]
struct State {
    serial: u32,
    active: bool,
    text: Option<String>,
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State:ignore WlSeat);
delegate_noop!(State:ignore Manager);
impl Dispatch<Method, ()> for State {
    fn event(
        s: &mut Self,
        _: &Method,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            Event::Activate => {
                s.active = true;
                s.text = None
            }
            Event::Deactivate => s.active = false,
            Event::SurroundingText { text, .. } => s.text = Some(text),
            Event::Done => s.serial += 1,
            Event::Unavailable => panic!("input method unavailable"),
            _ => {}
        }
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn wait<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = poll() {
            return v;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "timed out waiting for input"
        );
        sleep(Duration::from_millis(20));
    }
}
#[test]
#[ignore = "requires Sway, wtype and Vulkan"]
fn compose_on_wayland() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cmd = |exe: &str| {
        let mut c = Command::new(exe);
        for k in [
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "WAYLAND_SOCKET",
            "SWAYSOCK",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            c.env_remove(k);
        }
        c.current_dir(root)
            .env("HOME", root)
            .env("XDG_RUNTIME_DIR", root)
            .env("SHELL", "/bin/sh")
            .env("RUST_LOG", "warn");
        c
    };
    let config = root.join("sway.conf");
    fs::write(
        &config,
        "output * mode 800x480\nseat seat0 fallback true\ndefault_border none\nxwayland disable\n",
    )
    .unwrap();
    let _sway = Process(
        cmd("sway")
            .env("WLR_BACKENDS", "headless")
            .env("WLR_RENDERER", "gles2")
            .arg("-c")
            .arg(config)
            .spawn()
            .unwrap(),
    );
    let socket = wait(|| {
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("wayland-")
                    && p.extension().is_none()
                    && UnixStream::connect(p).is_ok()
            })
    });
    let client = |exe: &str| {
        let mut c = cmd(exe);
        c.env("WAYLAND_DISPLAY", &socket);
        c
    };
    let _kb = Process(client("wtype").args(["-s", "60000"]).spawn().unwrap());
    let keys = |args: &[&str]| assert!(client("wtype").args(args).status().unwrap().success());
    let conn = Connection::from_socket(UnixStream::connect(&socket).unwrap()).unwrap();
    let (globals, mut q) = registry_queue_init::<State>(&conn).unwrap();
    let handle = q.handle();
    let m: Manager = globals.bind(&handle, 1..=1, ()).unwrap();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ()).unwrap();
    let im = m.get_input_method(&seat, &handle, ());
    let mut s = State::default();
    q.roundtrip(&mut s).unwrap();
    let _term = Process(client(env!("CARGO_BIN_EXE_vulkanterm")).spawn().unwrap());
    let mut expect = |text: Option<&str>| {
        eprintln!("waiting for {text:?}");
        wait(|| {
            q.roundtrip(&mut s).unwrap();
            (s.active && s.text.as_deref() == text).then_some(s.serial)
        })
    };
    let serial = expect(None);
    im.set_preedit_string("discard".into(), 0, 7);
    im.commit(serial);
    conn.flush().unwrap();
    sleep(Duration::from_millis(100));
    for key in ["f", "p", "r"] {
        keys(&["-M", "ctrl", "-M", "shift", "-k", key]);
        let serial = expect(Some(""));
        im.set_preedit_string("に".into(), 3, 3);
        im.commit(serial);
        conn.flush().unwrap();
        sleep(Duration::from_millis(80));
        im.commit_string("ação".into());
        im.commit(expect(Some("")));
        let serial = expect(Some("ação"));
        im.delete_surrounding_text(3, 0);
        im.commit_string("úcar".into());
        im.commit(serial);
        expect(Some("açúcar"));
        keys(&["-k", "Escape"]);
        expect(None);
    }
    im.commit_string("printf '%s' 'ação日本".into());
    im.commit(expect(None));
    conn.flush().unwrap();
    sleep(Duration::from_millis(100));
    keys(&["-k", "dead_tilde", "-k", "a", "-k", "dead_acute", "-k", "e"]);
    // Shift may be released before the accent key, which must count only once.
    for letter in ["a", "e", "o"] {
        keys(&[
            "-M",
            "shift",
            "-P",
            "dead_circumflex",
            "-m",
            "shift",
            "-p",
            "dead_circumflex",
            "-k",
            letter,
        ]);
    }
    keys(&[
        "-M",
        "shift",
        "-k",
        "dead_tilde",
        "-P",
        "dead_tilde",
        "-m",
        "shift",
        "-p",
        "dead_tilde",
        "-k",
        "slash",
    ]);
    sleep(Duration::from_millis(100));
    im.commit_string("' > result".into());
    im.commit(expect(None));
    conn.flush().unwrap();
    sleep(Duration::from_millis(100));
    keys(&["-k", "Return"]);
    let result = wait(|| {
        fs::read_to_string(root.join("result"))
            .ok()
            .filter(|v| !v.is_empty())
    });
    assert_eq!(result, "ação日本ãéâêô~/");

    // Use real compositor events and collect the exact bytes on the slave PTY.
    let expected = b"\x1b[?0u\x1b[?1u\x1b[13;5u\x1b[97;5u\x1b[27;1u\r";
    fs::write(
        root.join("kitty.sh"),
        format!(
            r#"set -e
saved=$(stty -g)
trap 'stty "$saved"' EXIT
stty raw -echo
printf '\033[?u\033[>1u\033[?u'
timeout --foreground 5 dd bs=1 count={} of=kitty-active 2>/dev/null
printf '\033[<u\033[?u'
timeout --foreground 5 dd bs=1 count=7 of=kitty-restored 2>/dev/null
"#,
            expected.len()
        ),
    )
    .unwrap();
    keys(&["sh kitty.sh", "-k", "Return"]);
    let collected =
        |name: &str, len: usize| wait(|| fs::read(root.join(name)).ok().filter(|v| v.len() >= len));
    assert_eq!(collected("kitty-active", 10), b"\x1b[?0u\x1b[?1u");
    keys(&[
        "-M", "ctrl", "-k", "Return", "-k", "a", "-m", "ctrl", "-k", "Escape", "-k", "Return",
    ]);
    assert_eq!(collected("kitty-active", expected.len()), expected);
    assert_eq!(collected("kitty-restored", 5), b"\x1b[?0u");
    keys(&["-M", "ctrl", "-k", "Return", "-k", "a"]);
    assert_eq!(collected("kitty-restored", 7), b"\x1b[?0u\r\x01");

    // Zoom shortcuts change the grid that the shell sees.
    let columns = |name: &str| -> u16 {
        sleep(Duration::from_millis(200));
        keys(&[&format!("stty size > {name}"), "-k", "Return"]);
        let size = wait(|| {
            fs::read_to_string(root.join(name))
                .ok()
                .filter(|v| v.ends_with('\n'))
        });
        size.split_whitespace().nth(1).unwrap().parse().unwrap()
    };
    let original = columns("zoom-original");
    for key in ["plus", "equal"] {
        keys(&["-M", "ctrl", "-M", "shift", "-k", key]);
        keys(&["-M", "ctrl", "-k", key]);
    }
    let larger = columns("zoom-larger");
    assert!(larger < original, "{larger} < {original}");
    keys(&["-M", "ctrl", "-k", "minus"]);
    keys(&["-M", "ctrl", "-M", "shift", "-k", "underscore"]);
    let smaller = columns("zoom-smaller");
    assert!(larger < smaller && smaller < original);
    keys(&["-M", "ctrl", "-k", "0"]);
    assert_eq!(columns("zoom-reset"), original);
}
