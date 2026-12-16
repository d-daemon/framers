use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use framers::config::Config;
use framers::shell;

const SHELL_TEST_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn short_command_exits_successfully() {
    #[cfg(target_os = "macos")]
    let (shell_path, args) = (
        PathBuf::from("/bin/zsh"),
        vec![OsString::from("-c"), OsString::from("printf ok")],
    );
    #[cfg(target_os = "windows")]
    let (shell_path, args) = (
        PathBuf::from("pwsh.exe"),
        vec![
            OsString::from("-Command"),
            OsString::from("Write-Output ok"),
        ],
    );
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (shell_path, args) = (
        PathBuf::from("/bin/sh"),
        vec![OsString::from("-c"), OsString::from("printf ok")],
    );
    #[cfg(target_os = "windows")]
    let no_profile = true;
    #[cfg(not(target_os = "windows"))]
    let no_profile = false;

    let config = Config {
        shell: shell_path,
        shell_overridden: false,
        shell_args: args,
        no_profile,
        no_border: false,
        config_path: None,
    };
    let mut session = shell::spawn(&config, 80, 24).unwrap();
    let mut output = PtyOutput::start(session.reader);
    #[cfg(target_os = "windows")]
    answer_initial_cursor_request(&mut output, &mut *session.writer, "ok");
    let status = wait_for_child(&mut session.child, SHELL_TEST_TIMEOUT).unwrap();
    assert_eq!(status.exit_code(), 0);
    assert!(output.wait_for("ok", SHELL_TEST_TIMEOUT).unwrap());
}

#[test]
fn pty_resize_updates_reported_dimensions() {
    #[cfg(target_os = "macos")]
    let (shell_path, args) = (
        PathBuf::from("/bin/zsh"),
        vec![
            OsString::from("-c"),
            OsString::from("stty size; read ignored; stty size"),
        ],
    );
    #[cfg(target_os = "windows")]
    let (shell_path, args) = (
        PathBuf::from("pwsh.exe"),
        vec![
            OsString::from("-Command"),
            OsString::from(
                "$s = $Host.UI.RawUI.WindowSize; Write-Output \"$($s.Height) $($s.Width)\"; Read-Host | Out-Null; $s = $Host.UI.RawUI.WindowSize; Write-Output \"$($s.Height) $($s.Width)\"",
            ),
        ],
    );
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (shell_path, args) = (
        PathBuf::from("/bin/sh"),
        vec![
            OsString::from("-c"),
            OsString::from("stty size; read ignored; stty size"),
        ],
    );
    #[cfg(target_os = "windows")]
    let no_profile = true;
    #[cfg(not(target_os = "windows"))]
    let no_profile = false;

    let config = Config {
        shell: shell_path,
        shell_overridden: false,
        shell_args: args,
        no_profile,
        no_border: false,
        config_path: None,
    };
    let mut session = shell::spawn(&config, 80, 24).unwrap();
    let reader = session.master.try_clone_reader().unwrap();
    let mut output = PtyOutput::start(reader);
    #[cfg(target_os = "windows")]
    answer_initial_cursor_request(&mut output, &mut *session.writer, "24 80");

    let initial_size = session.master.get_size().unwrap();
    assert_eq!((initial_size.cols, initial_size.rows), (80, 24),);
    assert!(output.wait_for("24 80", SHELL_TEST_TIMEOUT).unwrap());

    session.resize(73, 19).unwrap();

    let size = session.master.get_size().unwrap();
    assert_eq!((size.cols, size.rows), (73, 19));
    #[cfg(target_os = "windows")]
    session.writer.write_all(b"\r").unwrap();
    #[cfg(not(target_os = "windows"))]
    session.writer.write_all(b"\n").unwrap();
    session.writer.flush().unwrap();
    assert!(
        output.wait_for("19 73", SHELL_TEST_TIMEOUT).unwrap(),
        "child shell did not report resized PTY dimensions"
    );
    assert_eq!(
        wait_for_child(&mut session.child, SHELL_TEST_TIMEOUT)
            .unwrap()
            .exit_code(),
        0
    );
}

#[cfg(target_os = "windows")]
fn answer_initial_cursor_request(output: &mut PtyOutput, writer: &mut dyn Write, expected: &str) {
    if output
        .wait_for_any(&["\x1b[6n", expected], SHELL_TEST_TIMEOUT)
        .unwrap()
        == Some(0)
    {
        writer.write_all(b"\x1b[1;1R").unwrap();
        writer.flush().unwrap();
    }
}

