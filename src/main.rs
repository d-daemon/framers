use std::{
    io::{self, Write},
    num::NonZeroU16,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use crossterm::{
    event::{
        self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture,
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
    },
    execute,
    terminal::{
        self, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
    },
};
use framers::config::{AppConfig, Config, ExitSequence, ParseResult};
use framers::{menu, preferences, pty_io, shell, ui};
use portable_pty::{MasterPty, PtySize};
use ratatui::{Terminal, backend::CrosstermBackend};
const FINAL_OUTPUT_QUIET_PERIOD: Duration = Duration::from_millis(100);
const FINAL_OUTPUT_MAX_WAIT: Duration = Duration::from_secs(5);

fn main() {
    let args = std::env::args_os().skip(1);
    let config = match Config::parse(args) {
        Err(error) => {
            eprintln!("framers: {error:#}");
            std::process::exit(1);
        }
        Ok(ParseResult::Help) => {
            let result = io::stdout()
                .write_all(framers::config::HELP.as_bytes())
                .and_then(|()| io::stdout().flush());
            if let Err(error) = result {
                eprintln!("framers: failed to write help: {error}");
                std::process::exit(1);
            }
            return;
        }
        Ok(ParseResult::GenerateConfig(path)) => {
            let result = (|| -> Result<()> {
                let path = match path {
                    Some(path) => path,
                    None => preferences::default_path()?,
                };
                preferences::generate_default(&path)?;
                writeln!(io::stdout(), "Generated configuration: {}", path.display())
                    .context("writing configuration location")?;
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("framers: {error:#}");
                std::process::exit(1);
            }
            return;
        }
        Ok(ParseResult::Config(config)) => config,
    };

    let code = match run(config) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("framers: {error:#}");
            1
        }
    };
    std::process::exit(process_exit_code(code));
}

fn process_exit_code(code: u32) -> i32 {
    // Preserve the child's full DWORD on Windows; Unix process exit status is OS-limited.
    i32::from_ne_bytes(code.to_ne_bytes())
}

