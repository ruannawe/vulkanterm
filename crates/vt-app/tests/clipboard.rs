//! Selecting, copying and pasting with a virtual mouse on a private compositor.
mod session;
use session::{wait, Pane, Session};
use std::{fs, os::unix::net::UnixStream, thread::sleep, time::Duration};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_pointer::ButtonState, wl_registry},
    Connection, Dispatch, EventQueue, QueueHandle,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as VirtualPointer,
};

struct State;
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
delegate_noop!(State: ignore Manager);
delegate_noop!(State: ignore VirtualPointer);

const LEFT: u32 = 0x110;
const MIDDLE: u32 = 0x112;

struct Mouse(VirtualPointer, EventQueue<State>, u32);
impl Mouse {
    fn new(session: &Session) -> Self {
        let stream = UnixStream::connect(&session.socket).unwrap();
        let conn = Connection::from_socket(stream).unwrap();
        let (globals, queue) = registry_queue_init::<State>(&conn).unwrap();
        let manager: Manager = globals.bind(&queue.handle(), 1..=1, ()).unwrap();
        let pointer = manager.create_virtual_pointer(None, &queue.handle(), ());
        Self(pointer, queue, 0)
    }
    fn send(&mut self, event: impl Fn(&VirtualPointer, u32)) {
        self.2 += 1000;
        event(&self.0, self.2);
        self.0.frame();
        self.1.roundtrip(&mut State).unwrap();
        sleep(Duration::from_millis(30));
    }
    fn to(&mut self, x: u32, y: u32) {
        self.send(|p, t| p.motion_absolute(t, x, y, 800, 480));
    }
    fn down(&mut self, button: u32) {
        self.send(|p, t| p.button(t, button, ButtonState::Pressed));
    }
    fn up(&mut self, button: u32) {
        self.send(|p, t| p.button(t, button, ButtonState::Released));
    }
    fn drag(&mut self, from: (u32, u32), to: (u32, u32)) {
        self.to(from.0, from.1);
        self.down(LEFT);
        self.to((from.0 + to.0) / 2, (from.1 + to.1) / 2);
        self.to(to.0, to.1);
        self.up(LEFT);
    }
}

fn clipboard(session: &Session, args: &[&str]) -> String {
    let out = session.client("wl-paste").arg("-n").args(args).output();
    String::from_utf8(out.unwrap().stdout).unwrap()
}
/// Wait until the terminal has processed everything printed so far.
fn sync(pane: &mut Pane) {
    pane.print("\x1b[5n");
    pane.expect("\x1b[0n");
}

/// The text is a sequence of numbered lines. Returns the first and the last.
fn lines(text: &str) -> (u32, u32) {
    let numbers: Vec<u32> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            l.trim()
                .strip_prefix("row ")
                .unwrap_or_else(|| panic!("{text:?}"))
        })
        .map(|n| n.parse().unwrap())
        .collect();
    assert!(numbers.windows(2).all(|w| w[1] == w[0] + 1), "{text:?}");
    (
        numbers[0],
        *numbers.last().unwrap_or_else(|| panic!("empty")),
    )
}

