use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table};

use serde::Deserialize;
use tracing::{info, warn};
use vt_gpu::RgbaColor;

const DEFAULT_BACKGROUND: &str = "#0b0b0f";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub window: WindowConfig,
    pub appearance: Appearance,
    pub motion: crate::motion::Motion,
    pub typography: Typography,
    pub shell: ShellConfig,
    pub colors: ColorsConfig,
    pub scroll: Scroll,
    pub clipboard: ClipboardConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Whether programs may copy with OSC 52: `write` or `off`.
    pub osc52: String,
}
impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            osc52: "write".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub title: String,
    pub always_show_tabs: bool,
    pub close_on_exit: bool,
    pub confirm_close: String,
    pub width: u32,
    pub height: u32,
    /// Background opacity in `[0.0, 1.0]`. Compositor blur (Hyprland/Sway) handles blur.
    pub opacity: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ColorsConfig {
    /// Hex color (`#RRGGBB` or `#RRGGBBAA`).
    pub background: String,
    pub foreground: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Scroll {
    pub smooth: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    pub scrollback: usize,
    pub git_status: bool,
    pub input_dock: bool,
    pub command: String,
}
impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            scrollback: 10000,
            git_status: false,
            input_dock: true,
            command: String::new(),
        }
    }
}

impl Default for Scroll {
    fn default() -> Self {
        Self { smooth: true }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "vulkanterm".to_owned(),
            always_show_tabs: false,
            close_on_exit: true,
            confirm_close: "running".into(),
            width: 1280,
            height: 800,
            opacity: 1.0,
        }
    }
}

