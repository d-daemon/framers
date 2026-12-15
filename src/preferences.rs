use std::{
    fmt, fs,
    io::Write,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Result, bail};
use ratatui::style::Color;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::config::BorderStyle;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Border {
    #[default]
    Plain,
    Rounded,
    Double,
    Thick,
    Ascii,
}

impl Border {
    pub fn symbols(self) -> BorderStyle {
        let (tl, tr, bl, br, h, v) = match self {
            Self::Plain => ('┌', '┐', '└', '┘', '─', '│'),
            Self::Rounded => ('╭', '╮', '╰', '╯', '─', '│'),
            Self::Double => ('╔', '╗', '╚', '╝', '═', '║'),
            Self::Thick => ('┏', '┓', '┗', '┛', '━', '┃'),
            Self::Ascii => ('+', '+', '+', '+', '-', '|'),
        };
        BorderStyle {
            top_left: tl,
            top_right: tr,
            bottom_left: bl,
            bottom_right: br,
            horizontal: h,
            vertical: v,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Terminal,
    TokyoNight,
    Nord,
    Dracula,
    GithubDark,
    NightOwl,
    PineRose,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Title {
    #[default]
    None,
    Shell,
    Cwd,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollBehavior {
    #[default]
    TerminalScrollback,
    CommandHistory,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalChoice {
    #[cfg_attr(not(target_os = "windows"), default)]
    PlatformDefault,
    #[serde(rename = "wezterm")]
    WezTerm,
    Cmd,
    #[serde(rename = "power_shell")]
    #[cfg_attr(target_os = "windows", default)]
    PowerShell,
}

impl TerminalChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::PlatformDefault => {
                #[cfg(target_os = "macos")]
                {
                    "Terminal"
                }
                #[cfg(target_os = "windows")]
                {
                    "pwsh"
                }
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    "System default"
                }
            }
            Self::WezTerm => "WezTerm",
            Self::Cmd => "cmd",
            Self::PowerShell => "pwsh",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexColor(pub u8, pub u8, pub u8);

impl FromStr for HexColor {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        if value.len() != 7
            || !value.starts_with('#')
            || !value[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("expected a color in #RRGGBB format");
        }
        let component = |range| u8::from_str_radix(&value[range], 16).map_err(|_| "invalid color");
        Ok(Self(component(1..3)?, component(3..5)?, component(5..7)?))
    }
}

impl fmt::Display for HexColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl Serialize for HexColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for HexColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

impl From<HexColor> for Color {
    fn from(value: HexColor) -> Self {
        Self::Rgb(value.0, value.1, value.2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub exit_shortcut: String,
    pub scroll_behavior: ScrollBehavior,
    pub terminal: TerminalChoice,
    pub border: Border,
    pub theme: Theme,
    pub show_border: bool,
    pub hide_border_in_alternate_screen: bool,
    pub horizontal_padding: u16,
    pub vertical_padding: u16,
    pub title: Title,
    pub title_alignment: Alignment,
    pub custom_title: String,
    pub transparent_background: bool,
    pub border_color: Option<HexColor>,
    pub top_color: Option<HexColor>,
    pub right_color: Option<HexColor>,
    pub bottom_color: Option<HexColor>,
    pub left_color: Option<HexColor>,
    pub inactive_color: Option<HexColor>,
    pub corner_color: Option<HexColor>,
    pub title_color: Option<HexColor>,
    pub foreground_color: Option<HexColor>,
    pub background_color: Option<HexColor>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            exit_shortcut: "ctrl+/,ctrl+\\".to_string(),
            scroll_behavior: ScrollBehavior::default(),
            terminal: TerminalChoice::default(),
            border: Border::Plain,
            theme: Theme::Terminal,
            show_border: true,
            hide_border_in_alternate_screen: true,
            horizontal_padding: 0,
            vertical_padding: 0,
            title: Title::None,
            title_alignment: Alignment::Left,
            custom_title: String::new(),
            transparent_background: true,
            border_color: None,
            top_color: None,
            right_color: None,
            bottom_color: None,
            left_color: None,
            inactive_color: None,
            corner_color: None,
            title_color: None,
            foreground_color: None,
            background_color: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub border: Color,
    pub foreground: Color,
    pub background: Color,
    pub accent: Color,
}

impl Preferences {
    pub fn validate(&self) -> Result<()> {
        #[cfg(target_os = "macos")]
        if matches!(
            self.terminal,
            TerminalChoice::Cmd | TerminalChoice::PowerShell
        ) {
            bail!("cmd and PowerShell terminal choices are only supported on Windows");
        }
        #[cfg(target_os = "windows")]
        if self.terminal == TerminalChoice::WezTerm {
            bail!("WezTerm terminal choice is only supported on macOS");
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        if self.terminal != TerminalChoice::PlatformDefault {
            bail!("custom terminal choices are not supported on this platform");
        }
        if self.horizontal_padding > 2 || self.vertical_padding > 2 {
            bail!("padding must be between 0 and 2");
        }
        if self.custom_title.chars().any(char::is_control) {
            bail!("custom title must not contain control characters");
        }
        crate::config::ExitSequence::parse(&self.exit_shortcut).context("invalid exit shortcut")?;
        Ok(())
    }

    pub fn palette(&self) -> Palette {
        let (border, fg, bg, accent) = match self.theme {
            Theme::Terminal => (Color::Reset, Color::Reset, Color::Reset, Color::Reset),
            Theme::TokyoNight => (
                Color::Rgb(122, 162, 247),
                Color::Rgb(192, 202, 245),
                Color::Rgb(26, 27, 38),
                Color::Rgb(187, 154, 247),
            ),
            Theme::Nord => (
                Color::Rgb(136, 192, 208),
                Color::Rgb(216, 222, 233),
                Color::Rgb(46, 52, 64),
                Color::Rgb(180, 142, 173),
            ),
            Theme::Dracula => (
                Color::Rgb(189, 147, 249),
                Color::Rgb(248, 248, 242),
                Color::Rgb(40, 42, 54),
                Color::Rgb(255, 121, 198),
            ),
            Theme::GithubDark => (
                Color::Rgb(88, 166, 255),
                Color::Rgb(201, 209, 217),
                Color::Rgb(13, 17, 23),
                Color::Rgb(188, 140, 255),
            ),
            Theme::NightOwl => (
                Color::Rgb(130, 170, 255),
                Color::Rgb(214, 222, 235),
                Color::Rgb(1, 22, 39),
                Color::Rgb(199, 146, 234),
            ),
            Theme::PineRose => (
                Color::Rgb(156, 207, 216),
                Color::Rgb(224, 222, 244),
                Color::Rgb(25, 23, 36),
                Color::Rgb(235, 188, 186),
            ),
        };
        Palette {
            border: self.border_color.map_or(border, Into::into),
            foreground: self.foreground_color.map_or(fg, Into::into),
            background: if self.transparent_background {
                Color::Reset
            } else {
                self.background_color.map_or(bg, Into::into)
            },
            accent,
        }
    }

    pub fn bordered(&self, alternate: bool) -> bool {
        self.show_border && !(alternate && self.hide_border_in_alternate_screen)
    }

    pub fn viewport_size(&self, cols: u16, rows: u16, alternate: bool) -> (u16, u16) {
        let border = u16::from(self.bordered(alternate)) * 2;
        (
            cols.saturating_sub(border + self.horizontal_padding * 2)
                .max(1),
            rows.saturating_sub(border + self.vertical_padding * 2)
                .max(1),
        )
    }
}

pub fn default_path() -> Result<PathBuf> {
    directories::BaseDirs::new()
        .map(|dirs| {
            let config = dirs.home_dir().join(".config");
            if cfg!(unix) {
                config.join("shares").join("framers").join("config.toml")
            } else {
                config.join("framers").join("config.toml")
            }
        })
        .context("could not determine home directory; use --config PATH")
}

pub fn load(path: &Path) -> Result<Preferences> {
    Ok(load_optional(path)?.unwrap_or_default())
}

pub fn load_default(path: &Path) -> Result<Preferences> {
    let legacy = directories::BaseDirs::new()
        .map(|dirs| {
            [
                dirs.home_dir().join(".config/framers/config.toml"),
                dirs.config_dir().join("framers").join("config.toml"),
            ]
        })
        .context("could not determine user configuration directory; use --config PATH")?;
    load_with_fallback(path, &legacy)
}

fn load_with_fallback(path: &Path, legacy_paths: &[PathBuf]) -> Result<Preferences> {
    if let Some(preferences) = load_optional(path)? {
        return Ok(preferences);
    }
    for legacy in legacy_paths {
        if path != legacy
            && let Some(preferences) = load_optional(legacy)?
        {
            return Ok(preferences);
        }
    }
    Ok(Preferences::default())
}

fn load_optional(path: &Path) -> Result<Option<Preferences>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => {
            return Err(error).with_context(|| format!("reading configuration {}", path.display()));
        }
    };
    let preferences: Preferences = toml::from_str(&text)
        .with_context(|| format!("parsing configuration {}", path.display()))?;
    preferences
        .validate()
        .with_context(|| format!("invalid configuration {}", path.display()))?;
    Ok(Some(preferences))
}

pub fn save(path: &Path, preferences: &Preferences) -> Result<()> {
    let temporary = write_temporary(path, preferences)?;
    temporary
        .persist(path)
        .with_context(|| format!("replacing configuration {}", path.display()))?;
    Ok(())
}

pub fn generate_default(path: &Path) -> Result<()> {
    let temporary = write_temporary(path, &Preferences::default())?;
    match temporary.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!(
                "configuration already exists at {}; refusing to overwrite",
                path.display()
            )
        }
        Err(error) => {
            Err(error).with_context(|| format!("creating configuration {}", path.display()))
        }
    }
}

fn write_temporary(path: &Path, preferences: &Preferences) -> Result<tempfile::NamedTempFile> {
    preferences.validate()?;
    let text = toml::to_string_pretty(preferences).context("serializing configuration")?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .with_context(|| format!("creating configuration directory {}", parent.display()))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("creating temporary configuration in {}", parent.display()))?;
    temporary
        .write_all(text.as_bytes())
        .with_context(|| format!("writing configuration {}", path.display()))?;
    Ok(temporary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_partial_config_and_rejects_bad_values() {
        let config: Preferences =
            toml::from_str("border = 'rounded'\nborder_color = '#123456'\n").unwrap();
        assert_eq!(config.border, Border::Rounded);
        assert_eq!(config.border_color, Some(HexColor(18, 52, 86)));
        assert!(toml::from_str::<Preferences>("border_color = '#12345z'").is_err());
        assert!(toml::from_str::<Preferences>("borderr = 'plain'").is_err());
        let invalid: Preferences = toml::from_str("horizontal_padding = 3").unwrap();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn viewport_accounts_for_border_and_padding_in_alternate_screen() {
        let mut config = Preferences {
            horizontal_padding: 2,
            vertical_padding: 1,
            ..Preferences::default()
        };
        assert_eq!(config.viewport_size(80, 24, false), (74, 20));
        assert_eq!(config.viewport_size(80, 24, true), (76, 22));
        config.hide_border_in_alternate_screen = false;
        assert_eq!(config.viewport_size(80, 24, true), (74, 20));
        assert_eq!(config.viewport_size(1, 1, false), (1, 1));
    }

    #[test]
    fn serialization_round_trip_preserves_overrides() {
        let config = Preferences {
            theme: Theme::Nord,
            scroll_behavior: ScrollBehavior::CommandHistory,
            terminal: TerminalChoice::WezTerm,
            title: Title::Custom,
            custom_title: "hello".into(),
            corner_color: Some(HexColor(1, 2, 3)),
            ..Preferences::default()
        };
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Preferences>(&text).unwrap(), config);
        assert_eq!(
            toml::from_str::<Preferences>("").unwrap().scroll_behavior,
            ScrollBehavior::TerminalScrollback
        );
        assert!(toml::from_str::<Preferences>("scroll_behavior = 'invalid'").is_err());
    }

    #[test]
    fn save_creates_directories_and_replaces_existing_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("config.toml");
        assert_eq!(load(&path).unwrap(), Preferences::default());
        let mut config = Preferences {
            border: Border::Double,
            ..Preferences::default()
        };
        save(&path, &config).unwrap();
        assert_eq!(load(&path).unwrap(), config);
        config.border = Border::Ascii;
        save(&path, &config).unwrap();
        assert_eq!(load(&path).unwrap(), config);
        config.horizontal_padding = 3;
        assert!(save(&path, &config).is_err());
        assert_eq!(load(&path).unwrap().border, Border::Ascii);
    }

    #[test]
    fn default_path_takes_precedence_over_legacy_settings() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let legacy = directory.path().join("legacy.toml");
        let older = directory.path().join("older.toml");
        let old = Preferences {
            border: Border::Double,
            ..Preferences::default()
        };
        save(&older, &old).unwrap();
        assert_eq!(
            load_with_fallback(&path, &[legacy.clone(), older.clone()]).unwrap(),
            old
        );
        save(&legacy, &Preferences::default()).unwrap();
        assert_eq!(
            load_with_fallback(&path, &[legacy.clone(), older]).unwrap(),
            Preferences::default()
        );
        save(&legacy, &old).unwrap();
        assert_eq!(
            load_with_fallback(&path, std::slice::from_ref(&legacy)).unwrap(),
            old
        );
        save(&path, &Preferences::default()).unwrap();
        assert_eq!(
            load_with_fallback(&path, &[legacy]).unwrap(),
            Preferences::default()
        );
    }
}
