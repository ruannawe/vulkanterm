#![cfg(all(target_os = "linux", feature = "e2e"))]

#[path = "e2e/metrics.rs"]
mod metrics;

use metrics::Sample;
use serde_json::json;
use std::{
    fs::{self, File},
    io::{BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const WARMUP: usize = 10;
const INTERVALS: usize = 120;
const TOTAL: usize = WARMUP + INTERVALS + 1;

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(label: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready() {
        assert!(Instant::now() < deadline, "timeout waiting for {label}");
        sleep(Duration::from_millis(3));
    }
}

fn callbacks(log: &Path) -> Vec<u64> {
    fs::read_to_string(log)
        .unwrap()
        .lines()
        .filter_map(|s| s.strip_prefix("callback ")?.parse().ok())
        .collect()
}

fn verify_image(path: &Path, selected: bool) {
    let decoder = png::Decoder::new(BufReader::new(File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    assert_eq!((info.width, info.height), (800, 480));
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert!(matches!(
        info.color_type,
        png::ColorType::Rgb | png::ColorType::Rgba
    ));
    let channels = info.color_type.samples();
    let mut highlight = 0;
    let mut red = 0;
    let mut cursor = 0;
    let mut ink = [0; 5];
    let mut background = 0;
    for (i, p) in data[..info.buffer_size()]
        .chunks_exact(channels)
        .enumerate()
    {
        let (x, y) = (i % 800, i / 800);
        if (16..116).contains(&x) && (44..67).contains(&y) && p[..3] == [54, 91, 147] {
            highlight += 1;
        }
        if p[0].abs_diff(16) < 6 && p[1].abs_diff(32) < 6 && p[2].abs_diff(48) < 6 {
            background += 1;
        }
        if (16..46).contains(&x) && (67..90).contains(&y) && p[..3] == [255, 0, 0] {
            red += 1;
        }
        if (16..18).contains(&x) && (182..205).contains(&y) && p[1] > 150 {
            cursor += 1;
        }
        if x >= 16 && y >= 44 && p[1] > 155 && p[0] < 80 && p[2] > 85 {
            // 16px font, 23px line height. The second line has a red ANSI background.
            if let Some(line) = [0, 2, 3, 4, 5].iter().position(|&n| n == (y - 44) / 23) {
                ink[line] += 1;
            }
        }
    }
    if selected {
        assert!(highlight > 1300, "selection missing: {highlight}");
    } else {
        assert_eq!(highlight, 0);
    }
    assert!(red > 600, "missing red ANSI background: {red}");
    assert!(cursor >= 40, "missing cursor: {cursor}");
    assert!(
        background > 800 * 418 * 9 / 10,
        "unexpected background: {background} pixels"
    );
    assert!(
        ink.iter().all(|&n| n > 40),
        "missing text, green pixels per line: {ink:?}"
    );
}

fn command_in(root: &Path, name: &str) -> Command {
    let mut cmd = Command::new(name);
    cmd.current_dir(root)
        .env("XDG_RUNTIME_DIR", root)
        .env("XDG_CONFIG_HOME", root)
        .env("WAYLAND_DISPLAY", "vt-test")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY");
    cmd
}

fn start_weston(root: &Path, out: &Path, shell: &str) -> Process {
    let mut weston = Process(
        command_in(root, "weston")
            .args([
                "--no-config",
                "--backend=headless",
                "--fake-seat",
                "--renderer=gl",
                shell,
                "--width=800",
                "--height=480",
                "--refresh-rate=60000",
                "--idle-time=0",
                "--debug",
                "--socket=vt-test",
            ])
            .stderr(File::create(out.join("weston.log")).unwrap())
            .spawn()
            .expect("weston"),
    );
    wait_for("Weston", || {
        assert!(weston.0.try_wait().unwrap().is_none(), "see weston.log");
        std::os::unix::net::UnixStream::connect(root.join("vt-test")).is_ok()
    });
    weston
}

fn start_app(root: &Path, out: &Path, redraws: usize) -> Process {
    let log = out.join("frames.log");
    let mut app_cmd = command_in(root, env!("CARGO_BIN_EXE_vulkanterm"));
    app_cmd
        .env("VT_E2E_REDRAWS", redraws.to_string())
        .env("RUST_LOG", "info")
        .env("SHELL", "/bin/sh")
        .env("HOME", root)
        .env("PS1", "")
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .env_remove("LESS")
        .env_remove("LESSOPEN")
        .env_remove("LESSCLOSE")
        .env_remove("ZDOTDIR")
        .env_remove("PROMPT_COMMAND")
        .env_remove("PS0")
        .env("XDG_DATA_HOME", root)
        .env("XDG_CACHE_HOME", root)
        .env("XDG_STATE_HOME", root)
        .env_remove("ENV")
        .env_remove("BASH_ENV")
        .stdin(Stdio::piped())
        .stdout(File::create(out.join("app.log")).unwrap())
        .stderr(File::create(&log).unwrap());
    Process(app_cmd.spawn().unwrap())
}

#[test]
#[ignore = "requires Weston with GL and the Vulkan loader"]
fn missing_vulkan_driver() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let _weston = start_weston(root, root, "--shell=kiosk");
    let output = command_in(root, env!("CARGO_BIN_EXE_vulkanterm"))
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env("VK_DRIVER_FILES", root.join("missing.json"))
        .env("VK_ICD_FILENAMES", root.join("missing.json"))
        .env("RUST_LOG", "off")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let msg = String::from_utf8(output.stderr).unwrap();
    assert!(
        msg.contains("could not initialize Vulkan") && msg.contains("graphics driver"),
        "{msg}"
    );
}

#[test]
#[ignore = "requires Weston with GL, Vulkan and a monospace font"]
fn wayland_vulkan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-e2e");
    fs::create_dir_all(&out).unwrap();
    println!("Artifacts: {}", out.display());
    let command = |name: &str| command_in(root, name);
    let _weston = start_weston(root, &out, "--shell=kiosk");
    fs::create_dir(root.join("vulkanterm")).unwrap();
    fs::write(
        root.join("vulkanterm/config.toml"),
        r#"
[window]
opacity = 1.0
[colors]
background = '#102030'
foreground = '#30ef90'
[font]
size = 16.0
[motion]
cursor_motion = "off"
[typography]
line_height = 1.4
"#,
    )
    .unwrap();
    let hz = metrics::ticks_per_second();
    let log = out.join("frames.log");
    let start = Instant::now();
    let mut app = start_app(root, &out, TOTAL - 1);
    let pid = app.0.id();
    // Only the shell can produce the escape sequences below. The final DECCKM
    // marks a complete screen, independent of how the PTY splits its reads.
    let input = app.0.stdin.as_mut().unwrap();
    writeln!(input,r"printf '\033[2J\033[Hvulkanterm  |  Wayland + Vulkan\n\033[48;2;255;0;0m   \033[0m\nShell interativo\nAcentuação: ação, café, São Paulo\nSímbolos:   → ← ≥ ≤ ≠  │ ┌─┐\nGrade: '; stty size; printf '\033[?1h'").unwrap();
    let mut until = |n| {
        wait_for("frame callback", || {
            assert!(
                app.0.try_wait().unwrap().is_none(),
                "see app.log and frames.log"
            );
            callbacks(&log).len() >= n
        })
    };
    until(1);
    let startup = start.elapsed();
    until(WARMUP + 1);
    let active_start = Sample::read(pid);
    until(TOTAL);
    let active_end = Sample::read(pid);
    sleep(Duration::from_millis(300));
    let idle_start = Sample::read(pid);
    let before = fs::read_to_string(&log).unwrap();
    sleep(Duration::from_secs(3));
    let idle_end = Sample::read(pid);
    let after = fs::read_to_string(&log).unwrap();
    assert!(app.0.try_wait().unwrap().is_none());
    let submitted = |s: &str| s.lines().filter(|&l| l == "submitted").count();
    assert_eq!(submitted(&before), TOTAL, "unexpected submission count");
    assert_eq!(submitted(&after), submitted(&before), "redrew while idle");
    let times = callbacks(&log);
    assert_eq!(times.len(), TOTAL);
    let mut intervals: Vec<_> = times[WARMUP..]
        .windows(2)
        .map(|w| (w[1] - w[0]) as f64 / 1000.0)
        .collect();
    intervals.sort_by(f64::total_cmp);
    let mut report = json!({
        "first_callback_observed_ms":startup.as_secs_f64()*1000.0,
        "callback_intervals":intervals.len(),
        "callback_ms_p50":intervals[INTERVALS/2-1],
        "callback_ms_p95":intervals[INTERVALS*95/100-1],
        "active":active_end.since(&active_start,hz),
        "idle":idle_end.since(&idle_start,hz),
        "idle_submissions":submitted(&after)-submitted(&before),
    });
    let capture = |name: &str, selected: bool| {
        let mut shot = Process(
            command("weston-screenshooter")
                .spawn()
                .expect("weston-screenshooter"),
        );
        wait_for("screenshot", || shot.0.try_wait().unwrap().is_some());
        assert!(shot.0.wait().unwrap().success());
        let png = fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "png"))
            .expect("Weston PNG");
        fs::copy(&png, out.join(name)).unwrap();
        if matches!(name, "preview.png" | "selection.png") {
            verify_image(&png, selected);
        } else if matches!(
            name,
            "dock.png"
                | "panes.png"
                | "shatter.png"
                | "word.png"
                | "scrolled.png"
                | "osc.png"
                | "osc-reset.png"
                | "split.png"
                | "theme.png"
                | "context.png"
                | "client.png"
                | "server.png"
                | "default.png"
                | "tabs.png"
                | "palette.png"
        ) {
            let mut reader = png::Decoder::new(BufReader::new(File::open(&png).unwrap()))
                .read_info()
                .unwrap();
            let mut data = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut data).unwrap();
            let pixel = |x: usize, y: usize| {
                let off = (800 * y + x) * info.color_type.samples();
                &data[off..off + 3]
            };
            match name {
                "panes.png" => {
                    for (x, y) in [(360, 398), (720, 169), (720, 398)] {
                        assert_ne!(
                            pixel(x, y),
                            pixel(x, y - 2),
                            "missing pane input rule at {x}, {y}"
                        );
                        assert_ne!(
                            pixel(x, y + 48),
                            pixel(x, y + 46),
                            "missing pane status at {x}, {y}"
                        );
                    }
                }
                "shatter.png" => {
                    assert!(
                        (407..433).any(|y| (264..277).any(|x| pixel(x, y)[0] > 38)),
                        "missing deletion particles"
                    );
                }
                "word.png" => {
                    assert!(
                        (414..429).all(|y| (212..277).all(|x| pixel(x, y)[0] < 35)),
                        "word still visible"
                    );
                    assert!(pixel(205, 422)[0] > 190, "cursor did not settle");
                }
                "scrolled.png" => assert_ne!(
                    pixel(410, 398),
                    pixel(410, 396),
                    "input lost while scrolling"
                ),
                "dock.png" => {
                    assert_ne!(pixel(400, 398), pixel(400, 395), "missing dock rule");
                    assert_ne!(pixel(400, 446), pixel(400, 445), "missing status rule");
                }
                "osc.png" | "osc-reset.png" => {
                    let base = [11, 11, 15];
                    assert_eq!(pixel(200, 300), base);
                    assert_eq!(pixel(700, 140), base);
                    let changed = name == "osc.png";
                    assert_eq!(pixel(700, 360), if changed { [18, 52, 86] } else { base });
                    for rgb in [[19, 180, 106], [245, 53, 153], [55, 220, 255]] {
                        let count = (250..444)
                            .flat_map(|y| (400..800).map(move |x| (x, y)))
                            .filter(|&(x, y)| pixel(x, y) == rgb)
                            .count();
                        assert_eq!(count > 4, changed, "{name} {rgb:?} {count}");
                    }
                }
                "split.png" => {
                    assert_ne!(pixel(399, 200), pixel(398, 200));
                    assert_ne!(pixel(510, 251), pixel(510, 252));
                }
                "context.png" => {
                    assert_ne!(pixel(480, 220), pixel(480, 250), "missing hover");
                    assert_ne!(pixel(480, 250), pixel(460, 250), "missing menu");
                }
                "client.png" => {
                    assert!((7..27).all(|y| (655..675).any(|x| pixel(x, y)[0] > 135)));
                    assert!(pixel(777, 17)[0] > 120, "missing close control");
                }
                "server.png" => {
                    assert!((7..27).all(|y| (767..787).any(|x| pixel(x, y)[0] > 135)));
                    assert_eq!(pixel(777, 17), pixel(700, 17));
                }
                "default.png" => {
                    assert_eq!(pixel(400, 400), [11, 11, 15]);
                    assert!(pixel(25, 17)[0] > 120);
                    assert_eq!(pixel(59, 17), pixel(80, 17));
                    let gear = (0..=3)
                        .map(|controls| 777 - 34 * controls - if controls > 0 { 10 } else { 0 })
                        .any(|x| {
                            (7..27)
                                .filter(|&y| (x - 10..x + 10).any(|i| pixel(i, y)[0] > 135))
                                .count()
                                >= 18
                        });
                    assert!(gear, "settings icon too small");
                    assert_ne!(pixel(400, 446), pixel(400, 400));
                }
                "tabs.png" => assert_eq!(pixel(300, 44), [255, 180, 110]),
                "palette.png" => assert_eq!(pixel(90, 145), [255, 180, 110]),
                _ => {
                    let bright = data[..info.buffer_size()]
                        .chunks_exact(info.color_type.samples())
                        .filter(|p| p[0] > 190 && p[1] > 190 && p[2] > 190)
                        .count();
                    assert!(bright > 300000, "missing light material: {bright}");
                }
            }
        }
        fs::remove_file(png).unwrap();
    };
    capture("preview.png", false);

    let marker = |event: &str| {
        wait_for(event, || {
            fs::read_to_string(&log)
                .unwrap()
                .lines()
                .any(|s| s == event)
        })
    };
    let snapshot = |app: &mut Process, name: &str| {
        writeln!(app.0.stdin.as_mut().unwrap(), "@probe:capture {name}").unwrap();
        marker(&format!("shown {name}"));
        capture(&format!("{name}.png"), false);
    };
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:select").unwrap();
    marker("clipboard ready");
    wait_for("selection frame", || callbacks(&log).len() > TOTAL);
    capture("selection.png", true);
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:paste").unwrap();
    marker("paste echoed");
    let scroll_start = Instant::now();
    writeln!(app.0.stdin.as_mut().unwrap(), "\x15seq 10000").unwrap();
    wait_for("last line after scroll", || {
        assert!(app.0.try_wait().unwrap().is_none());
        fs::read_to_string(&log)
            .unwrap()
            .lines()
            .any(|line| line == "scroll complete")
    });
    report["scroll_10000_ms"] = json!(scroll_start.elapsed().as_secs_f64() * 1000.0);
    report["rss_after_scroll_kib"] = json!(Sample::read(pid).rss);

    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:up").unwrap();
    marker("history offset 3");
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:down").unwrap();
    marker("history offset 0");
    let save = |text: &str| {
        let tmp = root.join("vulkanterm/next");
        fs::write(&tmp, text).unwrap();
        let path = root.join("vulkanterm/settings.toml");
        fs::rename(
            tmp,
            if path.exists() {
                path
            } else {
                root.join("vulkanterm/config.toml")
            },
        )
        .unwrap();
    };
    // The theme picker will migrate this legacy file without restarting.
    save("[shell]\nscrollback=50001");
    marker("rejected invalid shell.scrollback");
    let legacy="[shell]\nscrollback=50000\n[font]\nsize=14.0 # preserve\n[motion]\nbuffer_lift='smooth'\nsmooth_scrolling=true";
    save(legacy);
    marker("reload 50000");
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:select-history").unwrap();
    marker("history selection verified");
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:top").unwrap();
    marker("deep history");
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:bottom").unwrap();
    marker("live restored");
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:search").unwrap();
    marker("search hit");
    snapshot(&mut app, "search");
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:palette").unwrap();
    marker("palette live");
    // Read the actual PTY replies before painting the test pattern. Keep the
    // same cells on screen across the reset to exercise repainting.
    let replies=b"\x1b]4;1;rgb:1313/b4b4/6a6a\x07\x1b]10;rgb:f5f5/3535/9999\x07\x1b]11;rgb:1212/3434/5656\x1b\\\x1b]12;rgb:3737/dcdc/ffff\x07";
    fs::write(
        root.join("osc.sh"),
        format!(
            r#"set -e
saved=$(stty -g)
trap 'stty "$saved"' EXIT
stty raw -echo
printf '\033]4;1;#13b46a\007\033]10;#f53599\007\033]11;#123456\007\033]12;#37dcff\007'
printf '\033]4;1;?\007\033]10;?\007\033]11;?\033\\\033]12;?\007'
timeout --foreground 4 dd bs=1 count={} of=osc.reply 2>/dev/null
stty "$saved"
printf '\033[2J\033[H\033[41m      \033[0m\nOSC_READY\n'
read -r step
printf '\033]104;1\007\033]110\007\033]111\007\033]112\007OSC_RESET\n'
"#,
            replies.len()
        ),
    )
    .unwrap();
    for (cmd, expected) in [
        ("@probe:tabs", "pty TAB_OK"),
        ("@probe:split", "pty 10 42"),
        ("sh osc.sh", "pty OSC_READY"),
        ("", "pty OSC_RESET"),
        ("@probe:drag", "drag restored"),
        ("@probe:cancel", "cancelled"),
        ("exit", "closed 3"),
        ("stty size", "pty 22 42"),
        ("exit", "closed 2"),
        ("printf FULL: && stty size", "pty FULL:22 85"),
        ("exit", "closed 1"),
        ("@probe:original", "original restored"),
        (
            r"printf '\033[2J\033[H\033]7;file:///home/dev/vulkanterm\007\033[33m❯\033[0m cargo build --release\n   \033[32mCompiling\033[0m vt-gpu v0.1.0\n   \033[32mCompiling\033[0m vt-shell v0.1.0\n   \033[32mCompiling\033[0m vulkanterm v0.1.0\n    \033[32mFinished\033[0m release profile [optimized]\n\n\033[33m❯\033[0m ls\n\033[34mcrates   docs   target   vendor\033[0m   Cargo.toml   README.md   shell.nix\n\nReady.\n\n\033[33m❯\033[0m '",
            "pty Ready.",
        ),
        ("@probe:context", "context open"),
        ("@probe:server-frame", "server layout"),
        ("@probe:client-frame", "client layout"),
        ("@probe:actions", "actions open"),
        ("@probe:theme", "preview material"),
        ("@probe:save", "theme saved"),
    ] {
        writeln!(app.0.stdin.as_mut().unwrap(), "{cmd}").unwrap();
        marker(expected);
        match cmd {
            "@probe:tabs" => {
                sleep(Duration::from_millis(270));
                snapshot(&mut app, "tabs")
            }
            "@probe:split" => snapshot(&mut app, "split"),
            "sh osc.sh" => {
                assert_eq!(fs::read(root.join("osc.reply")).unwrap(), replies);
                snapshot(&mut app, "osc");
            }
            "" => snapshot(&mut app, "osc-reset"),
            "@probe:context" => snapshot(&mut app, "context"),
            "@probe:server-frame" => snapshot(&mut app, "server"),
            "@probe:client-frame" => snapshot(&mut app, "client"),
            "@probe:actions" => snapshot(&mut app, "palette"),
            _ if expected == "pty Ready." => snapshot(&mut app, "default"),
            "@probe:theme" => snapshot(&mut app, "theme"),
            _ => {}
        }
    }
    let saved = fs::read_to_string(root.join("vulkanterm/settings.toml")).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("vulkanterm/config.toml")).unwrap(),
        legacy
    );
    assert!(
        saved.contains("font_size")
            && saved.contains("feed_lift")
            && saved.contains("[scroll]")
            && saved.contains("# preserve")
    );
    assert!(saved.contains("brushed-aluminium") && saved.contains("scrollback=50000"));
    let mut send = |cmd: &str| writeln!(app.0.stdin.as_mut().unwrap(), "{cmd}").unwrap();
    send(r"printf '\033[2J\033[H\033]8;;https://example.org\007link\033]8;;\007\n'");
    marker("explicit link");
    send("@probe:hover");
    marker("link checked");
    if std::env::var_os("VT_TEST_TUIS").is_some() {
        let lines = (1..=100)
            .map(|n| format!("LESS_{n:03}\n"))
            .collect::<String>();
        fs::write(root.join("pager.txt"), lines).unwrap();
        fs::write(root.join("edit.txt"), "VIM_START\n").unwrap();
        send(r"printf '\033[2J\033[HPRIMARY_BUFFER\n'; less pager.txt && echo LESS_OK");
        marker("alternate LESS_001");
        send("@probe:down");
        marker("alternate LESS_004");
        send("@probe:up");
        wait_for("pager returned to first row", || {
            fs::read_to_string(&log)
                .unwrap()
                .split_once("wheel sent up")
                .is_some_and(|(_, after)| after.lines().any(|l| l == "alternate LESS_001"))
        });
        send("@probe:quit-less");
        marker("restored LESS_OK");
        send("vim -Nu NONE -i NONE -n --noplugin edit.txt && echo VIM_OK");
        marker("alternate VIM_START");
        send("@probe:vim-edit");
        marker("restored VIM_OK");
        assert_eq!(
            fs::read_to_string(root.join("edit.txt")).unwrap(),
            "VIM_STARXT\n"
        );
        send(
            r#"tmux -S "$HOME/test.sock" -f /dev/null new-session 'echo TMUX_READY; read answer; echo "$answer" > tmux.txt' && echo TMUX_OK"#,
        );
        marker("alternate TMUX_READY");
        send("through-multiplexer");
        marker("restored TMUX_OK");
        send("@probe:after-tui");
        marker("local scroll restored");
        assert_eq!(
            fs::read_to_string(root.join("tmux.txt")).unwrap(),
            "through-multiplexer\n"
        );
    }
    send("seq 50050 && echo END_FULL");
    marker("pty END_FULL");
    send("@probe:full");
    marker("full history");
    report["rss_history_50000_kib"] = json!(Sample::read(pid).rss);
    save("[shell]\nscrollback=0");
    marker("reload 0");
    send("seq 50050 && echo END_ZERO");
    marker("pty END_ZERO");
    send("@probe:zero");
    marker("no history");
    report["rss_after_disable_kib"] = json!(Sample::read(pid).rss);
    if std::env::var_os("VT_TEST_SHELLS").is_some() {
        assert!(command("git")
            .args(["init", "--quiet", "-b", "e2e", "fixture"])
            .status()
            .unwrap()
            .success());
        fs::write(root.join("fixture/new.txt"), "test").unwrap();
        for (id, shell) in (4..).zip(["bash", "zsh", "fish", "nu"]) {
            save(&format!(
                "[shell]\ngit_status=true\ncommand='{shell}'\nscrollback={id}"
            ));
            marker(&format!("reload {id}"));
            let start = Instant::now();
            send("@probe:shell");
            marker(&format!("directory {id}"));
            report["directory_ms"][shell] = json!(start.elapsed().as_secs_f64() * 1000.);
            if id == 4 {
                send("cd fixture");
                marker("repo 4 git e2e  ~0 ?1 ↑0 stash 0");
                send("cd ..");
                wait_for("cleared Git status", || {
                    let text = fs::read_to_string(&log).unwrap();
                    text.split_once("repo 4 git e2e")
                        .is_some_and(|(_, after)| after.lines().any(|s| s == "repo 4 "))
                });
            } else {
                send("echo SHELL_OK");
            }
            marker(&format!("completed {id}"));
            if id == 4 {
                send("@probe:type");
                marker("caret aligned 25");
                send("@probe:letter");
                marker("caret aligned 26");
                sleep(Duration::from_millis(350));
                send("@probe:capture dock");
                marker("shown dock");
                capture("dock.png", false);
                send("@probe:backspace");
                sleep(Duration::from_millis(105));
                send("@probe:capture shatter");
                marker("shown shatter");
                capture("shatter.png", false);
                sleep(Duration::from_millis(800));
                send("@probe:word");
                marker("caret aligned 19");
                let edits = fs::read_to_string(&log).unwrap();
                assert!(edits.contains("erase sample "), "missing erased glyph");
                assert!(edits.contains("word motion "), "missing word easing");
                sleep(Duration::from_millis(300));
                send("@probe:capture word");
                marker("shown word");
                capture("word.png", false);
                // Use unique reload markers and wait for the PTY echo to reach the glyph pass.
                for (n, (key, erase)) in [
                    ("fade", "iris"),
                    ("rise", "undertow"),
                    ("pop", "echo"),
                    ("extrude", "bleed"),
                    ("heat", "unravel"),
                    ("echo", "recede"),
                    ("drop", "sublime"),
                    ("ink", "iris"),
                    ("squeeze", "echo"),
                ]
                .into_iter()
                .enumerate()
                {
                    let lines = 110 + n;
                    save(&format!("[shell]\ncommand='bash'\nscrollback={lines}\n[motion]\nkeypress='{key}'\ndelete_mode='{erase}'\nreduce_motion='off'"));
                    marker(&format!("reload {lines}"));
                    send("@probe:letter");
                    marker(&format!("glyph key {key} {erase}"));
                    send("@probe:backspace");
                    marker(&format!("glyph erase {key} {erase}"));
                }
                save("[shell]\ncommand='bash'\nscrollback=119\ngit_status=true");
                marker("reload 119");
                send("@probe:clear-line");
                send("seq 1 40");
                sleep(Duration::from_millis(350));
                send("@probe:up");
                sleep(Duration::from_millis(300));
                send("@probe:capture scrolled");
                marker("shown scrolled");
                capture("scrolled.png", false);
                send("@probe:down");
            }
            send("exit");
            marker(&format!("closed {id}"));
        }
        save("[shell]\ncommand='bash'\nscrollback=800");
        marker("reload 800");
        for (id, action, cmd) in [
            (8, "shell", "echo VulkanTerm"),
            (9, "right", "false"),
            (10, "below", "sleep 1.1"),
        ] {
            send(&format!("@probe:{action}"));
            marker(&format!("directory {id}"));
            send(cmd);
            marker(&format!("completed {id}"));
        }
        sleep(Duration::from_millis(320));
        send("@probe:capture panes");
        marker("shown panes");
        capture("panes.png", false);
        for id in (8..=10).rev() {
            send("exit");
            marker(&format!("closed {id}"));
        }
    }
    send("@probe:settings");
    marker("settings open");
    send("@probe:capture preferences");
    marker("shown preferences");
    capture("preferences.png", false);
    for (action, setting) in [
        ("@probe:choose-keypress", "keypress = \"squeeze\""),
        ("@probe:choose-speed", "duration = 300"),
    ] {
        send(action);
        wait_for(setting, || {
            fs::read_to_string(root.join("vulkanterm/settings.toml"))
                .unwrap()
                .contains(setting)
        });
    }
    send("@probe:toggle-erase");
    wait_for("persistent erase setting", || {
        fs::read_to_string(root.join("vulkanterm/settings.toml"))
            .unwrap()
            .contains("delete_mode = \"off\"")
    });
    save("[shell]\nscrollback=42\n[window]\nclose_on_exit=false\nconfirm_close='always'\n[motion]\ncursor_motion='ease'\nduration=100");
    marker("reload 42");
    send("@probe:capture before-motion");
    marker("shown before-motion");
    let start = Instant::now();
    send("printf END_MOTION");
    marker("pty END_MOTION");
    report["command_to_submission_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
    marker("cursor animating");
    sleep(Duration::from_millis(400));
    let settled = callbacks(&log).len();
    sleep(Duration::from_millis(300));
    assert_eq!(callbacks(&log).len(), settled);
    send("@probe:clear-buffer");
    marker("buffer cleared");
    send("exit");
    marker("held 0");
    assert!(app.0.try_wait().unwrap().is_none());
    writeln!(app.0.stdin.as_mut().unwrap(), "@probe:close").unwrap();
    wait_for("shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
    println!("{report:#}");
    fs::write(out.join("metrics.json"), format!("{report:#}\n")).unwrap();
}

fn wait_frame(app: &mut Process, out: &Path, label: &str) -> String {
    let log = out.join("frames.log");
    let mut result = String::new();
    wait_for(label, || {
        assert!(app.0.try_wait().unwrap().is_none(), "see {out:?}");
        let frames = fs::read_to_string(&log).unwrap();
        // The app may still be writing the last line.
        let complete = frames.rfind('\n').map_or("", |end| &frames[..end]);
        if let Some(value) = complete.lines().find_map(|l| l.strip_prefix(label)) {
            result = value.to_owned();
            return true;
        }
        false
    });
    result
}

#[test]
#[ignore = "requires Weston desktop shell with GL and Vulkan"]
fn resize_during_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-resize");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=desktop");
    fs::create_dir(root.join("vulkanterm")).unwrap();
    fs::write(
        root.join("vulkanterm/settings.toml"),
        "[window]\nwidth=464\nheight=326\n[shell]\nscrollback=50000\n",
    )
    .unwrap();
    // A single foreground job stays alive across all compositor transitions.
    // Each read waits for the test without changing the prompt or selection.
    fs::write(
        root.join("stream.sh"),
        r#"set -e
stty -echo
printf '\033[2J\033[HANCHOR\n'
seq 100
printf '\033[?1h\033]2;resize-0\007'
for batch in $(seq 1 10); do
    read -r step
    seq -f '%05g-0123456789012345678901234567890123456789界abcdefghijklmnopqrstuvwxyz' $((batch*1000-999)) $((batch*1000-1))
    printf '%05d-0123456789012345678901234567890123456789界' $((batch*1000))
    printf '\033]2;resize-%s\007' "$batch"
    read -r step
    stty size > "size-$batch"
    printf 'abcdefghijklmnopqrstuvwxyz\n'
done
printf 'TAIL\033]2;resize-done\007'
read -r step
stty echo
"#,
    ).unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    writeln!(input, "sh stream.sh").unwrap();
    let mut wait = |label: &str| wait_frame(&mut app, &out, label);
    let normal = wait("resize-0 normal ");
    assert_eq!(normal, "14 48");
    writeln!(input, "@probe:resize-anchor").unwrap();
    wait("anchor selected");
    for i in 1..=10 {
        let state = if i % 2 == 1 { "max" } else { "normal" };
        writeln!(input, "@probe:resize-next").unwrap();
        writeln!(input, "@probe:resize-toggle").unwrap();
        let size = wait(&format!("resize-{i} {state} "));
        if state == "normal" {
            assert_eq!(size, normal);
        } else {
            assert_ne!(size, normal);
        }
        writeln!(input, "@probe:resize-next").unwrap();
        let path = root.join(format!("size-{i}"));
        wait_for("PTY dimensions", || {
            fs::read_to_string(&path).is_ok_and(|s| s.ends_with('\n'))
        });
        assert_eq!(fs::read_to_string(path).unwrap().trim(), size);
    }
    wait("resize-done normal ");
    writeln!(input, "@probe:resize-check").unwrap();
    wait("resize verified");
    writeln!(input, "@probe:resize-next").unwrap();
    writeln!(input, "exit").unwrap();
    wait_for("resize shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires unprivileged OpenSSH, ncurses, bubblewrap and Weston"]
