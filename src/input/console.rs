//! The armed console: `CONIN$`, mode arm and bit-exact restore, one record queue for keys and
//! resize, ESC-sequence peeking (`Input.ps1`).

use std::io::Write as _;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Console::{KEY_EVENT, WINDOW_BUFFER_SIZE_EVENT};

use super::{AfterEsc, ESC_WAIT_MS, EscSource, Event, KeyPress, VtOutcome, after_esc, key_from_record};
use crate::sys::{self, Handle, RawRecord};

const ENABLE_PROCESSED_INPUT: u32 = 0x0001;
const ENABLE_WINDOW_INPUT: u32 = 0x0008;

/// The arm: the original mode plus window input, minus processed input (Ctrl+C becomes a key).
/// `QuickEdit` stays as the terminal had it.
pub fn armed_mode(original: u32) -> u32 {
    (original | ENABLE_WINDOW_INPUT) & !ENABLE_PROCESSED_INPUT
}

/// `CLAUDE_AUTO_INPUT_TRACE=1`: every raw record, buffered, flushed only while idle.
#[derive(Debug, Default)]
struct Trace {
    path: Option<std::path::PathBuf>,
    buf: Vec<String>,
    count: usize,
}

const TRACE_MAX: usize = 20_000;

impl Trace {
    fn add(&mut self, line: String) {
        if self.path.is_none() || self.count >= TRACE_MAX {
            return;
        }
        self.buf.push(line);
        self.count += 1;
        if self.count >= TRACE_MAX {
            self.buf.push("-- trace cap reached --".into());
        }
        if self.buf.len() >= 256 {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let Some(p) = &self.path else { return };
        if self.buf.is_empty() {
            return;
        }
        let mut text = self.buf.join("\r\n");
        text.push_str("\r\n");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p)
            && f.write_all(text.as_bytes()).is_err()
        {
            // Fail-open: a trace that cannot be written is not worth a broken menu.
        }
        self.buf.clear();
    }
}

/// The armed console input. Dropping it restores the mode.
#[derive(Debug)]
pub struct ConsoleInput {
    handle: Handle,
    original_mode: u32,
    closed: bool,
    epoch: Instant,
    last_record_ms: Option<u64>,
    trace: Trace,
}

impl ConsoleInput {
    /// Arms the console. `None` means no console here: the caller keeps its keyboard-free path.
    pub fn open(trace_dir: Option<std::path::PathBuf>) -> Option<Self> {
        let handle = Handle::open_console("CONIN$")?;
        let original = sys::console_mode(&handle)?;
        if !sys::set_console_mode(&handle, armed_mode(original)) {
            return None;
        }
        Some(Self {
            handle,
            original_mode: original,
            closed: false,
            epoch: Instant::now(),
            last_record_ms: None,
            trace: Trace {
                path: trace_dir,
                ..Trace::default()
            },
        })
    }

    /// Restores the mode and verifies it came back bit-exact. Idempotent; closed only on success.
    pub fn close(&mut self) -> bool {
        if self.closed {
            return true;
        }
        self.trace.flush();
        let ok = sys::set_console_mode(&self.handle, self.original_mode) && sys::console_mode(&self.handle) == Some(self.original_mode);
        if ok {
            self.closed = true;
        } else {
            crate::out::err_line("claude-auto: the console mode could not be restored; QuickEdit may still be off in this terminal");
        }
        ok
    }

