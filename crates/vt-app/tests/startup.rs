use std::process::Command;

#[test]
fn unavailable_wayland_reports_an_actionable_error_even_with_logging_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vulkanterm"));
    cmd.env_clear()
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("RUST_LOG", "off");
    for x11 in [false, true] {
        if x11 {
            cmd.env("DISPLAY", ":0")
                .env("XDG_SESSION_TYPE", "x11")
                .env("WAYLAND_DISPLAY", "stale");
        }
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let msg = String::from_utf8(out.stderr).unwrap();
        assert!(
            msg.contains("not compatible") && msg.contains("Wayland desktop session"),
            "{msg}"
        );
    }
    for flag in ["--help", "--version", "--list-themes"] {
        let out = Command::new(env!("CARGO_BIN_EXE_vulkanterm"))
            .env_clear()
            .arg(flag)
            .output()
            .unwrap();
        assert!(out.status.success() && !out.stdout.is_empty(), "{flag}");
    }
}
