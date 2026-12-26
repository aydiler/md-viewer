// SPDX-License-Identifier: GPL-3.0-or-later
//! Selecting text on the page, over several blocks (devlogs 274, 276).
//!
//! egui selects what labels show, on one screen, and does not know the source
//! behind it. Here the selection is a range of the document's own bytes: it
//! holds while the page scrolls, and in Edit mode Delete, Cut and typing
//! change exactly what is marked. Preview only copies it, as the text it
//! shows (`page_text`). This half works on text: what a removal leaves, with the
//! signs of what was cut in half put right. `Tab` below has the mouse, the
//! keys and the drawing.

use std::ops::Range;

use eframe::egui::{self, layers::ShapeIdx, text_selection::LabelSelectionState};
use egui_commonmark_extended::{source_at, BlockPick};
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

use crate::{
    block_edit::{closing_change, take_typing, Caret, Change},
    md_edit,
    page_text::{self, Hidden},
    reload_diff::TextChange,
    Tab,
};

type Events<'a> = [(Event<'a>, Range<usize>)];

/// A block's running text.
#[derive(Clone, Debug, PartialEq)]
struct Stretch {
    text: Range<usize>,
    /// Where the line it starts on does: its block's signs are in between.
    lead: usize,
    /// Where its block ends: a heading may have signs after its text.
    tail: usize,
    /// The table it is a cell of.
    table: Option<usize>,
}

/// Text between signs: `**bold**`, a link, inline code.
#[derive(Clone, Debug, PartialEq)]
struct Marked {
    outer: Range<usize>,
    inner: Range<usize>,
}

/// What a selection has to know of the blocks it touches.
#[derive(Default)]
struct Shape {
    stretches: Vec<Stretch>,
    marked: Vec<Marked>,
    /// Pictures, formulas, footnote numbers: taken whole.
    solid: Vec<Range<usize>>,
    /// Code blocks, tables, HTML, front matter: a selection that crosses
    /// their edge takes them whole, since half of one is none.
    closed: Vec<Range<usize>>,
    tables: usize,
    /// The top-level blocks.
    blocks: Vec<Range<usize>>,
    /// Top-level blocks that show no text to mark: pictures, diagrams, rules.
    pictures: Vec<Range<usize>>,
}

/// `range` without the blanks at its end.
fn trimmed_end(text: &str, range: Range<usize>) -> Range<usize> {
    range.start..range.start + text[range].trim_end().len()
}

