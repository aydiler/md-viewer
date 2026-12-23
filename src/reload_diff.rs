//! What a live reload changed, line by line (devlog 157): where a place in
//! the old text lies in the new one, and which parts of the new text changed.
//! A line ends at `\n`, `\r\n` or a lone `\r`, as in `similar`, and lines
//! are compared without their line ending, so converting the line endings
//! changes nothing. The lines both texts start and end with are paired
//! before the diff, which sees only the stretch between them: appending to
//! or editing part of a long document costs a pass over its bytes, not a
//! diff of every line.
//!
//! A replaced stretch keeps the bytes its old and new text start and end
//! with (devlog 167): an agent that writes a paragraph as one line and adds
//! a sentence to it replaces the line, but the text before and after the
//! sentence is unchanged, and `map` and `changed` say so to the byte.

use similar::{Algorithm, DiffOp, DiffTag};
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long a reload may spend diffing the stretch between the common start
/// and end. Past it a valid but coarser diff comes back (longer replaced
/// stretches), which `map` handles proportionally.
const DIFF_TIMEOUT: Duration = Duration::from_millis(50);

/// The line diff between the text a tab showed and the text it reloaded.
pub struct TextChange {
    ops: Vec<DiffOp>,
    /// For each op: the bytes a replaced stretch's old and new text start
    /// with and end with in common, each cut to a character boundary and
    /// together no longer than the shorter text; `(0, 0)` for other ops.
    kept: Vec<(usize, usize)>,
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
    /// The line it lies on is unchanged.
    pub unchanged: bool,
    /// The offset is exact: its line is unchanged, or it lies in what a
    /// replaced stretch kept at its start or end (devlog 167).
    pub exact: bool,
    /// The line it lies on was deleted: the offset is the text after it.
    pub removed: bool,
}

impl TextChange {
    pub fn new(old: &str, new: &str) -> Self {
        let (old_lines, old_ends) = split_lines(old);
        let (new_lines, new_ends) = split_lines(new);
        let old_text = line_texts(old, &old_lines, &old_ends);
        let new_text = line_texts(new, &new_lines, &new_ends);
        let prefix = old_text
            .iter()
            .zip(&new_text)
            .take_while(|(old, new)| old == new)
            .count();
        let suffix = old_text[prefix..]
            .iter()
            .rev()
            .zip(new_text[prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        let (old_end, new_end) = (old_text.len() - suffix, new_text.len() - suffix);
        // Patience pairs the lines that occur once on each side first. Myers
        // breaks ties between equally short edit scripts as they come, and
        // across the blank lines between paragraphs it paired a deleted
        // paragraph with the next one, so an unchanged block was marked.
        let middle = similar::capture_diff_slices_deadline(
            Algorithm::Patience,
            &old_text[prefix..old_end],
            &new_text[prefix..new_end],
            Some(Instant::now() + DIFF_TIMEOUT),
        );
        let mut ops = Vec::with_capacity(middle.len() + 2);
        if prefix > 0 {
            ops.push(DiffOp::Equal {
                old_index: 0,
                new_index: 0,
                len: prefix,
            });
        }
        ops.extend(middle.into_iter().map(|op| shifted(op, prefix)));
        if suffix > 0 {
            ops.push(DiffOp::Equal {
                old_index: old_end,
                new_index: new_end,
                len: suffix,
            });
        }
        let kept = ops
            .iter()
            .map(|op| match *op {
                DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                } => kept_ends(
                    &old[old_lines[old_index]..old_lines[old_index + old_len]],
                    &new[new_lines[new_index]..new_lines[new_index + new_len]],
                ),
                _ => (0, 0),
            })
            .collect();
        Self {
            ops,
            kept,
            old_blank: blank_lines(&old_text),
            new_blank: blank_lines(&new_text),
            old_lines,
            new_lines,
        }
    }

    /// Where byte `offset` of the old text lies in the new text.
    ///
    /// - An unchanged line keeps its column.
    /// - In a replaced stretch, the bytes its old and new text start and end
    ///   with in common keep their place, exactly (devlog 167): `exact`, but
    ///   not `unchanged`, since their line changed. Any other
    ///   line maps to the line at the same fraction of the stretch that
    ///   replaced it. A reformat replaces the whole document, and its start
    ///   is the top.
    /// - A deleted line maps to the next line with text after the deletion,
    ///   so the block found there is the one that follows it.
    /// - The end maps to the end, unchanged only when nothing was added
    ///   after it.
    pub fn map(&self, offset: usize) -> Mapped {
        let old_count = self.old_lines.len() - 1;
        let line = line_index(&self.old_lines, offset);
        if line >= old_count {
            let new_count = self.new_lines.len() - 1;
            return Mapped {
                offset: self.new_lines[new_count],
                line: new_count,
                unchanged: self.ops.last().is_none_or(|op| op.tag() == DiffTag::Equal),
                exact: self.ops.last().is_none_or(|op| op.tag() == DiffTag::Equal),
                removed: false,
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
                    exact: true,
                    removed: false,
                }
            }
            DiffTag::Replace => {
                let index = self.ops.partition_point(|op| op.old_range().end <= line);
                let (prefix, suffix) = self.kept[index];
                let (old_start, old_end) = (
                    self.old_lines[old_range.start],
                    self.old_lines[old_range.end],
                );
                let (new_start, new_end) = (
                    self.new_lines[new_range.start],
                    self.new_lines[new_range.end],
                );
                let kept_at = if offset < old_start + prefix {
                    Some(new_start + (offset - old_start))
                } else if offset >= old_end - suffix {
                    Some(new_end - (old_end - offset))
                } else {
                    None
                };
                if let Some(at) = kept_at {
                    return Mapped {
                        offset: at,
                        line: line_index(&self.new_lines, at),
                        unchanged: false,
                        exact: true,
                        removed: false,
                    };
                }
                let at = (line - old_range.start) * new_range.len() / old_range.len();
                let new_line = new_range.start + at.min(new_range.len() - 1);
                Mapped {
                    offset: self.new_lines[new_line],
                    line: new_line,
                    unchanged: false,
                    exact: false,
                    removed: false,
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
                    exact: false,
                    removed: tag == DiffTag::Delete,
                }
            }
        }
    }