fn run(config: Config) -> Result<u32> {
    let config_path = match &config.config_path {
        Some(path) => path.clone(),
        None => preferences::default_path()?,
    };
    let prefs = if config.config_path.is_some() {
        preferences::load(&config_path)?
    } else {
        preferences::load_default(&config_path)?
    };
    #[cfg(target_os = "windows")]
    let config = if config.shell_overridden {
        config
    } else {
        Config {
            shell: windows_shell(prefs.terminal)?,
            ..config
        }
    };
    let initial_directory = std::env::current_dir()
        .context("reading initial working directory")?
        .to_string_lossy()
        .into_owned();
    let shell_name = config
        .shell
        .file_name()
        .unwrap_or(config.shell.as_os_str())
        .to_string_lossy()
        .into_owned();
    let mut app_config = AppConfig {
        show_border: !config.no_border,
        border_style: prefs.border.symbols(),
        exit_sequence: ExitSequence::parse(&prefs.exit_shortcut)
            .context("parsing exit shortcut")?,
        preferences: prefs,
        ..AppConfig::default()
    };
    let (cols, rows) = pty_size(&app_config, false)?;
    let mut current_size = (cols, rows);
    let shell = shell::spawn(&config, cols, rows)?;
    let reader = shell.reader;
    let mut writer = pty_io::PtyWriter::new(shell.writer);
    let master = shell.master;
    let mut child = shell.child;
    let pty_state = pty_io::PtyState::start(reader, rows, cols, writer.clone());

    install_panic_hook();
    enable_raw_mode().context("enabling terminal raw mode")?;
    let mut stdout = io::stdout();
    let _guard = TerminalGuard;
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableFocusChange,
        EnableMouseCapture,
        crossterm::cursor::Hide
    )
    .context("entering terminal alternate screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("initializing terminal renderer")?;

    let mut redraw = true;
    let mut is_alternate = false;
    let mut exit_sequence_started = false;
    let mut reader_finished = false;
    let mut menu: Option<menu::Menu> = None;
    loop {
        if let Some(update) = pty_state.try_recv_update() {
            match update {
                pty_io::PtyUpdate::Output => redraw = true,
                pty_io::PtyUpdate::Eof => {
                    redraw = true;
                    reader_finished = true;
                }
                pty_io::PtyUpdate::Error(message) => {
                    return Err(anyhow::anyhow!("shell PTY: {message}"));
                }
            }
        }

        let alternate = pty_state
            .alternate_screen()
            .context("checking alternate-screen state")?;
        if alternate != is_alternate {
            is_alternate = alternate;
            redraw = true;
        }
        let target_size = pty_size(&app_config, is_alternate)?;
        if target_size != current_size {
            resize_pty(&*master, &pty_state, target_size.0, target_size.1)
                .context("resizing shell PTY for viewport")?;
            current_size = target_size;
            redraw = true;
        }
        if redraw {
            app_config.title = match app_config.preferences.title {
                preferences::Title::None => String::new(),
                preferences::Title::Shell => shell_name.clone(),
                preferences::Title::Cwd => pty_state
                    .working_directory()
                    .context("reading shell working directory")?
                    .unwrap_or_else(|| initial_directory.clone()),
                preferences::Title::Custom => app_config.preferences.custom_title.clone(),
            };
            let parser = pty_state.lock().context("locking PTY parser")?;
            terminal.draw(|frame| {
                ui::render(frame, parser.screen(), &app_config);
                if let Some(menu) = &menu {
                    menu.render(frame, &app_config.preferences);
                }
            })?;
            redraw = false;
        }
        if let Some(status) = child.try_wait().context("checking shell status")? {
            if !reader_finished {
                finish_child_output(
                    &pty_state,
                    FINAL_OUTPUT_QUIET_PERIOD,
                    FINAL_OUTPUT_MAX_WAIT,
                    || {
                        let parser = pty_state.lock().context("locking PTY parser")?;
                        terminal.draw(|frame| ui::render(frame, parser.screen(), &app_config))?;
                        Ok(())
                    },
                )?;
            }
            return Ok(status.exit_code());
        }
        if event::poll(Duration::from_millis(20)).context("polling terminal input")? {
            match event::read().context("reading terminal input")? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    if exit_sequence_started
                        && pty_io::is_exit_key(key, &app_config.exit_sequence.second)
                    {
                        child.stop().context("stopping shell")?;
                        return Ok(0);
                    }
                    if pty_io::is_exit_key(key, &app_config.exit_sequence.first) {
                        exit_sequence_started = true;
                        continue;
                    }
                    exit_sequence_started = false;
                    if key.code == KeyCode::Char('o') && key.modifiers == KeyModifiers::CONTROL {
                        if menu.is_some() {
                            menu = None;
                        } else {
                            menu = Some(menu::Menu::default());
                        }
                        redraw = true;
                        continue;
                    }
                    if let Some(active_menu) = &mut menu {
                        match active_menu.handle(key, &mut app_config.preferences) {
                            menu::Action::None => {}
                            menu::Action::Changed => {
                                app_config.border_style = app_config.preferences.border.symbols();
                                if app_config.preferences.scroll_behavior
                                    == preferences::ScrollBehavior::CommandHistory
                                {
                                    pty_state.lock()?.screen_mut().set_scrollback(0);
                                }
                            }
                            menu::Action::Close => menu = None,
                            menu::Action::Save => {
                                match preferences::save(&config_path, &app_config.preferences) {
                                    Ok(()) => menu = None,
                                    Err(error) => active_menu.error = Some(format!("{error:#}")),
                                }
                            }
                        }
                        redraw = true;
                        continue;
                    }
                    pty_state.lock()?.screen_mut().set_scrollback(0);
                    redraw = true;
                    writer.send_key(key).context("forwarding key to shell")?;
                }
                Event::Mouse(mouse) if menu.is_none() => {
                    if matches!(
                        mouse.kind,
                        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                    ) {
                        let key = {
                            let mut parser = pty_state.lock().context("locking PTY parser")?;
                            handle_scroll(
                                &mut parser,
                                mouse.kind,
                                app_config.preferences.scroll_behavior,
                            )
                        };
                        if let Some(key) = key {
                            writer
                                .send_key(KeyEvent::new(key, KeyModifiers::NONE))
                                .context("forwarding scroll to shell")?;
                        }
                        redraw = true;
                    }
                }
                Event::Resize(_, _) => {
                    redraw = true;
                }
                Event::FocusGained => {
                    app_config.focused = true;
                    redraw = true;
                }
                Event::FocusLost => {
                    app_config.focused = false;
                    redraw = true;
                }
                _ => {}
            }
        }
    }
}