impl Shape {
    fn of(text: &str, events: &Events<'_>) -> Self {
        let mut shape = Self::default();
        let mut stretch: Option<Range<usize>> = None;
        // The open inline tags: their bytes and those of what is in them.
        let mut open: Vec<(Range<usize>, Option<Range<usize>>)> = Vec::new();
        let mut table = None;
        let mut code = false;
        let mut heading: Option<usize> = None;
        let (mut depth, mut images, mut diagram) = (0_usize, 0_usize, false);
        let mut words = false;
        for (event, span) in events {
            match event {
                Event::Start(tag) => {
                    if depth == 0 {
                        words = false;
                    }
                    depth += 1;
                    images += usize::from(matches!(tag, Tag::Image { .. }));
                    diagram = matches!(tag, Tag::CodeBlock(CodeBlockKind::Fenced(info))
                        if info.trim() == "mermaid");
                }
                Event::End(tag) => {
                    depth = depth.saturating_sub(1);
                    images -= usize::from(images > 0 && *tag == TagEnd::Image);
                }
                Event::Text(_) | Event::Code(_) => words |= images == 0 && !diagram,
                _ => {}
            }
            if depth == 0 && !matches!(event, Event::Text(_) | Event::Code(_)) {
                shape.blocks.push(trimmed_end(text, span.clone()));
            }
            if depth == 0 && !words && !matches!(event, Event::Text(_) | Event::Code(_)) {
                shape.pictures.push(trimmed_end(text, span.clone()));
            }
            let inline_tag = match event {
                Event::Start(tag) => is_inline(tag),
                Event::End(tag) => is_inline_end(tag),
                _ => false,
            };
            let inline = inline_tag
                || matches!(
                    event,
                    Event::Text(_)
                        | Event::Code(_)
                        | Event::InlineHtml(_)
                        | Event::InlineMath(_)
                        | Event::DisplayMath(_)
                        | Event::FootnoteReference(_)
                        | Event::SoftBreak
                        | Event::HardBreak
                );
            if inline {
                match &mut stretch {
                    Some(stretch) => stretch.end = stretch.end.max(span.end),
                    None => stretch = Some(span.clone()),
                }
            } else {
                shape.end_stretch(text, stretch.take(), table, heading);
            }
            if !matches!(event, Event::End(_)) {
                for (_, inner) in &mut open {
                    match inner {
                        Some(inner) => inner.end = inner.end.max(span.end),
                        None => *inner = Some(span.clone()),
                    }
                }
            }
            match event {
                Event::Start(Tag::Image { .. })
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::FootnoteReference(_)
                | Event::InlineHtml(_) => shape.solid.push(span.clone()),
                Event::Code(_) => {
                    let whole = &text[span.clone()];
                    let ticks = whole.len() - whole.trim_start_matches('`').len();
                    let inner = span.start + ticks..span.end.max(span.start + 2 * ticks) - ticks;
                    shape.marked.push(Marked {
                        outer: span.clone(),
                        inner,
                    });
                }
                Event::Start(Tag::Table(_)) => {
                    table = Some(shape.tables);
                    shape.tables += 1;
                    shape.closed.push(trimmed_end(text, span.clone()));
                }
                Event::End(TagEnd::Table) => table = None,
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)) => {
                    code = matches!(event, Event::Start(Tag::CodeBlock(_)));
                    shape.closed.push(trimmed_end(text, span.clone()));
                }
                Event::Start(Tag::Heading { .. }) => {
                    heading = Some(trimmed_end(text, span.clone()).end);
                }
                Event::End(TagEnd::Heading(_)) => heading = None,
                _ => {}
            }
            if inline_tag {
                if matches!(event, Event::Start(_)) {
                    open.push((span.clone(), None));
                } else if let Some((outer, Some(inner))) = open.pop() {
                    if matches!(event, Event::End(TagEnd::Image)) {
                        continue;
                    }
                    shape.marked.push(Marked { outer, inner });
                }
            }
            if code && matches!(event, Event::End(TagEnd::CodeBlock)) {
                code = false;
            }
        }
        shape.end_stretch(text, stretch, table, heading);
        shape
    }

    fn end_stretch(
        &mut self,
        text: &str,
        stretch: Option<Range<usize>>,
        table: Option<usize>,
        heading: Option<usize>,
    ) {
        let Some(stretch) = stretch else {
            return;
        };
        let stretch = trimmed_end(text, stretch);
        self.stretches.push(Stretch {
            lead: text[..stretch.start].rfind('\n').map_or(0, |at| at + 1),
            tail: heading.unwrap_or(stretch.end).max(stretch.end),
            table,
            text: stretch,
        });
    }

    /// `range` as it is taken: with the whole of what it may not cut.
    fn taken(&self, text: &str, range: Range<usize>) -> Range<usize> {
        let Range { mut start, mut end } = range;
        for closed in &self.closed {
            let (from, to) = (closed.contains(&start), closed.contains(&end));
            // At its first byte the end only touches it.
            if from && end > closed.end {
                start = closed.start;
            } else if to && start < closed.start && end > closed.start {
                end = closed.end;
            }
        }
        for solid in &self.solid {
            if solid.start < start && start < solid.end {
                start = solid.start;
            }
            if solid.start < end && end < solid.end {
                end = solid.end;
            }
        }
        // With all the text between two signs go the signs.
        while let Some(marked) = self.marked.iter().find(|marked| {
            let Range { start: a, end: b } = marked.inner;
            let blank =
                |range: Range<usize>| text.get(range).is_none_or(|rest| rest.trim().is_empty());
            let covered = start < b && end > a && blank(a..start.max(a)) && blank(end.min(b)..b);
            covered && (marked.outer.start < start || marked.outer.end > end)
        }) {
            start = start.min(marked.outer.start);
            end = end.max(marked.outer.end);
        }
        start..end
    }

    /// The first and last stretch `range` touches.
    fn ends(&self, range: &Range<usize>) -> Option<(&Stretch, &Stretch)> {
        let first = self
            .stretches
            .iter()
            .find(|stretch| stretch.text.end > range.start)?;
        let last = self
            .stretches
            .iter()
            .rev()
            .find(|stretch| stretch.text.start < range.end)?;
        (first.text.start <= last.text.start).then_some((first, last))
    }

    /// The signs that end what is open at `at` and closed within `range`.
    fn closing(&self, text: &str, at: usize, range: &Range<usize>) -> String {
        let mut open: Vec<&Marked> = self
            .marked
            .iter()
            .filter(|marked| marked.inner.start < at && at <= marked.inner.end)
            .filter(|marked| marked.inner.end < range.end)
            .collect();
        open.sort_by_key(|marked| std::cmp::Reverse(marked.outer.start));
        open.iter()
            .map(|marked| &text[marked.inner.end..marked.outer.end])
            .collect()
    }

    /// The signs that begin what is open at `at` and opened within `range`.
    fn opening(&self, text: &str, at: usize, range: &Range<usize>) -> String {
        let mut open: Vec<&Marked> = self
            .marked
            .iter()
            .filter(|marked| marked.inner.start <= at && at < marked.inner.end)
            .filter(|marked| marked.outer.start >= range.start)
            .collect();
        open.sort_by_key(|marked| marked.outer.start);
        open.iter()
            .map(|marked| &text[marked.outer.start..marked.inner.start])
            .collect()
    }

    /// Taking `range` out of `text`, with `typed` in its place: the change,
    /// and where the caret is after it.
    fn removal(&self, text: &str, range: Range<usize>, typed: &str) -> (Change, usize) {
        let range = self.taken(text, range);
        let change = |range: Range<usize>, after: String| Change {
            before: text[range.clone()].to_owned(),
            start: range.start,
            after,
        };
        let whole = |from: usize, to: usize| {
            // The blank lines around go as when a block is emptied.
            let rest = format!("{}{}", &text[..from], &text[to..]);
            let closing = closing_change(&rest, from..from, "");
            let gone = closing.before.len() + (from - closing.start);
            let lead = from - closing.start;
            let next = to + gone - 2 * lead;
            // A paragraph after a list would go on with its last item.
            let above = text[..from].trim_end_matches([' ', '\t', '\r']);
            let stood_apart = text[to..next].matches('\n').count() > 1;
            let close = above.ends_with('\n')
                && !above[..above.len() - 1]
                    .trim_end_matches('\r')
                    .ends_with('\n');
            let kept = if stood_apart && close && above.len() > 1 && next < text.len() {
                if text[to..].starts_with("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                }
            } else {
                ""
            };
            let caret = closing.start + kept.len();
            (change(closing.start..next, kept.to_owned()), caret)
        };
        let Some((first, last)) = self.ends(&range) else {
            // Rules, pictures, code taken whole.
            return if typed.is_empty() {
                let from = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
                let blank = text[from..range.start].trim().is_empty();
                whole(if blank { from } else { range.start }, range.end)
            } else {
                let caret = range.start + typed.len();
                (change(range, typed.to_owned()), caret)
            };
        };
        if first.table.is_some() && first.table == last.table && first != last {
            return self.cleared(text, &range, typed);
        }
        let from_start = range.start <= first.text.start && first != last;
        let to_end = range.end >= last.text.end;
        // Blocks around the text that have none of their own go too.
        let before = range.start < first.lead;
        let after = range.end > last.tail;
        let from = if from_start || before {
            first.lead.min(range.start)
        } else {
            range.start
        };
        let to = if to_end && (first != last || after) {
            last.tail.max(range.end)
        } else {
            range.end
        };
        let is_whole = (from_start || before && range.start <= first.text.start) && to_end
            || first == last && before && to_end;
        if is_whole && typed.is_empty() {
            return whole(from, to);
        }
        let mut new = String::new();
        let mut from = from;
        let at_start = from <= first.lead && (from_start || before);
        if at_start {
            // What is left of the last block stays what it was; what is
            // typed becomes what the first was.
            let signs = if typed.is_empty() { last } else { first };
            new.push_str(&text[signs.lead..signs.text.start]);
            new.push_str(typed);
        } else {
            new.push_str(typed);
            let closing = self.closing(text, from, &range);
            if !closing.is_empty() && typed.is_empty() {
                // `**bold **` is none: the space goes after the signs.
                let head = text[..from].trim_end_matches([' ', '\t']).len();
                new = format!("{closing}{}", &text[head..from]);
                from = head;
            } else {
                new.push_str(&closing);
            }
        }
        let caret = from
            + if typed.is_empty() {
                new.len()
            } else {
                new.find(typed).unwrap_or(0) + typed.len()
            };
        let mut to = to;
        if !to_end {
            let opening = self.opening(text, range.end, &range);
            if !opening.is_empty() {
                let rest = &text[to..];
                let blank = rest.len() - rest.trim_start_matches([' ', '\t']).len();
                new.push_str(&rest[..blank]);
                new.push_str(&opening);
                to += blank;
            }
            if first != last && last.tail > last.text.end {
                // A heading's signs below or after its text.
                new.push_str(&text[to..last.text.end]);
                to = last.tail;
            }
        }
        // What follows in the last one's block, a list's next item, would run
        // on into the first one's.
        let rest = to.max(last.tail);
        let block = self.block_of(last);
        let still_last = at_start && typed.is_empty();
        if !still_last
            && new_block_needed(text, rest, block.clone())
            && self.block_of(first) != block
        {
            new.push_str(&text[to..rest]);
            let line = if text[rest..].starts_with('\r') {
                "\r\n"
            } else {
                "\n"
            };
            new.push_str(line);
            to = rest;
            // Its lines stood further in below the item that is gone.
            let end = block.map_or(rest, |block| block.end);
            let next = rest + line.len();
            let indent = indent_of(&text[next..]);
            if indent > 0 {
                new.push_str(line);
                to = next;
                for row in text[next..end].split_inclusive('\n') {
                    let own = indent_of(row);
                    if own < indent && !row.trim().is_empty() {
                        break;
                    }
                    new.push_str(&row[own.min(indent)..]);
                    to += row.len();
                }
            }
        }
        (change(from..to, new), caret)
    }

    fn block_of(&self, stretch: &Stretch) -> Option<Range<usize>> {
        let at = stretch.text.start;
        let block = self.blocks.iter().find(|block| block.contains(&at));
        block.cloned()
    }

    /// Cells of a table: their text goes, the table stays.
    fn cleared(&self, text: &str, range: &Range<usize>, typed: &str) -> (Change, usize) {
        let mut after = String::new();
        let mut at = range.start;
        let mut caret = None;
        let cells = self.stretches.iter().filter(|cell| {
            cell.table.is_some() && cell.text.start < range.end && range.start < cell.text.end
        });
        for cell in cells {
            let part = range.start.max(cell.text.start)..range.end.min(cell.text.end);
            let part = self.taken(text, part);
            after.push_str(text.get(at..part.start).unwrap_or_default());
            if caret.is_none() {
                after.push_str(typed);
                caret = Some(range.start + after.len());
            }
            after.push_str(&self.closing(text, part.start, &part));
            after.push_str(&self.opening(text, part.end, &part));
            at = part.end.max(at);
        }
        let end = range.end.max(at);
        after.push_str(&text[at..end]);
        let change = Change {
            start: range.start,
            before: text[range.start..end].to_owned(),
            after,
        };
        (change, caret.unwrap_or(range.start))
    }

    /// The Markdown of `range` by itself, for the clipboard.
    fn copied(&self, text: &str, range: Range<usize>) -> String {
        let range = self.taken(text, range);
        let Some((first, last)) = self.ends(&range) else {
            return text[range].to_owned();
        };
        let several = first != last;
        let start = if several && range.start <= first.text.start {
            first.lead.min(range.start)
        } else {
            range.start
        };
        let end = if several && range.end >= last.text.end {
            last.tail.max(range.end)
        } else {
            range.end
        };
        let open = Marked::around(&self.marked, range.start, &range, text, true);
        let close = Marked::around(&self.marked, range.end, &range, text, false);
        format!("{open}{}{close}", &text[start..end])
    }
}

