use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph},
};

use crate::preferences::{
    Alignment, Border, HexColor, Preferences, ScrollBehavior, TerminalChoice, Theme, Title,
};

const LABELS: [&str; 25] = [
    "Show border",
    "Border style",
    "Theme",
    "Hide border in alternate screen",
    "Horizontal padding",
    "Vertical padding",
    "Title",
    "Title alignment",
    "Custom title",
    "Transparent background",
    "Border color",
    "Top color",
    "Right color",
    "Bottom color",
    "Left color",
    "Inactive color",
    "Corner color",
    "Title color",
    "Foreground color",
    "Background color",
    "Terminal",
    "Mouse wheel",
    "Save changes",
    "Close (keep session changes)",
    "Reset defaults",
];

#[cfg(target_os = "macos")]
const TERMINAL_CHOICES: &[TerminalChoice] =
    &[TerminalChoice::PlatformDefault, TerminalChoice::WezTerm];
#[cfg(target_os = "windows")]
const TERMINAL_CHOICES: &[TerminalChoice] = &[TerminalChoice::Cmd, TerminalChoice::PowerShell];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const TERMINAL_CHOICES: &[TerminalChoice] = &[TerminalChoice::PlatformDefault];

#[derive(Default)]
pub struct Menu {
    selected: usize,
    editing: Option<String>,
    pub error: Option<String>,
}

#[derive(PartialEq, Eq)]
pub enum Action {
    None,
    Changed,
    Save,
    Close,
}