fn handle_scroll<CB: vt100::Callbacks>(
    parser: &mut vt100::Parser<CB>,
    direction: MouseEventKind,
    behavior: preferences::ScrollBehavior,
) -> Option<KeyCode> {
    let up = match direction {
        MouseEventKind::ScrollUp => true,
        MouseEventKind::ScrollDown => false,
        _ => return None,
    };
    if parser.screen().alternate_screen() || behavior == preferences::ScrollBehavior::CommandHistory
    {
        return Some(if up { KeyCode::Up } else { KeyCode::Down });
    }
    let offset = parser.screen().scrollback();
    parser.screen_mut().set_scrollback(if up {
        offset.saturating_add(3)
    } else {
        offset.saturating_sub(3)
    });
    None
}

fn resize_pty(
    master: &dyn MasterPty,
    pty_state: &pty_io::PtyState,
    cols: u16,
    rows: u16,
) -> Result<()> {
    let rows = NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN);
    let cols = NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN);
    let mut parser = pty_state.lock().context("locking PTY parser for resize")?;
    master.resize(PtySize {
        rows: rows.get(),
        cols: cols.get(),
        pixel_width: 0,
        pixel_height: 0,
    })?;
    parser.set_size(rows, cols);
    Ok(())
}

fn finish_child_output(
    pty_state: &pty_io::PtyState,
    quiet_period: Duration,
    max_wait: Duration,
    mut redraw: impl FnMut() -> Result<()>,
) -> Result<()> {
    let max_deadline = Instant::now() + max_wait;
    let mut quiet_deadline = Instant::now() + quiet_period;
    loop {
        let now = Instant::now();
        if now >= quiet_deadline || now >= max_deadline {
            return Ok(());
        }
        let remaining = quiet_deadline
            .min(max_deadline)
            .saturating_duration_since(now);
        match pty_state
            .recv_update_timeout(remaining)
            .context("waiting for final shell PTY update")?
        {
            Some(pty_io::PtyUpdate::Output) => {
                redraw()?;
                quiet_deadline = Instant::now() + quiet_period;
            }
            Some(pty_io::PtyUpdate::Eof) | None => return Ok(()),
            Some(pty_io::PtyUpdate::Error(message)) => {
                return Err(anyhow::anyhow!("shell PTY: {message}"));
            }
        }
    }
}

fn pty_size(config: &AppConfig, alternate: bool) -> Result<(u16, u16)> {
    let (cols, rows) = terminal::size().context("reading terminal dimensions")?;
    let mut prefs = config.preferences.clone();
    prefs.show_border &= config.show_border;
    Ok(prefs.viewport_size(cols, rows, alternate))
}

fn install_panic_hook() {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Err(error) = restore_terminal() {
            eprintln!("framers: failed to restore terminal: {error:#}");
        }
        previous_hook(info);
    }));
}