/// Whether the line after `at` goes on with `block` without a blank line.
fn new_block_needed(text: &str, at: usize, block: Option<Range<usize>>) -> bool {
    let rest = &text[at..];
    let next = rest.strip_prefix("\r\n").or(rest.strip_prefix('\n'));
    block.is_some_and(|block| at < block.end)
        && next.is_some_and(|next| {
            next.lines()
                .next()
                .is_some_and(|line| !line.trim().is_empty())
        })
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

impl Marked {
    /// The signs a copy of `range` lacks at its start (`open`) or its end.
    fn around(marked: &[Self], at: usize, range: &Range<usize>, text: &str, open: bool) -> String {
        let mut cut: Vec<&Self> = marked
            .iter()
            .filter(|marked| {
                if open {
                    marked.outer.start < at && at < marked.inner.end
                } else {
                    marked.inner.start < at && at < marked.outer.end && range.end > at - 1
                }
            })
            .collect();
        cut.sort_by_key(|marked| marked.outer.start);
        if open {
            cut.iter()
                .map(|marked| &text[marked.outer.start..marked.inner.start])
                .collect()
        } else {
            cut.iter()
                .rev()
                .map(|marked| &text[marked.inner.end..marked.outer.end])
                .collect()
        }
    }
}

fn is_inline(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

fn is_inline_end(tag: &TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
    )
}

/// Room at the pane's edges where a drag scrolls the page.
const SCROLL_EDGE: f32 = 10.0;

/// The text selected on the page.
pub(crate) struct PageSelection {
    /// Where it began, and where the pointer took it.
    anchor: usize,
    head: usize,
    dragging: bool,
    /// The text it is a range of.
    version: u64,
    /// What it takes, and for which ends: `Shape::taken`.
    taken: Option<Taken>,
    /// The keyboard moved its end: bring that into view.
    reveal: bool,
    /// It grows by words or lines, always with the one first clicked.
    grows_by: Option<(Unit, Range<usize>)>,
}

/// What a double or a triple click takes in Preview.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Word,
    /// A line of code, else all of a paragraph's, an item's or a cell's text.
    Line,
}

/// The clicks made in one place, one right after the other. egui keeps this
/// count of the press at hand to itself.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Clicks {
    count: u32,
    pos: egui::Pos2,
    /// When the button was last down.
    time: f64,
}

impl Clicks {
    fn press(&mut self, ctx: &egui::Context, pos: egui::Pos2) -> u32 {
        let (delay, away) = ctx.options(|options| {
            let input = &options.input_options;
            (input.max_double_click_delay, input.max_click_dist)
        });
        let again = ctx.input(|i| i.time) - self.time < delay && self.pos.distance(pos) < away;
        self.count = if again && self.count > 0 {
            self.count + 1
        } else {
            1
        };
        self.pos = pos;
        self.count
    }
}

/// What a selection takes.
#[derive(Clone)]
struct Taken {
    /// The selection's ends it was found for.
    of: Range<usize>,
    range: Range<usize>,
    pictures: Vec<Range<usize>>,
}

/// A press on the page that may become a drag.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Press {
    /// On the text, at a byte of the text shown.
    Text(usize),
    /// In the open block's editor.
    Block,
}

impl Tab {
    /// The bytes selected on the page, if any.
    pub(crate) fn page_selection(&self) -> Option<Range<usize>> {
        let selection = self.in_place.selection.as_ref()?;
        let range = selection.anchor.min(selection.head)..selection.anchor.max(selection.head);
        (selection.version == self.content_version
            && !range.is_empty()
            && self.content.get(range.clone()).is_some())
        .then_some(range)
    }

    pub(crate) fn clear_page_selection(&mut self) {
        self.in_place.selection = None;
        self.in_place.press = None;
    }

    /// Whether the next pass has to tell where the text lies.
    pub(crate) fn wants_text_places(&self, ctx: &egui::Context) -> bool {
        self.is_editing()
            || self.in_place.selection.is_some()
            || ctx.input(|i| i.pointer.any_down() || i.pointer.any_pressed())
    }

