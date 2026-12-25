//! Geometry comparison for the 3024 × 1964 Metalterm recording and Weston run.
//! Keep the recording private. Decode only a blank column of each pane.
#![cfg(all(target_os = "linux", feature = "e2e"))]
use std::{path::Path, process::Command};

fn profile(file: &Path, time: &str, x: usize, h: usize) -> Vec<u8> {
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-ss", time, "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("crop=8:{h}:{x}:0,format=gray"),
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .expect("ffmpeg");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.len(), h * 8);
    out.stdout.chunks_exact(8).map(|row| row[4]).collect()
}
fn bands(column: &[u8], scale: usize) -> [f32; 2] {
    // The two brightest isolated horizontal rules in the bottom 90 logical pixels.
    let n = column.len();
    let rules: Vec<_> = (n - 90 * scale..n - 5 * scale)
        .filter(|&i| {
            column[i] > column[i - 2].saturating_add(4)
                && column[i] > column[i + 2].saturating_add(4)
        })
        .collect();
    assert_eq!(
        rules.len(),
        2,
        "unexpected input and status separators {rules:?}"
    );
    [
        (rules[1] - rules[0]) as f32 / scale as f32,
        (n - rules[1]) as f32 / scale as f32,
    ]
}

#[test]
#[ignore = "requires local reference videos and VT_TEST_SHELLS=1 E2E artifacts"]
fn compare_pane_geometry() {
    let dir = std::env::var_os("VT_REFERENCE_DIR").expect("VT_REFERENCE_DIR");
    let path =
        |time: &str| Path::new(&dir).join(format!("Screen Recording 2026-12-25 at {time}.mov"));
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-e2e");
    let reference = profile(&path("14.28.16"), "3", 2000, 1964);
    let dock = profile(&out.join("dock.png"), "0", 450, 480);
    let split = profile(&path("14.38.46"), "27", 1524, 1964);
    let panes = profile(&out.join("panes.png"), "0", 720, 480);
    for (name, a, b) in [
        ("full", bands(&reference, 2), bands(&dock, 1)),
        ("upper", bands(&split[..1014], 2), bands(&panes[..251], 1)),
        ("lower", bands(&split[1016..], 2), bands(&panes[252..], 1)),
    ] {
        println!("{name} Metalterm {a:?}, VulkanTerm {b:?}");
        assert!((a[0] - b[0]).abs() <= 0.5);
        assert!((a[1] - b[1]).abs() <= 0.5);
    }
}
