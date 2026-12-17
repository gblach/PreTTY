use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use alacritty_terminal::term::{Config, Osc52};
use alacritty_terminal::vte::ansi::{CursorShape as TermCursorShape, CursorStyle};
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::terminal::{ColorTheme, Palette, cell_size};
use crate::workspace::notify_error;

mod about;
mod panel;

pub use panel::{ACCENT, SettingsPanel, chrome};

const MIN_FONT_SIZE: f32 = 6.;
const MAX_FONT_SIZE: f32 = 72.;
const MIN_COLUMNS: f32 = 20.;
const MAX_COLUMNS: f32 = 1000.;
const MIN_ROWS: f32 = 5.;
const MAX_ROWS: f32 = 500.;
const MIN_OPACITY: f32 = 50.;
const MAX_OPACITY: f32 = 100.;
/// Rough room taken by the tab bar and padding. The window is corrected to the
/// exact grid size once its layout is known, so this only needs to be close.
const CHROME_ESTIMATE: Size<Pixels> = size(px(8.), px(48.));

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorShape {
    #[default]
    Underline,
    Beam,
    Block,
}

impl CursorShape {
    const ALL: [Self; 3] = [Self::Underline, Self::Beam, Self::Block];

    fn label(self) -> &'static str {
        match self {
            Self::Underline => "Underline",
            Self::Beam => "Beam",
            Self::Block => "Block",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    /// Empty means the theme's monospace font.
    pub family: String,
    pub size: f32,
    /// Draw bold text in the bright variant of its color.
    pub bright_bold: bool,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            family: String::new(),
            size: 14.,
            bright_bold: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorSettings {
    pub shape: CursorShape,
    pub blink: bool,
}

impl Default for CursorSettings {
    fn default() -> Self {
        Self {
            shape: CursorShape::Underline,
            blink: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    pub columns: u16,
    pub rows: u16,
    pub maximized: bool,
    pub titlebar: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            columns: 100,
            rows: 30,
            maximized: true,
            titlebar: false,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font: FontSettings,
    pub cursor: CursorSettings,
    pub window: WindowSettings,
    pub theme: ThemeSettings,
    pub background: BackgroundSettings,
    pub links: LinkSettings,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    /// Follow the desktop's light or dark style.
    Auto,
}

impl Appearance {
    const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::Auto];

    fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Auto => "Auto",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSettings {
    pub appearance: Appearance,
    pub dark: ColorTheme,
    pub light: ColorTheme,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            appearance: Appearance::Dark,
            dark: ColorTheme::TomorrowNight,
            light: ColorTheme::Paper,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundSettings {
    /// Percent; 100 is fully opaque.
    pub opacity: u8,
    /// Shade every other row.
    pub zebra: bool,
    /// Flash the terminal on a bell and mark background tabs that rang.
    pub visual_bell: bool,
}

impl Default for BackgroundSettings {
    fn default() -> Self {
        Self {
            opacity: 100,
            zebra: false,
            visual_bell: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkSettings {
    /// Addresses like https://example.com in plain text.
    pub urls: bool,
    /// Paths to existing files, like ~/notes.txt, in plain text.
    pub paths: bool,
    /// Links that programs print with OSC 8, e.g. `ls --hyperlink`.
    pub osc8: bool,
}

impl Default for LinkSettings {
    fn default() -> Self {
        Self {
            urls: true,
            paths: true,
            osc8: true,
        }
    }
}

impl Global for Settings {}

fn config_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("pretty.toml"))
}

/// Writes a sibling file and renames it over `path`, so a crash or a reader in
/// the middle of a write never sees a truncated file. The process ID keeps two
/// running instances from writing into the same temporary file.
fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

/// A missing file is not an error: it only means no setting was changed yet.
fn read_settings(path: &Path) -> Result<Settings, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    toml::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))
}

impl Settings {
    /// Falls back to the defaults when the file cannot be read, and returns the reason too.
    pub fn load(cx: &App) -> (Self, Option<String>) {
        let (mut settings, error) = match config_path().map(|path| read_settings(&path)) {
            Some(Err(err)) => {
                eprintln!("failed to load settings from {err}");
                (Settings::default(), Some(err))
            }
            Some(Ok(settings)) => (settings, None),
            None => (Settings::default(), None),
        };
        let font = &mut settings.font;
        if font.family.is_empty() {
            font.family = cx.theme().mono_font_family.to_string();
        }
        font.size = font.size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        let window = &mut settings.window;
        window.columns = window.columns.clamp(MIN_COLUMNS as u16, MAX_COLUMNS as u16);
        window.rows = window.rows.clamp(MIN_ROWS as u16, MAX_ROWS as u16);
        let background = &mut settings.background;
        background.opacity = background
            .opacity
            .clamp(MIN_OPACITY as u8, MAX_OPACITY as u8);
        (settings, error)
    }

    fn save(&self, cx: &mut App) {
        let Some(path) = config_path() else {
            return;
        };
        let result = toml::to_string(self)
            .map_err(|err| err.to_string())
            .and_then(|text| write_atomic(&path, &text).map_err(|err| err.to_string()));
        if let Err(err) = result {
            let message = format!("{}: {err}", path.display());
            eprintln!("failed to save settings to {message}");
            notify_error(cx, "Could not save the settings", message);
        }
    }

    fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
        cx.update_global::<Settings, _>(|settings, cx| {
            f(settings);
            settings.save(cx);
        });
    }

    /// `system` is the desktop's style, used when the appearance is Auto.
    pub fn palette(&self, system: WindowAppearance) -> &'static Palette {
        let light = match self.theme.appearance {
            Appearance::Auto => {
                matches!(
                    system,
                    WindowAppearance::Light | WindowAppearance::VibrantLight
                )
            }
            Appearance::Light => true,
            Appearance::Dark => false,
        };
        if light {
            self.theme.light.palette()
        } else {
            self.theme.dark.palette()
        }
    }

    pub fn opacity(&self) -> f32 {
        self.background.opacity as f32 / 100.
    }

    pub fn window_decorations(&self) -> WindowDecorations {
        if self.window.titlebar {
            WindowDecorations::Server
        } else {
            WindowDecorations::Client
        }
    }

    pub fn window_background(&self) -> WindowBackgroundAppearance {
        if self.background.opacity < 100 {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        }
    }

    pub fn window_chars(&self) -> (u16, u16) {
        (self.window.columns, self.window.rows)
    }

    pub fn window_bounds(&self, cx: &App) -> WindowBounds {
        let cell = cell_size(cx.text_system(), self);
        let window_size = size(
            cell.width * self.window.columns as f32 + CHROME_ESTIMATE.width,
            cell.height * self.window.rows as f32 + CHROME_ESTIMATE.height,
        );
        let bounds = Bounds::centered(None, window_size, cx);
        if self.window.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }
    }

