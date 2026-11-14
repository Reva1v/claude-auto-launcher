//! Input events and their pure decoding (`Input.ps1`): keys, VT cursor keys, and hotkeys on any
//! keyboard layout.

pub mod console;

/// Virtual-key codes (the values of .NET `ConsoleKey`).
pub mod vk {
    pub const BACKSPACE: u16 = 8;
    pub const TAB: u16 = 9;
    pub const ENTER: u16 = 13;
    pub const SHIFT: u16 = 16;
    pub const CONTROL: u16 = 17;
    pub const MENU: u16 = 18;
    pub const ESCAPE: u16 = 27;
    pub const SPACE: u16 = 32;
    pub const PAGE_UP: u16 = 33;
    pub const PAGE_DOWN: u16 = 34;
    pub const END: u16 = 35;
    pub const HOME: u16 = 36;
    pub const LEFT: u16 = 37;
    pub const UP: u16 = 38;
    pub const RIGHT: u16 = 39;
    pub const DOWN: u16 = 40;
    pub const INSERT: u16 = 45;
    pub const DELETE: u16 = 46;
    pub const F12: u16 = 123;
    pub const C: u16 = 0x43;
    pub const R: u16 = 0x52;
    pub const OEM2: u16 = 191;
}

/// One key press, with the modifiers and Caps Lock state its record carried.
#[expect(clippy::struct_excessive_bools, reason = "the record's own flags")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyPress {
    pub ch: char,
    pub vk: u16,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    /// A STATE, not a modifier: with it on, `u` arrives as 'U' with no Shift.
    pub caps_lock: bool,
}

impl KeyPress {
    pub fn named(vk: u16) -> Self {
        Self { vk, ..Self::default() }
    }

    pub fn char(ch: char) -> Self {
        Self { ch, ..Self::default() }
    }

    pub fn is(&self, code: u16) -> bool {
        self.vk == code
    }

    pub fn is_ctrl(&self, code: u16) -> bool {
        self.vk == code && self.ctrl
    }
}

/// What the screen loop consumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Key(KeyPress),
    Resize,
}

const KEY_NAMES: &[(&str, u16)] = &[
    ("Backspace", vk::BACKSPACE),
    ("Tab", vk::TAB),
    ("Enter", vk::ENTER),
    ("Escape", vk::ESCAPE),
    ("Spacebar", vk::SPACE),
    ("PageUp", vk::PAGE_UP),
    ("PageDown", vk::PAGE_DOWN),
    ("End", vk::END),
    ("Home", vk::HOME),
    ("LeftArrow", vk::LEFT),
    ("UpArrow", vk::UP),
    ("RightArrow", vk::RIGHT),
    ("DownArrow", vk::DOWN),
    ("Insert", vk::INSERT),
    ("Delete", vk::DELETE),
    ("Oem1", 186),
    ("OemPlus", 187),
    ("OemComma", 188),
    ("OemMinus", 189),
    ("OemPeriod", 190),
    ("Oem2", vk::OEM2),
    ("Oem3", 192),
    ("Oem4", 219),
    ("Oem5", 220),
    ("Oem6", 221),
    ("Oem7", 222),
];

/// A .NET `ConsoleKey` name (case-insensitive, or a number) to its virtual-key code.
pub fn parse_key_name(name: &str) -> Option<u16> {
    if let Ok(n) = name.parse::<u16>() {
        return Some(n);
    }
    if let Some(&(_, code)) = KEY_NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        return Some(code);
    }
    let up = name.to_ascii_uppercase();
    let mut chars = up.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(c), None, None) if c.is_ascii_uppercase() => Some(u16::from(c as u8)),
        (Some('D'), Some(d), None) if d.is_ascii_digit() => Some(u16::from(d as u8)),
        _ => {
            if let Some(n) = up.strip_prefix("NUMPAD").and_then(|d| d.parse::<u16>().ok()).filter(|n| *n <= 9) {
                return Some(96 + n);
            }
            up.strip_prefix('F')
                .and_then(|d| d.parse::<u16>().ok())
                .filter(|n| (1..=24).contains(n))
                .map(|n| 111 + n)
        }
    }
}

