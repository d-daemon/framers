use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;

use framers::config::Config;
use framers::shell;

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
            OsString::from("-NoLogo"),
            OsString::from("-NoProfile"),
            OsString::from("-Command"),
            OsString::from("Write-Output ok"),
        ],
    );
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (shell_path, args) = (
        PathBuf::from("/bin/sh"),
        vec![OsString::from("-c"), OsString::from("printf ok")],
    );

    let config = Config {
        shell: shell_path,
        shell_overridden: false,
        shell_args: args,
        no_profile: false,
        no_border: false,
        config_path: None,
    };
    let mut session = shell::spawn(&config, 80, 24).unwrap();
    let mut output = String::new();
    session.reader.read_to_string(&mut output).unwrap();
    let status = session.child.wait().unwrap();
    assert_eq!(status.exit_code(), 0);
    assert!(output.contains("ok"));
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
            OsString::from("-NoLogo"),
            OsString::from("-NoProfile"),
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

    let config = Config {
        shell: shell_path,
        shell_overridden: false,
        shell_args: args,
        no_profile: false,
        no_border: false,
        config_path: None,
    };
    let mut session = shell::spawn(&config, 80, 24).unwrap();

    let initial_size = session.master.get_size().unwrap();
    assert_eq!((initial_size.cols, initial_size.rows), (80, 24),);
    assert!(pty_output_contains(&mut *session.reader, "24 80").unwrap());

    session.resize(73, 19).unwrap();

    let size = session.master.get_size().unwrap();
    assert_eq!((size.cols, size.rows), (73, 19));
    #[cfg(target_os = "windows")]
    session.writer.write_all(b"\r").unwrap();
    #[cfg(not(target_os = "windows"))]
    session.writer.write_all(b"\n").unwrap();
    session.writer.flush().unwrap();
    assert!(
        pty_output_contains(&mut *session.reader, "19 73").unwrap(),
        "child shell did not report resized PTY dimensions"
    );
    assert_eq!(session.child.wait().unwrap().exit_code(), 0);
}

fn pty_output_contains(reader: &mut dyn Read, expected: &str) -> std::io::Result<bool> {
    let mut line = Vec::new();
    let mut byte = [0];
    loop {
        match reader.read(&mut byte)? {
            0 => {
                return Ok(String::from_utf8_lossy(&line).contains(expected));
            }
            _ if byte[0] == b'\n' => {
                if String::from_utf8_lossy(&line).contains(expected) {
                    return Ok(true);
                }
                line.clear();
            }
            _ if byte[0] != b'\r' => line.push(byte[0]),
            _ => {}
        }
    }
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
    let mut screen = vt100::Parser::new(12, 80, 0);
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