fn ssh_terminfo() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = dir.path();
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-ssh");
    fs::create_dir_all(&out).unwrap();
    assert!(Command::new("/bin/sh")
        .current_dir(root)
        .args(["-c", include_str!("e2e/ssh.sh")])
        .status()
        .unwrap()
        .success());
    let _weston = start_weston(root, &out, "--shell=desktop");
    fs::create_dir(root.join("vulkanterm")).unwrap();
    fs::write(
        root.join("vulkanterm/settings.toml"),
        "[window]\nwidth=464\nheight=326\n",
    )
    .unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    let mut wait = |label: &str| wait_frame(&mut app, &out, label);
    writeln!(
        input,
        "echo SSH_PRIMARY && ssh -F ./connect -tt vt-test true && TERM=xterm ssh -F ./connect -tt vt-test true && echo SSH_DONE"
    )
    .unwrap();
    let initial = wait("ssh-ready normal ");
    assert_eq!(
        fs::read_to_string(root.join("initial")).unwrap().trim(),
        initial
    );
    writeln!(input, "@probe:resize-toggle").unwrap();
    let resized = wait("ssh-ready max ");
    assert_ne!(initial, resized);
    writeln!(input, "@probe:ssh-up").unwrap();
    for marker in ["pty SSH_MISSING", "pty SSH_FALLBACK", "pty SSH_DONE"] {
        wait(marker);
    }
    assert_eq!(
        fs::read_to_string(root.join("resized")).unwrap().trim(),
        resized
    );
    writeln!(input, "@probe:ssh-restored").unwrap();
    wait("ssh restored");
    fs::copy(root.join("remote.log"), out.join("remote.log")).unwrap();
    writeln!(input, "exit").unwrap();
    wait_for("ssh shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires vttest, Weston desktop and Vulkan"]