impl Default for ColorsConfig {
    fn default() -> Self {
        Self {
            background: DEFAULT_BACKGROUND.to_owned(),
            foreground: "#e2d8c9".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Appearance {
    pub theme: String,
    pub command_gutter: bool,
    pub material: Material,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Material {
    pub grain: f32,
    pub sheen: f32,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            grain: 1.,
            sheen: 1.,
        }
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Typography {
    pub font_size: f32,
    pub family: String,
    pub cursor: String,
    pub line_height: f32,
}
impl Default for Typography {
    fn default() -> Self {
        Self {
            family: "monospace".into(),
            font_size: 14.,
            cursor: "bar".into(),
            line_height: 1.2,
        }
    }
}
impl Config {
    pub fn theme(&self) -> Option<usize> {
        let name = if self.appearance.theme.is_empty()
            && self.colors.background == DEFAULT_BACKGROUND
            && self.colors.foreground == ColorsConfig::default().foreground
        {
            "metalterm"
        } else {
            &self.appearance.theme
        };
        crate::themes::THEMES.iter().position(|t| t.0 == name)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut cfg: Self =
            toml_edit::de::from_document(settings_document(text)?).map_err(|e| e.to_string())?;
        if cfg.typography.family.is_empty() {
            cfg.typography.family = "monospace".into();
        }
        use crate::motion::{CURSORS, ERASE, KEYS, LIFT, REDUCE, SWITCH};
        if cfg.motion.cursor_motion == "snap" {
            cfg.motion.cursor_motion = "off".into();
        }
        let m = &cfg.motion;
        for (field, valid) in [
            (
                "motion.delete_mode",
                ERASE.contains(&m.delete_mode.as_str()),
            ),
            ("motion.keypress", KEYS.contains(&m.keypress.as_str())),
            (
                "motion.status_bar_animation",
                SWITCH.contains(&m.status_bar_animation.as_str()),
            ),
            ("motion.feed_lift", LIFT.contains(&m.feed_lift.as_str())),
            ("motion.duration", m.duration <= 600),
            (
                "motion.reduce_motion",
                REDUCE.contains(&m.reduce_motion.as_str()),
            ),
            (
                "motion.cursor_motion",
                CURSORS.contains(&m.cursor_motion.as_str()),
            ),
            (
                "clipboard.osc52",
                ["write", "off"].contains(&cfg.clipboard.osc52.as_str()),
            ),
            (
                "window.confirm_close",
                matches!(
                    cfg.window.confirm_close.as_str(),
                    "never" | "always" | "running"
                ),
            ),
            (
                "appearance.theme",
                cfg.appearance.theme.is_empty() || cfg.theme().is_some(),
            ),
            (
                "appearance.material.grain",
                (0.3..=1.8).contains(&cfg.appearance.material.grain),
            ),
            (
                "appearance.material.sheen",
                (0.0..=1.6).contains(&cfg.appearance.material.sheen),
            ),
            (
                "typography.cursor",
                matches!(
                    cfg.typography.cursor.as_str(),
                    "bar" | "block" | "underline"
                ),
            ),
            (
                "typography.line_height",
                (1.0..=1.4).contains(&cfg.typography.line_height),
            ),
            ("window.opacity", (0.0..=1.0).contains(&cfg.window.opacity)),
            ("window.width", (1..=32768).contains(&cfg.window.width)),
            ("window.height", (1..=32768).contains(&cfg.window.height)),
            ("window.title", !cfg.window.title.contains('\0')),
            (
                "typography.font_size",
                (6.0..=128.0).contains(&cfg.typography.font_size),
            ),
            (
                "typography.family",
                !cfg.typography.family.trim().is_empty(),
            ),
            (
                "colors.foreground",
                RgbaColor::from_hex(&cfg.colors.foreground, None).is_some(),
            ),
            (
                "colors.background",
                RgbaColor::from_hex(&cfg.colors.background, None).is_some(),
            ),
            ("shell.scrollback", cfg.shell.scrollback <= 50000),
            ("shell.command", !cfg.shell.command.contains('\0')),
        ] {
            if !valid {
                return Err(format!("invalid {field}"));
            }
        }
        Ok(cfg)
    }

    /// Loads `~/.config/vulkanterm/settings.toml` (or `$XDG_CONFIG_HOME/vulkanterm/settings.toml`).
    /// Falls back to defaults if the file is missing or cannot be parsed.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };

        let path = read_path(&path);
        match std::fs::read_to_string(&path) {
            Ok(contents) => match Self::parse(&contents) {
                Ok(cfg) => {
                    info!(path = %path.display(), "loaded configuration");
                    cfg
                }
                Err(err) => {
                    warn!(path = %path.display(), "failed to parse settings ({err}); using defaults");
                    Self::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                warn!(path = %path.display(), "failed to read settings ({err}); using defaults");
                Self::default()
            }
        }
    }

    pub fn foreground_rgba(&self) -> RgbaColor {
        RgbaColor::from_hex(&self.colors.foreground, None).unwrap_or_else(|| {
            warn!("invalid foreground color, using default");
            RgbaColor::from_hex(&ColorsConfig::default().foreground, None).unwrap()
        })
    }

    pub fn background_rgba(&self) -> RgbaColor {
        let alpha = self.window.opacity.clamp(0.0, 1.0);
        RgbaColor::from_hex(&self.colors.background, Some(alpha)).unwrap_or_else(|| {
            warn!(
                value = %self.colors.background,
                "invalid hex background color; falling back to {DEFAULT_BACKGROUND}"
            );
            RgbaColor::from_hex(DEFAULT_BACKGROUND, Some(alpha))
                .expect("default background hex is valid")
        })
    }
}

// The canonical file always wins, even if it contains an error.
pub fn read_path(path: &Path) -> PathBuf {
    let old = path.with_file_name("config.toml");
    if path.file_name().is_some_and(|n| n == "settings.toml") && !path.exists() && old.exists() {
        old
    } else {
        path.to_owned()
    }
}

// Share the migration between startup, live reload and panel edits.
pub fn settings_document(text: &str) -> Result<DocumentMut, String> {
    let mut doc = text.parse::<DocumentMut>().map_err(|e| e.to_string())?;
    for (group, key, dest, name) in [
        ("font", "family", "typography", "family"),
        ("font", "size", "typography", "font_size"),
        ("motion", "buffer_lift", "motion", "feed_lift"),
        ("motion", "smooth_scrolling", "scroll", "smooth"),
    ] {
        if doc.get(dest).and_then(|t| t.get(name)).is_some() {
            continue;
        }
        let Some(src) = doc.get_mut(group).and_then(Item::as_table_like_mut) else {
            continue;
        };
        let Some(old) = src.key(key) else { continue };
        let decor = old.leaf_decor().clone();
        let value = src.remove(key).unwrap();
        let table = doc
            .entry(dest)
            .or_insert(Item::Table(Table::new()))
            .as_table_like_mut()
            .ok_or_else(|| format!("invalid {dest}"))?;
        table.insert(name, value);
        *table.key_mut(name).unwrap().leaf_decor_mut() = decor;
    }
    Ok(doc)
}

pub fn config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("vulkanterm").join("settings.toml"));
        }
    }

    let home = std::env::var("HOME").ok()?;
    if home.is_empty() {
        return None;
    }

    Some(
        PathBuf::from(home)
            .join(".config")
            .join("vulkanterm")
            .join("settings.toml"),
    )
}