    /// The selection as it is in `text`, which a reload brings, if that left
    /// what is selected alone.
    pub(crate) fn selection_after(&self, change: &TextChange, text: &str) -> Option<PageSelection> {
        let range = self.page_selection()?;
        let selection = self.in_place.selection.as_ref()?;
        let start = change.map(range.start).offset;
        if text.get(start..start + range.len()) != self.content.get(range.clone()) {
            return None;
        }
        let map = |at: usize| start + (at - range.start);
        Some(PageSelection {
            anchor: map(selection.anchor),
            head: map(selection.head),
            dragging: selection.dragging,
            version: 0,
            taken: None,
            reveal: false,
            grows_by: None,
        })
    }

    pub(crate) fn keep_selection(&mut self, kept: Option<PageSelection>) {
        self.in_place.selection = kept.map(|kept| PageSelection {
            version: self.content_version,
            ..kept
        });
    }

    fn select_page(&mut self, anchor: usize, head: usize, dragging: bool) {
        self.in_place.selection = Some(PageSelection {
            anchor,
            head,
            dragging,
            version: self.content_version,
            taken: None,
            reveal: false,
            grows_by: None,
        });
    }

    fn shape_of(&self, range: &Range<usize>) -> Shape {
        self.cache
            .with_events(self.id, range, |events| Shape::of(&self.content, events))
            .unwrap_or_default()
    }

    /// The selection for the clipboard: as Markdown in Edit, as the text it
    /// shows in Preview.
    pub(crate) fn page_selection_text(&self) -> Option<String> {
        let range = self.page_selection()?;
        if self.is_editing() {
            return Some(self.shape_of(&range).copied(&self.content, range));
        }
        let folded = |at| self.cache.closed_range_at(self.id, at);
        let hidden = Hidden {
            folded: &folded,
            tags: &self.details_hidden,
        };
        self.cache.with_events(self.id, &range, |events| {
            page_text::plain(&self.content, events, &hidden, &range)
        })
    }

    /// The word or line at source byte `at`.
    fn unit_at(&self, unit: Unit, at: usize) -> Option<Range<usize>> {
        let text = &self.content;
        let near = at.saturating_sub(1)..(at + 1).min(text.len());
        let shape = self.shape_of(&near);
        let stretch = shape
            .stretches
            .iter()
            .find(|stretch| (stretch.text.start..=stretch.text.end).contains(&at))?;
        let mut line = stretch.text.clone();
        if stretch.table.is_none() && shape.closed.iter().any(|block| block.contains(&line.start)) {
            // Code: one of its lines.
            let start = text[line.start..at].rfind('\n');
            line.start = start.map_or(line.start, |found| line.start + found + 1);
            line.end = text[at..line.end]
                .find('\n')
                .map_or(line.end, |found| at + found);
        }
        match unit {
            Unit::Line => (!line.is_empty()).then_some(line),
            Unit::Word => {
                let hidden = Hidden {
                    folded: &|_| None,
                    tags: &[],
                };
                self.cache.with_events(self.id, &near, |events| {
                    page_text::word_at(text, events, &hidden, &line, at)
                })?
            }
        }
    }

    /// Before the shortcuts look at the frame's keys: take those meant for the
    /// selection. `typing` tells that a text field has the keyboard.
    pub(crate) fn page_selection_keys(&mut self, ctx: &egui::Context, typing: bool) {
        if self.edits_block() {
            // Several keys taken together, as a busy computer sends them: what
            // follows the one that closes the block is for the page.
            if self.block_has_focus(ctx) {
                self.block_edge_keys(ctx);
                if self.edits_block() || self.in_place.extend_next.is_some() {
                    return;
                }
            } else if let Some(esc) = self.esc_before(ctx, is_select_all) {
                ctx.input_mut(|i| drop(i.events.remove(esc)));
                self.close_block();
            } else {
                return;
            }
        }
        let typing = typing && ctx.text_edit_focused();
        if typing || self.in_place.busy || ctx.memory(|m| m.focused().is_some()) {
            // A menu's keys, or those of a button Tab went to.
            return;
        }
        // In the order they were pressed: one that came before a taken one is
        // not looked at again.
        let mut from = Some(0);
        while let Some(at) = from {
            from = self.page_selection_key(ctx, at);
        }
    }

