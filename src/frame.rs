//! Frame pieces every screen shares (`Screens.ps1` middle): the footer as data, radio rows and the
//! per-line truncate-then-paint chain. Pure.

use crate::layout::{display_width, limit_line, split_text_lines};
use crate::theme::{self, Glyphs};

/// 50 columns: a phone over RDP. 16 rows: the worst launch frame at 50 columns plus one.
pub const MIN_WIDTH: usize = 50;
pub const MIN_HEIGHT: usize = 16;
pub const TWO_PANE_WIDTH: usize = 100;
pub const SHORT_PICKER_HEIGHT: usize = 30;

/// `Get-FrameWidth`: the last console column is never written (it wraps on some terminals).
pub fn frame_width(width: usize) -> usize {
    width.saturating_sub(1)
}

/// Colour and glyph decisions for one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub color: bool,
    pub ascii: bool,
}

/// A button or plain hint of the footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub token: String,
    pub label: String,
    pub button: bool,
    /// The `ConsoleKey` name the button stands for ('' when `ch` carries it); it names the button
    /// a footer lights.
    pub key: String,
    pub ch: Option<char>,
}

impl Hint {
    pub fn plain(token: &str, label: &str) -> Self {
        Self {
            token: token.into(),
            label: label.into(),
            button: false,
            key: String::new(),
            ch: None,
        }
    }

    pub fn key(token: &str, label: &str, key: &str) -> Self {
        Self {
            token: token.into(),
            label: label.into(),
            button: true,
            key: key.into(),
            ch: None,
        }
    }

    pub fn ch(token: &str, label: &str, ch: char) -> Self {
        Self {
            token: token.into(),
            label: label.into(),
            button: true,
            key: String::new(),
            ch: Some(ch),
        }
    }
}

/// Columns of one hint on its footer line. `start`/`end` cover token and label (-1 when the hint
/// is not a button); `key_start`/`key_end` the token alone. Character columns of the plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterSpan {
    pub start: i32,
    pub end: i32,
    pub key_start: usize,
    pub key_end: usize,
    pub key: String,
    pub ch: Option<char>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterLine {
    pub text: String,
    pub spans: Vec<FooterSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footer {
    pub lines: Vec<FooterLine>,
}

/// `New-HintFooter`: one list drives what is printed and which hints are buttons. All hints on one
/// line when they fit `width` (0 = never wrap); else the plain hints drop, and the buttons left go
/// on one line or into an aligned grid with the most columns that fit. A hint is never split.
pub fn new_hint_footer(hints: &[Hint], g: &Glyphs, width: usize, plain: bool) -> Footer {
    let sep = format!("  {}  ", g.hint_sep);
    let token_of = |h: &Hint| {
        if !h.button {
            h.token.clone()
        } else if plain {
            format!("[{}]", h.token)
        } else {
            format!(" {} ", h.token)
        }
    };
    let piece_of = |h: &Hint| {
        let mut piece = token_of(h);
        if !h.label.is_empty() {
            piece.push(' ');
            piece.push_str(&h.label);
        }
        piece
    };
    let one_line =
        |hs: &[&Hint]| 2 + hs.iter().map(|h| display_width(&piece_of(h))).sum::<usize>() + display_width(&sep) * hs.len().saturating_sub(1);
    let all: Vec<&Hint> = hints.iter().collect();
    let buttons: Vec<&Hint> = hints.iter().filter(|h| h.button).collect();
    let (shown, columns) = if width == 0 || one_line(&all) <= width || buttons.is_empty() {
        (all, hints.len().max(1))
    } else if one_line(&buttons) <= width {
        let n = buttons.len();
        (buttons, n)
    } else {
        let fits = |k: usize| 2 + column_widths(&buttons, k, &piece_of).iter().sum::<usize>() + display_width(&sep) * (k - 1) <= width;
        let most = (1..buttons.len()).rev().find(|k| fits(*k)).unwrap_or(1);
        // As few rows as the widest grid needs, filled evenly: 3 + 3 rather than 5 + 1.
        let even = buttons.len().div_ceil(buttons.len().div_ceil(most));
        let k = if fits(even) { even } else { most };
        (buttons, k)
    };
    let col_w = if shown.len() > columns {
        column_widths(&shown, columns, &piece_of)
    } else {
        Vec::new()
    };
    let mut lines = Vec::new();
    for (r, chunk) in shown.chunks(columns).enumerate() {
        let mut text = String::from("  ");
        let mut spans = Vec::new();
        let mut prev_w = 0;
        for (c, h) in chunk.iter().enumerate() {
            if c > 0 {
                let pad = col_w.get(c - 1).map_or(0, |w| w.saturating_sub(prev_w));
                text.push_str(&" ".repeat(pad));
                text.push_str(&sep);
            }
            prev_w = display_width(&piece_of(h));
            let token = token_of(h);
            let start = text.chars().count();
            let token_end = start + token.chars().count() - 1;
            text.push_str(&piece_of(h));
            let end = text.chars().count() - 1;
            let col = |v: usize| i32::try_from(v).unwrap_or(i32::MAX);
            spans.push(FooterSpan {
                start: if h.button { col(start) } else { -1 },
                end: if h.button { col(end) } else { -1 },
                key_start: start,
                key_end: token_end,
                key: if h.button { h.key.clone() } else { String::new() },
                ch: if h.button { h.ch } else { None },
                line: r,
            });
        }
        lines.push(FooterLine { text, spans });
    }
    Footer { lines }
}

/// The width of each grid column when `hints` fill rows of `k`, row-major.
fn column_widths(hints: &[&Hint], k: usize, piece_of: &dyn Fn(&Hint) -> String) -> Vec<usize> {
    let mut w = vec![0; k];
    for (i, h) in hints.iter().enumerate() {
        if let Some(slot) = w.get_mut(i % k) {
            *slot = (*slot).max(display_width(&piece_of(h)));
        }
    }
    w
}

/// Which footer buttons are lit: by (key, char), so a wrapped footer stays correct.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FooterLight {
    pub selected: Vec<(String, Option<char>)>,
}