fn restore_terminal() -> Result<()> {
    let raw_result = disable_raw_mode().context("disabling terminal raw mode");
    let screen_result = execute!(
        io::stdout(),
        DisableFocusChange,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    )
    .context("restoring terminal screen and cursor");
    match (raw_result, screen_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(raw), Err(screen)) => Err(raw.context(format!("{screen:#}"))),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
    }
}

#[cfg(any(target_os = "windows", test))]
fn windows_shell(choice: preferences::TerminalChoice) -> Result<std::path::PathBuf> {
    match choice {
        preferences::TerminalChoice::Cmd => Ok("cmd.exe".into()),
        preferences::TerminalChoice::PlatformDefault | preferences::TerminalChoice::PowerShell => {
            Ok("pwsh.exe".into())
        }
        preferences::TerminalChoice::WezTerm => {
            anyhow::bail!("WezTerm terminal choice is only supported on macOS")
        }
    }
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if let Err(error) = restore_terminal() {
            eprintln!("framers: failed to restore terminal: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        io::{self, Cursor, Read},
        num::NonZeroU16,
        sync::mpsc,
    };

    fn new_parser(rows: u16, cols: u16, scrollback: usize) -> vt100::Parser {
        let rows = NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN);
        let cols = NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN);
        vt100::Parser::new(rows, cols, scrollback)
    }

    #[test]
    fn windows_terminal_choices_resolve_to_the_selected_shell() {
        assert_eq!(
            windows_shell(preferences::TerminalChoice::Cmd).unwrap(),
            std::path::Path::new("cmd.exe")
        );
        assert_eq!(
            windows_shell(preferences::TerminalChoice::PowerShell).unwrap(),
            std::path::Path::new("pwsh.exe")
        );
        assert_eq!(
            windows_shell(preferences::TerminalChoice::PlatformDefault).unwrap(),
            std::path::Path::new("pwsh.exe")
        );
        assert!(windows_shell(preferences::TerminalChoice::WezTerm).is_err());
    }

    #[test]
    fn wheel_scrolls_output_and_clamps_at_both_ends() {
        let mut parser = new_parser(3, 20, 100);
        parser.process(b"one\r\ntwo\r\nthree\r\nfour\r\nfive");
        assert_eq!(
            handle_scroll(
                &mut parser,
                MouseEventKind::ScrollUp,
                preferences::ScrollBehavior::TerminalScrollback
            ),
            None
        );
        assert_eq!(parser.screen().scrollback(), 2);
        assert!(parser.screen().contents().starts_with("one"));
        handle_scroll(
            &mut parser,
            MouseEventKind::ScrollDown,
            preferences::ScrollBehavior::TerminalScrollback,
        );
        assert_eq!(parser.screen().scrollback(), 0);
        assert!(parser.screen().contents().starts_with("three"));
        handle_scroll(
            &mut parser,
            MouseEventKind::ScrollDown,
            preferences::ScrollBehavior::TerminalScrollback,
        );
        assert_eq!(parser.screen().scrollback(), 0);
    }

    #[test]
    fn wheel_scrolls_beyond_viewport_and_back() {
        let mut parser = new_parser(3, 20, 100);
        parser.process(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\neight");

        for expected in [3, 5] {
            handle_scroll(
                &mut parser,
                MouseEventKind::ScrollUp,
                preferences::ScrollBehavior::TerminalScrollback,
            );
            assert_eq!(parser.screen().scrollback(), expected);
            let _ = parser.screen().contents();
        }
        assert!(parser.screen().contents().starts_with("one"));

        handle_scroll(
            &mut parser,
            MouseEventKind::ScrollDown,
            preferences::ScrollBehavior::TerminalScrollback,
        );
        assert_eq!(parser.screen().scrollback(), 2);
        assert!(parser.screen().contents().starts_with("four"));
    }

    #[test]
    fn wheel_sends_history_keys_and_preserves_alternate_screen_navigation() {
        let mut parser = new_parser(3, 20, 100);
        for (direction, expected) in [
            (MouseEventKind::ScrollUp, KeyCode::Up),
            (MouseEventKind::ScrollDown, KeyCode::Down),
        ] {
            assert_eq!(
                handle_scroll(
                    &mut parser,
                    direction,
                    preferences::ScrollBehavior::CommandHistory
                ),
                Some(expected)
            );
            parser.process(b"\x1b[?1049h");
            assert_eq!(
                handle_scroll(
                    &mut parser,
                    direction,
                    preferences::ScrollBehavior::TerminalScrollback
                ),
                Some(expected)
            );
            parser.process(b"\x1b[?1049l");
        }
        assert_eq!(
            handle_scroll(
                &mut parser,
                MouseEventKind::Moved,
                preferences::ScrollBehavior::CommandHistory
            ),
            None
        );
    }

    #[test]
    fn child_exit_finalization_renders_pending_pty_output() {
        let pty_state = pty_io::PtyState::start(
            Box::new(Cursor::new(b"final".to_vec())),
            24,
            80,
            pty_io::PtyWriter::new(Box::new(io::sink())),
        );
        let rendered = Cell::new(false);

        finish_child_output(
            &pty_state,
            Duration::from_millis(30),
            Duration::from_secs(1),
            || {
                let parser = pty_state.lock().context("locking PTY parser")?;
                assert_eq!(
                    parser
                        .screen()
                        .cell(0, 0)
                        .map(|cell| cell.contents())
                        .as_deref(),
                    Some("f")
                );
                rendered.set(true);
                Ok(())
            },
        )
        .unwrap();

        assert!(rendered.get());
    }

    struct OutputThenWait {
        release: mpsc::Receiver<()>,
        sent_output: bool,
    }

    impl Read for OutputThenWait {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if !self.sent_output {
                self.sent_output = true;
                buffer[..5].copy_from_slice(b"final");
                return Ok(5);
            }
            self.release
                .recv()
                .map_err(|error| io::Error::other(format!("reader released: {error}")))?;
            Ok(0)
        }
    }

    #[test]
    fn child_exit_drain_times_out_when_descendant_keeps_pty_open() {
        let (release, keep_open) = mpsc::channel();
        let pty_state = pty_io::PtyState::start(
            Box::new(OutputThenWait {
                release: keep_open,
                sent_output: false,
            }),
            24,
            80,
            pty_io::PtyWriter::new(Box::new(io::sink())),
        );
        let rendered = Cell::new(false);
        let started = Instant::now();

        finish_child_output(
            &pty_state,
            Duration::from_millis(30),
            Duration::from_secs(1),
            || {
                rendered.set(true);
                Ok(())
            },
        )
        .unwrap();

        assert!(rendered.get());
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(release);
    }

    #[test]
    fn child_exit_code_preserves_full_u32_bit_pattern() {
        assert_eq!(process_exit_code(0x7fff_ffff), i32::MAX);
        assert_eq!(process_exit_code(0x8000_0000), i32::MIN);
        assert_eq!(process_exit_code(u32::MAX), -1);
    }

    #[test]
    fn child_exit_drain_renders_marker_after_large_output_payload() {
        let mut payload = vec![b'x'; 1_100_000];
        payload.extend_from_slice(b"TAIL-MARKER");
        let pty_state = pty_io::PtyState::start(
            Box::new(Cursor::new(payload)),
            24,
            80,
            pty_io::PtyWriter::new(Box::new(io::sink())),
        );
        let rendered_marker = Cell::new(false);

        finish_child_output(
            &pty_state,
            FINAL_OUTPUT_QUIET_PERIOD,
            FINAL_OUTPUT_MAX_WAIT,
            || {
                let parser = pty_state.lock().context("locking PTY parser")?;
                rendered_marker.set(parser.screen().contents().contains("TAIL-MARKER"));
                Ok(())
            },
        )
        .unwrap();

        assert!(
            rendered_marker.get(),
            "final output marker was not rendered"
        );
    }
}