    /// The first of the frame's keys from `from` on that is meant for the
    /// selection. Returns where the next one may be.
    fn page_selection_key(&mut self, ctx: &egui::Context, from: usize) -> Option<usize> {
        let read_only = !self.is_editing();
        let events = ctx.input(|i| i.events.clone());
        for (index, event) in events.iter().enumerate().skip(from) {
            if is_select_all(event) {
                ctx.input_mut(|i| drop(i.events.remove(index)));
                self.select_page(0, self.content.len(), false);
                return Some(index);
            }
            if let Some(redo) = undo_or_redo(event).filter(|_| !read_only) {
                ctx.input_mut(|i| drop(i.events.remove(index)));
                self.undo_in_place(redo);
                ctx.request_repaint();
                return Some(index);
            }
            let Some(range) = self.page_selection() else {
                continue;
            };
            let typed = match event {
                egui::Event::Copy | egui::Event::Cut
                    if read_only || matches!(event, egui::Event::Copy) =>
                {
                    ctx.copy_text(self.page_selection_text().unwrap_or_default());
                    ctx.input_mut(|i| drop(i.events.remove(index)));
                    return Some(index);
                }
                egui::Event::Cut => {
                    ctx.copy_text(self.page_selection_text().unwrap_or_default());
                    String::new()
                }
                egui::Event::Text(_) | egui::Event::Paste(_) if read_only => continue,
                egui::Event::Text(text) if !text.chars().all(char::is_control) => text.clone(),
                egui::Event::Paste(text) => text.replace("\r\n", "\n"),
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    egui::Key::Escape if modifiers.is_none() => {
                        ctx.input_mut(|i| drop(i.events.remove(index)));
                        self.clear_page_selection();
                        return Some(index);
                    }
                    egui::Key::ArrowUp | egui::Key::ArrowDown if modifiers.shift_only() => {
                        ctx.input_mut(|i| drop(i.events.remove(index)));
                        self.extend_by_block(*key == egui::Key::ArrowDown);
                        return Some(index);
                    }
                    _ if read_only => continue,
                    egui::Key::Delete | egui::Key::Backspace if !modifiers.alt => String::new(),
                    egui::Key::Enter if modifiers.is_none() => String::new(),
                    _ if md_edit::is_command(*key, *modifiers) => {
                        ctx.input_mut(|i| drop(i.events.remove(index)));
                        self.format_selected(&range, event.clone());
                        ctx.request_repaint();
                        return None;
                    }
                    _ => continue,
                },
                _ => continue,
            };
            // What follows is typed into what that leaves.
            let mut rest = ctx.input_mut(|i| {
                i.events.remove(index);
                take_typing(&mut i.events, index)
            });
            if let egui::Event::Key {
                key: egui::Key::Enter,
                ..
            } = event
            {
                // And a new line there.
                rest.insert(0, event.clone());
            }
            self.replace_selected(range, &typed, rest);
            ctx.request_repaint();
            return None;
        }
        None
    }

    /// Take the selected text out and put `typed` there; the block that is
    /// left opens with the caret at it, for the keys in `rest`.
    fn replace_selected(&mut self, range: Range<usize>, typed: &str, rest: Vec<egui::Event>) {
        self.clear_page_selection();
        if self.refuses_edits() {
            return;
        }
        let (change, caret) = self.shape_of(&range).removal(&self.content, range, typed);
        let before = egui::util::hash(&self.content);
        let clean = !self.has_unsaved_edits();
        if !change.apply(&mut self.content) {
            return;
        }
        self.record_step(before, change.clone());
        self.took_change(&change, clean);
        self.in_place.open_next = Some(caret);
        self.in_place.held = rest;
    }

    /// Ctrl+B and its like on a selection: within one block it opens with the
    /// text selected and takes the key. Over several there is nothing to do.
    fn format_selected(&mut self, range: &Range<usize>, key: egui::Event) {
        let block = |tab: &mut Self, at| tab.cache.top_level_block(tab.id, at, BlockPick::At);
        let first = block(self, range.start);
        let last = block(self, range.end.saturating_sub(1).max(range.start));
        if first.is_some() && first == last {
            let caret = Caret::Range(range.start, range.end);
            if self.open_block(range.start, BlockPick::At, caret) {
                self.in_place.held = vec![key];
            }
        }
    }

    /// Shift+Up or Down: the selection's end goes a block on.
    fn extend_by_block(&mut self, down: bool) {
        let Some((anchor, head)) = self
            .in_place
            .selection
            .as_ref()
            .map(|selection| (selection.anchor, selection.head))
        else {
            return;
        };
        let head = self.block_edge(head, down);
        self.select_page(anchor, head, false);
        if let Some(selection) = &mut self.in_place.selection {
            selection.reveal = true;
        }
    }

    /// The end (or start) of the text around `at`, or where it is there
    /// already, of the next block (or the one before).
    fn block_edge(&mut self, at: usize, down: bool) -> usize {
        let span = |tab: &mut Self, at, pick| {
            let span = tab.cache.top_level_block(tab.id, at, pick)?;
            tab.content.get(span.clone())?;
            Some(trimmed_end(&tab.content, span))
        };
        let here = span(self, at, BlockPick::At);
        let edge = here
            .as_ref()
            .map(|here| if down { here.end } else { here.start });
        match edge {
            Some(edge) if (down && at < edge) || (!down && edge < at) => edge,
            _ => {
                let pick = if down {
                    BlockPick::After
                } else {
                    BlockPick::Before
                };
                let from = here.map_or(at, |here| if down { here.end } else { here.start });
                match span(self, from, pick) {
                    Some(next) if down => next.end,
                    Some(next) => next.start,
                    None => edge.unwrap_or(at),
                }
            }
        }
    }

    /// In an open block: Ctrl+A when all of it is selected takes the document,
    /// Shift+Up or Down at its edge goes on into the next block, and Ctrl+Z
    /// with nothing typed here takes back the change before.
    fn block_edge_keys(&mut self, ctx: &egui::Context) {
        let Some(state) = self.block_state(ctx) else {
            return;
        };
        let found = ctx.input(|i| {
            i.events.iter().enumerate().find_map(|(index, event)| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return None;
                };
                let plain = modifiers.command && !modifiers.shift && !modifiers.alt;
                let act = match key {
                    egui::Key::A if plain && state.all => EdgeKey::All,
                    egui::Key::Z if plain && state.untouched => EdgeKey::Undo,
                    egui::Key::ArrowUp if modifiers.shift_only() && state.first_row => {
                        EdgeKey::Extend(false)
                    }
                    egui::Key::ArrowDown if modifiers.shift_only() && state.last_row => {
                        EdgeKey::Extend(true)
                    }
                    _ => return None,
                };
                // What was typed before it in this frame is not in yet.
                let typed = i.events[..index]
                    .iter()
                    .any(|event| matches!(event, egui::Event::Text(_) | egui::Event::Paste(_)));
                (!typed).then_some((index, act))
            })
        });
        let Some((index, act)) = found else {
            return;
        };
        if matches!(act, EdgeKey::Undo) && !self.can_undo_in_place() {
            return;
        }
        ctx.input_mut(|i| drop(i.events.remove(index)));
        ctx.memory_mut(|m| m.surrender_focus(state.id));
        match act {
            EdgeKey::Undo => {
                self.undo_in_place(false);
            }
            EdgeKey::All => {
                self.close_block();
                self.select_page(0, self.content.len(), false);
            }
            EdgeKey::Extend(down) => {
                self.close_block();
                let anchor = state.anchor.min(self.content.len());
                // Its other end is found once the page shows this text.
                self.select_page(anchor, anchor, false);
                self.in_place.extend_next = Some(down);
            }
        }
        ctx.request_repaint();
    }

    /// After the page's pass: follow the mouse, and draw what is selected.
    pub(crate) fn page_select_pass(
        &mut self,
        ui: &egui::Ui,
        pane: egui::Rect,
        column: egui::Rangef,
    ) {
        if let Some(down) = self.in_place.extend_next.take() {
            self.extend_by_block(down);
        }
        let (pressed, down, dragged, shift, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.is_decidedly_dragging(),
                // The press's own, as every chord goes by its key's.
                i.events.iter().any(|event| {
                    matches!(event, egui::Event::PointerButton { pressed: true, modifiers, .. }
                        if modifiers.shift)
                }),
                i.pointer.latest_pos(),
            )
        });
        if pressed {
            self.note_press(ui, pane, pos, shift);
        }
        if let (true, Some(pos)) = (down, pos) {
            if dragged && self.in_place.press.is_some() {
                self.begin_drag(ui, pos);
            }
            self.follow_drag(ui, pane, pos);
        } else if !down {
            self.in_place.press = None;
        }
        if dragged {
            // No click.
            self.in_place.clicks = Clicks::default();
        } else if down || pressed {
            self.in_place.clicks.time = ui.input(|i| i.time);
        }
        if !down {
            let ended = self.in_place.selection.as_mut().is_some_and(|selection| {
                std::mem::take(&mut selection.dragging) && selection.anchor != selection.head
            });
            if ended {
                // As egui reports its own: the X11 selection, for one.
                if let Some(text) = self.page_selection_text() {
                    ui.ctx()
                        .send_cmd(egui::OutputCommand::TextSelectionSettled(text));
                }
            }
        }
        self.paint_page_selection(ui, pane, column);
    }

    fn note_press(
        &mut self,
        ui: &egui::Ui,
        pane: egui::Rect,
        pos: Option<egui::Pos2>,
        shift: bool,
    ) {
        self.in_place.press = None;
        let clicks = self
            .in_place
            .clicks
            .press(ui.ctx(), pos.unwrap_or_default());
        let Some(pos) = pos.filter(|pos| pane.contains(*pos)) else {
            // Elsewhere: Delete belongs to what was clicked there.
            self.clear_page_selection();
            return;
        };
        let block = self.in_place.block.as_ref();
        let in_block = block.is_some_and(|block| block.frame().contains(pos));
        if in_block {
            self.in_place.press = Some(Press::Block);
            return;
        }
        if !self.cache.text_pressed() || self.in_place.ignore_click && self.is_editing() {
            // On the scroll bar, a picture, a button: the selection stays.
            return;
        }
        let Some(at) = source_at(self.cache.text_rows(), pos) else {
            return;
        };
        if !self.is_editing() {
            // The label under the pointer began one of egui's own.
            ui.ctx()
                .with_plugin(|state: &mut LabelSelectionState| state.clear_selection());
            let unit = match clicks {
                _ if shift => None,
                1 => None,
                2 => Some(Unit::Word),
                _ => Some(Unit::Line),
            };
            if let Some((unit, first)) = unit.and_then(|unit| Some((unit, self.unit_at(unit, at)?)))
            {
                self.select_page(first.start, first.end, true);
                if let Some(selection) = &mut self.in_place.selection {
                    selection.grows_by = Some((unit, first));
                }
                // Without what egui painted for its own.
                ui.ctx().request_discard("the page selects the word");
                return;
            }
        }
        let version = self.content_version;
        match &mut self.in_place.selection {
            Some(selection) if shift && selection.version == version => {
                if let Some((_, first)) = selection.grows_by.take() {
                    selection.anchor = if at < first.start {
                        first.end
                    } else {
                        first.start
                    };
                }
                selection.head = at;
                selection.dragging = true;
            }
            _ if shift && self.in_place.block.is_some() => {
                self.in_place.press = Some(Press::Block);
                self.begin_drag(ui, pos);
            }
            _ => {
                self.in_place.selection = None;
                self.in_place.press = Some(Press::Text(at));
            }
        }
    }

    /// The press became a drag: over the page's text, or out of the open
    /// block, which closes.
    fn begin_drag(&mut self, ui: &egui::Ui, pos: egui::Pos2) {
        let anchor = match self.in_place.press {
            Some(Press::Text(at)) => at,
            Some(Press::Block) => {
                let gap = self.cache.block_gap_rect();
                let left =
                    gap.is_none_or(|gap| pos.y < gap.top() - 6.0 || pos.y > gap.bottom() + 6.0);
                let state = self.block_state(ui.ctx()).filter(|_| left);
                let Some(state) = state else {
                    return;
                };
                state.anchor
            }
            None => return,
        };
        let from_block = matches!(self.in_place.press, Some(Press::Block));
        self.in_place.press = None;
        let Some(head) = source_at(self.cache.text_rows(), pos) else {
            return;
        };
        let (mut anchor, mut head) = (anchor, head);
        if let Some(block) = &self.in_place.block {
            ui.memory_mut(|m| m.surrender_focus(block.id()));
            // The text shown so far is the one from before the edit.
            let change = self.close_block_with();
            let map = |at| change.as_ref().map_or(at, |change: &Change| change.map(at));
            head = map(head);
            if !from_block {
                anchor = map(anchor);
            }
            anchor = anchor.min(self.content.len());
            ui.ctx().request_discard("the selection leaves the block");
        }
        ui.ctx()
            .with_plugin(|state: &mut LabelSelectionState| state.clear_selection());
        self.select_page(anchor, head, true);
    }

    fn follow_drag(&mut self, ui: &egui::Ui, pane: egui::Rect, pos: egui::Pos2) {
        let version = self.content_version;
        let Some(grows_by) = self
            .in_place
            .selection
            .as_ref()
            .filter(|selection| selection.dragging && selection.version == version)
            .map(|selection| selection.grows_by.clone())
        else {
            return;
        };
        ui.set_cursor_icon(egui::CursorIcon::Text);
        let inside = pane.shrink(1.0).clamp(pos);
        let head = source_at(self.cache.text_rows(), inside);
        let ends = head.map(|at| match &grows_by {
            None => (None, at),
            Some((unit, first)) => {
                let here = self.unit_at(*unit, at).unwrap_or(at..at);
                if here.start < first.start {
                    (Some(first.end), here.start)
                } else {
                    (Some(first.start), here.end.max(first.end))
                }
            }
        });
        if let (Some((anchor, head)), Some(selection)) = (ends, &mut self.in_place.selection) {
            selection.anchor = anchor.unwrap_or(selection.anchor);
            selection.head = head;
        }
        let past = (pos.y - pane.bottom() + SCROLL_EDGE).max(0.0)
            - (pane.top() + SCROLL_EDGE - pos.y).max(0.0);
        if past != 0.0 {
            // At once at a fair pace: a maximised window leaves no room past it.
            let speed = past.signum() * 200.0 + past.clamp(-120.0, 120.0) * 20.0;
            let step = speed * ui.input(|i| i.stable_dt.min(0.05));
            let last = (self.last_content_height - self.last_viewport_height).max(0.0);
            let to = (self.scroll_offset + step).clamp(0.0, last);
            if to != self.scroll_offset {
                self.pending_scroll_offset = Some(to);
                ui.ctx().request_repaint();
            }
        }
    }

    fn paint_page_selection(&mut self, ui: &egui::Ui, pane: egui::Rect, column: egui::Rangef) {
        let Some(range) = self.page_selection() else {
            return;
        };
        let known = self
            .in_place
            .selection
            .as_ref()
            .and_then(|selection| selection.taken.clone())
            .filter(|taken| taken.of == range);
        let taken = match known {
            Some(taken) => taken,
            None => {
                let shape = self.shape_of(&range);
                let taken = Taken {
                    // Preview takes the letters marked, no more.
                    range: if self.is_editing() {
                        shape.taken(&self.content, range.clone())
                    } else {
                        range.clone()
                    },
                    of: range,
                    pictures: shape.pictures,
                };
                if let Some(selection) = &mut self.in_place.selection {
                    selection.taken = Some(taken.clone());
                }
                taken
            }
        };
        let visuals = ui.visuals();
        let fill = visuals.selection.bg_fill;
        let rows = self.cache.text_rows();
        let marks: Vec<egui::Rect> = rows
            .iter()
            .flat_map(|row| row.marked(&taken.range))
            .filter(|mark| mark.intersects(pane))
            .map(|mark| mark.expand2(egui::vec2(0.5, 0.0)))
            .collect();
        paint_under_text(ui, &marks);
        // Pictures, diagrams, rules: marked as a whole.
        let painter = ui.painter().with_clip_rect(pane);
        let to_screen = pane.top() - self.scroll_offset;
        let view = self.scroll_offset..self.scroll_offset + pane.height();
        for block in self.cache.measured_blocks(self.id, view) {
            let inside = |picture: &Range<usize>| {
                block.source.contains(&picture.start)
                    && taken.range.start <= picture.start
                    && picture.end <= taken.range.end
            };
            if taken.pictures.iter().any(inside) {
                let y = egui::Rangef::new(to_screen + block.top, to_screen + block.bottom);
                let left = rows.iter().map(|row| row.rect.left());
                let left = left.fold(column.max, f32::min).max(column.min);
                let rect = egui::Rect::from_x_y_ranges(left..=column.max, y);
                painter.rect_filled(rect, 2.0, fill.gamma_multiply(0.4));
            }
        }
        let reveal =
            self.in_place.selection.as_mut().and_then(|selection| {
                std::mem::take(&mut selection.reveal).then_some(selection.head)
            });
        if let Some(head) = reveal {
            let shown = rows.iter().any(|row| {
                let source = row.source();
                (source.start..=source.end).contains(&head) && pane.contains_rect(row.rect)
            });
            if !shown {
                self.jump_to_source(head.min(self.content.len()));
            }
        }
    }
}

