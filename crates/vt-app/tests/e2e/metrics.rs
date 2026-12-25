//! Linux process counters. DRM fields are optional and driver-dependent.
//! https://docs.kernel.org/gpu/drm-usage-stats.html
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    process::Command,
    time::Instant,
};

pub struct Sample {
    time: Instant,
    ticks: u64,
    pub rss: u64,
    peak: u64,
    render_ns: HashMap<String, u64>,
    resident: Option<u64>,
}

fn kib(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let number: u64 = parts.next()?.parse().ok()?;
    match parts.next() {
        Some("KiB" | "kB") => Some(number),
        Some("MiB") => Some(number * 1024),
        None => Some(number / 1024),
        _ => None,
    }
}

pub fn ticks_per_second() -> f64 {
    let output = Command::new("getconf").arg("CLK_TCK").output().unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

impl Sample {
    pub fn read(pid: u32) -> Self {
        let time = Instant::now();
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        // Field 3 follows the parenthesized process name. Fields 14/15 are utime/stime.
        let ticks = stat
            .rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .skip(11)
            .take(2)
            .map(|v| v.parse::<u64>().unwrap())
            .sum();
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        let memory = |key| {
            status
                .lines()
                .find_map(|s| kib(s.strip_prefix(key)?))
                .unwrap()
        };
        let mut clients = HashSet::new();
        let mut render_ns = HashMap::new();
        let mut resident = None;
        for fd in fs::read_dir(format!("/proc/{pid}/fdinfo"))
            .unwrap()
            .flatten()
        {
            let Ok(data) = fs::read_to_string(fd.path()) else {
                continue;
            };
            let field = |key: &str| {
                data.lines()
                    .find_map(|s| s.strip_prefix(key))
                    .map(str::trim)
            };
            let Some(id) = field("drm-client-id:") else {
                continue;
            };
            let key = format!(
                "{}:{id}",
                field("drm-pdev:")
                    .or_else(|| field("drm-driver:"))
                    .unwrap_or("?")
            );
            if !clients.insert(key.clone()) {
                continue;
            }
            if let Some(ns) = field("drm-engine-render:")
                .and_then(|v| v.strip_suffix(" ns"))
                .and_then(|v| v.parse().ok())
            {
                render_ns.insert(key, ns);
            }
            for line in data.lines().filter(|l| l.starts_with("drm-resident-")) {
                if let Some(amount) = line.split_once(':').and_then(|(_, v)| kib(v)) {
                    *resident.get_or_insert(0) += amount;
                }
            }
        }
        Self {
            time,
            ticks,
            rss: memory("VmRSS:"),
            peak: memory("VmHWM:"),
            render_ns,
            resident,
        }
    }

    pub fn since(&self, start: &Self, hz: f64) -> Value {
        let seconds = (self.time - start.time).as_secs_f64();
        let render = if self.render_ns.is_empty() || self.render_ns.len() != start.render_ns.len() {
            None
        } else {
            self.render_ns.iter().try_fold(0u64, |total, (key, ns)| {
                total.checked_add(ns.checked_sub(*start.render_ns.get(key)?)?)
            })
        };
        json!({
            "seconds": seconds,
            "cpu_percent_one_core": (self.ticks-start.ticks) as f64 * 100.0 / hz / seconds,
            "rss_kib": self.rss, "peak_rss_kib": self.peak,
            "drm_render_ms": render.map(|ns| ns as f64 / 1e6),
            "drm_resident_kib": self.resident,
        })
    }
}