/// The `ConsoleKey` name of a code, for log records.
pub fn key_name(code: u16) -> String {
    if let Some(&(n, _)) = KEY_NAMES.iter().find(|(_, c)| *c == code) {
        return n.to_owned();
    }
    match code {
        0x41..=0x5A => char::from_u32(u32::from(code)).map_or_else(|| code.to_string(), String::from),
        0x30..=0x39 => format!("D{}", code - 0x30),
        112..=135 => format!("F{}", code - 111),
        _ => code.to_string(),
    }
}

/// `New-ScriptedKeyReader`'s rule: one character is a typed character, anything longer a key name.
pub fn scripted_key(entry: &str) -> Option<KeyPress> {
    let mut chars = entry.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(KeyPress::char(c)),
        _ => parse_key_name(entry).map(KeyPress::named),
    }
}

pub const SHIFT_PRESSED: u32 = 0x0010;
pub const CAPSLOCK_ON: u32 = 0x0080;
const ALT_PRESSED: u32 = 0x0001 | 0x0002;
const CTRL_PRESSED: u32 = 0x0004 | 0x0008;

/// `ConvertTo-ClaudeInputEvent` for a `KEY_EVENT` record: key-ups and bare modifiers are nothing.
/// A char-only record (vk 0) of a control key gets that key's vk: psmux writes keys that way, and
/// the screens match Enter, Tab, Esc by vk.
pub fn key_from_record(down: bool, code: u16, unicode: u16, control_state: u32) -> Option<KeyPress> {
    if !down || matches!(code, vk::SHIFT | vk::CONTROL | vk::MENU) {
        return None;
    }
    let code = match (code, unicode) {
        (0, 13) => vk::ENTER,
        (0, 9) => vk::TAB,
        (0, 8) => vk::BACKSPACE,
        (0, 27) => vk::ESCAPE,
        _ => code,
    };
    Some(KeyPress {
        ch: char::from_u32(u32::from(unicode)).unwrap_or('\0'),
        vk: code,
        shift: control_state & SHIFT_PRESSED != 0,
        alt: control_state & ALT_PRESSED != 0,
        ctrl: control_state & CTRL_PRESSED != 0,
        caps_lock: control_state & CAPSLOCK_ON != 0,
    })
}

/// What one escape sequence turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtOutcome {
    Key(KeyPress),
    Swallow,
}

/// How long an ESC waits for the `[` or `O` of a sequence before it is a real Escape.
pub const ESC_WAIT_MS: u64 = 5;
const _: () = assert!(ESC_WAIT_MS < 50, "an Esc press must not feel late");

/// The key-down chars after an ESC: the console queue, or a scripted timeline in tests.
pub trait EscSource {
    /// The next key-down char within `timeout_ms`, left queued.
    fn peek_down(&mut self, timeout_ms: u64) -> Option<u16>;
    /// Takes the next key-down char within `timeout_ms`.
    fn take_down(&mut self, timeout_ms: u32) -> Option<u16>;
}

/// What followed an ESC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterEsc {
    Sequence(VtOutcome),
    /// No key-down within the wait: a real Escape.
    Alone,
    /// Another key came first: a real Escape.
    Followed,
}

/// `Skip-ClaudeVtSequence`, called with the ESC consumed.
pub fn after_esc(src: &mut impl EscSource, wait_ms: u64) -> AfterEsc {
    let Some(next) = src.peek_down(wait_ms) else {
        return AfterEsc::Alone;
    };
    if next != u16::from(b'[') && next != u16::from(b'O') {
        return AfterEsc::Followed;
    }
    src.take_down(0);
    if next == u16::from(b'O') {
        let fin = src.take_down(4).and_then(|c| char::from_u32(u32::from(c)));
        let seq: String = std::iter::once('O').chain(fin).collect();
        return AfterEsc::Sequence(vt_key(&seq).map_or(VtOutcome::Swallow, VtOutcome::Key));
    }
    let mut seq = String::from("[");
    for _ in 0..64 {
        let Some(c) = src.take_down(2) else { break };
        seq.push(char::from_u32(u32::from(c)).unwrap_or('\0'));
        if (0x40..=0x7E).contains(&c) {
            break;
        }
    }
    AfterEsc::Sequence(decode_csi(&seq))
}