/// Fill `marks` right behind the text they are for, over the page and the
/// ground of code. What is painted over text takes its contrast.
fn paint_under_text(ui: &egui::Ui, marks: &[egui::Rect]) {
    if marks.is_empty() {
        return;
    }
    let mut left = marks.to_vec();
    let page = ui.visuals().panel_fill;
    let selection = ui.visuals().selection.bg_fill;
    ui.ctx().graphics_mut(|graphics| {
        let Some(list) = graphics.get_mut(ui.layer_id()) else {
            return;
        };
        // By its rows: a wrapped text spans the pieces beside its last one.
        let texts: Vec<(usize, egui::Color32, Vec<egui::Rect>)> = list
            .all_entries()
            .enumerate()
            .filter_map(|(index, entry)| match &entry.shape {
                egui::Shape::Text(text) => {
                    let rows = text.galley.rows.iter();
                    let on_screen = |row: &egui::epaint::text::PlacedRow| {
                        row.rect().translate(text.pos.to_vec2()).expand(1.0)
                    };
                    let fill = selection_behind(text, page, selection);
                    Some((index, fill, rows.map(on_screen).collect()))
                }
                _ => None,
            })
            .collect();
        for (index, fill, rows) in texts {
            let mut shapes = Vec::new();
            left.retain(|mark| {
                let here = rows.iter().any(|row| row.contains(mark.center()));
                if here {
                    shapes.push(egui::Shape::rect_filled(*mark, 0.0, fill));
                }
                !here
            });
            if !shapes.is_empty() {
                list.mutate_shape(ShapeIdx(index), |entry| {
                    shapes.push(entry.shape.clone());
                    entry.shape = egui::Shape::Vec(shapes);
                });
            }
        }
    });
}