fn char_slice(chars: &[char], from: usize, to_inclusive: usize) -> String {
    chars.get(from..=to_inclusive).map_or_else(String::new, |s| s.iter().collect())
}

/// `Add-HintColor`: paints key tokens by COLUMN, so stripping the colour returns the line exactly.
pub fn add_hint_color(line: &str, spans: &[FooterSpan], enabled: bool, light: &FooterLight) -> String {
    if !enabled || line.is_empty() || spans.is_empty() {
        return line.to_owned();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut sorted: Vec<&FooterSpan> = spans.iter().collect();
    sorted.sort_by_key(|s| s.key_start);
    let mut out = String::new();
    let mut cursor = 0usize;
    for s in sorted {
        if s.key_start < cursor || s.key_end >= chars.len() {
            continue;
        }
        out.push_str(theme::DIM);
        out.push_str(
            &chars
                .get(cursor..s.key_start)
                .map_or_else(String::new, |c| c.iter().collect::<String>()),
        );
        out.push_str(theme::RESET);
        let id = (s.key.clone(), s.ch);
        let selected = s.start >= 0 && light.selected.contains(&id);
        let cap = if selected {
            format!("{}{}", theme::ACCENT_BG, theme::ACCENT_FG)
        } else if s.start >= 0 {
            format!("{}{}", theme::BUTTON_BG, theme::BUTTON_FG)
        } else {
            theme::DIM.to_owned()
        };
        let label_tint = if selected { theme::BOLD } else { theme::DIM };
        out.push_str(&cap);
        out.push_str(&char_slice(&chars, s.key_start, s.key_end));
        out.push_str(theme::RESET);
        cursor = s.key_end + 1;
        if let Ok(end) = usize::try_from(s.end)
            && end >= cursor
            && cursor < chars.len()
        {
            let label_end = end.min(chars.len() - 1);
            out.push_str(label_tint);
            out.push_str(&char_slice(&chars, cursor, label_end));
            out.push_str(theme::RESET);
            cursor = label_end + 1;
        }
    }
    if cursor < chars.len() {
        out.push_str(theme::DIM);
        out.push_str(&chars.get(cursor..).map_or_else(String::new, |c| c.iter().collect::<String>()));
        out.push_str(theme::RESET);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioRow {
    pub text: String,
    pub compact: bool,
}

/// Inputs of `New-RadioRow`.
#[derive(Debug, Clone)]
pub struct RadioSpec<'a> {
    pub prefix: &'a str,
    pub label: &'a str,
    pub values: &'a [String],
    pub current: &'a str,
    /// The drawn text of each value, parallel to `values`.
    pub texts: &'a [String],
    pub label_width: usize,
    pub max_width: usize,
    pub compact: bool,
}

fn pad_right(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n >= width {
        s.to_owned()
    } else {
        format!("{s}{}", " ".repeat(width - n))
    }
}

/// `New-RadioRow`: `label  ○ a ● [b] ○ c`. The compact form drops the
/// glyphs; a value whose label carries a space has no readable compact form.
pub fn new_radio_row(spec: &RadioSpec<'_>, g: &Glyphs) -> RadioRow {
    let label_part = pad_right(&theme::strip_ctl(spec.label), spec.label_width);
    let text_of = |i: usize| theme::strip_ctl(spec.texts.get(i).map_or("", String::as_str));
    let build = |compact: bool| {
        let plain: Vec<String> = spec
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let t = text_of(i);
                let cur = v.eq_ignore_ascii_case(spec.current);
                match (compact, cur) {
                    (true, true) => format!("[{t}]"),
                    (true, false) => t,
                    (false, true) => format!("{} [{t}]", g.on),
                    (false, false) => format!("{} {t}", g.off),
                }
            })
            .collect();
        RadioRow {
            text: format!("{}{label_part}{}", spec.prefix, plain.join(" ")),
            compact,
        }
    };
    let readable = (0..spec.values.len()).all(|i| !text_of(i).contains(' '));
    if spec.compact && readable {
        return build(true);
    }
    let full = build(false);
    if spec.max_width == 0 || display_width(&full.text) <= spec.max_width || !readable {
        return full;
    }
    build(true)
}

