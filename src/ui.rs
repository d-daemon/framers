use crate::config::AppConfig;
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color as TuiColor, Modifier, Style},
    text::Line,
    widgets::Widget,
};
use vt100::{Color as VtColor, Screen};

#[allow(dead_code)]
pub fn draw(frame: &mut Frame<'_>, screen: &Screen) {
    render(frame, screen, &AppConfig::default());
}

pub fn render(frame: &mut Frame<'_>, screen: &Screen, config: &AppConfig) {
    let area = frame.area();
    if area.width == 0 || area.height == 0 {
        return;
    }
    let prefs = &config.preferences;
    let palette = prefs.palette();
    frame.buffer_mut().set_style(
        area,
        Style::default()
            .fg(palette.foreground)
            .bg(palette.background),
    );
    let bordered = config.show_border && prefs.bordered(screen.alternate_screen());
    let interior = if bordered {
        draw_border(frame, area, config);
        Rect::new(
            area.x.saturating_add(1),
            area.y.saturating_add(1),
            area.width.saturating_sub(2),
            area.height.saturating_sub(2),
        )
    } else {
        area
    };
    let horizontal = prefs.horizontal_padding.min(interior.width / 2);
    let vertical = prefs.vertical_padding.min(interior.height / 2);
    let inner = Rect::new(
        interior.x + horizontal,
        interior.y + vertical,
        interior.width.saturating_sub(horizontal * 2),
        interior.height.saturating_sub(vertical * 2),
    );
    let pinned_area_height = config.input_bar_height.min(inner.height);

    if screen.alternate_screen() || screen.scrollback() > 0 || inner.height <= pinned_area_height {
        frame.render_widget(
            VtRegion {
                screen,
                row_offset: 0,
                palette,
            },
            inner,
        );
        if screen.scrollback() == 0 {
            place_cursor(frame, screen, inner, 0, 0, None);
        }
        return;
    }

    let screen_rows = screen.size().0.get();
    let prompt_rows = pinned_area_height.min(screen_rows);
    let prompt_start = screen_rows.saturating_sub(prompt_rows);
    let body_height = prompt_start.min(inner.height.saturating_sub(pinned_area_height));
    let body = Rect::new(inner.x, inner.y, inner.width, body_height);
    let bottom = Rect::new(
        inner.x,
        inner.bottom().saturating_sub(pinned_area_height),
        inner.width,
        pinned_area_height,
    );
    frame.render_widget(
        VtRegion {
            screen,
            row_offset: 0,
            palette,
        },
        body,
    );
    frame.render_widget(
        VtRegion {
            screen,
            row_offset: prompt_start,
            palette,
        },
        bottom,
    );
    place_cursor(
        frame,
        screen,
        inner,
        prompt_start,
        body_height,
        Some(bottom),
    );
}

