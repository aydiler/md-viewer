//! What a live reload changed, line by line (devlog 157): where a place in
//! the old text lies in the new one, and which parts of the new text changed.
//! `similar` diffs the lines, and its own tokens give the line starts, so a
//! lone `\r` ends a line here exactly as it does there.

use similar::{Algorithm, DiffOp, DiffTag, TextDiff};
use std::ops::Range;
use std::time::Duration;

/// How long a reload may spend diffing. Past it a valid but coarser diff
/// comes back (longer replaced stretches), which `map` handles
/// proportionally.
const DIFF_TIMEOUT: Duration = Duration::from_millis(50);

/// The line diff between the text a tab showed and the text it reloaded.
pub struct TextChange {
    ops: Vec<DiffOp>,
    /// Byte offset of each old line's start, then the old text's length.
    old_lines: Vec<usize>,
    /// The same for the new text.
    new_lines: Vec<usize>,
    /// Whether each old line holds only whitespace.
    old_blank: Vec<bool>,
    /// Whether each new line holds only whitespace.
    new_blank: Vec<bool>,
}

/// A place in the old text, mapped into the new text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapped {
    /// Byte offset in the new text.
    pub offset: usize,
    /// Its line, counted from 0.
    pub line: usize,
    /// The line it lies on is unchanged, so the offset is exact.
    pub unchanged: bool,
}

impl TextChange {
    pub fn new(old: &str, new: &str) -> Self {
        // Patience pairs the lines that occur once on each side first. Myers
        // breaks ties between equally short edit scripts as they come, and
        // across the blank lines between paragraphs it paired a deleted
        // paragraph with the next one, so an unchanged block was marked.
        let diff = TextDiff::configure()
            .algorithm(Algorithm::Patience)
            .timeout(DIFF_TIMEOUT)
            .diff_lines(old, new);
        let (old_lines, old_blank) = lines(diff.iter_old_slices());
        let (new_lines, new_blank) = lines(diff.iter_new_slices());
        Self {
            ops: diff.ops().to_vec(),
            old_lines,
            new_lines,
            old_blank,
            new_blank,
        }
    }

    /// Where byte `offset` of the old text lies in the new text.
    ///
    /// - An unchanged line keeps its column.
    /// - A line in a replaced stretch maps to the line at the same fraction
    ///   of the stretch that replaced it. A line-ending conversion or a
    ///   reformat replaces the whole document, and its start is the top.
    /// - A deleted line maps to the next line with text after the deletion,
    ///   so the block found there is the one that follows it.
    pub fn map(&self, offset: usize) -> Mapped {
        let old_count = self.old_lines.len() - 1;
        let line = line_index(&self.old_lines, offset);
        if line >= old_count {
            let new_count = self.new_lines.len() - 1;
            return Mapped {
                offset: self.new_lines[new_count],
                line: new_count,
                unchanged: true,
            };
        }
        let column = offset - self.old_lines[line];
        let (tag, old_range, new_range) = self.op_holding_old_line(line).as_tag_tuple();
        match tag {
            DiffTag::Equal => {
                let new_line = new_range.start + (line - old_range.start);
                let start = self.new_lines[new_line];
                let length = self.new_lines[new_line + 1] - start;
                Mapped {
                    offset: start + column.min(length),
                    line: new_line,
                    unchanged: true,
                }
            }
            DiffTag::Replace => {
                let at = (line - old_range.start) * new_range.len() / old_range.len();
                let new_line = new_range.start + at.min(new_range.len() - 1);
                Mapped {
                    offset: self.new_lines[new_line],
                    line: new_line,
                    unchanged: false,
                }
            }
            DiffTag::Delete | DiffTag::Insert => {
                let new_line = (new_range.start..self.new_blank.len())
                    .find(|&line| !self.new_blank[line])
                    .unwrap_or(new_range.start);
                Mapped {
                    offset: self.new_lines[new_line],
                    line: new_line,
                    unchanged: false,
                }
            }
        }
    }