/// A finished frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frame {
    pub lines: Vec<String>,
}

/// A screen's body painter (`Add-LaunchColor`, `Add-PickerColor`), run after dim spans.
pub type BodyPainter<'a> = &'a dyn Fn(&str, bool) -> String;

/// `Format-FrameLine`, body lines: truncate, dim spans, then the body painter.
pub fn format_body_line(line: &str, width: usize, style: Style, painter: BodyPainter<'_>) -> String {
    let l = limit_line(line, width, style.ascii);
    let l = theme::add_dim_span_color(&l, style.color);
    painter(&l, style.color)
}

/// `Complete-PickerFrame`: paints the body and appends the footer.
pub fn complete_frame(
    lines: &[String],
    footer: &Footer,
    width: usize,
    style: Style,
    painter: BodyPainter<'_>,
    light: &FooterLight,
) -> Vec<String> {
    let mut out_lines: Vec<String> = lines.iter().map(|l| format_body_line(l, width, style, painter)).collect();
    for fl in &footer.lines {
        let text = limit_line(&theme::add_dim_span_color(&fl.text, false), width, style.ascii);
        out_lines.push(add_hint_color(&text, &fl.spans, style.color, light));
    }
    out_lines
}

/// `Get-TooSmallFrame`: the size line first, so the numbers survive any cut.
pub fn too_small_frame(width: usize, height: usize, ascii: bool) -> Vec<String> {
    let fw = frame_width(width);
    let mut lines: Vec<String> = [
        format!("  need {MIN_WIDTH}x{MIN_HEIGHT}, have {width}x{height}"),
        "  terminal too small".into(),
        String::new(),
        "  resize the window, or press esc".into(),
    ]
    .iter()
    .map(|l| limit_line(l, fw, ascii))
    .collect();
    lines.truncate(height.max(1));
    lines
}

/// `Get-HeldSessionFrame`: the key hint placed first, the warning wrapped into what is left.
pub fn held_session_frame(warning: &str, width: usize, height: usize, ascii: bool) -> Vec<String> {
    let fw = frame_width(width);
    let sets: [&[&str]; 3] = [
        &["  enter continue anyway   esc back"],
        &["  enter continue anyway", "  esc back"],
        &["enter = go on", "esc = back"],
    ];
    let chosen = sets.iter().find(|s| s.iter().all(|l| display_width(l) <= fw)).unwrap_or(&sets[2]);
    let hint: Vec<String> = chosen.iter().map(|l| limit_line(l, fw, ascii)).collect();
    let warn: Vec<String> = split_text_lines(warning, fw.saturating_sub(2).max(1), 0, ascii)
        .into_iter()
        .map(|l| format!("  {l}"))
        .collect();
    let budget = height.max(1);
    let full_len = 2 + warn.len() + hint.len();
    if full_len <= budget {
        let mut full = vec![String::new()];
        full.extend(warn);
        full.push(String::new());
        full.extend(hint);
        return full;
    }
    let Some(room) = budget.checked_sub(hint.len()).filter(|r| *r > 0) else {
        return hint.into_iter().take(budget).collect();
    };
    let mut out: Vec<String> = warn.into_iter().take(room).collect();
    out.extend(hint);
    out
}

#[cfg(test)]
mod tests;
