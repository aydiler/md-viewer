// SPDX-License-Identifier: GPL-3.0-or-later
//! Line breaks that are none on the page (devlog 285).
//!
//! Many files wrap their paragraphs at 80 columns. Markdown reads such a
//! break as a space, so the page fills its rows, and a block opened in place
//! grew by the rows its breaks made. [`SoftBreaks::shown`] gives the block's
//! text with those breaks as spaces, byte for byte as long as the text, so a
//! place in one is the same place in the other. A break typed while the block
//! is open stays one: Enter that shows nothing would look broken.

use std::ops::Range;

use eframe::egui;
use pulldown_cmark::{Event, Options};

/// Stands for a sign that takes no room: what a wrapped line starts with
/// before its text, as the `> ` of a quote. One byte, like what it replaces.
pub(crate) const NO_ROOM: char = '\u{1}';

/// The breaks of one open block.
#[derive(Default)]
pub(crate) struct SoftBreaks {
    /// The open block: another starts anew.
    block: Option<egui::Id>,
    /// The text as the block was opened with it.
    opened: String,
    /// The text last shown, and how.
    text: String,
    shown: String,
    /// From the end of one line's text to the start of the next, for each
    /// break shown as a space.
    gaps: Vec<Range<usize>>,
    /// Where in `text` the breaks typed since are.
    typed: Vec<usize>,
}

impl SoftBreaks {
    pub(crate) fn open(&mut self, block: egui::Id) {
        if self.block != Some(block) {
            *self = Self {
                block: Some(block),
                ..Self::default()
            };
        }
    }

    /// `text` as it is laid out.
    pub(crate) fn shown(&mut self, text: &str) -> &str {
        if self.text == text && !text.is_empty() {
            return &self.shown;
        }
        if self.opened.is_empty() {
            text.clone_into(&mut self.opened);
        } else if self.opened == text {
            // Undone, or typed away again.
            self.typed.clear();
        } else {
            self.follow(text);
        }
        text.clone_into(&mut self.text);
        self.gaps = gaps(text);
        self.gaps.retain(|gap| {
            let is_typed = |at: &usize| gap.contains(at);
            !self.typed.iter().any(is_typed)
        });
        let mut shown = text.to_owned().into_bytes();
        for gap in &self.gaps {
            shown[gap.clone()].fill(NO_ROOM as u8);
            shown[gap.start] = b' ';
        }
        self.shown = String::from_utf8(shown).unwrap_or_else(|_| text.to_owned());
        &self.shown
    }

    /// Carry the typed breaks over to `text` and add the ones new in it.
    fn follow(&mut self, text: &str) {
        let old = self.text.as_bytes();
        let new = text.as_bytes();
        let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let room = old.len().min(new.len()) - prefix;
        let ends = old.iter().rev().zip(new.iter().rev());
        let suffix = ends.take(room).take_while(|(a, b)| a == b).count();
        let breaks = |bytes: &[u8]| -> Vec<usize> {
            let stretch = prefix..bytes.len() - suffix;
            stretch.filter(|&at| bytes[at] == b'\n').collect()
        };
        let (before, after) = (breaks(old), breaks(new));
        let was_typed = |at: &usize| self.typed.binary_search(at).is_ok();
        let mut typed: Vec<usize> = self.typed.clone();
        typed.retain(|&at| at < prefix);
        if before.len() == after.len() {
            // Lines were indented, or a word replaced: the breaks are the
            // same ones.
            let pairs = before.iter().zip(&after);
            typed.extend(pairs.filter(|(at, _)| was_typed(at)).map(|(_, at)| *at));
        } else {
            typed.extend(after);
        }
        let rest = self.typed.iter().filter(|&&at| at >= old.len() - suffix);
        typed.extend(rest.map(|at| at + new.len() - old.len()));
        self.typed = typed;
    }

    /// Where a caret at byte `at` belongs: past what takes no room, or typing
    /// there would come between a quote's sign and its line.
    pub(crate) fn settled(&self, at: usize) -> usize {
        match self.gap_at(at) {
            Some(gap) if gap.start < at => gap.end,
            _ => at,
        }
    }

    /// The bytes the page shows as the one space before (`back`) or after
    /// byte `at`, where there are several.
    pub(crate) fn space(&self, at: usize, back: bool) -> Option<Range<usize>> {
        let gap = self.gap_at(at)?;
        let edge = if back { gap.end } else { gap.start };
        (edge == at && gap.len() > 1).then_some(gap)
    }

    fn gap_at(&self, at: usize) -> Option<Range<usize>> {
        let next = self.gaps.partition_point(|gap| gap.end < at);
        self.gaps.get(next).filter(|gap| gap.start <= at).cloned()
    }
}