fn vttest_reports_and_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-vttest");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=desktop");
    fs::create_dir(root.join("vulkanterm")).unwrap();
    fs::write(
        root.join("vulkanterm/settings.toml"),
        "[window]\nwidth=752\nheight=448\n[typography]\nline_height=1.05\n",
    )
    .unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    writeln!(input, "@probe:vttest").unwrap();
    let mut page = 0;
    let mut choose = |key: &str| {
        writeln!(input, "{key}").unwrap();
        let text = wait_frame(&mut app, &out, &format!("vttest {page} "));
        page += 1;
        text
    };
    choose("vttest 24x80.80 && echo VTTEST_DONE");
    choose("6");
    let dsr = choose("3");
    choose("");
    let da = choose("4");
    choose("");
    choose("0");
    // Exercise both passes at the same width. This does not test DECCOLM.
    let borders = [choose("1"), choose("")];
    let wraps = [choose(""), choose("")];
    let controls = choose("");
    let zeros = choose("");
    choose("");
    writeln!(input, "0").unwrap();
    wait_frame(&mut app, &out, "pty VTTEST_DONE");
    writeln!(input, "exit").unwrap();
    wait_for("vttest shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
    assert!(dsr.contains("TERMINAL OK"), "{dsr}");
    assert_eq!(dsr.matches("5 ; 1 R  -- OK").count(), 2, "{dsr}");
    assert!(da.contains("VT100 with AVO"), "{da}");
    for text in borders {
        let rows: Vec<_> = text.strip_prefix("24x80 ").unwrap().split('|').collect();
        assert_eq!(rows.len(), 24);
        for (r, line) in rows.iter().enumerate() {
            assert_eq!(line.len(), 80, "row {r}: {line}");
            for (c, b) in line.bytes().enumerate() {
                if r == 0 || r == 23 || c == 0 || c == 79 {
                    assert_eq!(b, b'*', "outer border {r},{c}");
                } else if r == 1 || r == 22 || c == 1 || c == 78 {
                    assert_eq!(b, b'+', "inner border {r},{c}");
                } else if (8..=15).contains(&r)
                    && (10..=69).contains(&c)
                    && (r == 8 || r == 15 || c == 10 || c == 69)
                {
                    assert_eq!(b, b'E', "alignment frame {r},{c}");
                }
            }
        }
    }
    for text in wraps {
        let rows: Vec<_> = text.strip_prefix("24x80 ").unwrap().split('|').collect();
        for (i, ch) in (b'I'..=b'Z').enumerate() {
            assert_eq!(
                rows[i + 2],
                format!(
                    "{}{}{}",
                    char::from(ch),
                    " ".repeat(78),
                    char::from(ch.to_ascii_lowercase())
                )
            );
        }
    }
    assert_eq!(controls.matches("A B C D E F G H I").count(), 4);
    assert_eq!(zeros.split('|').nth(3), Some("This is a correct sentence"));
}

