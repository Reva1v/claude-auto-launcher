//! The frame memo (`Get-MemoFrame`): the last frame built, reused while nothing it shows changed.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::PickerView;
use crate::frame::Frame;
use crate::list::add_picker_color;
use crate::theme::Glyphs;

/// The last frame built and the key of what it shows.
#[derive(Debug, Clone, Default)]
pub struct Memo {
    pub(super) key: u64,
    pub(super) lines: Vec<String>,
}

pub(super) fn memo_key(v: &PickerView<'_>) -> u64 {
    let mut h = DefaultHasher::new();
    (
        v.width,
        v.height,
        v.style.color,
        v.style.ascii,
        v.index,
        v.filter,
        v.scope,
        v.project_name,
    )
        .hash(&mut h);
    (v.clock.now_ms.div_euclid(60_000), v.clock.offset_minutes).hash(&mut h);
    for s in v.sessions {
        s.hash(&mut h);
    }
    h.finish()
}

pub(super) fn painter(g: Glyphs) -> impl Fn(&str, bool) -> String {
    move |l: &str, c: bool| add_picker_color(l, c, &g)
}

impl Memo {
    /// The memoised frame when nothing it shows changed, or `None` to rebuild.
    pub(super) fn hit(&self, key: u64) -> Option<Frame> {
        (self.key == key && !self.lines.is_empty()).then(|| Frame { lines: self.lines.clone() })
    }
}