impl Menu {
    pub fn handle(&mut self, key: KeyEvent, prefs: &mut Preferences) -> Action {
        if let Some(text) = &mut self.editing {
            match key.code {
                KeyCode::Esc => {
                    self.editing = None;
                    self.error = None;
                }
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && !ch.is_control() =>
                {
                    text.push(ch)
                }
                KeyCode::Enter => {
                    if self.selected == 8 {
                        prefs.custom_title = text.clone();
                    } else {
                        let color = if text.is_empty() {
                            None
                        } else {
                            match text.parse::<HexColor>() {
                                Ok(color) => Some(color),
                                Err(error) => {
                                    self.error = Some(error.into());
                                    return Action::None;
                                }
                            }
                        };
                        *color_field(prefs, self.selected) = color;
                    }
                    self.editing = None;
                    self.error = None;
                    return Action::Changed;
                }
                _ => {}
            }
            return Action::None;
        }
        self.error = None;
        match key.code {
            KeyCode::Esc => Action::Close,
            KeyCode::Up => {
                self.selected = self.selected.checked_sub(1).unwrap_or(LABELS.len() - 1);
                Action::None
            }
            KeyCode::Down => {
                self.selected = (self.selected + 1) % LABELS.len();
                Action::None
            }
            KeyCode::Char('s') => Action::Save,
            KeyCode::Left | KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ') => {
                let reverse = key.code == KeyCode::Left;
                match self.selected {
                    0 => prefs.show_border = !prefs.show_border,
                    1 => {
                        prefs.border = cycle(
                            prefs.border,
                            &[
                                Border::Plain,
                                Border::Rounded,
                                Border::Double,
                                Border::Thick,
                                Border::Ascii,
                            ],
                            reverse,
                        )
                    }
                    2 => {
                        prefs.theme = cycle(
                            prefs.theme,
                            &[
                                Theme::Terminal,
                                Theme::TokyoNight,
                                Theme::Nord,
                                Theme::Dracula,
                                Theme::GithubDark,
                                Theme::NightOwl,
                                Theme::PineRose,
                            ],
                            reverse,
                        )
                    }
                    3 => {
                        prefs.hide_border_in_alternate_screen =
                            !prefs.hide_border_in_alternate_screen
                    }
                    4 => {
                        prefs.horizontal_padding =
                            cycle(prefs.horizontal_padding, &[0, 1, 2], reverse)
                    }
                    5 => {
                        prefs.vertical_padding = cycle(prefs.vertical_padding, &[0, 1, 2], reverse)
                    }
                    6 => {
                        prefs.title = cycle(
                            prefs.title,
                            &[Title::None, Title::Shell, Title::Cwd, Title::Custom],
                            reverse,
                        )
                    }
                    7 => {
                        prefs.title_alignment = cycle(
                            prefs.title_alignment,
                            &[Alignment::Left, Alignment::Center, Alignment::Right],
                            reverse,
                        )
                    }
                    8 => {
                        self.editing = Some(prefs.custom_title.clone());
                        return Action::None;
                    }
                    9 => prefs.transparent_background = !prefs.transparent_background,
                    10..=19 => {
                        self.editing = Some(
                            color_field(prefs, self.selected)
                                .map_or_else(String::new, |c| c.to_string()),
                        );
                        return Action::None;
                    }
                    20 => {
                        if TERMINAL_CHOICES.len() == 1 {
                            return Action::None;
                        }
                        prefs.terminal = cycle(prefs.terminal, TERMINAL_CHOICES, reverse)
                    }
                    21 => {
                        prefs.scroll_behavior = cycle(
                            prefs.scroll_behavior,
                            &[
                                ScrollBehavior::TerminalScrollback,
                                ScrollBehavior::CommandHistory,
                            ],
                            reverse,
                        )
                    }
                    22 => return Action::Save,
                    23 => return Action::Close,
                    24 => *prefs = Preferences::default(),
                    _ => return Action::None,
                }
                Action::Changed
            }
            _ => Action::None,
        }
    }

    pub fn render(&self, frame: &mut Frame<'_>, prefs: &Preferences) {
        let screen = frame.area();
        let width = screen.width.min(72);
        let height = screen.height.min(29);
        let area = Rect::new(
            screen.x + (screen.width - width) / 2,
            screen.y + (screen.height - height) / 2,
            width,
            height,
        );
        frame.render_widget(Clear, area);
        frame.render_widget(
            Block::default()
                .title(" Configuration (Ctrl+O) ")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White).bg(Color::DarkGray)),
            area,
        );
        let inner = area.inner(ratatui::layout::Margin {
            horizontal: 1,
            vertical: 1,
        });
        if inner.height == 0 || inner.width == 0 {
            return;
        }
        let list_height = inner.height.saturating_sub(2) as usize;
        let start = (self.selected + 1).saturating_sub(list_height);
        for (row, index) in (start..LABELS.len()).take(list_height).enumerate() {
            let value = self.value(prefs, index);
            let style = if index == self.selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White).bg(Color::DarkGray)
            };
            let line = format!(
                "{} {:<31} {}",
                if index == self.selected { ">" } else { " " },
                LABELS[index],
                value
            );
            frame.render_widget(
                Paragraph::new(Line::raw(line)).style(style),
                Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
            );
        }
        if inner.height >= 2 {
            let help = if self.editing.is_some() {
                "Enter: apply  Esc: cancel edit  empty: inherit"
            } else {
                "↑/↓ select  ←/→ change  Enter edit  s save  Esc close"
            };
            frame.render_widget(
                Paragraph::new(help).style(Style::default().fg(Color::White).bg(Color::DarkGray)),
                Rect::new(inner.x, inner.bottom() - 2, inner.width, 1),
            );
            let message = self
                .error
                .as_deref()
                .unwrap_or("Save to persist; terminal selection applies on next launch.");
            frame.render_widget(
                Paragraph::new(message).style(
                    Style::default()
                        .fg(if self.error.is_some() {
                            Color::Red
                        } else {
                            Color::White
                        })
                        .bg(Color::DarkGray),
                ),
                Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
            );
        }
    }

    fn value(&self, prefs: &Preferences, index: usize) -> String {
        if index == self.selected
            && let Some(text) = &self.editing
        {
            return format!("{text}_");
        }
        match index {
            0 => prefs.show_border.to_string(),
            1 => format!("{:?}", prefs.border),
            2 => format!("{:?}", prefs.theme),
            3 => prefs.hide_border_in_alternate_screen.to_string(),
            4 => prefs.horizontal_padding.to_string(),
            5 => prefs.vertical_padding.to_string(),
            6 => format!("{:?}", prefs.title),
            7 => format!("{:?}", prefs.title_alignment),
            8 => prefs.custom_title.clone(),
            9 => prefs.transparent_background.to_string(),
            10 => color_text(prefs.border_color),
            11 => color_text(prefs.top_color),
            12 => color_text(prefs.right_color),
            13 => color_text(prefs.bottom_color),
            14 => color_text(prefs.left_color),
            15 => color_text(prefs.inactive_color),
            16 => color_text(prefs.corner_color),
            17 => color_text(prefs.title_color),
            18 => color_text(prefs.foreground_color),
            19 => color_text(prefs.background_color),
            20 => prefs.terminal.label().into(),
            21 => match prefs.scroll_behavior {
                ScrollBehavior::TerminalScrollback => "Terminal scrollback".into(),
                ScrollBehavior::CommandHistory => "Command history".into(),
            },
            _ => String::new(),
        }
    }
}