#[test]
#[ignore = "requires Weston and Vulkan"]
fn synchronized_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-sync");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=kiosk");
    // With no animation callbacks, recovery must wake a sleeping event loop.
    fs::create_dir(root.join("vulkanterm")).unwrap();
    fs::write(
        root.join("vulkanterm/settings.toml"),
        "[motion]\nreduce_motion='on'\n",
    )
    .unwrap();
    // Wait for the driver at each stage, including the abandoned block.
    // No additional PTY traffic may be needed to release that frame.
    fs::write(root.join("sync.sh"),r#"set -e
saved=$(stty -g)
trap 'stty "$saved"' EXIT
stty raw -echo
printf '\033[?1h\033[2J\033[H\033]11;#123456\007SYNC_BASE\033[?2026h\033[HSYNC_PARTIAL\033]11;#ff0000\007'
printf '\033[?2026$p\033[6n'
timeout --foreground 3 dd bs=1 count=18 of=active 2>/dev/null
stty "$saved" -echo
read -r step
printf '\033[2J\033[HSYNC_FINAL\033[?2026l'
read -r step
printf '\033[2J\033[H\033]11;#123456\007SYNC_BASE\033[?2026h\033[HSYNC_TIMEOUT\033]11;#ff0000\007'
read -r step
stty raw -echo
printf '\033[?2026$p'
timeout --foreground 3 dd bs=1 count=11 of=expired 2>/dev/null
printf '\033[2J\033[HSYNC_EXIT\r\n'
"#).unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    writeln!(input, "sh sync.sh").unwrap();
    wait_frame(&mut app, &out, "held SYNC_PARTIAL");
    wait_for("live queries", || {
        fs::read(root.join("active")).is_ok_and(|v| v == b"\x1b[?2026;1$y\x1b[1;13R")
    });
    writeln!(input).unwrap();
    wait_frame(&mut app, &out, "pty SYNC_FINAL");
    let start = Instant::now();
    writeln!(input).unwrap();
    wait_frame(&mut app, &out, "held SYNC_TIMEOUT");
    wait_frame(&mut app, &out, "pty SYNC_TIMEOUT");
    let elapsed = start.elapsed();
    assert!(
        (Duration::from_millis(150)..Duration::from_secs(2)).contains(&elapsed),
        "{elapsed:?}"
    );
    eprintln!("Synchronized output recovery including frame presentation took {elapsed:?}");
    writeln!(input).unwrap();
    wait_frame(&mut app, &out, "pty SYNC_EXIT");
    assert_eq!(fs::read(root.join("expired")).unwrap(), b"\x1b[?2026;2$y");
    assert!(!fs::read_to_string(out.join("frames.log"))
        .unwrap()
        .contains("pty SYNC_PARTIAL"));
    writeln!(input, "exit").unwrap();
    wait_for("sync shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires Weston and Vulkan"]
fn keyboard_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-layouts");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=kiosk");
    fs::write(
        root.join("layout.sh"),
        r#"set -e
saved=$(stty -g)
trap 'stty "$saved"' EXIT
stty raw -echo
printf '\033[?1h\033[2J\033[HLAYOUT_READY'
timeout --foreground 5 dd bs=1 count=7 of=bytes 2>/dev/null
printf '\033[2J\033[HLAYOUT_DONE\r\n'
"#,
    )
    .unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    writeln!(input, "sh layout.sh").unwrap();
    wait_frame(&mut app, &out, "pty LAYOUT_READY");
    writeln!(input, "@probe:layouts").unwrap();
    wait_frame(&mut app, &out, "pty LAYOUT_DONE");
    assert_eq!(
        fs::read(root.join("bytes")).unwrap(),
        "\x03\x04\x1bсç".as_bytes()
    );
    writeln!(input, "exit").unwrap();
    wait_for("layout shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires Weston and Vulkan"]
