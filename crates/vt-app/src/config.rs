use std::path::PathBuf;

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
    pub font: FontConfig,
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
pub struct FontConfig {
    pub family: String,
    pub size: f32,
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

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "monospace".into(),
            size: 14.0,
        }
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
    pub cursor: String,
    pub line_height: f32,
}
impl Default for Typography {
    fn default() -> Self {
        Self {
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
        let cfg: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        for (field, valid) in [
            (
                "motion.delete_mode",
                matches!(cfg.motion.delete_mode.as_str(), "off" | "shatter"),
            ),
            (
                "motion.keypress",
                matches!(cfg.motion.keypress.as_str(), "off" | "rise"),
            ),
            (
                "motion.buffer_lift",
                matches!(cfg.motion.buffer_lift.as_str(), "off" | "smooth"),
            ),
            ("motion.duration", cfg.motion.duration <= 600),
            (
                "motion.reduce_motion",
                matches!(cfg.motion.reduce_motion.as_str(), "off" | "on"),
            ),
            (
                "motion.cursor_motion",
                matches!(cfg.motion.cursor_motion.as_str(), "off" | "ease"),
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
            ("font.size", (6.0..=128.0).contains(&cfg.font.size)),
            ("font.family", !cfg.font.family.trim().is_empty()),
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

    /// Loads `~/.config/vulkanterm/config.toml` (or `$XDG_CONFIG_HOME/vulkanterm/config.toml`).
    /// Falls back to defaults if the file is missing or cannot be parsed.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };

        match std::fs::read_to_string(&path) {
            Ok(contents) => match Self::parse(&contents) {
                Ok(cfg) => {
                    info!(path = %path.display(), "loaded configuration");
                    cfg
                }
                Err(err) => {
                    warn!(path = %path.display(), "failed to parse config.toml ({err}); using defaults");
                    Self::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                warn!(path = %path.display(), "failed to read config.toml ({err}); using defaults");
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

pub fn config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("vulkanterm").join("config.toml"));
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
            .join("config.toml"),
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
        AddWatchFlags::IN_CLOSE_WRITE | AddWatchFlags::IN_MOVED_TO,
    )?;
    app.handle
        .insert_source(
            Generic::new(fd, Interest::READ, Mode::Level),
            move |_, fd, state| {
                if fd
                    .read_events()?
                    .iter()
                    .any(|e| e.name.as_deref() == path.file_name())
                {
                    match std::fs::read_to_string(&path)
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
                            state.base_colors = (c.background_rgba(), c.foreground_rgba());
                            state.saved_theme = c.theme();
                            state.motion = c.motion;
                            state.material = c.appearance.material;
                            state.typography = c.typography;
                            state.picker = None;
                            state.apply_colors();
                            state.font = c.font;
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
        let cfg: Config = toml::from_str("[colors]\nbackground = '#abcdef'").unwrap();
        assert_eq!(cfg.font.family, "monospace");
        assert_eq!(cfg.foreground_rgba(), Config::default().foreground_rgba());
    }

    #[test]
    fn example_parses() {
        let cfg: Config = Config::parse(include_str!("../../../docs/config.example.toml")).unwrap();
        assert_eq!(cfg.font.size, 14.0);
        assert_eq!(cfg.window.opacity, 1.0);
    }

    #[test]
    fn invalid_unicode_color_uses_default() {
        let mut cfg = Config::default();
        cfg.colors.foreground = "#aé123".into();
        assert_eq!(cfg.foreground_rgba(), Config::default().foreground_rgba());
    }
}
