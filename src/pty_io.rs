use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, SyncSender, TrySendError},
};
use std::thread;
use std::time::Duration;
use std::{
    io::{self, Read, Write},
    num::NonZeroU16,
};

use crate::config::ExitChord;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use vt100::Parser;

const SCROLLBACK_LINES: usize = 10_000;

pub(crate) fn vt100_dimensions(rows: u16, cols: u16) -> (NonZeroU16, NonZeroU16) {
    (
        NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN),
        NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN),
    )
}

#[derive(Default)]
pub struct ParserCallbacks {
    title: String,
}

impl vt100::Callbacks for ParserCallbacks {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.title = String::from_utf8_lossy(title).into_owned();
    }
}

pub struct PtyState {
    parser: Arc<Mutex<Parser<ParserCallbacks>>>,
    notifications: Receiver<PtyUpdate>,
    working_directory: Arc<Mutex<Option<String>>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PtyUpdate {
    Output,
    Eof,
    Error(String),
}

impl PtyState {
    pub fn start(
        reader: Box<dyn Read + Send>,
        rows: u16,
        cols: u16,
        mut writer: PtyWriter,
    ) -> Self {
        let (rows, cols) = vt100_dimensions(rows, cols);
        let parser = Arc::new(Mutex::new(Parser::new_with_callbacks(
            rows,
            cols,
            SCROLLBACK_LINES,
            ParserCallbacks::default(),
        )));
        let (sender, notifications) = mpsc::sync_channel(2);
        let thread_parser = Arc::clone(&parser);
        let working_directory = Arc::new(Mutex::new(None));
        let thread_working_directory = Arc::clone(&working_directory);
        thread::spawn(move || {
            let mut reader = reader;
            let mut buffer = [0; 8192];
            let mut cursor_position_sequences = CursorPositionSequences::default();
            let mut directory_sequences = DirectorySequences::default();
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => {
                        send_terminal_update(&sender, PtyUpdate::Eof);
                        break;
                    }
                    Ok(count) => {
                        if let Some(directory) = directory_sequences.process(&buffer[..count]) {
                            match thread_working_directory.lock() {
                                Ok(mut current) => *current = Some(directory),
                                Err(error) => {
                                    send_terminal_update(
                                        &sender,
                                        PtyUpdate::Error(format!(
                                            "working directory mutex was poisoned: {error}"
                                        )),
                                    );
                                    break;
                                }
                            }
                        }
                        let actions = cursor_position_sequences.normalize(&mut buffer[..count]);
                        let mut cursor_reports = Vec::new();
                        match thread_parser.lock() {
                            Ok(mut parser) => {
                                let mut start = 0;
                                for (end, action) in actions {
                                    parser.process(&buffer[start..=end]);
                                    match action {
                                        SequenceAction::PreviousLine => parser.process(b"\r"),
                                        SequenceAction::CursorReport => {
                                            cursor_reports.push(parser.screen().cursor_position());
                                        }
                                    }
                                    start = end + 1;
                                }
                                parser.process(&buffer[start..count]);
                            }
                            Err(error) => {
                                send_terminal_update(
                                    &sender,
                                    PtyUpdate::Error(format!(
                                        "PTY parser mutex was poisoned: {error}"
                                    )),
                                );
                                break;
                            }
                        }
                        for (row, col) in cursor_reports {
                            // ConPTY can wait for this response before the shell produces output.
                            let response =
                                format!("\x1b[{};{}R", u32::from(row) + 1, u32::from(col) + 1);
                            if let Err(error) = writer.write_bytes(response.as_bytes()) {
                                send_terminal_update(
                                    &sender,
                                    PtyUpdate::Error(format!(
                                        "writing cursor position response: {error}"
                                    )),
                                );
                                return;
                            }
                        }
                        coalesce_output(&sender);
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        send_terminal_update(&sender, PtyUpdate::Error(error.to_string()));
                        break;
                    }
                }
            }
        });
        Self {
            parser,
            notifications,
            working_directory,
        }
    }

    pub fn try_recv_update(&self) -> Option<PtyUpdate> {
        let mut update = None;
        loop {
            match self.notifications.try_recv() {
                Ok(next) => update = Some(next),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        update
    }

    /// Waits for the next PTY notification.
    ///
    /// # Errors
    ///
    /// Returns an error if the reader thread exits without sending a terminal update.
    pub fn recv_update(&self) -> io::Result<PtyUpdate> {
        self.notifications.recv().map_err(|error| {
            io::Error::other(format!("PTY reader notification channel closed: {error}"))
        })
    }

    /// Waits up to `timeout` for the next PTY notification.
    ///
    /// # Errors
    ///
    /// Returns an error if the reader thread exits without sending a terminal update.
    pub fn recv_update_timeout(&self, timeout: Duration) -> io::Result<Option<PtyUpdate>> {
        match self.notifications.recv_timeout(timeout) {
            Ok(update) => Ok(Some(update)),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(io::Error::other("PTY reader notification channel closed"))
            }
        }
    }

    pub fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, Parser<ParserCallbacks>>> {
        self.parser
            .lock()
            .map_err(|error| io::Error::other(format!("PTY parser mutex was poisoned: {error}")))
    }

    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        let (rows, cols) = vt100_dimensions(rows, cols);
        self.lock()?.set_size(rows, cols);
        Ok(())
    }

    pub fn alternate_screen(&self) -> io::Result<bool> {
        Ok(self.lock()?.screen().alternate_screen())
    }

    pub fn working_directory(&self) -> io::Result<Option<String>> {
        self.working_directory
            .lock()
            .map(|directory| directory.clone())
            .map_err(|error| {
                io::Error::other(format!("working directory mutex was poisoned: {error}"))
            })
    }
}