fn selection_gestures() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-selection");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=kiosk");
    fs::write(root.join("select.sh"),r#"set -e
saved=$(stty -g)
trap 'stty "$saved"' EXIT
stty raw -echo
printf '\033[?1h\033[2J\033[H/tmp/a-b, beta\r\n  second\r\nSELECT_READY\r\n\033]133;A\007PS> \033]133;B\007echo hello'
timeout --foreground 5 dd bs=1 count=3 of=arrow 2>/dev/null
printf '\033[2D\0337\033[3;1HSELECT_DONE\033[K\0338'
timeout --foreground 5 dd bs=1 count=1 >/dev/null 2>&1
"#).unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    writeln!(input, "sh select.sh").unwrap();
    wait_frame(&mut app, &out, "pty SELECT_READY");
    writeln!(input, "@probe:select-grains").unwrap();
    wait_frame(&mut app, &out, "selection gestures verified");
    wait_frame(&mut app, &out, "pty SELECT_DONE");
    assert_eq!(fs::read(root.join("arrow")).unwrap(), b"\x1bOD");
    writeln!(input, "@probe:select-caret").unwrap();
    wait_frame(&mut app, &out, "dock caret verified");
    writeln!(input, "exit").unwrap();
    wait_for("selection shell exit", || {
        app.0.try_wait().unwrap().is_some()
    });
    assert!(app.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires Weston, Vulkan, Bash and Zsh"]
fn multiline_input() {
    for shell in ["bash", "zsh"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("vulkanterm-multi-{shell}"));
        fs::create_dir_all(&out).unwrap();
        let _weston = start_weston(root, &out, "--shell=kiosk");
        fs::create_dir(root.join("vulkanterm")).unwrap();
        fs::write(
            root.join("vulkanterm/settings.toml"),
            format!("[shell]\ncommand='{shell}'\n"),
        )
        .unwrap();
        fs::write(
            root.join(format!(".{shell}rc")),
            r#"PS1='primary> '
PS2='more> '
printf '\033[?1h'
"#,
        )
        .unwrap();
        let mut app = start_app(root, &out, 0);
        let mut input = app.0.stdin.take().unwrap();
        wait_frame(&mut app, &out, "primary ready 1");
        writeln!(input, "printf '%s' 'alpha").unwrap();
        wait_frame(&mut app, &out, "secondary 1 []");
        writeln!(input, "@probe:multi-edit").unwrap();
        wait_frame(&mut app, &out, "secondary 1 [  beta]");
        writeln!(input, "@probe:multi-check").unwrap();
        wait_frame(&mut app, &out, "multi selection verified");
        wait_frame(&mut app, &out, "clipboard ready");
        let copy = command_in(root, "timeout")
            .args(["4", "wl-paste", "--no-newline"])
            .output()
            .unwrap();
        assert!(copy.status.success(), "{:?}", copy);
        assert_eq!(copy.stdout, b"printf '%s' 'alpha\n  beta");
        writeln!(input, "' > result").unwrap();
        wait_frame(&mut app, &out, "primary ready 2");
        assert_eq!(
            fs::read_to_string(root.join("result")).unwrap(),
            "alpha\n  beta"
        );
        writeln!(input, "@probe:multi-restored").unwrap();
        wait_frame(&mut app, &out, "dock restored 2");
        writeln!(input, "echo 'unfinished").unwrap();
        wait_frame(&mut app, &out, "secondary 2 []");
        writeln!(input, "@probe:multi-cancel").unwrap();
        wait_frame(&mut app, &out, "primary ready 3");
        writeln!(input, "@probe:multi-restored").unwrap();
        wait_frame(&mut app, &out, "dock restored 3");
        writeln!(input, "exit").unwrap();
        wait_for("multiline shell exit", || {
            app.0.try_wait().unwrap().is_some()
        });
        assert!(app.0.wait().unwrap().success());
    }
}

#[test]
#[ignore = "requires Weston, Vulkan, Bash and Zsh"]
fn history_suggestions() {
    for (shell, external) in [
        ("bash", false),
        ("zsh", false),
        ("bash", true),
        ("zsh", true),
    ] {
        if external && shell == "zsh" && std::env::var_os("VT_TEST_ZSH_AUTOSUGGESTIONS").is_none() {
            eprintln!("skipping optional zsh-autosuggestions fixture");
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let out = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("vulkanterm-history-{shell}-{external}"));
        fs::create_dir_all(&out).unwrap();
        let _weston = start_weston(root, &out, "--shell=kiosk");
        fs::create_dir(root.join("vulkanterm")).unwrap();
        fs::write(
            root.join("vulkanterm/settings.toml"),
            format!("[shell]\ncommand='{shell}'\n"),
        )
        .unwrap();
        fs::write(
            root.join("local_history"),
            "git stash list\nprintf antigo > older\necho SKIP > rejected\nprintf ação > accepted\n",
        )
        .unwrap();
        fs::write(
            root.join(format!(".{shell}rc")),
            r#"PS1='test> '
HISTFILE="$HOME/local_history"
HISTSIZE=100
SAVEHIST=100
printf '\033[?1h'
"#,
        )
        .unwrap();
        if external {
            let extra = if shell == "bash" {
                r#"bind '"\e[C":"lt > custom"'
bind '"\eOC":"lt > custom"'"#
            } else {
                r#"source "$VT_TEST_ZSH_AUTOSUGGESTIONS""#
            };
            let mut file = fs::OpenOptions::new()
                .append(true)
                .open(root.join(format!(".{shell}rc")))
                .unwrap();
            writeln!(file, "{extra}").unwrap();
        }
        let mut app = start_app(root, &out, 0);
        let mut input = app.0.stdin.take().unwrap();
        wait_frame(&mut app, &out, "primary ready 1");
        writeln!(input, "@probe:history-start").unwrap();
        if external {
            wait_frame(
                &mut app,
                &out,
                if shell == "bash" {
                    "history prefix"
                } else {
                    "plugin preview"
                },
            );
            writeln!(input, "@probe:history-external").unwrap();
            wait_frame(
                &mut app,
                &out,
                if shell == "bash" {
                    "custom right"
                } else {
                    "history accepted"
                },
            );
            writeln!(input, "@probe:history-clear").unwrap();
            wait_frame(&mut app, &out, "primary ready 2");
            writeln!(input, "exit").unwrap();
            wait_for("external shell exit", || {
                app.0.try_wait().unwrap().is_some()
            });
            assert!(app.0.wait().unwrap().success());
            continue;
        }
        wait_frame(&mut app, &out, "history seed");
        writeln!(input, "@probe:history-right").unwrap();
        wait_frame(&mut app, &out, "history accepted");
        assert!(!root.join("accepted").exists());
        writeln!(input, "@probe:history-enter").unwrap();
        wait_frame(&mut app, &out, "primary ready 2");
        assert_eq!(fs::read_to_string(root.join("accepted")).unwrap(), "ação");
        writeln!(input, "@probe:history-reject").unwrap();
        wait_frame(&mut app, &out, "history reject");
        writeln!(input, "@probe:history-enter").unwrap();
        wait_frame(&mut app, &out, "primary ready 3");
        assert!(!root.join("rejected").exists());
        writeln!(input, "printf live > recent").unwrap();
        wait_frame(&mut app, &out, "primary ready 4");
        writeln!(input, "@probe:history-recent").unwrap();
        wait_frame(&mut app, &out, "history recent");
        writeln!(input, "@probe:history-word").unwrap();
        wait_frame(&mut app, &out, "word accepted");
        writeln!(input, "@probe:history-end").unwrap();
        wait_frame(&mut app, &out, "end accepted");
        writeln!(input, "@probe:history-clear").unwrap();
        wait_frame(&mut app, &out, "primary ready 5");
        writeln!(input, "@probe:catalog-history").unwrap();
        wait_frame(&mut app, &out, "history before catalog");
        writeln!(input, "@probe:history-clear").unwrap();
        wait_frame(&mut app, &out, "primary ready 6");
        writeln!(input, "@probe:catalog-nested").unwrap();
        wait_frame(&mut app, &out, "catalog preview");
        writeln!(input, "@probe:history-ctrl-e").unwrap();
        wait_frame(&mut app, &out, "catalog accepted");
        writeln!(input, "@probe:history-clear").unwrap();
        wait_frame(&mut app, &out, "primary ready 7");
        writeln!(input, "@probe:search-start").unwrap();
        wait_frame(&mut app, &out, "search drawn");
        writeln!(input, "@probe:search-check").unwrap();
        wait_frame(&mut app, &out, "search-check verified");
        writeln!(input, "@probe:history-right").unwrap();
        wait_frame(&mut app, &out, "search accepted");
        writeln!(input, "@probe:search-accepted").unwrap();
        wait_frame(&mut app, &out, "search-accepted verified");
        writeln!(input, "@probe:history-clear").unwrap();
        wait_frame(&mut app, &out, "primary ready 8");
        writeln!(input, "exit").unwrap();
        wait_for("history shell exit", || app.0.try_wait().unwrap().is_some());
        assert!(app.0.wait().unwrap().success());
    }
}

#[test]
#[ignore = "requires Weston, Vulkan and Bash"]
fn repeated_word_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-word");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=kiosk");
    fs::create_dir(root.join("vulkanterm")).unwrap();
    // A slow movement leaves time to press the key again before it ends.
    fs::write(
        root.join("vulkanterm/settings.toml"),
        "[shell]\ncommand='bash'\n[motion]\nduration=600\nreduce_motion='off'\n",
    )
    .unwrap();
    // Without a bell, Readline sends nothing when the line is already empty.
    fs::write(
        root.join(".bashrc"),
        "PS1='test> '\nbind 'set bell-style none'\nprintf '\\033[?1h'\n",
    )
    .unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    wait_frame(&mut app, &out, "primary ready 1");
    writeln!(input, "@probe:word-type").unwrap();
    wait_frame(&mut app, &out, "word typed");
    // Opening effects keep the frame loop running and would hide a stalled cursor.
    sleep(Duration::from_millis(1000));
    writeln!(input, "@probe:word-delete").unwrap();
    wait_frame(&mut app, &out, "word motion ");
    writeln!(input, "@probe:word-delete").unwrap();
    sleep(Duration::from_millis(800));
    writeln!(input, "@probe:word-settled").unwrap();
    wait_frame(&mut app, &out, "word settled");
    writeln!(input, "exit").unwrap();
    wait_for("shell exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires Weston, Vulkan, Bash and Zsh"]