#[test]
#[ignore = "requires Sway, wtype, wl-clipboard and Vulkan"]
fn select_copy_and_paste() {
    let session = Session::start();
    let mut mouse = Mouse::new(&session);
    let _terminal = session.terminal();
    let mut pane = Pane::open(&session, 1);
    let rows: String = (100..200).map(|n| format!("row {n}\r\n")).collect();
    pane.print(&rows);
    sync(&mut pane);
    sleep(Duration::from_millis(300));
    let shortcut = |key: &str| {
        session.keys(&[
            "-M", "ctrl", "-M", "shift", "-k", key, "-m", "shift", "-m", "ctrl",
        ]);
    };
    let copy = || {
        let status = session.client("wl-copy").arg("stale").status();
        assert!(status.unwrap().success());
        shortcut("c");
        sleep(Duration::from_millis(100));
        clipboard(&session, &[])
    };

    // Selecting with the mouse is enough to paste with the middle button.
    mouse.drag((10, 200), (400, 260));
    let (first, last) = lines(&copy());
    assert!(last > first, "{first}..{last}");
    assert_eq!(lines(&clipboard(&session, &["-p"])), (first, last));
    mouse.down(MIDDLE);
    mouse.up(MIDDLE);
    let pasted: Vec<_> = (first..=last).map(|n| format!("row {n}")).collect();
    pane.expect(&pasted.join(" "));

    // Letting go over the title bar or the footer ends the selection there.
    for edge in [5, 475] {
        mouse.drag((400, 240), (400, edge));
        let selected = lines(&copy());
        mouse.to(300, 150);
        mouse.to(200, 300);
        assert_eq!(lines(&copy()), selected, "released at {edge}");
    }

    // Holding the button past the edge keeps scrolling through the history.
    mouse.to(400, 240);
    mouse.down(LEFT);
    mouse.to(10, 5);
    sleep(Duration::from_millis(600));
    mouse.up(LEFT);
    let (start, end) = lines(&copy());
    assert!(start < first - 15, "{start}..{end}");

    // The program redraws over the selection: copy what the user selected.
    mouse.drag((10, 200), (400, 260));
    let selected = lines(&clipboard(&session, &["-p"]));
    pane.print("\x1b[2J\x1b[3J\x1b[H");
    pane.print(&rows.replace("row", "other"));
    sync(&mut pane);
    assert_eq!(lines(&copy()), selected);
    mouse.to(300, 300);
    mouse.down(LEFT);
    mouse.up(LEFT);
    assert_eq!(copy(), "stale");

    // With Shift, a program that uses the mouse does not see the selection.
    shortcut("k");
    pane.print(&rows);
    pane.print("\x1b[?1002;1006h\x1b[>1u");
    sync(&mut pane);
    let shift = session
        .client("wtype")
        .args(["-M", "shift", "-s", "400", "-m", "shift"])
        .spawn();
    sleep(Duration::from_millis(150));
    mouse.to(10, 200);
    mouse.down(LEFT);
    shift.unwrap().wait().unwrap();
    mouse.to(400, 260);
    mouse.up(LEFT);
    let selected = lines(&copy());
    assert!(selected.1 > selected.0);
    sync(&mut pane);
    // Without it, the program gets the mouse and then the shortcut to copy.
    mouse.down(LEFT);
    mouse.up(LEFT);
    assert_eq!(copy(), "stale");
    pane.expect("\x1b[<0;43;13M\x1b[<0;43;13m\x1b[99;6u");

    // Programs can copy, for example over SSH, but never read the clipboard.
    pane.print("\x1b[?1002l\x1b[<u\x1b]52;c;Y8OzcGlh\x07\x1b]52;c;?\x07");
    sync(&mut pane);
    wait("OSC 52", || {
        (clipboard(&session, &[]) == "cópia").then_some(())
    });
    assert_eq!(lines(&clipboard(&session, &["-p"])), selected);
    pane.print("\x1b]52;p;cHJpbWFyeQ==\x07\x1b]52;c;/w==\x07");
    sync(&mut pane);
    wait("OSC 52 primary", || {
        (clipboard(&session, &["-p"]) == "primary").then_some(())
    });
    assert_eq!(clipboard(&session, &[]), "cópia");

    // The setting takes effect without restarting.
    let settings = session.root().join(".config/vulkanterm/settings.toml");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "[clipboard]\nosc52 = \"off\"\n").unwrap();
    sleep(Duration::from_millis(300));
    pane.print("\x1b]52;c;bm8=\x07");
    sync(&mut pane);
    sleep(Duration::from_millis(100));
    assert_eq!(clipboard(&session, &[]), "cópia");
}