    /// Whether the reload changed the old text's bytes `range`: a line they
    /// lie on was replaced or deleted, or text was inserted between two of
    /// those lines.
    pub fn changed(&self, range: Range<usize>) -> bool {
        let first = line_index(&self.old_lines, range.start);
        let last = line_index(
            &self.old_lines,
            range.end.saturating_sub(1).max(range.start),
        );
        let from = self.ops.partition_point(|op| op.old_range().end <= first);
        for op in &self.ops[from..] {
            let (tag, old_range, _) = op.as_tag_tuple();
            if old_range.start > last {
                break;
            }
            match tag {
                DiffTag::Equal => {}
                DiffTag::Insert => {
                    if old_range.start > first && old_range.start <= last {
                        return true;
                    }
                }
                DiffTag::Delete | DiffTag::Replace => return true,
            }
        }
        false
    }

    /// The parts of the new text the reload changed, in order: the inserted
    /// and replaced lines, and an empty range where text was only removed.
    /// Stretches of blank lines alone are left out.
    pub fn marks(&self) -> Vec<Range<usize>> {
        let blank = |lines: &[bool], range: Range<usize>| range.into_iter().all(|line| lines[line]);
        self.ops
            .iter()
            .filter_map(|op| {
                let (tag, old_range, new_range) = op.as_tag_tuple();
                let removed_text = !blank(&self.old_blank, old_range);
                let added_text = !blank(&self.new_blank, new_range.clone());
                let at = self.new_lines[new_range.start];
                match tag {
                    DiffTag::Equal => None,
                    _ if added_text => Some(at..self.new_lines[new_range.end]),
                    _ if removed_text => Some(at..at),
                    _ => None,
                }
            })
            .collect()
    }

    /// `range` of the old text, mapped into the new text (for marks of an
    /// earlier reload not seen yet).
    pub fn map_range(&self, range: Range<usize>) -> Range<usize> {
        let start = self.map(range.start).offset;
        if range.is_empty() {
            return start..start;
        }
        start..self.map(range.end).offset.max(start)
    }

    fn op_holding_old_line(&self, line: usize) -> DiffOp {
        let index = self.ops.partition_point(|op| op.old_range().end <= line);
        self.ops[index]
    }
}

