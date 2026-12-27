use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    thread,
    time::{Duration, SystemTime},
};

use eframe::egui::{Color32, FontFamily as EguiFontFamily, Vec2, ViewportBuilder, WindowLevel};
use serde::{Deserialize, Serialize};
use zbus::{blocking::connection::Builder, zvariant::OwnedValue};

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Config {
    pub appearance: Appearance,
    pub window: WindowConfig,
    pub behavior: Behavior,
    pub text: Text,
    pub typography: Typography,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub danger: Option<String>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "system".to_owned(),
            background: None,
            text: None,
            primary: None,
            success: None,
            warning: None,
            danger: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemAppearance {
    dark: bool,
    accent: Option<Color32>,
    shared: SharedColors,
}

/// Colours from `~/.config/desktop-theme.json`, a file several apps share.
/// They win over the portal, and each missing or wrong one keeps its default.
#[derive(Debug, Clone, Copy, Default)]
struct SharedColors {
    background: Option<Color32>,
    text: Option<Color32>,
    accent: Option<Color32>,
    success: Option<Color32>,
    warning: Option<Color32>,
    error: Option<Color32>,
}

impl SharedColors {
    /// The colours, and whether the file says it is a dark theme.
    fn parse(json: &str) -> (Self, Option<bool>) {
        let file: serde_json::Value = match serde_json::from_str(json) {
            Ok(file) => file,
            Err(error) => {
                eprintln!("desktop-theme.json: {error}");
                return Default::default();
            }
        };
        // A see-through dialog or invisible text must not come from this file.
        let color = |key: &str| parse_color(file["colors"][key].as_str()).filter(|c| c.is_opaque());
        let colors = Self {
            background: color("background"),
            text: color("text"),
            accent: color("accent"),
            success: color("success"),
            warning: color("warning"),
            error: color("error"),
        };
        (colors, file["mode"].as_str().map(|mode| mode != "light"))
    }

    fn read() -> (Self, Option<bool>) {
        read_small_file(&config_home().join("desktop-theme.json"))
            .map(|json| Self::parse(&json))
            .unwrap_or_default()
    }
}

/// The dialog waits for this: only a regular file, and not an endless one.
fn read_small_file(path: &Path) -> Option<String> {
    const LIMIT: u64 = 64 * 1024;
    let size = fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    (size <= LIMIT).then(|| fs::read_to_string(path).ok())?
}

/// WCAG contrast ratio of two opaque colours, from 1 to 21.
fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |color: Color32| {
        let [r, g, b, _] = color.to_array().map(|channel| {
            let c = f32::from(channel) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl SystemAppearance {
    pub fn read() -> Self {
        let connection = Builder::session()
            .and_then(|builder| builder.method_timeout(Duration::from_millis(150)).build())
            .ok();
        let read = |key| -> Option<OwnedValue> {
            connection
                .as_ref()?
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Settings"),
                    "ReadOne",
                    &("org.freedesktop.appearance", key),
                )
                .ok()?
                .body()
                .deserialize()
                .ok()
        };
        let dark = read("color-scheme").and_then(|value| u32::try_from(value).ok()) != Some(2);
        let accent = read("accent-color")
            .and_then(|value| <(f64, f64, f64)>::try_from(value).ok())
            .and_then(|(r, g, b)| {
                let channels = [r, g, b];
                if channels.iter().all(|channel| (0.0..=1.0).contains(channel)) {
                    let [r, g, b] = channels.map(|channel| (channel * 255.0).round() as u8);
                    Some(Color32::from_rgb(r, g, b))
                } else {
                    None
                }
            });
        let (shared, shared_dark) = SharedColors::read();
        Self {
            dark: shared_dark.unwrap_or(dark),
            accent,
            shared,
        }
    }

    fn palette(self) -> Palette {
        let colors = if self.dark {
            [0x242424, 0xdedede, 0x3584e4, 0x2ec27e, 0xe5a50a, 0xe01b24]
        } else {
            [0xfafafa, 0x2e3436, 0x3584e4, 0x26a269, 0xc64600, 0xc01c28]
        };
        let base = Palette::from_rgb(colors);
        let shared = self.shared;
        let background = shared.background.unwrap_or(base.background);
        let text = shared.text.unwrap_or(base.text);
        let (background, text) = if contrast(background, text) >= 4.5 {
            (background, text)
        } else {
            (base.background, base.text)
        };
        Palette {
            background,
            text,
            primary: shared.accent.or(self.accent).unwrap_or(base.primary),
            success: shared.success.unwrap_or(base.success),
            warning: shared.warning.unwrap_or(base.warning),
            danger: shared.error.unwrap_or(base.danger),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: Color32,
    pub text: Color32,
    pub primary: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

impl Palette {
    fn from_rgb(colors: [u32; 6]) -> Self {
        let [background, text, primary, success, warning, danger] = colors.map(|rgb| {
            let [_, r, g, b] = rgb.to_be_bytes();
            Color32::from_rgb(r, g, b)
        });
        Self {
            background,
            text,
            primary,
            success,
            warning,
            danger,
        }
    }
}

impl Appearance {
    pub fn theme(&self, system: SystemAppearance) -> Palette {
        let base = match self.theme.trim().to_ascii_lowercase().as_str() {
            "system" => system.palette(),
            name => builtin_theme(name),
        };
        Palette {
            background: parse_color(self.background.as_deref()).unwrap_or(base.background),
            text: parse_color(self.text.as_deref()).unwrap_or(base.text),
            primary: parse_color(self.primary.as_deref()).unwrap_or(base.primary),
            success: parse_color(self.success.as_deref()).unwrap_or(base.success),
            warning: parse_color(self.warning.as_deref()).unwrap_or(base.warning),
            danger: parse_color(self.danger.as_deref()).unwrap_or(base.danger),
        }
    }
}

fn builtin_theme(name: &str) -> Palette {
    Palette::from_rgb(match name {
        "light" => [0xffffff, 0x000000, 0x5865f2, 0x12664f, 0xb77e33, 0xc3423f],
        "dracula" => [0x282a36, 0xf8f8f2, 0xbd93f9, 0x50fa7b, 0xf1fa8c, 0xff5555],
        "nord" => [0x2e3440, 0xeceff4, 0x8fbcbb, 0xa3be8c, 0xebcb8b, 0xbf616a],
        "solarized-light" => [0xfdf6e3, 0x657b83, 0x2aa198, 0x859900, 0xb58900, 0xdc322f],
        "solarized-dark" => [0x002b36, 0x839496, 0x2aa198, 0x859900, 0xb58900, 0xdc322f],
        "gruvbox-light" => [0xfbf1c7, 0x282828, 0x458588, 0x98971a, 0xd79921, 0xcc241d],
        "gruvbox-dark" => [0x282828, 0xfbf1c7, 0x458588, 0x98971a, 0xd79921, 0xcc241d],
        "catppuccin-latte" => [0xeff1f5, 0x4c4f69, 0x1e66f5, 0x40a02b, 0xdf8e1d, 0xd20f39],
        "catppuccin-frappe" => [0x303446, 0xc6d0f5, 0x8caaee, 0xa6d189, 0xe5c890, 0xe78284],
        "catppuccin-macchiato" => [0x24273a, 0xcad3f5, 0x8aadf4, 0xa6da95, 0xeed49f, 0xed8796],
        "catppuccin-mocha" => [0x1e1e2e, 0xcdd6f4, 0x89b4fa, 0xa6e3a1, 0xf9e2af, 0xf38ba8],
        "tokyo-night" => [0x1a1b26, 0x9aa5ce, 0x2ac3de, 0x9ece6a, 0xe0af68, 0xf7768e],
        "tokyo-night-storm" => [0x24283b, 0x9aa5ce, 0x2ac3de, 0x9ece6a, 0xe0af68, 0xf7768e],
        "tokyo-night-light" => [0xd5d6db, 0x565a6e, 0x166775, 0x485e30, 0x8f5e15, 0x8c4351],
        "kanagawa-wave" => [0x1f1f28, 0xdcd7ba, 0x7fb4ca, 0x76946a, 0xff9e3b, 0xc34043],
        "kanagawa-dragon" => [0x181616, 0xc5c9c5, 0x223249, 0x8a9a7b, 0xff9e3b, 0xc4746e],
        "kanagawa-lotus" => [0xf2ecbc, 0x545464, 0x4d699b, 0x6f894e, 0xe98a00, 0xc84053],
        "moonfly" => [0x080808, 0xbdbdbd, 0x80a0ff, 0x8cc85f, 0xe3c78a, 0xff5454],
        "nightfly" => [0x011627, 0xbdc1c6, 0x82aaff, 0xa1cd5e, 0xe3d18a, 0xfc514e],
        "oxocarbon" => [0x232323, 0xd0d0d0, 0x00b4ff, 0x00c15a, 0xbe95ff, 0xf62d0f],
        "ferra" => [0x2b292d, 0xfecdb2, 0xd1d1e0, 0xb1b695, 0xf5d76e, 0xe06b75],
        _ => [0x2b2d31, 0xe6e6e6, 0x5865f2, 0x12664f, 0xffc14e, 0xc3423f],
    })
}

fn parse_color(value: Option<&str>) -> Option<Color32> {
    let value = value?.trim();
    let value = value.strip_prefix('#').unwrap_or(value);

    if !value.is_ascii() {
        return None;
    }

    match value.len() {
        3 => {
            let r = u8::from_str_radix(&value[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&value[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&value[2..3], 16).ok()? * 17;
            Some(Color32::from_rgb(r, g, b))
        }
        6 => {
            let r = u8::from_str_radix(&value[0..2], 16).ok()?;
            let g = u8::from_str_radix(&value[2..4], 16).ok()?;
            let b = u8::from_str_radix(&value[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&value[0..2], 16).ok()?;
            let g = u8::from_str_radix(&value[2..4], 16).ok()?;
            let b = u8::from_str_radix(&value[4..6], 16).ok()?;
            let a = u8::from_str_radix(&value[6..8], 16).ok()?;
            Some(Color32::from_rgba_unmultiplied(r, g, b, a))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct WindowConfig {
    pub width: f32,
    pub height: f32,
    pub placement: Placement,
    pub x: f32,
    pub y: f32,
    pub resizable: bool,
    pub decorations: bool,
    pub always_on_top: bool,
    pub closeable: bool,
    pub minimizable: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            width: 520.0,
            height: 380.0,
            placement: Placement::Center,
            x: 0.0,
            y: 0.0,
            resizable: false,
            decorations: true,
            always_on_top: false,
            closeable: true,
            minimizable: false,
        }
    }
}

impl WindowConfig {
    pub fn size(&self) -> Vec2 {
        Vec2::new(
            self.width.clamp(320.0, 4096.0),
            self.height.clamp(200.0, 4096.0),
        )
    }

    pub fn viewport(&self, title: &str) -> ViewportBuilder {
        let viewport = ViewportBuilder::default()
            .with_app_id("eguard")
            .with_title(title)
            .with_transparent(true)
            .with_inner_size(self.size())
            .with_resizable(self.resizable)
            .with_decorations(self.decorations)
            .with_close_button(self.closeable)
            .with_minimize_button(self.minimizable)
            .with_window_level(if self.always_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        if self.placement == Placement::Fixed {
            viewport.with_position([self.x, self.y])
        } else {
            viewport
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Placement {
    Default,
    #[default]
    Center,
    Fixed,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Behavior {
    pub autofocus: bool,
    pub close_on_escape: bool,
    pub submit_on_enter: bool,
    pub max_attempts: usize,
    pub show_action_id: bool,
    pub show_details: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            autofocus: true,
            close_on_escape: true,
            submit_on_enter: true,
            max_attempts: 3,
            show_action_id: false,
            show_details: false,
        }
    }
}

impl Behavior {
    pub fn max_attempts(&self) -> usize {
        self.max_attempts.clamp(1, 10)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Text {
    pub window_title: String,
    pub title: String,
    pub identity: String,
    pub waiting: String,
    pub authenticating: String,
    pub password: String,
    pub submit: String,
    pub cancel: String,
    pub failed: String,
    pub cancelled: String,
    pub retry: String,
    pub action: String,
    pub details: String,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            window_title: "eguard".to_owned(),
            title: "Authentication required".to_owned(),
            identity: "Identity".to_owned(),
            waiting: "Waiting for authentication...".to_owned(),
            authenticating: "Authenticating...".to_owned(),
            password: "Password".to_owned(),
            submit: "Authenticate".to_owned(),
            cancel: "Cancel".to_owned(),
            failed: "Authentication failed".to_owned(),
            cancelled: "Authentication cancelled".to_owned(),
            retry: "Authentication failed. Try again.".to_owned(),
            action: "Action".to_owned(),
            details: "Details".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Typography {
    pub font: FontFamily,
    pub weight: FontWeight,
    pub title_size: f32,
    pub body_size: f32,
    pub small_size: f32,
    pub input_size: f32,
    pub spacing: f32,
    pub padding: f32,
    pub input_padding: f32,
    pub button_padding_x: f32,
    pub button_padding_y: f32,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            font: FontFamily::SansSerif,
            weight: FontWeight::Normal,
            title_size: 22.0,
            body_size: 14.0,
            small_size: 13.0,
            input_size: 16.0,
            spacing: 10.0,
            padding: 24.0,
            input_padding: 10.0,
            button_padding_x: 16.0,
            button_padding_y: 8.0,
        }
    }
}

impl Typography {
    pub fn font(&self) -> EguiFontFamily {
        match self.font {
            FontFamily::Monospace => EguiFontFamily::Monospace,
            _ => EguiFontFamily::Proportional,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum FontFamily {
    #[default]
    SansSerif,
    Serif,
    Monospace,
    Cursive,
    Fantasy,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Normal,
    Medium,
    Semibold,
    Bold,
    ExtraBold,
    Black,
}

fn config_home() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn path() -> PathBuf {
    config_home().join("eguard").join("config.toml")
}

pub fn load() -> (Config, Option<SystemTime>) {
    let path = path();

    let config = if path.exists() {
        load_from(&path).unwrap_or_default()
    } else {
        let config = Config::default();

        if let Err(error) = write_default(&path, &config) {
            eprintln!(
                "eguard: could not create the configuration at {}: {error}",
                path.display()
            );
        }

        config
    };

    (config, modified(&path))
}

pub fn watch(shared: Arc<RwLock<Config>>, mut last_modified: Option<SystemTime>) -> io::Result<()> {
    let path = path();
    thread::Builder::new()
        .name("eguard-config".to_owned())
        .spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(1));
                let current = modified(&path);
                if current != last_modified {
                    last_modified = current;
                    if current.is_some()
                        && let Some(config) = load_from(&path)
                        && let Ok(mut shared) = shared.write()
                    {
                        *shared = config;
                    }
                }
            }
        })?;
    Ok(())
}

pub fn load_from(path: &Path) -> Option<Config> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                eprintln!(
                    "eguard: could not read the configuration at {}: {error}",
                    path.display()
                );
            }

            return None;
        }
    };

    match toml::from_str(&contents) {
        Ok(config) => Some(config),
        Err(error) => {
            eprintln!(
                "eguard: invalid configuration at {}: {error}",
                path.display()
            );
            None
        }
    }
}

pub fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

fn write_default(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let body = toml::to_string_pretty(config).map_err(io::Error::other)?;
    let contents = format!(
        "# eguard configuration\n\
         # Los cambios se recargan automáticamente al guardar.\n\
         #\n\
         # appearance.theme: system (default), dark, light, dracula, nord, solarized-light,\n\
         #   solarized-dark, gruvbox-light, gruvbox-dark, catppuccin-*,\n\
         #   tokyo-night, tokyo-night-storm, tokyo-night-light, kanagawa-*,\n\
         #   moonfly, nightfly, oxocarbon, ferra\n\
         # appearance colors: #RRGGBB o #RRGGBBAA\n\
         # window.placement: default, center, fixed\n\
         # typography.font: sans-serif, serif, monospace, cursive, fantasy\n\
         # typography.weight: thin, extra-light, light, normal, medium,\n\
         #   semibold, bold, extra-bold, black\n\
         \n{body}"
    );

    fs::write(path, contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_custom_values() {
        let config: Config = toml::from_str(
            r##"
            [appearance]
            theme = "nord"
            primary = "#ff0000"

            [window]
            width = 640
            height = 400
            placement = "fixed"
            x = 10
            y = 20

            [behavior]
            max_attempts = 5
            show_details = true

            [text]
            title = "Hola"

            [typography]
            font = "monospace"
            weight = "bold"
            "##,
        )
        .expect("configuration should parse");

        assert_eq!(config.window.width, 640.0);
        assert_eq!(config.window.height, 400.0);
        assert_eq!(config.window.x, 10.0);
        assert_eq!(config.window.y, 20.0);
        assert!(matches!(config.window.placement, Placement::Fixed));
        assert_eq!(config.behavior.max_attempts(), 5);
        assert!(config.behavior.show_details);
        assert_eq!(config.text.title, "Hola");
        assert!(matches!(config.typography.font, FontFamily::Monospace));
        assert!(matches!(config.typography.weight, FontWeight::Bold));
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(
            parse_color(Some("#0f0")),
            Some(Color32::from_rgb(0, 255, 0))
        );
        assert_eq!(
            parse_color(Some("336699")),
            Some(Color32::from_rgb(0x33, 0x66, 0x99))
        );
        assert_eq!(
            parse_color(Some("#33669980")),
            Some(Color32::from_rgba_unmultiplied(0x33, 0x66, 0x99, 128))
        );
        assert_eq!(parse_color(Some("nope")), None);
    }

    #[test]
    fn unknown_theme_falls_back_to_dark() {
        let appearance = Appearance {
            theme: "unknown".to_owned(),
            ..Appearance::default()
        };

        let system = SystemAppearance {
            accent: Some(Color32::GREEN),
            ..Default::default()
        };
        assert_eq!(appearance.theme(system), builtin_theme("dark"));
    }

    #[test]
    fn system_theme_uses_scheme_and_accent() {
        let appearance = Appearance::default();
        assert_eq!(appearance.theme, "system");

        for (dark, colors) in [
            (
                true,
                [0x242424, 0xdedede, 0x3584e4, 0x2ec27e, 0xe5a50a, 0xe01b24],
            ),
            (
                false,
                [0xfafafa, 0x2e3436, 0x3584e4, 0x26a269, 0xc64600, 0xc01c28],
            ),
        ] {
            let expected = Palette::from_rgb(colors);
            assert_eq!(
                appearance.theme(SystemAppearance {
                    dark,
                    ..Default::default()
                }),
                expected
            );
            assert_eq!(
                appearance.theme(SystemAppearance {
                    dark,
                    accent: Some(Color32::GREEN),
                    ..Default::default()
                }),
                Palette {
                    primary: Color32::GREEN,
                    ..expected
                }
            );
        }
    }

    #[test]
    fn shared_colors_win_over_the_portal_and_miss_one_by_one() {
        let (shared, dark) = SharedColors::parse(
            r##"{"mode":"dark","colors":{"accent":"#d8d8de","text":"white","border":"#3a3a3f"}}"##,
        );
        assert_eq!(dark, Some(true));
        let palette = Appearance::default().theme(SystemAppearance {
            dark: true,
            accent: Some(Color32::GREEN),
            shared,
        });
        assert_eq!(palette.primary, Color32::from_rgb(0xd8, 0xd8, 0xde));
        assert_eq!(palette.text, Color32::from_rgb(0xde, 0xde, 0xde));
        assert_eq!(SharedColors::parse("not json").1, None);
    }

    #[test]
    fn shared_colors_cannot_hide_the_dialog() {
        let palette = |json: &str, dark| {
            let (shared, _) = SharedColors::parse(json);
            Appearance::default().theme(SystemAppearance {
                dark,
                shared,
                ..Default::default()
            })
        };
        let base = palette("{}", true);
        // Transparent, same as the background, and dark under the light text colour.
        assert_eq!(
            palette(
                r##"{"colors":{"background":"#18181a00","text":"#ffffff00"}}"##,
                true
            ),
            base
        );
        assert_eq!(
            palette(
                r##"{"colors":{"background":"#18181a","text":"#18181a"}}"##,
                true
            ),
            base
        );
        assert_eq!(
            palette(r##"{"colors":{"background":"#18181a"}}"##, false),
            palette("{}", false)
        );
        let good = palette(
            r##"{"colors":{"background":"#18181a","text":"#e6e6ea"}}"##,
            true,
        );
        assert_eq!(good.background, Color32::from_rgb(0x18, 0x18, 0x1a));
        assert_eq!(good.text, Color32::from_rgb(0xe6, 0xe6, 0xea));
    }

    #[test]
    fn theme_file_must_be_regular_and_small() {
        let dir = env::temp_dir().join(format!("eguard-theme-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("theme.json");
        assert_eq!(read_small_file(&file), None);
        fs::write(&file, "{}").unwrap();
        assert_eq!(read_small_file(&file).as_deref(), Some("{}"));
        fs::write(&file, vec![b' '; 64 * 1024 + 1]).unwrap();
        assert_eq!(read_small_file(&file), None);
        assert_eq!(read_small_file(Path::new("/dev/zero")), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn explicit_primary_overrides_system_accent() {
        let appearance = Appearance {
            primary: Some("#123456".to_owned()),
            ..Appearance::default()
        };
        let palette = appearance.theme(SystemAppearance {
            dark: true,
            accent: Some(Color32::GREEN),
            ..Default::default()
        });

        assert_eq!(palette.primary, Color32::from_rgb(0x12, 0x34, 0x56));
    }

    #[test]
    fn partial_config_uses_current_defaults() {
        let config: Config = toml::from_str(
            r#"
            [behavior]
            show_action_id = true

            [typography]
            font = "monospace"
            "#,
        )
        .expect("partial configuration should use defaults for missing fields");

        assert_eq!(config.window, WindowConfig::default());
        assert_eq!(config.behavior.max_attempts(), 3);
        assert!(config.behavior.show_action_id);
        assert!(!config.behavior.show_details);
        assert_eq!(config.text.title, Text::default().title);
        assert_eq!(config.text.identity, Text::default().identity);
        assert!(matches!(config.typography.font, FontFamily::Monospace));
        assert_eq!(
            config.typography.title_size,
            Typography::default().title_size
        );
    }

    #[test]
    fn window_size_and_attempts_are_bounded() {
        let window = WindowConfig {
            width: 100.0,
            height: 5000.0,
            ..WindowConfig::default()
        };
        assert_eq!(window.size(), Vec2::new(320.0, 4096.0));

        assert_eq!(
            Behavior {
                max_attempts: 0,
                ..Behavior::default()
            }
            .max_attempts(),
            1
        );
        assert_eq!(
            Behavior {
                max_attempts: 99,
                ..Behavior::default()
            }
            .max_attempts(),
            10
        );
    }

    #[test]
    fn custom_theme_overrides_only_selected_palette_slots() {
        let base = builtin_theme("nord");
        let appearance = Appearance {
            theme: "nord".to_owned(),
            primary: Some("#123456".to_owned()),
            ..Appearance::default()
        };
        let customized = appearance.theme(SystemAppearance {
            dark: true,
            ..Default::default()
        });

        assert_eq!(customized.primary, Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(customized.background, base.background);
        assert_eq!(customized.text, base.text);
        assert_eq!(customized.success, base.success);
        assert_eq!(customized.warning, base.warning);
        assert_eq!(customized.danger, base.danger);
    }
}