fn draw_border(frame: &mut Frame<'_>, area: Rect, config: &AppConfig) {
    let style = &config.border_style;
    let prefs = &config.preferences;
    let palette = prefs.palette();
    let inactive = if config.focused {
        None
    } else {
        prefs.inactive_color.map(Into::into)
    };
    let edge = |color: Option<crate::preferences::HexColor>| {
        inactive.unwrap_or_else(|| color.map_or(palette.border, Into::into))
    };
    let top = edge(prefs.top_color);
    let right_color = edge(prefs.right_color);
    let bottom_color = edge(prefs.bottom_color);
    let left = edge(prefs.left_color);
    let corner = inactive.unwrap_or_else(|| prefs.corner_color.map_or(palette.border, Into::into));
    let buffer = frame.buffer_mut();
    let right = area.right().saturating_sub(1);
    let bottom = area.bottom().saturating_sub(1);
    if area.width == 1 {
        let corner = style.top_left.to_string();
        buffer[(area.x, area.y)].set_symbol(&corner).set_fg(left);
        return;
    }
    buffer[(area.x, area.y)]
        .set_symbol(&style.top_left.to_string())
        .set_fg(corner);
    buffer[(right, area.y)]
        .set_symbol(&style.top_right.to_string())
        .set_fg(corner);
    buffer[(area.x, bottom)]
        .set_symbol(&style.bottom_left.to_string())
        .set_fg(corner);
    buffer[(right, bottom)]
        .set_symbol(&style.bottom_right.to_string())
        .set_fg(corner);
    for x in area.x.saturating_add(1)..right {
        let horizontal = style.horizontal.to_string();
        buffer[(x, area.y)].set_symbol(&horizontal).set_fg(top);
        buffer[(x, bottom)]
            .set_symbol(&horizontal)
            .set_fg(bottom_color);
    }
    for y in area.y.saturating_add(1)..bottom {
        let vertical = style.vertical.to_string();
        buffer[(area.x, y)].set_symbol(&vertical).set_fg(left);
        buffer[(right, y)].set_symbol(&vertical).set_fg(right_color);
    }
    if area.width > 2 && !config.title.is_empty() {
        let line = Line::raw(format!(" {} ", config.title));
        let max_width = usize::from(area.width - 2);
        let width = line.width().min(max_width);
        let offset = match prefs.title_alignment {
            crate::preferences::Alignment::Left => 0,
            crate::preferences::Alignment::Center => (max_width - width) / 2,
            crate::preferences::Alignment::Right => max_width - width,
        };
        let x = area.x + 1 + offset as u16;
        buffer.set_line(
            x,
            area.y,
            &line.style(
                Style::default()
                    .fg(prefs.title_color.map_or(palette.accent, Into::into))
                    .bg(palette.background),
            ),
            width as u16,
        );
    }
}

fn place_cursor(
    frame: &mut Frame<'_>,
    screen: &Screen,
    area: Rect,
    prompt_start: u16,
    body_height: u16,
    pinned_area: Option<Rect>,
) {
    let (row, col) = screen.cursor_position();
    if let Some(pinned_area) = pinned_area
        && row >= prompt_start
        && row < prompt_start.saturating_add(pinned_area.height)
    {
        let pinned_row = row.saturating_sub(prompt_start);
        if pinned_row < pinned_area.height && col < pinned_area.width {
            frame.set_cursor_position(Position::new(
                pinned_area.x + col,
                pinned_area.y + pinned_row,
            ));
        }
    } else if row < area.height
        && col < area.width
        && (pinned_area.is_none() || (row < prompt_start && row < body_height))
    {
        frame.set_cursor_position(Position::new(area.x + col, area.y + row));
    }
}

struct VtRegion<'a> {
    screen: &'a Screen,
    row_offset: u16,
    palette: crate::preferences::Palette,
}

impl Widget for VtRegion<'_> {
    fn render(self, area: Rect, buffer: &mut Buffer) {
        for y in 0..area.height {
            let source_row = self.row_offset + y;
            for x in 0..area.width {
                if let Some(cell) = self.screen.cell(source_row, x) {
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let contents = cell.contents();
                    let mut style = Style::default()
                        .fg(map_color(cell.fgcolor(), self.palette.foreground))
                        .bg(map_color(cell.bgcolor(), self.palette.background));
                    if cell.bold() {
                        style = style.add_modifier(Modifier::BOLD);
                    }
                    if cell.italic() {
                        style = style.add_modifier(Modifier::ITALIC);
                    }
                    if cell.underline() {
                        style = style.add_modifier(Modifier::UNDERLINED);
                    }
                    if cell.inverse() {
                        style = style.add_modifier(Modifier::REVERSED);
                    }
                    let target = &mut buffer[(area.x + x, area.y + y)];
                    target.reset();
                    target
                        .set_symbol(if contents.is_empty() { " " } else { contents })
                        .set_style(style);
                } else {
                    let target = &mut buffer[(area.x + x, area.y + y)];
                    target.reset();
                    target.set_style(
                        Style::default()
                            .fg(self.palette.foreground)
                            .bg(self.palette.background),
                    );
                }
            }
        }
    }
}