/// The selection's colour behind `text`: as strong as leaves its own colours,
/// those of code and quotes among them, readable. It covers what is behind
/// it, so nothing shows where two marks meet.
fn selection_behind(
    text: &egui::epaint::TextShape,
    page: egui::Color32,
    selection: egui::Color32,
) -> egui::Color32 {
    const READABLE: f32 = 4.6;
    let colors: Vec<egui::Color32> = match text.override_text_color {
        Some(color) => vec![color],
        None => {
            let sections = text.galley.job.sections.iter();
            let mut colors: Vec<_> = sections
                .map(|section| match section.format.color {
                    egui::Color32::PLACEHOLDER => text.fallback_color,
                    color => color,
                })
                .collect();
            colors.dedup();
            colors
        }
    };
    let steps = (6..=17).rev().map(|step| step as f32 * 0.05);
    let mut shades = steps.map(|part| page.lerp_to_gamma(selection, part));
    let readable = |shade: &egui::Color32| {
        colors
            .iter()
            .all(|color| contrast(*color, *shade) >= READABLE)
    };
    shades
        .find(readable)
        .unwrap_or(page.lerp_to_gamma(selection, 0.3))
}

fn is_select_all(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Key { key: egui::Key::A, pressed: true, modifiers, .. }
        if modifiers.command && !modifiers.shift && !modifiers.alt)
}