/// From the end of a line's text to the start of the next line's, for each
/// break in `text` that the page shows as a space.
fn gaps(text: &str) -> Vec<Range<usize>> {
    let mut gaps = Vec::new();
    if !text.contains('\n') {
        return gaps;
    }
    let bytes = text.as_bytes();
    let read = egui_commonmark_extended::ReadText::new(text, Options::all());
    let mut open: Option<Range<usize>> = None;
    for (event, range) in read.events() {
        if let Some(mut gap) = open.take() {
            // A quote's signs and an item's indent belong to neither text.
            gap.end = gap.end.max(range.start);
            gaps.push(gap);
        }
        match event {
            Event::SoftBreak => {
                // Not from a space before it: that one may just have been
                // typed, and the caret has to stay there for the next word.
                let at = text[range.clone()].find('\n').unwrap_or(0) + range.start;
                let line = text[..at].trim_end_matches('\r');
                open = Some(line.len()..range.end.max(at + 1));
            }
            // The parser gives no event for a break inside.
            Event::Code(_) => {
                let code = range.start..range.end;
                let breaks = code.filter(|&at| bytes[at] == b'\n');
                gaps.extend(breaks.map(|at| {
                    let rest = text[at + 1..].trim_start_matches([' ', '\t', '>']);
                    at..text.len() - rest.len()
                }));
            }
            _ => {}
        }
    }
    gaps.extend(open);
    let sign = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'>');
    gaps.retain(|gap| {
        let part = &bytes[gap.start.min(gap.end)..gap.end];
        part.iter().all(sign) && part.iter().filter(|&&b| b == b'\n').count() == 1
    });
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        let mut breaks = SoftBreaks::default();
        let shown = breaks.shown(text).to_owned();
        assert_eq!(shown.len(), text.len());
        shown.replace(NO_ROOM, "~")
    }

    #[test]
    fn breaks_the_page_shows_as_spaces_are_spaces() {
        for (text, wanted) in [
            ("one\ntwo\nthree", "one two three"),
            ("one \ntwo", "one  two"),
            ("one\r\ntwo", "one ~two"),
            ("one  \ntwo\\\nthree", "one  \ntwo\\\nthree"),
            ("- a\n  b\n- c", "- a ~~b\n- c"),
            ("> a\n> b\nc", "> a ~~b c"),
            ("> - a\n>   b", "> - a ~~~~b"),
            ("*a\nb* `c\nd` e", "*a b* `c d` e"),
            ("a\n\nb", "a\n\nb"),
            ("# a\nb", "# a\nb"),
            ("a | b\n--|--\nc | d", "a | b\n--|--\nc | d"),
            ("$$\na\nb\n$$", "$$\na\nb\n$$"),
            ("- a\n  ```\n  b\n  c\n  ```", "- a\n  ```\n  b\n  c\n  ```"),
            ("ä\nö", "ä ö"),
            ("> [!NOTE]\n> a\n> b", "> [!NOTE]\n> a ~~b"),
        ] {
            assert_eq!(shown(text), wanted, "{text:?}");
        }
    }

    #[test]
    fn a_typed_break_stays_one() {
        let mut breaks = SoftBreaks::default();
        breaks.open(egui::Id::unique(1));
        let mut steps = |steps: &[(&str, &str)]| {
            for (text, wanted) in steps {
                assert_eq!(breaks.shown(text), *wanted, "{text:?}");
            }
        };
        steps(&[
            ("one two\nthree", "one two three"),
            ("one\n two\nthree", "one\n two three"),
            ("one\ntwo\nthree", "one\ntwo three"),
            ("Xone\ntwo\nthree four", "Xone\ntwo three four"),
            ("Xonetwo\nthree four", "Xonetwo three four"),
            ("one two\nthree", "one two three"),
        ]);
        breaks.open(egui::Id::unique(2));
        assert_eq!(breaks.shown("one\ntwo"), "one two");
    }

    #[test]
    fn indented_lines_keep_their_breaks() {
        let mut breaks = SoftBreaks::default();
        breaks.shown("- x\n- a\n  b\n- c");
        let shown = breaks.shown("- x\n  - a\n    b\n- c");
        assert_eq!(shown.replace(NO_ROOM, "~"), "- x\n  - a ~~~~b\n- c");
    }

    #[test]
    fn the_caret_keeps_out_of_signs_without_room() {
        let mut breaks = SoftBreaks::default();
        breaks.shown("> ab\n> cd");
        assert_eq!([4, 5, 6, 7].map(|at| breaks.settled(at)), [4, 7, 7, 7]);
        assert_eq!(breaks.space(7, true), Some(4..7));
        assert_eq!(breaks.space(4, false), Some(4..7));
        assert_eq!(breaks.space(4, true), None);
        breaks.shown("ab\ncd");
        assert_eq!(breaks.space(3, true), None, "one byte needs no help");
    }
}