fn map_color(color: VtColor, default: TuiColor) -> TuiColor {
    match color {
        VtColor::Default => default,
        VtColor::Idx(index) => TuiColor::Indexed(index),
        VtColor::Rgb(red, green, blue) => TuiColor::Rgb(red, green, blue),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::compute_inner_size;
    use ratatui::{Terminal, backend::TestBackend};

    fn new_parser(rows: u16, cols: u16, scrollback: usize) -> vt100::Parser {
        let (rows, cols) = crate::pty_io::vt100_dimensions(rows, cols);
        vt100::Parser::new(rows, cols, scrollback)
    }

    #[test]
    fn border_and_wide_character_remain_inside_frame() {
        let backend = TestBackend::new(20, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(6, 18, 100);
        parser.process("中".as_bytes());

        terminal
            .draw(|frame| render(frame, parser.screen(), &AppConfig::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "┌");
        assert_eq!(buffer[(19, 0)].symbol(), "┐");
        assert_eq!(buffer[(0, 9)].symbol(), "└");
        assert_eq!(buffer[(19, 9)].symbol(), "┘");
        assert_eq!(buffer[(19, 1)].symbol(), "│");
        assert_eq!(buffer[(19, 8)].symbol(), "│");
    }

    #[test]
    fn renders_custom_border_rgb_and_plain_text() {
        let backend = TestBackend::new(30, 12);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(8, 28, 100);
        parser.process(b"plain ");
        parser.process(b"\x1b[38;2;12;34;56mRGB");
        let mut config = AppConfig::default();
        config.border_style = crate::config::BorderStyle {
            top_left: '#',
            top_right: '#',
            bottom_left: '#',
            bottom_right: '#',
            horizontal: '=',
            vertical: '|',
        };

        terminal
            .draw(|frame| render(frame, parser.screen(), &config))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "#");
        assert_eq!(buffer[(29, 0)].symbol(), "#");
        assert_eq!(buffer[(29, 11)].symbol(), "#");
        assert_eq!(buffer[(0, 11)].symbol(), "#");
        assert_eq!(buffer[(29, 4)].symbol(), "|");
        assert_eq!(buffer[(1, 1)].symbol(), "p");
        assert_eq!(buffer[(7, 1)].symbol(), "R");
        assert_eq!(buffer[(7, 1)].fg, TuiColor::Rgb(12, 34, 56));
    }

    #[test]
    fn computed_pty_size_fills_the_frame_without_a_blank_band() {
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        let (cols, rows) = compute_inner_size(120, 40);
        let mut parser = new_parser(rows, cols, 100);
        for row in 0..rows {
            let marker = if row < rows - 3 { 'b' } else { 'p' };
            parser.process(format!("\x1b[{};1H{marker}", row + 1).as_bytes());
        }
        let mut config = AppConfig::default();
        config.input_bar_height = 3;

        terminal
            .draw(|frame| render(frame, parser.screen(), &config))
            .unwrap();
        let backend = terminal.backend_mut();
        let buffer = backend.buffer();
        assert_eq!(buffer[(1, 35)].symbol(), "b");
        assert_eq!(buffer[(1, 36)].symbol(), "p");
        assert_eq!(buffer[(1, 38)].symbol(), "p");
        backend.assert_cursor_position(Position::new(2, 38));
    }

    #[test]
    fn scrollback_uses_the_entire_viewport() {
        let backend = TestBackend::new(12, 6);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(4, 10, 100);
        parser.process(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
        parser.screen_mut().set_scrollback(2);
        terminal
            .draw(|frame| render(frame, parser.screen(), &AppConfig::default()))
            .unwrap();
        let backend = terminal.backend();
        let buffer = backend.buffer();
        assert_eq!(buffer[(1, 1)].symbol(), "o");
        assert_eq!(buffer[(1, 4)].symbol(), "f");
    }

    #[test]
    fn resizing_scrollback_returns_to_the_live_screen() {
        let backend = TestBackend::new(12, 6);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(4, 10, 100);
        parser.process(
            b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight\r\nnine\r\nten",
        );
        parser.screen_mut().set_scrollback(6);

        terminal
            .draw(|frame| render(frame, parser.screen(), &AppConfig::default()))
            .unwrap();
        assert_eq!(terminal.backend().buffer()[(1, 1)].symbol(), "o");
        assert_eq!(terminal.backend().buffer()[(1, 4)].symbol(), "f");

        let (rows, cols) = crate::pty_io::vt100_dimensions(2, 10);
        parser.set_size(rows, cols);
        assert_eq!(parser.screen().scrollback(), 0);
        let live_rows =
            [0, 1].map(|row| parser.screen().cell(row, 0).unwrap().contents().to_owned());
        terminal
            .draw(|frame| render(frame, parser.screen(), &AppConfig::default()))
            .unwrap();
        assert_eq!(terminal.backend().buffer()[(1, 2)].symbol(), live_rows[0]);
        assert_eq!(terminal.backend().buffer()[(1, 3)].symbol(), live_rows[1]);
    }

    #[test]
    fn alternate_screen_uses_full_area_without_border_or_pinned_rows() {
        let backend = TestBackend::new(30, 12);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(12, 30, 100);
        parser.process(b"\x1b[?1049hfullscreen");

        terminal
            .draw(|frame| render(frame, parser.screen(), &AppConfig::default()))
            .unwrap();

        let backend = terminal.backend_mut();
        let buffer = backend.buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "f");
        assert_eq!(buffer[(9, 0)].symbol(), "n");
        assert_eq!(buffer[(29, 0)].symbol(), " ");
        assert_eq!(buffer[(0, 11)].symbol(), " ");
        backend.assert_cursor_position(Position::new(10, 0));
    }

    #[test]
    fn no_border_uses_full_area_for_normal_shell_content() {
        let backend = TestBackend::new(30, 12);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(12, 30, 100);
        parser.process(b"shell");
        let config = AppConfig {
            show_border: false,
            ..AppConfig::default()
        };

        terminal
            .draw(|frame| render(frame, parser.screen(), &config))
            .unwrap();

        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "s");
        assert_eq!(buffer[(4, 0)].symbol(), "l");
    }

    #[test]
    fn renders_padding_title_colors_and_default_vt_colors() {
        use crate::preferences::{Alignment, Border, HexColor, Preferences, Theme};
        let backend = TestBackend::new(20, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(6, 14, 0);
        parser.process(b"x\x1b[31my");
        let prefs = Preferences {
            border: Border::Rounded,
            theme: Theme::Nord,
            horizontal_padding: 2,
            vertical_padding: 1,
            transparent_background: false,
            top_color: Some(HexColor(1, 2, 3)),
            corner_color: Some(HexColor(4, 5, 6)),
            title_alignment: Alignment::Right,
            ..Preferences::default()
        };
        let config = AppConfig {
            border_style: prefs.border.symbols(),
            preferences: prefs,
            title: "Hi".into(),
            ..AppConfig::default()
        };
        terminal
            .draw(|frame| render(frame, parser.screen(), &config))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "╭");
        assert_eq!(buffer[(0, 0)].fg, TuiColor::Rgb(4, 5, 6));
        assert_eq!(buffer[(1, 0)].fg, TuiColor::Rgb(1, 2, 3));
        assert_eq!(buffer[(16, 0)].symbol(), "H");
        assert_eq!(buffer[(3, 2)].symbol(), "x");
        assert_eq!(buffer[(3, 2)].fg, TuiColor::Rgb(216, 222, 233));
        assert_eq!(buffer[(3, 2)].bg, TuiColor::Rgb(46, 52, 64));
        assert_eq!(buffer[(4, 2)].fg, TuiColor::Indexed(1));
    }

    #[test]
    fn alternate_screen_can_keep_border_and_inactive_color() {
        use crate::preferences::{HexColor, Preferences};
        let backend = TestBackend::new(12, 8);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut parser = new_parser(6, 10, 0);
        parser.process(b"\x1b[?1049hX");
        let config = AppConfig {
            focused: false,
            preferences: Preferences {
                hide_border_in_alternate_screen: false,
                inactive_color: Some(HexColor(10, 20, 30)),
                ..Preferences::default()
            },
            ..AppConfig::default()
        };
        terminal
            .draw(|frame| render(frame, parser.screen(), &config))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "┌");
        assert_eq!(buffer[(0, 1)].fg, TuiColor::Rgb(10, 20, 30));
        assert_eq!(buffer[(1, 1)].symbol(), "X");
    }
}