/// Marks sorted by start, overlapping changes joined, and a removal inside a
/// changed stretch dropped: what `CommonMarkCache::set_change_marks` takes,
/// after marks of reloads the reader has not seen were mapped and added.
pub fn merge_marks(mut marks: Vec<Range<usize>>) -> Vec<Range<usize>> {
    marks.sort_by_key(|mark| (mark.start, mark.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(marks.len());
    for mark in marks {
        if let Some(last) = merged.last_mut() {
            if *last == mark
                || (mark.is_empty() && last.start < mark.start && mark.start < last.end)
            {
                continue;
            }
            if !mark.is_empty() && last.start < last.end && mark.start <= last.end {
                last.end = last.end.max(mark.end);
                continue;
            }
        }
        merged.push(mark);
    }
    merged
}

/// Line starts (with the total length last) and blank flags of a token list.
fn lines<'a>(slices: impl Iterator<Item = &'a str>) -> (Vec<usize>, Vec<bool>) {
    let mut starts = vec![0];
    let mut blank = Vec::new();
    for slice in slices {
        starts.push(starts[starts.len() - 1] + slice.len());
        blank.push(slice.trim().is_empty());
    }
    (starts, blank)
}

/// The line holding byte `offset`; the line count at or past the end.
fn line_index(starts: &[usize], offset: usize) -> usize {
    starts
        .partition_point(|&start| start <= offset)
        .saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapped(old: &str, new: &str, at: &str) -> (Mapped, String) {
        let change = TextChange::new(old, new);
        let offset = old.find(at).expect("in the old text");
        let mapped = change.map(offset);
        let shown = new[mapped.offset..]
            .chars()
            .take(at.chars().count())
            .collect();
        (mapped, shown)
    }

    #[test]
    fn an_unchanged_line_keeps_its_place_and_column() {
        let old = "a\n\nkeep this line\n\nz\n";
        let new = "inserted\n\nabove\n\na\n\nkeep this line\n\nz\n";
        let (map, there) = mapped(old, new, "this line");
        assert!(map.unchanged);
        assert_eq!(there, "this line");
        assert_eq!(map.line, 6);
        // Bytes, not characters: a column after multi-byte text.
        let (map, there) = mapped("äö ü\n", "x\näö ü\n", "ü");
        assert!(map.unchanged);
        assert_eq!(there, "ü");
        // Text removed above moves it up.
        let (map, there) = mapped("one\ntwo\nthree\nkeep\n", "three\nkeep\n", "keep");
        assert!(map.unchanged);
        assert_eq!(there, "keep");
    }

    #[test]
    fn a_deleted_line_maps_to_the_next_text_after_it() {
        let old = "a\n\ngone\n\nnext\n";
        let new = "a\n\nnext\n";
        let (map, there) = mapped(old, new, "gone");
        assert!(!map.unchanged);
        assert_eq!(there, "next");
    }

    #[test]
    fn a_replaced_stretch_maps_proportionally() {
        // A line-ending conversion replaces every line.
        let old: String = (0..10).map(|i| format!("line {i}\n")).collect();
        let new = old.replace('\n', "\r\n");
        let (map, there) = mapped(&old, &new, "line 7");
        assert!(!map.unchanged);
        assert_eq!(map.line, 7);
        assert_eq!(there, "line 7");
        // A stretch rewritten shorter: the middle maps to the middle.
        let old = "keep\nold 1\nold 2\nold 3\nold 4\nkeep too\n";
        let new = "keep\nnew 1\nnew 2\nkeep too\n";
        let (map, _) = mapped(old, new, "old 3");
        assert_eq!(map.line, 2);
    }

    #[test]
    fn lines_end_where_the_diff_ends_them() {
        // A lone carriage return ends a line for `similar`.
        let (map, there) = mapped("a\rkeep\r", "x\ra\rkeep\r", "keep");
        assert!(map.unchanged);
        assert_eq!(there, "keep");
        // No newline at the end.
        let (map, there) = mapped("a\nlast", "a\nlast\nmore", "last");
        assert_eq!(there, "last");
        assert_eq!(map.line, 1);
        // The end of the old text is the end of the new one.
        let change = TextChange::new("a\n", "a\nb\n");
        assert_eq!(change.map(2).offset, 4);
        let change = TextChange::new("", "a\n");
        assert_eq!(change.map(0).offset, 2);
    }

    #[test]
    fn marks_cover_what_changed_and_where_text_went() {
        let old = "keep\n\ngone\n\nkeep 2\n\nedit me\n";
        let new = "keep\n\nkeep 2\n\nedited\n\nadded\n";
        let change = TextChange::new(old, new);
        let marks = change.marks();
        let texts: Vec<&str> = marks.iter().map(|mark| &new[mark.clone()]).collect();
        assert_eq!(texts, ["", "edited\n\nadded\n"]);
        assert_eq!(marks[0].start, new.find("keep 2").unwrap());
        // Blank lines alone mark nothing.
        let change = TextChange::new("a\nb\n", "a\n\n\nb\n");
        assert!(change.marks().is_empty());
    }

    #[test]
    fn a_block_changed_only_where_its_lines_did() {
        let old = "para one\nstill one\n\npara two\n\npara three\n";
        let new = "para one\nstill one\n\npara two, edited\n\nadded\n\npara three\n";
        let change = TextChange::new(old, new);
        let block = |text: &str| {
            let start = old.find(text).unwrap();
            start..start + text.len()
        };
        assert!(!change.changed(block("para one\nstill one\n")));
        assert!(change.changed(block("para two\n")));
        assert!(
            !change.changed(block("para three\n")),
            "the insertion is before it"
        );
        // Text inserted between two lines of a block changes it.
        let change = TextChange::new("a\nb\n", "a\nnew\nb\n");
        assert!(change.changed(0..4));
        assert!(!change.changed(0..2));
    }

    #[test]
    fn merged_marks_are_sorted_and_do_not_overlap() {
        assert_eq!(
            merge_marks(vec![10..20, 0..5, 15..30, 12..12, 40..40, 40..40, 5..8]),
            [0..8, 10..30, 40..40]
        );
    }

    #[test]
    fn earlier_marks_follow_the_text() {
        let old = "intro\n\nmarked\n\nend\n";
        let new = "new top\n\nintro\n\nmarked\n\nend\n";
        let change = TextChange::new(old, new);
        let marked = old.find("marked").unwrap();
        let moved = change.map_range(marked..marked + "marked\n".len());
        assert_eq!(&new[moved], "marked\n");
        let tick = change.map_range(marked..marked);
        assert!(tick.is_empty());
        assert_eq!(tick.start, new.find("marked").unwrap());
    }
}