// Watch the directory so an editor can replace the inode with rename(2).
pub fn watch(app: &super::AppState) -> Result<(), Box<dyn std::error::Error>> {
    use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};
    use smithay_client_toolkit::reexports::calloop::{
        generic::Generic, Interest, Mode, PostAction,
    };
    let Some(path) = config_path() else {
        return Ok(());
    };
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let fd = Inotify::init(InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC)?;
    fd.add_watch(
        dir,
        AddWatchFlags::IN_CLOSE_WRITE
            | AddWatchFlags::IN_MOVED_TO
            | AddWatchFlags::IN_DELETE
            | AddWatchFlags::IN_MOVED_FROM,
    )?;
    app.handle
        .insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            move |_, fd, state| {
                let events = fd.read_events()?;
                let active = read_path(&path);
                if events.iter().any(|e| {
                    e.name.as_deref() == active.file_name() || e.name.as_deref() == path.file_name()
                }) {
                    match std::fs::read_to_string(&active)
                        .map_err(|e| e.to_string())
                        .and_then(|s| Config::parse(&s))
                    {
                        Ok(c) => {
                            state.window.set_title(&c.window.title);
                            state.title.clone_from(&c.window.title);
                            state.ws.always = c.window.always_show_tabs;
                            state.confirm_close = c.window.confirm_close.clone();
                            state.close_on_exit = c.window.close_on_exit;
                            state.gutter = c.appearance.command_gutter;
                            state.cursor.reset();
                            state.effects = Default::default();
                            state.scroll_slide = Default::default();
                            state.base_colors = (c.background_rgba(), c.foreground_rgba());
                            state.saved_theme = c.theme();
                            state.motion = c.motion;
                            state.material = c.appearance.material;
                            if c.typography.font_size != state.typography.font_size {
                                state.font_zoom = 0.;
                            }
                            state.typography = c.typography;
                            state.picker = None;
                            state.apply_colors();
                            state.scroll = c.scroll;
                            state.clipboard.osc52 = c.clipboard.osc52 == "write";
                            for pane in std::iter::once(&mut state.active)
                                .chain(state.ws.hidden.values_mut())
                            {
                                if let Some(session) = &mut pane.session {
                                    session.limit_history(c.shell.scrollback);
                                    pane.selection.prune(session.screen());
                                }
                            }
                            if c.shell.git_status != state.shell.git_status {
                                let active = state.ws.id();
                                for (id, pane) in std::iter::once((active, &mut state.active))
                                    .chain(state.ws.hidden.iter_mut().map(|(&id, p)| (id, p)))
                                {
                                    pane.repo.clear();
                                    pane.generation += 1;
                                    if let Some(s) =
                                        pane.session.as_ref().filter(|_| c.shell.git_status)
                                    {
                                        state.status.request(id, pane.generation, s);
                                    }
                                }
                            }
                            state.shell = c.shell;
                            state.invalidate_grid();
                            info!("configuration reloaded");
                            #[cfg(feature = "e2e")]
                            eprintln!("reload {}", state.shell.scrollback);
                        }
                        Err(e) => {
                            warn!("keeping previous configuration: {e}");
                            #[cfg(feature = "e2e")]
                            eprintln!("rejected {e}");
                        }
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_history() {
        assert_eq!(Config::parse("").unwrap().shell.scrollback, 10000);
        for n in [0, 50000] {
            assert!(Config::parse(&format!("[shell]\nscrollback = {n}")).is_ok());
        }
        assert!(Config::parse("[shell]\nscrollback = 50001")
            .unwrap_err()
            .contains("shell.scrollback"));
    }
    #[test]
    fn legacy_config_defaults_text_settings() {
        let cfg = Config::parse("[colors]\nbackground = '#abcdef'").unwrap();
        assert_eq!(cfg.typography.family, "monospace");
        assert_eq!(cfg.foreground_rgba(), Config::default().foreground_rgba());
    }

    #[test]
    fn metalterm_keys_override_legacy_values_individually() {
        let text = r#"
            [font]
            family = "Old"
            size = 18
            [typography]
            font_size = 13.5
            [motion]
            buffer_lift = "smooth"
            feed_lift = "off"
            smooth_scrolling = true
            [scroll]
            smooth = false
        "#;
        let c = Config::parse(text).unwrap();
        assert_eq!(c.typography.family, "Old");
        assert_eq!(c.typography.font_size, 13.5);
        assert_eq!(c.motion.feed_lift, "off");
        assert!(!c.scroll.smooth);
        assert_eq!(
            Config::parse("typography.family = ''")
                .unwrap()
                .typography
                .family,
            "monospace"
        );
        assert!(Config::parse("typography.font_size = 0").is_err());
        assert!(Config::parse("scroll.smooth = 'false'").is_err());
        assert!(Config::parse("motion.feed_lift = 'invalid'").is_err());
    }

    #[test]
    fn example_parses() {
        let cfg: Config =
            Config::parse(include_str!("../../../docs/settings.example.toml")).unwrap();
        assert_eq!(cfg.typography.font_size, 14.0);
        assert_eq!(cfg.window.opacity, 1.0);
    }

    #[test]
    fn invalid_unicode_color_uses_default() {
        let mut cfg = Config::default();
        cfg.colors.foreground = "#aé123".into();
        assert_eq!(cfg.foreground_rgba(), Config::default().foreground_rgba());
    }
}
