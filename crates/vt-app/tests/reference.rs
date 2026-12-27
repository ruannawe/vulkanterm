//! Compare Weston geometry and editing motion with private Metalterm recordings.
//! Decode only the required regions in memory.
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

#[test]
#[ignore = "requires local reference video and VT_TEST_SHELLS=1 E2E artifacts"]
fn compare_edit_motion() {
    let dir = std::env::var_os("VT_REFERENCE_DIR").expect("VT_REFERENCE_DIR");
    let clip = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-ss", "128.60", "-i"])
        .arg(Path::new(&dir).join("Screen Recording 2026-12-25 at 14.28.16.mov"))
        .args([
            "-t",
            "2.1",
            "-vf",
            "fps=60,crop=200:70:380:1810,format=gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .expect("ffmpeg");
    assert!(
        clip.status.success(),
        "{}",
        String::from_utf8_lossy(&clip.stderr)
    );
    let frames: Vec<_> = clip.stdout.chunks_exact(200 * 70).collect();
    let cursor = |i: usize| {
        (0..200)
            .find(|&x| {
                frames[i]
                    .chunks_exact(200)
                    .filter(|row| row[x] > 120)
                    .count()
                    >= 28
            })
            .expect("visible cursor") as f32
    };
    let log = std::fs::read_to_string(
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("vulkanterm-e2e/frames.log"),
    )
    .unwrap();
    // The erased glyph occupies columns 151..162 after the cursor moves left.
    let start = (1..20).find(|&i| cursor(i) < cursor(0)).unwrap();
    let end = (start..60)
        .find(|&i| {
            frames[i]
                .chunks_exact(200)
                .all(|row| row[151..162].iter().all(|&v| v < 45))
        })
        .unwrap();
    let reference = (end - start) as f32 / 60.;
    // 45 gray corresponds to about 17% of the glyph's original contrast.
    let fade = log
        .lines()
        .filter_map(|l| l.strip_prefix("erase sample "))
        .find_map(|l| {
            let (age, alpha) = l.split_once(' ')?;
            (alpha.parse::<f32>().unwrap() < 0.17).then(|| age.parse::<f32>().unwrap())
        })
        .expect("fading glyph");
    assert!(
        (reference - fade).abs() < 0.08,
        "fade {fade}s vs {reference}s"
    );

    // Normalize by word width and interpolate between the 60 Hz video samples.
    let target = cursor(113);
    let distance = cursor(104) - target;
    let mut samples = 0;
    for line in log.lines().filter_map(|l| l.strip_prefix("word motion ")) {
        let mut fields = line.split_whitespace().map(|s| s.parse::<f32>().unwrap());
        let frame = 104. + fields.next().unwrap() * 60.;
        let i = frame.floor() as usize;
        let x = cursor(i) + (cursor(i + 1) - cursor(i)) * frame.fract();
        let expected = (x - target) / distance;
        let actual = fields.next().unwrap() / fields.next().unwrap();
        assert!(
            (actual - expected).abs() < 0.10,
            "frame {frame}: {actual} vs {expected}"
        );
        samples += 1;
    }
    assert!(samples >= 2);
    eprintln!("Fade {fade:.3}s vs {reference:.3}s, {samples} cursor samples");
}