#[cfg(target_os = "windows")]
#[test]
fn windows_shell_output_flows_through_terminal_reader() {
    use framers::pty_io::{PtyState, PtyWriter};

    for (shell_path, args, no_profile) in [
        ("cmd.exe", vec!["/c", "echo FRAME_READY"], false),
        (
            "pwsh.exe",
            vec!["-Command", "Write-Output FRAME_READY"],
            true,
        ),
    ] {
        let config = Config {
            shell: shell_path.into(),
            shell_overridden: true,
            shell_args: args.into_iter().map(OsString::from).collect(),
            no_profile,
            no_border: false,
            config_path: None,
        };
        let mut session = shell::spawn(&config, 80, 24).unwrap();
        let state = PtyState::start(session.reader, 24, 80, PtyWriter::new(session.writer));
        wait_for_screen(&state, "FRAME_READY");
        assert_eq!(
            wait_for_child(&mut session.child, SHELL_TEST_TIMEOUT)
                .unwrap()
                .exit_code(),
            0
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
fn farmers_renders_and_accepts_input_for_windows_shells() {
    use framers::pty_io::{PtyState, PtyWriter};

    for (shell_path, no_profile, command) in [
        ("cmd.exe", false, "echo FRAME_RE^ADY\r"),
        ("pwsh.exe", true, "Write-Output ('FRAME_' + 'READY')\r"),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let mut args: Vec<OsString> = vec![
            "--config".into(),
            directory.path().join("config.toml").into_os_string(),
            "--shell".into(),
            shell_path.into(),
        ];
        if no_profile {
            args.push("--no-profile".into());
        }
        let config = Config {
            shell: env!("CARGO_BIN_EXE_framers").into(),
            shell_overridden: true,
            shell_args: args,
            no_profile: false,
            no_border: false,
            config_path: None,
        };
        let mut session = shell::spawn(&config, 80, 24).unwrap();
        let mut writer = PtyWriter::new(session.writer);
        let state = PtyState::start(session.reader, 24, 80, writer.clone());
        wait_for_screen(&state, ">");
        writer.write_bytes(command.as_bytes()).unwrap();
        wait_for_screen(&state, "FRAME_READY");
        writer.write_bytes(b"exit\r").unwrap();
        assert_eq!(
            wait_for_child(&mut session.child, SHELL_TEST_TIMEOUT)
                .unwrap()
                .exit_code(),
            0
        );
    }
}

#[cfg(target_os = "windows")]
fn wait_for_screen(state: &framers::pty_io::PtyState, expected: &str) {
    use framers::pty_io::PtyUpdate;

    let deadline = Instant::now() + SHELL_TEST_TIMEOUT;
    loop {
        if state.lock().unwrap().screen().contents().contains(expected) {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {expected}");
        match state.recv_update_timeout(remaining).unwrap() {
            Some(PtyUpdate::Output) => {}
            Some(PtyUpdate::Error(error)) => panic!("PTY error: {error}"),
            Some(PtyUpdate::Eof) => {
                assert!(
                    state.lock().unwrap().screen().contents().contains(expected),
                    "PTY exited before displaying {expected}"
                );
                return;
            }
            None => panic!("timed out waiting for {expected}"),
        }
    }
}

struct PtyOutput {
    updates: Receiver<io::Result<Vec<u8>>>,
    output: Vec<u8>,
}

impl PtyOutput {
    fn start(mut reader: Box<dyn Read + Send>) -> Self {
        let (sender, updates) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => {
                        let _ = sender.send(Ok(Vec::new()));
                        break;
                    }
                    Ok(count) => {
                        if sender.send(Ok(buffer[..count].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        break;
                    }
                }
            }
        });
        Self {
            updates,
            output: Vec::new(),
        }
    }

    fn wait_for(&mut self, expected: &str, timeout: Duration) -> io::Result<bool> {
        Ok(self.wait_for_any(&[expected], timeout)?.is_some())
    }

    fn wait_for_any(&mut self, expected: &[&str], timeout: Duration) -> io::Result<Option<usize>> {
        let deadline = Instant::now() + timeout;
        loop {
            let text = String::from_utf8_lossy(&self.output);
            if let Some(index) = expected.iter().position(|value| text.contains(value)) {
                return Ok(Some(index));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("timed out waiting for PTY output: {expected:?}"),
                ));
            }
            match self.updates.recv_timeout(remaining) {
                Ok(Ok(bytes)) if bytes.is_empty() => return Ok(None),
                Ok(Ok(bytes)) => self.output.extend(bytes),
                Ok(Err(error)) => return Err(error),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("timed out waiting for PTY output: {expected:?}"),
                    ));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("PTY reader stopped without reporting EOF"));
                }
            }
        }
    }
}

fn wait_for_child(
    child: &mut shell::ManagedChild,
    timeout: Duration,
) -> io::Result<portable_pty::ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            child.stop().map_err(|error| {
                io::Error::other(format!("stopping timed-out shell: {error:#}"))
            })?;
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "shell did not exit before the test deadline",
            ));
        }
        thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}

#[test]
fn pty_output_wait_is_bounded_when_output_never_arrives() {
    struct BlockingReader(Receiver<()>);

    impl Read for BlockingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    let (release, blocked) = mpsc::channel();
    let mut output = PtyOutput::start(Box::new(BlockingReader(blocked)));
    let error = output
        .wait_for("missing", Duration::from_millis(20))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);

    drop(release);
    assert!(!output.wait_for("missing", Duration::from_secs(1)).unwrap());
}