    /// What `open` was called with, to re-arm after a cooked-mode read.
    pub fn reopen_params(&self) -> Option<std::path::PathBuf> {
        self.trace.path.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Milliseconds (monotonic) at which the terminal delivered the last record.
    pub fn last_record_ms(&self) -> Option<u64> {
        self.last_record_ms
    }

    /// One non-blocking look at the queue depth; never consumes.
    pub fn pending(&self) -> bool {
        !self.closed && sys::pending_events(&self.handle) > 0
    }

    /// Drops everything queued while a child owned the screen.
    pub fn flush(&self) -> bool {
        !self.closed && sys::flush_input(&self.handle)
    }

    pub fn flush_trace(&mut self) {
        self.trace.flush();
    }

    fn read_raw(&mut self, timeout_ms: u32) -> Option<RawRecord> {
        if !sys::wait_signalled(&self.handle, timeout_ms) {
            return None;
        }
        let rec = sys::read_record(&self.handle)?;
        if self.trace.path.is_some() {
            self.trace.add(format_record(&rec));
        }
        self.last_record_ms = u64::try_from(self.epoch.elapsed().as_millis()).ok();
        Some(rec)
    }

    fn key_down_char(rec: &RawRecord) -> Option<u16> {
        if u32::from(rec.EventType) != KEY_EVENT {
            return None;
        }
        let (down, _, ch, _) = sys::key_fields(rec);
        down.then_some(ch)
    }

    /// The char of the next pending key-down, polling ~`timeout_ms` (a sequence can arrive byte by
    /// byte). Peeks sixteen records and skips releases, so the ESC's own key-up hides nothing.
    fn peek_key_char(&self, timeout_ms: u64) -> Option<u16> {
        let start = Instant::now();
        loop {
            if let Some(c) = sys::peek_records(&self.handle, 16).iter().find_map(Self::key_down_char) {
                return Some(c);
            }
            if start.elapsed() >= Duration::from_millis(timeout_ms) {
                return None;
            }
            // Sleep, not a wait on the handle: the ESC's own key-up keeps it signalled, so a wait
            // would return at once and the loop would spin a core for the whole timeout.
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// `Read-ClaudeInputEvent`: one event within `timeout_ms`, or `None`.
    pub fn read_event(&mut self, timeout_ms: u32) -> Option<Event> {
        if self.closed {
            return None;
        }
        let rec = self.read_raw(timeout_ms)?;
        let t = u32::from(rec.EventType);
        if t == KEY_EVENT {
            let (down, code, ch, cks) = sys::key_fields(&rec);
            if down && ch == 27 {
                let wait = ESC_WAIT_MS;
                match after_esc(self, wait) {
                    AfterEsc::Sequence(VtOutcome::Swallow) => return None,
                    AfterEsc::Sequence(VtOutcome::Key(k)) => return Some(Event::Key(k)),
                    AfterEsc::Alone if self.trace.path.is_some() => {
                        let at = self.epoch.elapsed().as_millis();
                        self.trace
                            .add(format!("ESC alone at {at} ms: no key-down within {wait} ms, Escape"));
                    }
                    AfterEsc::Alone | AfterEsc::Followed => {}
                }
            }
            return key_from_record(down, code, ch, cks).map(Event::Key);
        }
        if t == WINDOW_BUFFER_SIZE_EVENT {
            return Some(Event::Resize);
        }
        None
    }
}

impl EscSource for ConsoleInput {
    fn peek_down(&mut self, timeout_ms: u64) -> Option<u16> {
        self.peek_key_char(timeout_ms)
    }

    /// Reads past releases (the queue interleaves them), at most sixteen records.
    fn take_down(&mut self, timeout_ms: u32) -> Option<u16> {
        for _ in 0..16 {
            let rec = self.read_raw(timeout_ms)?;
            if let Some(c) = Self::key_down_char(&rec) {
                return Some(c);
            }
        }
        None
    }
}

impl Drop for ConsoleInput {
    fn drop(&mut self) {
        self.close();
    }
}

/// One greppable trace line per record.
fn format_record(rec: &RawRecord) -> String {
    let t = u32::from(rec.EventType);
    if t == KEY_EVENT {
        let (down, code, ch, cks) = sys::key_fields(rec);
        let glyph = match ch {
            33..=126 => char::from_u32(u32::from(ch)).map_or_else(|| ".".into(), String::from),
            27 => "ESC".into(),
            32 => "SP".into(),
            _ => ".".into(),
        };
        return format!("KEY down={} vk={code:<3} ch=U+{ch:04X} [{glyph}] cks=0x{cks:04X}", i32::from(down));
    }
    if t == WINDOW_BUFFER_SIZE_EVENT {
        let (cols, rows) = sys::size_fields(rec);
        return format!("SIZE {cols}x{rows}");
    }
    format!("OTHER type={t}")
}

/// Keeps the decoded key type reachable for callers that only import this module.
pub type Key = KeyPress;

#[cfg(test)]
mod tests {
    use super::*;

    const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;

    #[test]
    fn arm_adds_window_input_drops_processed_input_and_keeps_the_rest() {
        let original = 0x01F7;
        let armed = armed_mode(original);
        assert_eq!(armed & ENABLE_PROCESSED_INPUT, 0, "Ctrl+C becomes a key");
        assert_ne!(armed & ENABLE_WINDOW_INPUT, 0, "resize events arrive");
        assert_ne!(armed & ENABLE_QUICK_EDIT_MODE, 0, "QuickEdit stays as the terminal had it");
        assert_eq!(armed & 0x0100, 0x0100, "unrelated bits survive");
        assert_eq!(armed_mode(0), ENABLE_WINDOW_INPUT);
    }
}