#[derive(Default)]
struct DirectorySequences {
    state: u8,
    bytes: Vec<u8>,
}

impl DirectorySequences {
    fn process(&mut self, input: &[u8]) -> Option<String> {
        let mut directory = None;
        for &byte in input {
            match (self.state, byte) {
                (0, 0x1b) => self.state = 1,
                (1, b']') => {
                    self.bytes.clear();
                    self.state = 2;
                }
                (1, 0x1b) => {}
                (1, _) => self.state = 0,
                (2, 0x07) | (3, b'\\') => {
                    if let Some(value) = parse_directory_osc(&self.bytes) {
                        directory = Some(value);
                    }
                    self.state = 0;
                }
                (2, 0x1b) => self.state = 3,
                (3, _) => {
                    self.bytes.clear();
                    self.state = 0;
                }
                (2, _) if self.bytes.len() < 4096 => self.bytes.push(byte),
                (2, _) => {
                    self.bytes.clear();
                    self.state = 0;
                }
                _ => {}
            }
        }
        directory
    }
}

fn parse_directory_osc(bytes: &[u8]) -> Option<String> {
    let url = bytes.strip_prefix(b"7;file://")?;
    let start = url.iter().position(|byte| *byte == b'/')?;
    let path = &url[start..];
    let mut decoded = Vec::with_capacity(path.len());
    let mut index = 0;
    while index < path.len() {
        if path[index] == b'%' {
            let hex = std::str::from_utf8(path.get(index + 1..index + 3)?).ok()?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(path[index]);
            index += 1;
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod directory_tests {
    use super::*;

    #[test]
    fn tracks_split_osc7_sequences_and_decodes_paths() {
        let mut sequences = DirectorySequences::default();
        assert_eq!(sequences.process(b"\x1b]7;file://host/tmp/hello%2"), None);
        assert_eq!(sequences.process(b"0world\x1b"), None);
        assert_eq!(sequences.process(b"\\"), Some("/tmp/hello world".into()));
        assert_eq!(sequences.process(b"\x1b]7;file:///bad%xx\x07"), None);
        assert_eq!(
            sequences.process(b"\x1b]7;file:///next\x07"),
            Some("/next".into())
        );
    }
}

#[derive(Default)]
enum SequenceState {
    #[default]
    Ground,
    Escape,
    EscapeIntermediate,
    Csi {
        position: bool,
        single: bool,
        report: Option<u16>,
    },
    String {
        osc: bool,
    },
}

#[derive(Default)]
struct CursorPositionSequences(SequenceState);

enum SequenceAction {
    PreviousLine,
    CursorReport,
}

impl CursorPositionSequences {
    fn normalize(&mut self, data: &mut [u8]) -> Vec<(usize, SequenceAction)> {
        use SequenceState::{Csi, Escape, EscapeIntermediate, Ground, String};

        let mut actions = Vec::new();
        for (index, byte) in data.iter_mut().enumerate() {
            self.0 = match (&self.0, *byte) {
                (_, 0x1b) => Escape,
                (_, 0x18 | 0x1a) => Ground,
                (String { osc: true }, 0x07) => Ground,
                (String { osc: false }, 0x9c) => Ground,
                (String { osc }, _) => String { osc: *osc },
                (Escape, b'[') => Csi {
                    position: true,
                    single: true,
                    report: Some(0),
                },
                (Escape, b']') => String { osc: true },
                (Escape, b'P' | b'X' | b'^' | b'_') => String { osc: false },
                (Escape | EscapeIntermediate, 0x20..=0x2f) => EscapeIntermediate,
                (Escape, 0x00..=0x1f | 0x7f..=0xff) => Escape,
                (EscapeIntermediate, 0x00..=0x1f | 0x7f..=0xff) => EscapeIntermediate,
                (
                    Csi {
                        position,
                        single,
                        report,
                    },
                    digit @ b'0'..=b'9',
                ) => Csi {
                    position: *position,
                    single: *single,
                    report: report.and_then(|number| {
                        number.checked_mul(10)?.checked_add(u16::from(digit - b'0'))
                    }),
                },
                (
                    Csi {
                        position,
                        single,
                        report,
                    },
                    0x00..=0x1f | 0x7f..=0xff,
                ) => Csi {
                    position: *position,
                    single: *single,
                    report: *report,
                },
                (Csi { position, .. }, b';') => Csi {
                    position: *position,
                    single: false,
                    report: None,
                },
                (Csi { .. }, 0x20..=0x3f) => Csi {
                    position: false,
                    single: false,
                    report: None,
                },
                (
                    Csi {
                        report: Some(6), ..
                    },
                    b'n',
                ) => {
                    actions.push((index, SequenceAction::CursorReport));
                    Ground
                }
                (Csi { position: true, .. }, b'f') => {
                    // HVP and CUP are equivalent; vt100 0.15 implements only CUP.
                    *byte = b'H';
                    Ground
                }
                (
                    Csi {
                        position: true,
                        single: true,
                        ..
                    },
                    b'F',
                ) => {
                    // CNL's upward counterpart is CUU followed by carriage return.
                    *byte = b'A';
                    actions.push((index, SequenceAction::PreviousLine));
                    Ground
                }
                (Ground | Escape | EscapeIntermediate | Csi { .. }, _) => Ground,
            };
        }
        actions
    }
}

fn coalesce_output(sender: &SyncSender<PtyUpdate>) {
    match sender.try_send(PtyUpdate::Output) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {} // A queued output notification already schedules redraw.
        Err(TrySendError::Disconnected(_)) => {} // The UI has shut down.
    }
}

fn send_terminal_update(sender: &SyncSender<PtyUpdate>, update: PtyUpdate) {
    // The channel holds at most one coalesced output update, leaving room for terminal state.
    // If the receiver is gone, the application has already shut down.
    let _ = sender.send(update);
}

#[derive(Clone)]
pub struct PtyWriter {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl PtyWriter {
    pub fn new(writer: Box<dyn Write + Send>) -> Self {
        Self {
            writer: Arc::new(Mutex::new(writer)),
        }
    }

    pub fn write_bytes(&mut self, data: &[u8]) -> io::Result<()> {
        let mut writer = self
            .writer
            .lock()
            .map_err(|error| io::Error::other(format!("PTY writer mutex was poisoned: {error}")))?;
        writer.write_all(data)?;
        writer.flush()
    }

    pub fn send_key(&mut self, key: KeyEvent) -> io::Result<()> {
        let mut writer = self
            .writer
            .lock()
            .map_err(|error| io::Error::other(format!("PTY writer mutex was poisoned: {error}")))?;
        send_key(&mut **writer, key)
    }
}

pub fn start_reader(mut reader: Box<dyn Read + Send>) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = [0; 8192];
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
    receiver
}

pub fn send_key(writer: &mut dyn Write, key: KeyEvent) -> io::Result<()> {
    if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
        return Ok(());
    }

    if let Some(bytes) = encode_key(key) {
        writer.write_all(&bytes)?;
        writer.flush()?;
    }
    Ok(())
}

pub fn is_exit_key(key: KeyEvent, chord: &ExitChord) -> bool {
    key.code == chord.code && key.modifiers.contains(chord.modifiers)
}

pub fn encode_key(key: KeyEvent) -> Option<Vec<u8>> {
    let modifiers = key.modifiers;
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    let alt = modifiers.contains(KeyModifiers::ALT);
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    let modifier_parameter = 1 + u8::from(shift) + (u8::from(alt) * 2) + (u8::from(ctrl) * 4);

    let mut bytes = match key.code {
        KeyCode::Char(ch) if ctrl => {
            let ch = ch.to_ascii_uppercase();
            if ('@'..='_').contains(&ch) {
                let control = vec![(ch as u8) & 0x1f];
                if alt {
                    let mut bytes = vec![0x1b];
                    bytes.extend(control);
                    bytes
                } else {
                    control
                }
            } else if ch == ' ' {
                vec![0]
            } else {
                return None;
            }
        }
        KeyCode::Char(ch) => ch.to_string().into_bytes(),
        KeyCode::Enter => vec![b'\r'],
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Tab if shift => b"\x1b[Z".to_vec(),
        KeyCode::Tab => vec![b'\t'],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => cursor_key(b'A', modifier_parameter),
        KeyCode::Down => cursor_key(b'B', modifier_parameter),
        KeyCode::Right => cursor_key(b'C', modifier_parameter),
        KeyCode::Left => cursor_key(b'D', modifier_parameter),
        KeyCode::Home => tilde_or_cursor_key(b'H', modifier_parameter),
        KeyCode::End => tilde_or_cursor_key(b'F', modifier_parameter),
        KeyCode::Insert => tilde_key(2, modifier_parameter),
        KeyCode::Delete => tilde_key(3, modifier_parameter),
        KeyCode::PageUp => tilde_key(5, modifier_parameter),
        KeyCode::PageDown => tilde_key(6, modifier_parameter),
        KeyCode::F(1) => function_key(b'P', modifier_parameter),
        KeyCode::F(2) => function_key(b'Q', modifier_parameter),
        KeyCode::F(3) => function_key(b'R', modifier_parameter),
        KeyCode::F(4) => function_key(b'S', modifier_parameter),
        KeyCode::F(5) => tilde_key(15, modifier_parameter),
        KeyCode::F(6) => tilde_key(17, modifier_parameter),
        KeyCode::F(7) => tilde_key(18, modifier_parameter),
        KeyCode::F(8) => tilde_key(19, modifier_parameter),
        KeyCode::F(9) => tilde_key(20, modifier_parameter),
        KeyCode::F(10) => tilde_key(21, modifier_parameter),
        KeyCode::F(11) => tilde_key(23, modifier_parameter),
        KeyCode::F(12) => tilde_key(24, modifier_parameter),
        _ => return None,
    };

    if alt && !ctrl && !matches!(key.code, KeyCode::Esc | KeyCode::Tab) {
        bytes.insert(0, 0x1b);
    }
    Some(bytes)
}

fn cursor_key(final_byte: u8, modifier: u8) -> Vec<u8> {
    if modifier == 1 {
        vec![0x1b, b'[', final_byte]
    } else {
        format!("\x1b[1;{modifier}{}", final_byte as char).into_bytes()
    }
}

fn tilde_or_cursor_key(final_byte: u8, modifier: u8) -> Vec<u8> {
    if modifier == 1 {
        vec![0x1b, b'[', final_byte]
    } else {
        format!("\x1b[1;{modifier}{}", final_byte as char).into_bytes()
    }
}

fn tilde_key(number: u8, modifier: u8) -> Vec<u8> {
    if modifier == 1 {
        format!("\x1b[{number}~").into_bytes()
    } else {
        format!("\x1b[{number};{modifier}~").into_bytes()
    }
}

fn function_key(final_byte: u8, modifier: u8) -> Vec<u8> {
    if modifier == 1 {
        vec![0x1b, b'O', final_byte]
    } else {
        format!("\x1b[1;{modifier}{}", final_byte as char).into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEventState, KeyModifiers};
    use std::sync::{Arc, Mutex};

    struct SharedWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            match self.0.lock() {
                Ok(mut output) => output.extend_from_slice(data),
                Err(error) => {
                    return Err(io::Error::other(format!(
                        "shared writer mutex poisoned: {error}"
                    )));
                }
            }
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    fn new_parser(rows: u16, cols: u16, scrollback: usize) -> vt100::Parser {
        let (rows, cols) = vt100_dimensions(rows, cols);
        vt100::Parser::new(rows, cols, scrollback)
    }

    fn sink_writer() -> PtyWriter {
        PtyWriter::new(Box::new(io::sink()))
    }

    #[test]
    fn encodes_control_c_and_modified_arrows() {
        assert_eq!(
            encode_key(key(KeyCode::Char('c'), KeyModifiers::CONTROL)).unwrap(),
            vec![0x03]
        );
        assert_eq!(
            encode_key(key(KeyCode::Up, KeyModifiers::CONTROL)).unwrap(),
            b"\x1b[1;5A"
        );
        assert_eq!(
            encode_key(key(KeyCode::F(1), KeyModifiers::CONTROL)).unwrap(),
            b"\x1b[1;5P"
        );
    }

    #[test]
    fn reserves_control_backslash_for_wrapper_exit() {
        let chord = ExitChord::default();
        assert!(is_exit_key(
            key(KeyCode::Char('\\'), KeyModifiers::CONTROL),
            &chord
        ));
        assert!(!is_exit_key(
            key(KeyCode::Char('\\'), KeyModifiers::NONE),
            &chord
        ));
    }

    #[test]
    fn ignores_key_release_events() {
        let mut output = Vec::new();
        let release = KeyEvent {
            kind: KeyEventKind::Release,
            ..key(KeyCode::Char('a'), KeyModifiers::NONE)
        };
        send_key(&mut output, release).unwrap();
        assert!(output.is_empty());
    }

    #[test]
    fn encodes_ascii_ctrl_d_and_alt_combinations() {
        assert_eq!(
            encode_key(key(KeyCode::Char('d'), KeyModifiers::CONTROL)).unwrap(),
            vec![0x04]
        );
        assert_eq!(
            encode_key(key(KeyCode::Char('x'), KeyModifiers::ALT)).unwrap(),
            b"\x1bx"
        );
        assert_eq!(
            encode_key(key(
                KeyCode::Char('d'),
                KeyModifiers::CONTROL.union(KeyModifiers::ALT)
            ))
            .unwrap(),
            b"\x1b\x04"
        );
    }

    #[test]
    fn parser_handles_split_utf8_alternate_screen_and_colors() {
        let mut parser = new_parser(24, 80, 100);
        parser.process("中".as_bytes());
        parser.process(b"\x1b[?1049h");
        assert!(parser.screen().alternate_screen());
        parser.process(b"\x1b[38;2;1;2;3mRGB");
        parser.process(b"\x1b[?1049l");
        assert!(!parser.screen().alternate_screen());

        let mut parser = new_parser(24, 80, 100);
        let bytes = "😀".as_bytes();
        parser.process(&bytes[..1]);
        parser.process(&bytes[1..]);
        assert!(
            parser
                .screen()
                .cell(0, 0)
                .is_some_and(|cell| cell.is_wide())
        );
    }

    #[test]
    fn parser_tracks_indexed_truecolor_and_plain_styles() {
        let mut parser = new_parser(24, 80, 100);
        parser.process(b"\x1b[31mred\x1b[38;5;42mindexed\x1b[38;2;12;34;56mRGB\x1b[0mplain");
        assert_eq!(
            parser.screen().cell(0, 0).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
        let indexed = parser.screen().cell(0, 4).unwrap();
        assert_eq!(indexed.fgcolor(), vt100::Color::Idx(42));
        let rgb = parser.screen().cell(0, 12).unwrap();
        assert_eq!(rgb.fgcolor(), vt100::Color::Rgb(12, 34, 56));
    }

    #[test]
    fn pty_state_feeds_fragmented_output_and_resizes() {
        use std::io::Cursor;
        let state = PtyState::start(
            Box::new(Cursor::new("hel".as_bytes().to_vec())),
            24,
            80,
            sink_writer(),
        );
        thread::sleep(Duration::from_millis(20));
        state.resize(10, 40).unwrap();
        let parser = state.lock().unwrap();
        let (rows, cols) = parser.screen().size();
        assert_eq!((rows.get(), cols.get()), (10, 40));
    }

    #[test]
    fn pty_reader_answers_fragmented_cursor_queries_at_the_requested_positions() {
        struct OneByteReader(std::io::Cursor<Vec<u8>>);
        impl Read for OneByteReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.0.read(&mut buffer[..1])
            }
        }

        let input = b"\x1b[?6n\x1b[16n\x1b[2;3H\x1b[6nX\x1b[6n";
        for fragmented in [false, true] {
            let output = Arc::new(Mutex::new(Vec::new()));
            let writer = PtyWriter::new(Box::new(SharedWriter(Arc::clone(&output))));
            let reader: Box<dyn Read + Send> = if fragmented {
                Box::new(OneByteReader(std::io::Cursor::new(input.to_vec())))
            } else {
                Box::new(std::io::Cursor::new(input.to_vec()))
            };
            let state = PtyState::start(reader, 5, 20, writer);
            while state.recv_update().unwrap() != PtyUpdate::Eof {}

            assert_eq!(&*output.lock().unwrap(), b"\x1b[2;3R\x1b[2;4R");
            assert_eq!(
                state
                    .lock()
                    .unwrap()
                    .screen()
                    .cell(1, 2)
                    .unwrap()
                    .contents(),
                "X"
            );
        }
    }

    #[test]
    fn cursor_response_write_errors_are_reported() {
        struct FailingWriter;
        impl Write for FailingWriter {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("write failed"))
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let state = PtyState::start(
            Box::new(std::io::Cursor::new(b"\x1b[6n".to_vec())),
            5,
            20,
            PtyWriter::new(Box::new(FailingWriter)),
        );
        assert_eq!(
            state.recv_update().unwrap(),
            PtyUpdate::Error("writing cursor position response: write failed".to_owned())
        );
    }

    #[test]
    fn pty_reader_positions_fullscreen_content_with_fragmented_hvp_sequences() {
        struct OneByteReader(std::io::Cursor<Vec<u8>>);
        impl Read for OneByteReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.0.read(&mut buffer[..1])
            }
        }

        let bytes =
            b"\x1b[?1049h\x1b]2;status\x07\x1b[1;1fTOP\x1b[3;5fPANEL\x1b[5;1fBOTTOM".to_vec();
        let state = PtyState::start(
            Box::new(OneByteReader(std::io::Cursor::new(bytes))),
            5,
            20,
            sink_writer(),
        );
        while state.recv_update().unwrap() != PtyUpdate::Eof {}

        let parser = state.lock().unwrap();
        let screen = parser.screen();
        assert!(screen.alternate_screen());
        assert_eq!(parser.callbacks().title, "status");
        assert_eq!(screen.cell(0, 0).unwrap().contents(), "T");
        assert_eq!(screen.cell(2, 4).unwrap().contents(), "P");
        assert_eq!(screen.cell(4, 0).unwrap().contents(), "B");
        assert_eq!(screen.cursor_position(), (4, 6));

        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 5)).unwrap();
        terminal
            .draw(|frame| crate::ui::render(frame, screen, &crate::config::AppConfig::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "T");
        assert_eq!(buffer[(4, 2)].symbol(), "P");
        assert_eq!(buffer[(0, 4)].symbol(), "B");
    }

    #[test]
    fn homebrew_progress_redraws_multiple_rows_in_place() {
        struct OneByteReader(std::io::Cursor<Vec<u8>>);
        impl Read for OneByteReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.0.read(&mut buffer[..1])
            }
        }

        let bytes = b"Downloading:\r\n\
            \r- alpha 10%\x1b[K\n\r- beta 20%\x1b[K\n\r- gamma 30%\x1b[K\x1b[2F\
            \r- alpha 90%\x1b[K\n\r- beta 80%\x1b[K\n\r- gamma 70%\x1b[K\x1b[2F"
            .to_vec();
        let state = PtyState::start(
            Box::new(OneByteReader(std::io::Cursor::new(bytes))),
            8,
            40,
            sink_writer(),
        );
        while state.recv_update().unwrap() != PtyUpdate::Eof {}

        let parser = state.lock().unwrap();
        let screen = parser.screen();
        let rows: Vec<_> = screen.rows(0, 40).collect();
        assert_eq!(
            &rows[..5],
            &[
                "Downloading:",
                "- alpha 90%",
                "- beta 80%",
                "- gamma 70%",
                ""
            ]
        );
        assert_eq!(screen.cursor_position(), (1, 0));

        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(42, 10)).unwrap();
        terminal
            .draw(|frame| crate::ui::render(frame, screen, &crate::config::AppConfig::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(9, 2)].symbol(), "9");
        assert_eq!(buffer[(8, 3)].symbol(), "8");
        assert_eq!(buffer[(9, 4)].symbol(), "7");
        assert_eq!(buffer[(1, 5)].symbol(), " ");
    }

    #[test]
    fn cursor_previous_line_defaults_to_one_and_resets_column() {
        let state = PtyState::start(
            Box::new(std::io::Cursor::new(
                b"first\r\nsecond\x1b[0FX\x1b[1F\x1b[3GZ".to_vec(),
            )),
            4,
            20,
            sink_writer(),
        );
        while state.recv_update().unwrap() != PtyUpdate::Eof {}

        let parser = state.lock().unwrap();
        let rows: Vec<_> = parser.screen().rows(0, 20).collect();
        assert_eq!(&rows[..2], &["XiZst", "second"]);
        assert_eq!(parser.screen().cursor_position(), (0, 3));
    }

    #[test]
    fn cursor_previous_line_normalizes_only_unqualified_single_parameter_sequences() {
        let mut bytes = b"\x1b]2;literal [2F\x07\x1b[2;3F\x1b[?2F\x1b[F\x1b[3F".to_vec();
        let offsets = CursorPositionSequences::default().normalize(&mut bytes);

        assert_eq!(
            bytes,
            b"\x1b]2;literal [2F\x07\x1b[2;3F\x1b[?2F\x1b[A\x1b[3A"
        );
        assert_eq!(offsets.len(), 2);
        assert!(offsets.iter().all(|(offset, _)| bytes[*offset] == b'A'));
    }

    #[test]
    fn hvp_normalization_does_not_change_control_string_content() {
        let mut normalizer = CursorPositionSequences::default();
        let mut bytes = b"\x1b]2;literal [2;3f title\x1b\\\x1b[2;3fX".to_vec();
        let original = bytes.clone();

        for byte in bytes.chunks_mut(1) {
            normalizer.normalize(byte);
        }

        let sequence_start = original.len() - b"\x1b[2;3fX".len();
        assert_eq!(&bytes[..sequence_start], &original[..sequence_start]);
        assert_eq!(&bytes[sequence_start..], b"\x1b[2;3HX");
    }

    #[test]
    fn hvp_after_an_interrupted_control_string_is_normalized() {
        let mut bytes = b"\x1b]2;interrupted\x1b[2;3fX".to_vec();
        CursorPositionSequences::default().normalize(&mut bytes);

        assert!(bytes.ends_with(b"\x1b[2;3HX"));
    }

    #[test]
    fn terminal_reader_error_is_preserved_behind_queued_output() {
        struct OutputThenError(bool);

        impl Read for OutputThenError {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                if !self.0 {
                    self.0 = true;
                    buffer[..5].copy_from_slice(b"ready");
                    Ok(5)
                } else {
                    Err(io::Error::other("reader failed"))
                }
            }
        }

        let state = PtyState::start(Box::new(OutputThenError(false)), 24, 80, sink_writer());

        let first = state.recv_update().unwrap();
        let second = state.recv_update().unwrap();

        assert_eq!(first, PtyUpdate::Output);
        assert_eq!(second, PtyUpdate::Error("reader failed".to_owned()));
        assert_eq!(
            state
                .lock()
                .unwrap()
                .screen()
                .cell(0, 0)
                .unwrap()
                .contents(),
            "r"
        );
    }

    #[test]
    fn terminal_update_is_not_dropped_when_output_notification_is_queued() {
        let (sender, receiver) = mpsc::sync_channel(2);
        coalesce_output(&sender);
        send_terminal_update(&sender, PtyUpdate::Eof);

        assert_eq!(receiver.try_recv().unwrap(), PtyUpdate::Output);
        assert_eq!(receiver.try_recv().unwrap(), PtyUpdate::Eof);
    }

    #[test]
    fn writer_forwards_key_bytes() {
        let output = Arc::new(Mutex::new(Vec::new()));
        let mut writer = PtyWriter::new(Box::new(SharedWriter(Arc::clone(&output))));
        writer
            .send_key(key(KeyCode::Char('d'), KeyModifiers::CONTROL))
            .unwrap();
        drop(writer);
        assert_eq!(*output.lock().unwrap(), vec![0x04]);
    }
}