/// `ConvertFrom-ClaudeVtKey`: a cursor key spelled as VT text (`[A`, `OA`, `[1~`, `[4~`).
pub fn vt_key(seq: &str) -> Option<KeyPress> {
    let code = match seq {
        "[1~" => vk::HOME,
        "[4~" => vk::END,
        _ => {
            let mut c = seq.chars();
            let (Some('[' | 'O'), Some(f), None) = (c.next(), c.next(), c.next()) else {
                return None;
            };
            match f {
                'A' => vk::UP,
                'B' => vk::DOWN,
                'C' => vk::RIGHT,
                'D' => vk::LEFT,
                'H' => vk::HOME,
                'F' => vk::END,
                _ => return None,
            }
        }
    };
    Some(KeyPress::named(code))
}

/// A CSI sequence scanned to its final byte (introducer included): a VT key, or something
/// swallowed (focus, device report).
pub fn decode_csi(seq: &str) -> VtOutcome {
    vt_key(seq).map_or(VtOutcome::Swallow, VtOutcome::Key)
}

/// The lowercase letter the same physical key produces on the Cyrillic (Russian and Ukrainian)
/// layouts, per Latin hotkey. Code points, so the source stays ASCII.
const HOTKEY_LAYOUT: &[(char, char)] = &[
    ('u', '\u{0433}'),
    ('r', '\u{043A}'),
    ('d', '\u{0432}'),
    ('m', '\u{044C}'),
    ('p', '\u{0437}'),
    ('i', '\u{0448}'),
    ('f', '\u{0430}'),
    ('/', '\u{002E}'),
    ('w', '\u{0446}'),
    ('a', '\u{0444}'),
    ('s', '\u{044B}'),
    ('c', '\u{0441}'),
    ('t', '\u{0435}'),
];

/// The Cyrillic-layout letter for a Latin hotkey, if it has one.
pub fn layout_char(hotkey: char) -> Option<char> {
    HOTKEY_LAYOUT.iter().find(|(k, _)| *k == hotkey).map(|(_, c)| *c)
}

/// `Test-ClaudeHotkey`: does this press mean the Latin hotkey on ANY layout? The character
/// itself, the virtual key, or the Cyrillic letter on that key. Ctrl and Alt never are. Case never
/// matters: psmux drops the Caps Lock flag, a Latin letter then arrives as a bare uppercase char
/// (vk 0, no flags) and a Cyrillic one as Shift + the letter.
pub fn is_hotkey(key: &KeyPress, hotkey: char) -> bool {
    if key.ch == hotkey {
        return true;
    }
    if key.ctrl || key.alt {
        return false;
    }
    let lower = key.ch.to_lowercase().next().unwrap_or(key.ch);
    if lower == hotkey {
        return true;
    }
    let code = if hotkey == '/' {
        Some(vk::OEM2)
    } else if hotkey.is_ascii_lowercase() || hotkey.is_ascii_digit() {
        Some(u16::from(hotkey.to_ascii_uppercase() as u8))
    } else {
        None
    };
    if code.is_some_and(|c| key.vk == c) {
        return true;
    }
    layout_char(hotkey).is_some_and(|c| lower == c)
}

/// The strict form for screens whose hotkeys run something heavy (maintenance actions): an
/// uppercase char or a Shift is never the hotkey. Caps Lock still counts when its flag survived.
pub fn is_hotkey_exact(key: &KeyPress, hotkey: char) -> bool {
    if key.ch == hotkey {
        return true;
    }
    if key.shift || (!key.caps_lock && key.ch.is_uppercase()) {
        return false;
    }
    is_hotkey(key, hotkey)
}

#[cfg(test)]
mod tests;