fn shared_history() {
    for shell in ["zsh", "bash"] {
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join("shared");
        fs::write(&history, "").unwrap();
        let launch = |name: &str| {
            let root = dir.path().join(name);
            let out =
                Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("vt-shared-{shell}-{name}"));
            fs::create_dir_all(&out).unwrap();
            fs::create_dir_all(root.join("vulkanterm")).unwrap();
            let weston = start_weston(&root, &out, "--shell=kiosk");
            fs::write(
                root.join("vulkanterm/settings.toml"),
                format!("[shell]\ncommand='{shell}'\n"),
            )
            .unwrap();
            let share = if shell == "zsh" {
                "setopt SHARE_HISTORY"
            } else {
                "shopt -s histappend\nPROMPT_COMMAND='history -a; history -c; history -r'"
            };
            fs::write(
                root.join(format!(".{shell}rc")),
                format!(
                    r#"PS1='vt> '
HISTFILE="$HOME/../shared"
HISTSIZE=100
SAVEHIST=100
{share}
printf '\033[?1h'
"#
                ),
            )
            .unwrap();
            let mut app = start_app(&root, &out, 0);
            let input = app.0.stdin.take().unwrap();
            wait_frame(&mut app, &out, "primary ready 1");
            (weston, app, input, out)
        };
        let (_wa, mut a, mut ia, oa) = launch("a");
        let (_wb, mut b, mut ib, ob) = launch("b");
        writeln!(ia, "echo VT_A_FIRST").unwrap();
        wait_frame(&mut a, &oa, "primary ready 2");
        writeln!(ib, "echo VT_B_SECOND").unwrap();
        wait_frame(&mut b, &ob, "primary ready 2");
        writeln!(ia, ":").unwrap();
        wait_frame(&mut a, &oa, "primary ready 3");
        writeln!(ib, "@probe:shared-first").unwrap();
        writeln!(ia, "@probe:shared-second").unwrap();
        wait_frame(&mut b, &ob, "shared first");
        wait_frame(&mut a, &oa, "shared second");
        for (app, mut input, out, n) in [(&mut a, ia, oa, 4), (&mut b, ib, ob, 3)] {
            writeln!(input, "@probe:history-clear").unwrap();
            wait_frame(app, &out, &format!("primary ready {n}"));
            writeln!(input, "exit").unwrap();
            wait_for("shared shell exit", || app.0.try_wait().unwrap().is_some());
            assert!(app.0.wait().unwrap().success());
        }
        let text = fs::read_to_string(history).unwrap();
        for line in ["echo VT_A_FIRST", "echo VT_B_SECOND"] {
            assert_eq!(text.matches(line).count(), 1, "{shell}: {text}");
        }
    }
}

