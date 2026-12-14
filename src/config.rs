use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Result, bail};
use crossterm::event::{KeyCode, KeyModifiers};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BorderStyle {
    pub top_left: char,
    pub top_right: char,
    pub bottom_left: char,
    pub bottom_right: char,
    pub horizontal: char,
    pub vertical: char,
}

impl Default for BorderStyle {
    fn default() -> Self {
        Self {
            top_left: '┌',
            top_right: '┐',
            bottom_left: '└',
            bottom_right: '┘',
            horizontal: '─',
            vertical: '│',
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExitChord {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl Default for ExitChord {
    fn default() -> Self {
        Self {
            code: KeyCode::Char('\\'),
            modifiers: KeyModifiers::CONTROL,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExitSequence {
    pub first: ExitChord,
    pub second: ExitChord,
}

impl Default for ExitSequence {
    fn default() -> Self {
        Self {
            first: ExitChord {
                code: KeyCode::Char('/'),
                modifiers: KeyModifiers::CONTROL,
            },
            second: ExitChord {
                code: KeyCode::Char('\\'),
                modifiers: KeyModifiers::CONTROL,
            },
        }
    }
}

impl ExitSequence {
    pub fn parse(value: &str) -> Result<Self> {
        let mut parts = value.split(',').map(str::trim);
        let first = Self::parse_chord(parts.next().unwrap_or_default())?;
        let second = Self::parse_chord(parts.next().unwrap_or_default())?;
        if parts.next().is_some() {
            bail!("exit shortcut must contain exactly two comma-separated keys");
        }
        Ok(Self { first, second })
    }

    fn parse_chord(value: &str) -> Result<ExitChord> {
        let (modifier, key) = value
            .split_once('+')
            .ok_or_else(|| anyhow::anyhow!("exit shortcut keys must use CTRL+<key>"))?;
        if !modifier.trim().eq_ignore_ascii_case("ctrl") {
            bail!("exit shortcut keys must use CTRL");
        }
        let key = key.trim();
        let mut chars = key.chars();
        let Some(code) = chars.next() else {
            bail!("exit shortcut key cannot be empty");
        };
        if chars.next().is_some() {
            bail!("exit shortcut keys must be one character");
        }
        Ok(ExitChord {
            code: KeyCode::Char(code),
            modifiers: KeyModifiers::CONTROL,
        })
    }
}

pub struct AppConfig {
    pub border_style: BorderStyle,
    pub show_border: bool,
    pub input_bar_height: u16,
    pub exit_chord: ExitChord,
    pub exit_sequence: ExitSequence,
    pub shell_override: Option<String>,
    pub shell_args: Vec<String>,
    pub debug_log_path: Option<PathBuf>,
    pub preferences: crate::preferences::Preferences,
    pub focused: bool,
    pub title: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            border_style: BorderStyle::default(),
            show_border: true,
            input_bar_height: 3,
            exit_chord: ExitChord::default(),
            exit_sequence: ExitSequence::default(),
            shell_override: None,
            shell_args: Vec::new(),
            debug_log_path: None,
            preferences: crate::preferences::Preferences::default(),
            focused: true,
            title: String::new(),
        }
    }
}

#[derive(Debug)]
pub struct Config {
    pub shell: PathBuf,
    pub shell_overridden: bool,
    pub shell_args: Vec<OsString>,
    pub no_profile: bool,
    pub no_border: bool,
    pub config_path: Option<PathBuf>,
}

pub fn compute_inner_size(host_cols: u16, host_rows: u16) -> (u16, u16) {
    let cols = host_cols.saturating_sub(2).max(1);
    let rows = host_rows.saturating_sub(2).max(1);
    (cols, rows)
}

pub fn compute_viewport_size(host_cols: u16, host_rows: u16, show_border: bool) -> (u16, u16) {
    if show_border {
        compute_inner_size(host_cols, host_rows)
    } else {
        (host_cols.max(1), host_rows.max(1))
    }
}

pub enum ParseResult {
    Help,
    GenerateConfig(Option<PathBuf>),
    Config(Config),
}

impl Config {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<ParseResult> {
        let mut args = args.into_iter();
        let mut shell = None;
        let mut shell_overridden = false;
        let mut shell_args = Vec::new();
        let mut no_profile = false;
        let mut no_border = false;
        let mut config_path = None;
        let mut generate_config = false;
        let iter = args.by_ref();

        while let Some(arg) = iter.next() {
            if arg == "--" {
                shell_args.extend(iter);
                break;
            } else if arg == "--help" || arg == "-h" {
                return Ok(ParseResult::Help);
            } else if arg == "--shell" {
                let Some(path) = iter.next() else {
                    bail!("--shell requires a path");
                };
                shell = Some(PathBuf::from(path));
                shell_overridden = true;
            } else if arg == "--no-profile" {
                no_profile = true;
            } else if arg == "--no-border" {
                no_border = true;
            } else if arg == "--gen-config" {
                generate_config = true;
            } else if arg == "--config" {
                let Some(path) = iter.next() else {
                    bail!("--config requires a path");
                };
                config_path = Some(PathBuf::from(path));
            } else if arg.to_string_lossy().starts_with('-') {
                bail!("unknown option: {}", arg.to_string_lossy());
            } else {
                bail!(
                    "unexpected argument {}; pass shell arguments after --",
                    arg.to_string_lossy()
                );
            }
        }

        if generate_config {
            if shell.is_some() || !shell_args.is_empty() || no_profile || no_border {
                bail!("--gen-config cannot be combined with shell options");
            }
            return Ok(ParseResult::GenerateConfig(config_path));
        }

        Ok(ParseResult::Config(Config {
            shell: shell.unwrap_or_else(default_shell),
            shell_overridden,
            shell_args,
            no_profile,
            no_border,
            config_path,
        }))
    }
}

#[cfg(target_os = "macos")]
fn default_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"))
}

#[cfg(target_os = "windows")]
fn default_shell() -> PathBuf {
    PathBuf::from("pwsh.exe")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn default_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

pub const HELP: &str = "\
framers - run an interactive shell inside a framed terminal

Usage: framers [--config PATH] [--shell PATH] [--no-profile] [--no-border] [-- SHELL_ARGS...]
       framers --gen-config [--config PATH]

Options:
  --shell PATH   Shell executable (default: $SHELL on macOS, pwsh.exe on Windows)
  --no-profile   Pass -NoProfile to PowerShell
  --no-border    Disable the outer frame (also automatic for alternate-screen apps)
  --config PATH  Read and save configuration at PATH
  --gen-config   Generate a default configuration without overwriting an existing file
  -h, --help     Show this help

Press Ctrl+/ followed by Ctrl+\\ to exit the wrapper and terminate its shell.
Press Ctrl+O to open the configuration menu.
";

#[cfg(test)]
mod tests {
    use super::*;

    fn os_args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_configurable_exit_sequence() {
        let sequence = ExitSequence::parse("ctrl+x,ctrl+y").unwrap();
        assert_eq!(sequence.first.code, KeyCode::Char('x'));
        assert_eq!(sequence.second.code, KeyCode::Char('y'));
        assert_eq!(sequence.first.modifiers, KeyModifiers::CONTROL);
        assert_eq!(sequence.second.modifiers, KeyModifiers::CONTROL);
    }

    #[test]
    fn rejects_invalid_exit_sequences() {
        assert!(ExitSequence::parse("x,ctrl+y").is_err());
        assert!(ExitSequence::parse("ctrl+x").is_err());
        assert!(ExitSequence::parse("ctrl+xy,ctrl+y").is_err());
        assert!(ExitSequence::parse("ctrl+x,ctrl+y,ctrl+z").is_err());
    }

    #[test]
    fn parses_shell_and_forwards_arguments_after_separator() {
        let ParseResult::Config(config) = Config::parse(os_args(&[
            "--shell",
            "/bin/test-shell",
            "--",
            "-i",
            "hello",
        ]))
        .unwrap() else {
            panic!("expected config");
        };

        assert_eq!(config.shell, PathBuf::from("/bin/test-shell"));
        assert!(config.shell_overridden);
        assert_eq!(config.shell_args, os_args(&["-i", "hello"]));
    }

    #[test]
    fn rejects_shell_arguments_without_separator() {
        assert!(Config::parse(os_args(&["-i"])).is_err());
    }

    #[test]
    fn parses_no_border_option() {
        let ParseResult::Config(config) = Config::parse(os_args(&["--no-border"])).unwrap() else {
            panic!("expected config");
        };

        assert!(config.no_border);
    }

    #[test]
    fn parses_config_path_and_reports_missing_argument() {
        let ParseResult::Config(config) = Config::parse(os_args(&["--config", "my.toml"])).unwrap()
        else {
            panic!("expected config");
        };
        assert_eq!(config.config_path, Some(PathBuf::from("my.toml")));
        assert!(Config::parse(os_args(&["--config"])).is_err());
    }

    #[test]
    fn generates_config_with_optional_path_and_rejects_shell_options() {
        assert!(matches!(
            Config::parse(os_args(&["--gen-config"])).unwrap(),
            ParseResult::GenerateConfig(None)
        ));
        let ParseResult::GenerateConfig(Some(path)) =
            Config::parse(os_args(&["--config", "my.toml", "--gen-config"])).unwrap()
        else {
            panic!("expected generation mode");
        };
        assert_eq!(path, PathBuf::from("my.toml"));
        assert!(Config::parse(os_args(&["--gen-config", "--shell", "sh"])).is_err());
        assert!(Config::parse(os_args(&["--gen-config", "--", "-i"])).is_err());
    }

    #[test]
    fn computes_normal_inner_size() {
        assert_eq!(compute_inner_size(120, 40), (118, 38));
    }

    #[test]
    fn guards_tiny_inner_size() {
        assert_eq!(compute_inner_size(0, 0), (1, 1));
        assert_eq!(compute_inner_size(2, 2), (1, 1));
    }

    #[test]
    fn viewport_dimensions_include_frame_only_when_enabled() {
        assert_eq!(compute_viewport_size(120, 40, true), (118, 38));
        assert_eq!(compute_viewport_size(120, 40, false), (120, 40));
    }
}