fn color_text(color: Option<HexColor>) -> String {
    color.map_or_else(|| "inherit".into(), |color| color.to_string())
}

fn color_field(prefs: &mut Preferences, index: usize) -> &mut Option<HexColor> {
    match index {
        10 => &mut prefs.border_color,
        11 => &mut prefs.top_color,
        12 => &mut prefs.right_color,
        13 => &mut prefs.bottom_color,
        14 => &mut prefs.left_color,
        15 => &mut prefs.inactive_color,
        16 => &mut prefs.corner_color,
        17 => &mut prefs.title_color,
        18 => &mut prefs.foreground_color,
        19 => &mut prefs.background_color,
        _ => unreachable!("menu color index"),
    }
}

fn cycle<T: Copy + PartialEq>(current: T, values: &[T], reverse: bool) -> T {
    let position = values
        .iter()
        .position(|value| *value == current)
        .unwrap_or(0);
    values[if reverse {
        (position + values.len() - 1) % values.len()
    } else {
        (position + 1) % values.len()
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn editing_color_rejects_bad_values_and_applies_valid_values() {
        let mut menu = Menu {
            selected: 10,
            ..Menu::default()
        };
        let mut prefs = Preferences::default();
        menu.handle(key(KeyCode::Enter), &mut prefs);
        menu.handle(key(KeyCode::Char('x')), &mut prefs);
        assert!(menu.handle(key(KeyCode::Enter), &mut prefs) == Action::None);
        assert!(menu.error.is_some());
        menu.handle(key(KeyCode::Backspace), &mut prefs);
        for ch in "#123456".chars() {
            menu.handle(key(KeyCode::Char(ch)), &mut prefs);
        }
        assert!(menu.handle(key(KeyCode::Enter), &mut prefs) == Action::Changed);
        assert_eq!(prefs.border_color, Some(HexColor(18, 52, 86)));
    }

    #[test]
    fn menu_cycles_and_requests_save_without_forwarding_keys() {
        let mut menu = Menu {
            selected: 1,
            ..Menu::default()
        };
        let mut prefs = Preferences::default();
        assert!(menu.handle(key(KeyCode::Right), &mut prefs) == Action::Changed);
        assert_eq!(prefs.border, Border::Rounded);
        assert!(menu.handle(key(KeyCode::Char('s')), &mut prefs) == Action::Save);
    }

    #[test]
    fn mouse_wheel_setting_cycles_between_scrollback_and_history() {
        let mut menu = Menu {
            selected: 21,
            ..Menu::default()
        };
        let mut prefs = Preferences::default();
        assert_eq!(menu.value(&prefs, 21), "Terminal scrollback");
        assert!(menu.handle(key(KeyCode::Right), &mut prefs) == Action::Changed);
        assert_eq!(prefs.scroll_behavior, ScrollBehavior::CommandHistory);
        assert_eq!(menu.value(&prefs, 21), "Command history");
        menu.handle(key(KeyCode::Left), &mut prefs);
        assert_eq!(prefs.scroll_behavior, ScrollBehavior::TerminalScrollback);
    }

    #[test]
    fn terminal_setting_cycles_through_platform_choices() {
        let mut menu = Menu {
            selected: 20,
            ..Menu::default()
        };
        let mut prefs = Preferences::default();
        assert_eq!(menu.value(&prefs, 20), prefs.terminal.label());
        if TERMINAL_CHOICES.len() == 1 {
            assert!(menu.handle(key(KeyCode::Right), &mut prefs) == Action::None);
            assert_eq!(prefs.terminal, TerminalChoice::PlatformDefault);
        } else {
            assert!(menu.handle(key(KeyCode::Right), &mut prefs) == Action::Changed);
            #[cfg(target_os = "macos")]
            assert_eq!(prefs.terminal, TerminalChoice::WezTerm);
            #[cfg(target_os = "windows")]
            assert_eq!(prefs.terminal, TerminalChoice::Cmd);
        }
    }
}