    pub fn term_config(&self) -> Config {
        let shape = match self.cursor.shape {
            CursorShape::Block => TermCursorShape::Block,
            CursorShape::Beam => TermCursorShape::Beam,
            CursorShape::Underline => TermCursorShape::Underline,
        };
        Config {
            default_cursor_style: CursorStyle {
                shape,
                blinking: self.cursor.blink,
            },
            // Programs may set the clipboard but never read it: reading would
            // hand its contents to anything printed, e.g. by a remote host.
            osc52: Osc52::OnlyCopy,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::term::Osc52;

    use gpui_kit::WindowAppearance;

    use super::{Appearance, CursorShape, Settings, write_atomic};

    #[test]
    fn writes_into_missing_directory_without_leftovers() {
        let dir = std::env::temp_dir().join(format!("pretty-test-{}", std::process::id()));
        let path = dir.join("nested").join("pretty.toml");
        write_atomic(&path, "a = 1").unwrap();
        write_atomic(&path, "a = 2").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a = 2");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["pretty.toml"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn auto_follows_the_desktop_style() {
        let mut settings = Settings::default();
        let light = WindowAppearance::Light;
        let dark = WindowAppearance::VibrantDark;
        assert!(!settings.palette(light).light);
        settings.theme.appearance = Appearance::Auto;
        assert!(settings.palette(light).light);
        assert!(!settings.palette(dark).light);
        settings.theme.appearance = Appearance::Dark;
        assert!(!settings.palette(light).light);
        settings.theme.appearance = Appearance::Light;
        assert!(settings.palette(dark).light);
    }

    #[test]
    fn programs_cannot_read_the_clipboard() {
        assert_eq!(Settings::default().term_config().osc52, Osc52::OnlyCopy);
    }

    #[test]
    fn partial_file_falls_back_to_defaults() {
        let settings: Settings = toml::from_str("[cursor]\nshape = \"block\"").unwrap();
        assert!(settings.cursor.shape == CursorShape::Block);
        assert_eq!(settings.font.size, 14.);
        assert!(settings.font.bright_bold);
        assert!(settings.cursor.blink);
        assert!(settings.window.maximized);
    }

    #[test]
    fn round_trips_through_toml() {
        let mut settings = Settings::default();
        settings.font.family = "Fira Code".into();
        settings.font.size = 16.;
        settings.cursor.shape = CursorShape::Block;
        let text = toml::to_string(&settings).unwrap();
        assert!(text.contains("[font]\nfamily = \"Fira Code\""));
        assert!(text.contains("[cursor]\nshape = \"block\""));
        assert!(text.contains("[window]\ncolumns = 100"));
        let loaded: Settings = toml::from_str(&text).unwrap();
        assert_eq!(loaded.font.family, "Fira Code");
        assert_eq!(loaded.font.size, 16.);
        assert!(loaded.cursor.shape == CursorShape::Block);
        assert!(loaded.cursor.blink);
    }
}