#[cfg(unix)]
#[test]
fn mouse_wheel_scrolls_output_then_forwards_history_after_menu_change() {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    struct ChildGuard(Box<dyn portable_pty::Child + Send + Sync>);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if matches!(self.0.try_wait(), Ok(None)) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let input_path = temp.path().join("input");
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 12,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_framers"));
    command.arg("--config");
    command.arg(&config_path);
    command.arg("--shell");
    command.arg("/bin/sh");
    command.arg("--no-border");
    command.arg("--");
    command.arg("-c");
    command.arg(format!(
        "stty raw -echo; i=1; while [ \"$i\" -le 30 ]; do printf 'ROW%02d\\r\\n' \"$i\"; i=$((i+1)); done; dd bs=1 count=4 of='{}' 2>/dev/null",
        input_path.to_string_lossy().replace('\'', "'\\''")
    ));
    command.env("TERM", "xterm-256color");
    let mut child = ChildGuard(pair.slave.spawn_command(command).unwrap());
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let mut writer = pair.master.take_writer().unwrap();
    let (sender, receiver) = mpsc::channel();
    let read_thread = thread::spawn(move || {
        let mut bytes = [0; 4096];
        while let Ok(count) = reader.read(&mut bytes) {
            if count == 0 || sender.send(bytes[..count].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut screen = vt100::Parser::new(
        std::num::NonZeroU16::new(12).unwrap(),
        std::num::NonZeroU16::new(80).unwrap(),
        0,
    );
    let mut wait_for = |expected: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !screen.screen().contents().contains(expected) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let bytes = receiver.recv_timeout(remaining).expect(expected);
            screen.process(&bytes);
        }
    };
    wait_for("ROW30");
    writer.write_all(b"\x1b[<64;5;5M").unwrap();
    writer.flush().unwrap();
    wait_for("ROW17");
    writer.write_all(b"x").unwrap();
    writer.flush().unwrap();
    wait_for("ROW30");
    writer.write_all(b"\x1b[<64;5;5M").unwrap();
    writer.flush().unwrap();
    wait_for("ROW17");
    writer.write_all(b"\x1b[<65;5;5M").unwrap();
    writer.flush().unwrap();
    wait_for("ROW30");

    writer.write_all(b"\x0f").unwrap();
    writer.flush().unwrap();
    wait_for("Configuration");
    for _ in 0..21 {
        writer.write_all(b"\x1b[B").unwrap();
    }
    writer.write_all(b"\x1b[Cs").unwrap();
    writer.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !config_path.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        framers::preferences::load(&config_path)
            .unwrap()
            .scroll_behavior,
        framers::preferences::ScrollBehavior::CommandHistory
    );
    writer.write_all(b"\x1b[<64;5;5M").unwrap();
    writer.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "application did not exit");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read(input_path).unwrap(), b"x\x1b[A");
    drop(writer);
    drop(pair.master);
    drop(receiver);
    read_thread.join().unwrap();
}

#[cfg(unix)]
#[test]
fn configuration_menu_changes_and_saves_from_a_real_terminal() {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    struct ChildGuard(Box<dyn portable_pty::Child + Send + Sync>);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if matches!(self.0.try_wait(), Ok(None)) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let config_path = temp.path().join("config.toml");
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 30,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_framers"));
    command.arg("--config");
    command.arg(&config_path);
    command.arg("--shell");
    command.arg("/bin/sh");
    command.env("TERM", "xterm-256color");
    let mut child = ChildGuard(pair.slave.spawn_command(command).unwrap());
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let mut writer = pair.master.take_writer().unwrap();
    let (sender, receiver) = mpsc::channel();
    let read_thread = thread::spawn(move || {
        let mut bytes = [0; 4096];
        while let Ok(count) = reader.read(&mut bytes) {
            if count == 0 || sender.send(bytes[..count].to_vec()).is_err() {
                break;
            }
        }
    });

    receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("application did not render");
    writer.write_all(b"\x0f").unwrap();
    writer.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut output = Vec::new();
    while !output
        .windows(b"Configuration".len())
        .any(|part| part == b"Configuration")
    {
        let remaining = deadline.saturating_duration_since(Instant::now());
        output.extend(
            receiver
                .recv_timeout(remaining)
                .expect("configuration menu did not open"),
        );
    }
    writer
        .write_all(b"\x1b[B\x1b[C\x1b[B\x1b[B\x1b[B\x1b[Cs")
        .unwrap();
    writer.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !config_path.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let saved = framers::preferences::load(&config_path).unwrap();
    assert_eq!(saved.border, framers::preferences::Border::Rounded);
    assert_eq!(saved.horizontal_padding, 1);
    let size_path = temp.path().join("size");
    let quoted = size_path.to_string_lossy().replace('\'', "'\\''");
    writer
        .write_all(format!("stty size > '{quoted}'\rexit\r").as_bytes())
        .unwrap();
    writer.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            assert_eq!(status.exit_code(), 0);
            break;
        }
        assert!(Instant::now() < deadline, "application did not exit");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_to_string(size_path).unwrap().trim(), "28 76");
    drop(writer);
    drop(pair.master);
    read_thread.join().unwrap();
}