    /// Whether the reload changed the old text's bytes `range`: a line they
    /// lie on was replaced (unless they lie in what the replaced stretch
    /// kept at its start or end) or deleted, or text was inserted between
    /// two of those lines.
    pub fn changed(&self, range: Range<usize>) -> bool {
        let first = line_index(&self.old_lines, range.start);
        let last = line_index(
            &self.old_lines,
            range.end.saturating_sub(1).max(range.start),
        );
        let from = self.ops.partition_point(|op| op.old_range().end <= first);
        for (op, &(prefix, suffix)) in self.ops[from..].iter().zip(&self.kept[from..]) {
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
                DiffTag::Replace => {
                    let (start, end) = (
                        self.old_lines[old_range.start],
                        self.old_lines[old_range.end],
                    );
                    let inside = range.start.max(start)..range.end.min(end);
                    let kept = inside.end <= start + prefix || inside.start >= end - suffix;
                    if !inside.is_empty() && !kept {
                        return true;
                    }
                }
                DiffTag::Delete => return true,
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

    /// What the reload changed, in order: the old text's bytes and the new
    /// text's that replaced them. Stretches of blank lines alone are left
    /// out, as in `marks`.
    pub fn hunks(&self) -> Vec<(Range<usize>, Range<usize>)> {
        let blank = |starts: &[usize], blank: &[bool], range: &Range<usize>| {
            let first = starts.partition_point(|&start| start < range.start);
            let last = starts.partition_point(|&start| start < range.end);
            blank[first..last].iter().all(|&blank| blank)
        };
        let mut hunks = self.replaced();
        hunks.retain(|(old, new)| {
            !blank(&self.old_lines, &self.old_blank, old)
                || !blank(&self.new_lines, &self.new_blank, new)
        });
        hunks
    }

    /// Every replaced stretch, blank lines too: whole lines.
    pub fn replaced(&self) -> Vec<(Range<usize>, Range<usize>)> {
        self.ops
            .iter()
            .filter_map(|op| {
                let (tag, old, new) = op.as_tag_tuple();
                (tag != DiffTag::Equal).then(|| {
                    (
                        self.old_lines[old.start]..self.old_lines[old.end],
                        self.new_lines[new.start]..self.new_lines[new.end],
                    )
                })
            })
            .collect()
    }

    /// Where the new text's whole lines `range` lie in the old text, if they
    /// are unchanged.
    pub fn unchanged_source(&self, range: Range<usize>) -> Option<Range<usize>> {
        let line = |at: usize| self.new_lines.partition_point(|&start| start < at);
        let (first, last) = (line(range.start), line(range.end));
        self.ops.iter().find_map(|op| {
            let (tag, old, new) = op.as_tag_tuple();
            (tag == DiffTag::Equal && new.start <= first && last <= new.end).then(|| {
                self.old_lines[old.start + first - new.start]
                    ..self.old_lines[old.start + last - new.start]
            })
        })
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

/// Each line's start (with the text's length last) and the end of its text
/// before the line ending: `\n`, `\r\n` or a lone `\r`, as `similar` splits
/// lines.
fn split_lines(text: &str) -> (Vec<usize>, Vec<usize>) {
    let bytes = text.as_bytes();
    let mut starts = vec![0];
    let mut ends = Vec::new();
    let mut at = 0;
    while let Some(found) = bytes[at..]
        .iter()
        .position(|&byte| byte == b'\n' || byte == b'\r')
    {
        let end = at + found;
        ends.push(end);
        at = if bytes[end..].starts_with(b"\r\n") {
            end + 2
        } else {
            end + 1
        };
        starts.push(at);
    }
    if at < bytes.len() {
        ends.push(bytes.len());
        starts.push(bytes.len());
    }
    (starts, ends)
}

/// The text of each line, without its line ending.
fn line_texts<'a>(text: &'a str, starts: &[usize], ends: &[usize]) -> Vec<&'a str> {
    starts
        .iter()
        .zip(ends)
        .map(|(&start, &end)| &text[start..end])
        .collect()
}

fn blank_lines(texts: &[&str]) -> Vec<bool> {
    texts.iter().map(|text| text.trim().is_empty()).collect()
}

/// `op` of the stretch after the first `by` lines, in whole-text lines.
fn shifted(op: DiffOp, by: usize) -> DiffOp {
    match op {
        DiffOp::Equal {
            old_index,
            new_index,
            len,
        } => DiffOp::Equal {
            old_index: old_index + by,
            new_index: new_index + by,
            len,
        },
        DiffOp::Delete {
            old_index,
            old_len,
            new_index,
        } => DiffOp::Delete {
            old_index: old_index + by,
            old_len,
            new_index: new_index + by,
        },
        DiffOp::Insert {
            old_index,
            new_index,
            new_len,
        } => DiffOp::Insert {
            old_index: old_index + by,
            new_index: new_index + by,
            new_len,
        },
        DiffOp::Replace {
            old_index,
            old_len,
            new_index,
            new_len,
        } => DiffOp::Replace {
            old_index: old_index + by,
            old_len,
            new_index: new_index + by,
            new_len,
        },
    }
}

/// How many bytes `old` and `new` start with in common, and how many they
/// end with in common after that, each cut back to a character boundary.
pub fn kept_ends(old: &str, new: &str) -> (usize, usize) {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let room = a.len().min(b.len()) - prefix;
    let mut suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(room)
        .take_while(|(x, y)| x == y)
        .count();
    while !old.is_char_boundary(old.len() - suffix) {
        suffix -= 1;
    }
    (prefix, suffix)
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
        assert!(map.removed);
        assert_eq!(there, "next");
        let (map, _) = mapped(old, new, "next");
        assert!(map.unchanged && !map.removed);
    }

    #[test]
    fn a_line_ending_conversion_changes_nothing() {
        let old: String = (0..10).map(|i| format!("line {i}\n")).collect();
        for new in [old.replace('\n', "\r\n"), old.replace('\n', "\r")] {
            let change = TextChange::new(&old, &new);
            let (map, there) = mapped(&old, &new, "line 7");
            assert!(map.unchanged);
            assert_eq!(map.line, 7);
            assert_eq!(there, "line 7");
            assert!(change.marks().is_empty());
            assert!(!change.changed(0..old.len()));
        }
    }

    #[test]
    fn a_replaced_stretch_maps_proportionally() {
        // Every line rewritten.
        let old: String = (0..10).map(|i| format!("line {i}\n")).collect();
        let new = old.replace("line", "LINE");
        let (map, there) = mapped(&old, &new, "line 7");
        assert!(!map.unchanged && !map.removed);
        assert_eq!(map.line, 7);
        assert_eq!(there, "LINE 7");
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
        // The end of the old text is the end of the new one, unchanged only
        // when nothing was added after it.
        let change = TextChange::new("a\n", "a\nb\n");
        assert_eq!(change.map(2).offset, 4);
        assert!(!change.map(2).unchanged);
        let change = TextChange::new("", "a\n");
        assert_eq!(change.map(0).offset, 2);
        assert!(!change.map(0).unchanged);
        let change = TextChange::new("a\nb\n", "x\nb\n");
        assert!(change.map(4).unchanged);
        assert!(TextChange::new("", "").map(0).unchanged);
    }

    #[test]
    fn the_common_start_and_end_are_paired_before_the_diff() {
        let lines: Vec<String> = (0..2000).map(|i| format!("line {i}\n")).collect();
        let old = lines.concat();
        // Appended: one Equal for all old lines, then the insertion.
        let appended = format!("{old}appended\n");
        let change = TextChange::new(&old, &appended);
        assert_eq!(change.ops.len(), 2);
        assert_eq!(
            change.marks(),
            std::slice::from_ref(&(old.len()..appended.len()))
        );
        // Edited in the middle: equal start and end around the edit only.
        let edited = old.replace("line 1000\n", "line one thousand\n");
        let change = TextChange::new(&old, &edited);
        assert_eq!(change.ops.len(), 3);
        let at = edited.find("line one thousand").unwrap();
        assert_eq!(
            change.marks(),
            std::slice::from_ref(&(at..at + "line one thousand\n".len()))
        );
        let (map, there) = mapped(&old, &edited, "line 1500");
        assert!(map.unchanged);
        assert_eq!(there, "line 1500");
        // A line repeated at the edit is still paired once.
        let doubled = old.replace("line 5\n", "line 5\nline 5\n");
        let change = TextChange::new(&old, &doubled);
        let at = doubled.find("line 5\nline 5\n").unwrap() + "line 5\n".len();
        assert_eq!(
            change.marks(),
            std::slice::from_ref(&(at..at + "line 5\n".len()))
        );
    }

    /// The costs the review measured (devlog 157), on a 1.9 MB document of
    /// 50,000 lines: `cargo test --release -- --ignored --nocapture diff_cost`.
    #[test]
    #[ignore]
    fn diff_cost() {
        let old: String = (0..50_000)
            .map(|i| format!("Line {i} of a long document, with words enough to be typical.\n"))
            .collect();
        let cases = [
            ("one line appended", format!("{old}One more line.\n")),
            (
                "one line edited",
                old.replace("Line 25000 ", "Line 25000 (edited) "),
            ),
            ("LF to CRLF", old.replace('\n', "\r\n")),
            ("every line changed", old.replace("Line", "Row")),
        ];
        println!("{} bytes, {} lines", old.len(), 50_000);
        for (name, new) in cases {
            let start = Instant::now();
            let change = TextChange::new(&old, &new);
            let marks = change.marks().len();
            println!("{name}: {:?} ({marks} marks)", start.elapsed());
        }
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

    /// A sentence added inside a paragraph written as one line: the text
    /// before and after it keeps its place to the byte and counts as
    /// unchanged; text that spans the insertion does not.
    #[test]
    fn a_replaced_line_keeps_the_text_it_starts_and_ends_with() {
        let sentence = |i: usize| format!("Sentence number {i} of the paragraph. ");
        let line: String = (0..40).map(sentence).collect();
        let old = format!("# Title\n\n{}\n\nAfter.\n", line.trim_end());
        let at = old.find("Sentence number 5 ").unwrap();
        let added = "A new sentence the agent wrote. ";
        let new = format!("{}{added}{}", &old[..at], &old[at..]);
        let change = TextChange::new(&old, &new);
        let (map, there) = mapped(&old, &new, "number 3 ");
        assert!(map.exact && !map.unchanged, "exact, on a changed line");
        assert_eq!(there, "number 3 ");
        let (map, there) = mapped(&old, &new, "number 30 ");
        assert!(map.exact, "after the insertion");
        assert_eq!(there, "number 30 ");
        let range = |text: &str| {
            let start = old.find(text).unwrap();
            start..start + text.len()
        };
        assert!(!change.changed(range("Sentence number 2 of the paragraph. ")));
        assert!(!change.changed(range("Sentence number 31 of the paragraph. ")));
        // Across the insertion point.
        assert!(change.changed(range("number 4 of the paragraph. Sentence number 5")));
        // The bar still marks the line.
        let line_start = new.find("Sentence number 0").unwrap();
        assert_eq!(change.marks().len(), 1);
        assert_eq!(change.marks()[0].start, line_start);
        // Rewritten in the middle: the ends keep, the middle maps
        // proportionally and counts as changed.
        let rewritten = old.replace("number 20 ", "NUMBER TWENTY ");
        let change = TextChange::new(&old, &rewritten);
        let (map, there) = mapped(&old, &rewritten, "number 35 ");
        assert!(map.exact);
        assert_eq!(there, "number 35 ");
        assert!(change.changed(range("number 20 ")));
    }

    #[test]
    fn kept_ends_stop_at_character_boundaries_and_do_not_overlap() {
        // "é" and "è" share their first byte.
        assert_eq!(kept_ends("café au lait", "cafè au lait"), (3, 8));
        // An emoji differing in its last byte.
        assert_eq!(kept_ends("a😀b", "a😁b"), (1, 1));
        // A repeated text: prefix and suffix together fit the shorter one.
        assert_eq!(kept_ends("aaaa", "aaaaaa"), (4, 0));
        assert_eq!(kept_ends("abcabc", "abc"), (3, 0));
        assert_eq!(kept_ends("", "new"), (0, 0));
        // Over several lines: what the stretch kept maps exactly.
        let old = "a\none two three\nfour five\nz\n";
        let new = "a\none TWO three\nfour five six\nz\n";
        let (map, there) = mapped(old, new, "one");
        assert!(map.exact);
        assert_eq!(there, "one");
        let (map, _) = mapped(old, new, "four");
        assert!(!map.exact, "between the two edits");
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