#[test]
#[ignore = "requires Weston, Vulkan, Zsh and zsh-syntax-highlighting"]
fn zsh_reload() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vt-zsh-reload");
    fs::create_dir_all(&out).unwrap();
    let _weston = start_weston(root, &out, "--shell=kiosk");
    fs::create_dir(root.join("vulkanterm")).unwrap();
    fs::write(
        root.join("vulkanterm/settings.toml"),
        "[shell]\ncommand='zsh'\n",
    )
    .unwrap();
    fs::write(root.join("commands"), "printf ação > accepted\n").unwrap();
    let rc = r#"HISTFILE="$HOME/commands"
HISTSIZE=100
SAVEHIST=100
PS1='initial> '
PS2='more> '
printf '\033[?1h'
source "$VT_TEST_ZSH_HIGHLIGHT"
ZSH_HIGHLIGHT_STYLES[builtin]='fg=green'
"#;
    fs::write(root.join(".zshrc"), rc).unwrap();
    let mut app = start_app(root, &out, 0);
    let mut input = app.0.stdin.take().unwrap();
    wait_frame(&mut app, &out, "primary ready 1");
    // A theme installed during reload replaces both prompt hook lists.
    let updated = format!(
        r#"{rc}
change_prompt() {{ PROMPT='reload> '; }}
precmd_functions=(change_prompt)
preexec_functions=()
"#
    );
    fs::write(root.join(".zshrc"), &updated).unwrap();
    for n in 2..=4 {
        writeln!(input, "source ~/.zshrc && false").unwrap();
        wait_frame(&mut app, &out, &format!("primary ready {n}"));
    }
    writeln!(input, "@probe:history-start").unwrap();
    wait_frame(&mut app, &out, "highlighted 4");
    wait_frame(&mut app, &out, "history seed");
    writeln!(input, "@probe:reload-check").unwrap();
    wait_frame(&mut app, &out, "reload dock verified");
    writeln!(input, "@probe:history-right").unwrap();
    wait_frame(&mut app, &out, "history accepted");
    writeln!(input, "@probe:history-enter").unwrap();
    wait_frame(&mut app, &out, "primary ready 5");
    assert_eq!(fs::read_to_string(root.join("accepted")).unwrap(), "ação");
    writeln!(input, "echo 'continued").unwrap();
    wait_frame(&mut app, &out, "secondary 5 []");
    writeln!(input, "@probe:multi-cancel").unwrap();
    wait_frame(&mut app, &out, "primary ready 6");
    // Installing a macro after startup must release the arrow to ZLE.
    let updated =
        format!("{updated}bindkey -s '^[[C' 'lt > custom'\nbindkey -s '^[OC' 'lt > custom'\n");
    fs::write(root.join(".zshrc"), &updated).unwrap();
    writeln!(input, ". ~/.zshrc").unwrap();
    wait_frame(&mut app, &out, "primary ready 7");
    writeln!(input, "@probe:history-start").unwrap();
    wait_frame(&mut app, &out, "highlighted 7");
    writeln!(input, "@probe:history-external").unwrap();
    wait_frame(&mut app, &out, "custom right");
    writeln!(input, "@probe:history-clear").unwrap();
    wait_frame(&mut app, &out, "primary ready 8");
    writeln!(input, "exit").unwrap();
    wait_for("zsh reload exit", || app.0.try_wait().unwrap().is_some());
    assert!(app.0.wait().unwrap().success());
    assert_eq!(fs::read_to_string(root.join(".zshrc")).unwrap(), updated);
}
