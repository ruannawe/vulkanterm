//! Where new tabs and splits start, on a private compositor.
mod session;
use session::{Pane, Session};
use std::{fs, thread::sleep, time::Duration};

#[test]
#[ignore = "requires Sway, wtype and Vulkan"]
fn tabs_start_at_home_and_splits_in_the_current_folder() {
    let session = Session::start();
    let _terminal = session.terminal();
    // Where the shell of a responding pane started.
    let start = |number: usize| {
        let mut pane = Pane::open(&session, number);
        pane.print("\x1b[5n");
        pane.expect("\x1b[0n");
        fs::read_to_string(session.root().join(format!("pane{number}/start"))).unwrap()
    };
    let open = |key: &str| {
        session.keys(&[
            "-M", "ctrl", "-M", "shift", "-k", key, "-m", "shift", "-m", "ctrl",
        ]);
    };
    // Each shell moves to its own folder after recording where it started.
    let home = session.root().display();
    start(1);
    // Wait for the window to receive the keyboard.
    sleep(Duration::from_millis(300));
    open("d");
    assert_eq!(start(2), format!("{home}/pane1\n"));
    open("t");
    assert_eq!(start(3), format!("{home}\n"));
}