/// Whether the key undoes (`Some(false)`) or redoes.
fn undo_or_redo(event: &egui::Event) -> Option<bool> {
    match event {
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if modifiers.ctrl && !modifiers.alt => match key {
            egui::Key::Z => Some(modifiers.shift),
            egui::Key::Y if !modifiers.shift => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// WCAG's contrast ratio.
fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let light = |color: egui::Color32| {
        let [r, g, b, _] = egui::Rgba::from(color).to_array();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What a key at the edge of the open block does.
#[derive(Clone, Copy, Debug)]
enum EdgeKey {
    All,
    Undo,
    Extend(bool),
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::{Options, Parser};

    fn shape(text: &str) -> Shape {
        let events: Vec<_> = Parser::new_ext(text, Options::all())
            .into_offset_iter()
            .collect();
        Shape::of(text, &events)
    }

    /// The text and the selection, which `‹` and `›` stand around.
    fn split(marked: &str) -> (String, Range<usize>) {
        let start = marked.find('‹').expect("a start");
        let text = marked.replacen('‹', "", 1);
        let end = text.find('›').expect("an end");
        (text.replacen('›', "", 1), start..end)
    }

    /// The text after the removal, with `|` at the caret.
    fn removed(marked: &str, typed: &str) -> String {
        let (mut text, range) = split(marked);
        let original = text.clone();
        let (change, caret) = shape(&text).removal(&text, range, typed);
        assert!(change.apply(&mut text), "{change:?} fits {original:?}");
        let mut back = text.clone();
        assert!(change.reversed().apply(&mut back));
        assert_eq!(back, original);
        text.insert(caret, '|');
        text
    }

    fn copied(marked: &str) -> String {
        let (text, range) = split(marked);
        shape(&text).copied(&text, range)
    }

    #[test]
    fn two_paragraphs_become_one() {
        assert_eq!(removed("One ‹two.\n\nThree› four.\n", ""), "One | four.\n");
        assert_eq!(
            removed("One ‹two.\n\nThree› four.\n", "x"),
            "One x| four.\n"
        );
        assert_eq!(removed("A‹.\n\nB.\n\nC›.\n", ""), "A|.\n");
    }

    #[test]
    fn whole_blocks_go_with_their_signs_and_blank_lines() {
        assert_eq!(removed("A.\n\n# ‹B\n\nC.›\n\nD.\n", ""), "A.\n\n|D.\n");
        assert_eq!(removed("A.\n\n‹B.\n\nC.›\n", ""), "A.\n|");
        assert_eq!(removed("‹A.\n\nB.›\n\nC.\n", ""), "|C.\n");
        assert_eq!(removed("- a\n- ‹b\n- c›\n- d\n", ""), "- a\n|- d\n");
        assert_eq!(removed("- a\n- ‹b\n- c›\n\nEnd.\n", ""), "- a\n\n|End.\n");
        // Typed over, they become one of the first's kind.
        assert_eq!(
            removed("A.\n\n# ‹B\n\nC.›\n\nD.\n", "x"),
            "A.\n\n# x|\n\nD.\n"
        );
        assert_eq!(removed("‹A.\n\nB.›\n", "xy"), "xy|\n");
    }

    #[test]
    fn what_is_left_keeps_its_own_signs() {
        assert_eq!(removed("‹A.\n\n- b› c\n- d\n", ""), "- | c\n- d\n");
        assert_eq!(removed("‹A.\n\n## B› c\n", ""), "## | c\n");
        assert_eq!(
            removed("A ‹b\n\nTitle› c\n=====\n\nD.\n", ""),
            "A | c\n\nD.\n"
        );
        assert_eq!(
            removed("- one ‹two\n- three› four\n- five\n", ""),
            "- one | four\n- five\n"
        );
        assert_eq!(removed("> a ‹b\n>\n> c› d\n", ""), "> a | d\n");
    }

    #[test]
    fn the_rest_of_a_list_stays_a_list() {
        assert_eq!(removed("A ‹b\n\n1. c› d\n2. e\n", ""), "A | d\n\n2. e\n");
        assert_eq!(removed("A‹.\n\n- b›\n- c\n\nD.\n", ""), "A|\n\n- c\n\nD.\n");
        assert_eq!(
            removed("A‹.\n\n- b›\n    - c\n      - d\n- e\n", ""),
            "A|\n\n- c\n  - d\n- e\n"
        );
        assert_eq!(
            removed("A‹.\r\n\r\n- b›\r\n- c\r\n", ""),
            "A|\r\n\r\n- c\r\n"
        );
    }

    #[test]
    fn signs_cut_in_half_are_put_right() {
        assert_eq!(removed("A **bo‹ld** b\n\nc› d\n", ""), "A **bo**| d\n");
        assert_eq!(
            removed("A **bold ‹text** b\n\nc› d\n", ""),
            "A **bold** | d\n"
        );
        assert_eq!(removed("A ‹b\n\nc **bo›ld** d\n", ""), "A |**ld** d\n");
        assert_eq!(removed("A ‹b\n\nc **bo› ld** d\n", ""), "A | **ld** d\n");
        assert_eq!(
            removed("A **bo‹ld**\n\n*sl›ant* d\n", "x"),
            "A **box|***ant* d\n"
        );
        assert_eq!(
            removed("See [the ‹page](https://a.example)\n\nand› more\n", ""),
            "See [the](https://a.example) | more\n"
        );
        assert_eq!(removed("A `co‹de` b\n\nc› d\n", ""), "A `co`| d\n");
        // Within one pair nothing is cut.
        assert_eq!(removed("A **b‹ol›d** c\n", ""), "A **b|d** c\n");
        // All of it: the signs go too.
        assert_eq!(removed("A **‹bold›** c\n", ""), "A | c\n");
        assert_eq!(removed("A ***‹both›*** c\n", ""), "A | c\n");
        assert_eq!(removed("A [‹link›](https://a.example) c\n", ""), "A | c\n");
    }

    #[test]
    fn one_block_keeps_its_kind() {
        assert_eq!(removed("# ‹Title›\n\nA.\n", ""), "# |\n\nA.\n");
        assert_eq!(removed("- ‹a›\n- b\n", "x"), "- x|\n- b\n");
        assert_eq!(removed("```\na‹b\nc›d\n```\n", ""), "```\na|d\n```\n");
    }

    #[test]
    fn tables_and_code_are_taken_whole_or_stay() {
        let table = "| a | b |\n|---|---|\n| c | d |\n";
        assert_eq!(
            removed(
                &format!("A ‹x\n\n{}\nB.\n", table.replace("a |", "a› |")),
                ""
            ),
            "A |\n\nB.\n"
        );
        assert_eq!(
            removed("A ‹x\n\n```\nco›de\n```\n\nB.\n", ""),
            "A |\n\nB.\n"
        );
        assert_eq!(removed("```\nco‹de\n```\n\nB› c.\n", ""), "| c.\n");
        // Within one table the cells are emptied.
        assert_eq!(
            removed("| a‹a | bb |\n|---|---|\n| cc› | dd |\n", ""),
            "| a| |  |\n|---|---|\n|  | dd |\n"
        );
        assert_eq!(
            removed("| a‹a›b | c |\n|---|---|\n", ""),
            "| a|b | c |\n|---|---|\n"
        );
    }

    #[test]
    fn blocks_without_text_go_too() {
        assert_eq!(removed("A.\n\n‹---\n\n›B.\n", ""), "A.\n\n|B.\n");
        assert_eq!(
            removed("A ‹b.\n\n![pic](p.png)\n\n---\n\nC› d.\n", ""),
            "A | d.\n"
        );
    }

    #[test]
    fn a_copy_is_markdown_of_its_own() {
        assert_eq!(copied("A **bo‹ld** b\n\nc› d\n"), "**ld** b\n\nc");
        assert_eq!(copied("A ‹b\n\nc **bo›ld** d\n"), "b\n\nc **bo**");
        assert_eq!(copied("A **b‹ol›d** c\n"), "**ol**");
        assert_eq!(copied("# ‹Title\n\nText.›\n"), "# Title\n\nText.");
        assert_eq!(copied("# ‹Title›\n"), "Title");
        assert_eq!(copied("- ‹a\n- b›\n"), "- a\n- b");
        assert_eq!(
            copied("A [‹link›](https://a.example) c\n"),
            "[link](https://a.example)"
        );
    }

    /// Whatever is selected, the rest of the document is untouched, and what
    /// was outside the selection is still there.
    #[test]
    fn every_selection_can_be_taken_out_and_put_back() {
        let text = "# T *i*\n\nSome **bo ld** and `co` [li](u) x.\nSoft.\n\n- a\n  - b\n\n\
                    1. n\n\n| q | r |\n|---|---|\n| s | t |\n\n> u\n\n```\nv\nw\n```\n\n\
                    ![p](q.png)\n\n---\n\nשלום[^1] é.\n\n[^1]: note\n";
        let shape = shape(text);
        let at: Vec<usize> = (0..=text.len())
            .filter(|&at| text.is_char_boundary(at))
            .collect();
        for &start in &at {
            for &end in at.iter().filter(|&&end| end > start) {
                for typed in ["", "x"] {
                    let (change, caret) = shape.removal(text, start..end, typed);
                    let mut new = text.to_owned();
                    let what = format!("{:?} -> {change:?}", &text[start..end]);
                    assert!(change.apply(&mut new), "{what}");
                    assert!(new.is_char_boundary(caret), "{what}");
                    assert!(change.start <= caret.max(change.start), "{what}");
                    assert!(change.reversed().apply(&mut new) && new == text, "{what}");
                }
                shape.copied(text, start..end);
            }
        }
    }
}
