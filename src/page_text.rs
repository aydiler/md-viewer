// SPDX-License-Identifier: GPL-3.0-or-later
//! The text a stretch of the document shows (devlog 276): what Preview copies,
//! and the words and lines a double and a triple click take there. It is read
//! from the parsed events, so it does not need the text to be on screen.

use std::ops::Range;

use eframe::egui::text::CCursor;
use eframe::egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
use egui_commonmark_extended::{details::html_text, html, html_table, shown_text};
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

type Events<'a> = [(Event<'a>, Range<usize>)];

/// What stands between two pieces of text.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Gap {
    Space,
    /// Between the cells of a table's row.
    Cell,
    Line,
    Blank,
}

enum Part<'a> {
    /// Text, the source bytes it is shown for, and whether those are the
    /// text itself. Where they are not (`&amp;`) it is taken as a whole.
    Text(&'a str, Range<usize>, bool),
    Gap(Gap),
}

/// What decides which text of the source shows.
pub(crate) struct Hidden<'a> {
    /// The folded part of the document that a place is in.
    pub(crate) folded: &'a dyn Fn(usize) -> Option<Range<usize>>,
    /// The tags of `<details>` blocks.
    pub(crate) tags: &'a [Range<usize>],
}

impl Hidden<'_> {
    fn has_tags(&self, range: &Range<usize>) -> bool {
        let first = self.tags.partition_point(|tag| tag.end <= range.start);
        self.tags
            .get(first)
            .is_some_and(|tag| tag.start < range.end)
    }
}

/// Give `part` the shown text of `events`, those of whole blocks of `text`.
fn visit(text: &str, events: &Events<'_>, hidden: &Hidden<'_>, mut part: impl FnMut(Part<'_>)) {
    let (mut lists, mut images) = (0_usize, 0_usize);
    let (mut diagram, mut verbatim) = (false, false);
    // An item's first paragraph starts on the item's own line.
    let mut item_starts = false;
    let mut raw_html: Option<(String, Range<usize>)> = None;
    let mut folded_until = 0;
    for (event, span) in events {
        if span.start < folded_until {
            continue;
        }
        if let Event::Start(_) | Event::Html(_) | Event::Rule = event {
            if let Some(folded) = (hidden.folded)(span.start) {
                folded_until = folded.end;
                continue;
            }
        }
        let lead = std::mem::take(&mut item_starts);
        let is_source = |shown: &str, at: &Range<usize>| text.get(at.clone()) == Some(shown);
        match event {
            Event::Start(tag) => match tag {
                Tag::Image { .. } => images += 1,
                Tag::Item => {
                    part(Part::Gap(Gap::Line));
                    item_starts = true;
                }
                Tag::List(_) => {
                    let inner = lists > 0;
                    lists += 1;
                    part(Part::Gap(if inner { Gap::Line } else { Gap::Blank }));
                }
                Tag::Paragraph if lead => {}
                Tag::DefinitionListTitle | Tag::DefinitionListDefinition => {
                    part(Part::Gap(Gap::Line));
                }
                Tag::CodeBlock(kind) => {
                    diagram = matches!(kind, CodeBlockKind::Fenced(info)
                        if info.trim() == "mermaid");
                    verbatim = true;
                    part(Part::Gap(Gap::Blank));
                }
                Tag::MetadataBlock(_) => {
                    verbatim = true;
                    part(Part::Gap(Gap::Blank));
                }
                Tag::HtmlBlock => {
                    raw_html = Some((String::new(), span.start..span.start));
                    part(Part::Gap(Gap::Blank));
                }
                Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::BlockQuote(_)
                | Tag::FootnoteDefinition(_)
                | Tag::DefinitionList
                | Tag::Table(_) => part(Part::Gap(Gap::Blank)),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Image => images = images.saturating_sub(1),
                TagEnd::TableCell => part(Part::Gap(Gap::Cell)),
                TagEnd::Item
                | TagEnd::Paragraph
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition => part(Part::Gap(Gap::Line)),
                TagEnd::List(_) => {
                    lists = lists.saturating_sub(1);
                    part(Part::Gap(if lists > 0 { Gap::Line } else { Gap::Blank }));
                }
                TagEnd::HtmlBlock => {
                    if let Some((shown, at)) = raw_html.take() {
                        visit_html(&shown, at, text, hidden, &mut part);
                    }
                    part(Part::Gap(Gap::Blank));
                }
                TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => {
                    (diagram, verbatim) = (false, false);
                    part(Part::Gap(Gap::Blank));
                }
                TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::FootnoteDefinition
                | TagEnd::DefinitionList
                | TagEnd::Table => part(Part::Gap(Gap::Blank)),
                _ => {}
            },
            // Pictures and diagrams show none.
            _ if images > 0 || diagram => {}
            Event::Text(shown) if verbatim => {
                part(Part::Text(shown, span.clone(), is_source(shown, span)));
            }
            Event::Text(shown) => shown_text(shown, span, |piece, at| {
                let exact = is_source(piece, &at);
                part(Part::Text(piece, at, exact));
            }),
            Event::Code(shown) => {
                let whole = text.get(span.clone()).unwrap_or_default();
                match whole.find(shown.as_ref()) {
                    Some(lead) => {
                        let start = span.start + lead;
                        part(Part::Text(shown, start..start + shown.len(), true));
                    }
                    None => part(Part::Text(shown, span.clone(), false)),
                }
            }
            Event::InlineMath(_) | Event::DisplayMath(_) => {
                // A picture on the page: as it is written.
                if let Some(written) = text.get(span.clone()) {
                    part(Part::Text(written, span.clone(), false));
                }
            }
            Event::FootnoteReference(label) => {
                part(Part::Text(&format!("[{label}]"), span.clone(), false));
            }
            Event::SoftBreak => part(Part::Gap(Gap::Space)),
            Event::HardBreak => part(Part::Gap(Gap::Line)),
            Event::Rule => part(Part::Gap(Gap::Blank)),
            Event::Html(shown) => match &mut raw_html {
                Some((all, at)) => {
                    all.push_str(shown);
                    at.end = at.end.max(span.end);
                }
                None => visit_html(shown, span.clone(), text, hidden, &mut part),
            },
            Event::InlineHtml(_) | Event::TaskListMarker(_) => {}
        }
    }
}

/// A block of HTML shows as a table, as its text, or as it is written.
fn visit_html(
    shown: &str,
    at: Range<usize>,
    text: &str,
    hidden: &Hidden<'_>,
    part: &mut impl FnMut(Part<'_>),
) {
    if let Some(table) = html_table::parse_html_table(shown) {
        for row in table.header.iter().chain(&table.rows) {
            for cell in row {
                part(Part::Text(cell.text.trim(), at.clone(), false));
                part(Part::Gap(Gap::Cell));
            }
            part(Part::Gap(Gap::Line));
        }
    } else if hidden.has_tags(&at) || html::parse_fragment(shown).has_images() {
        part(Part::Text(&html_text(shown), at, false));
    } else {
        let exact = text.get(at.clone()) == Some(shown);
        part(Part::Text(shown, at, exact));
    }
}

/// The part of `shown` that `range` takes, with its source bytes.
fn cut<'a>(
    shown: &'a str,
    at: &Range<usize>,
    exact: bool,
    range: &Range<usize>,
) -> Option<(&'a str, Range<usize>)> {
    let both = at.start.max(range.start)..at.end.min(range.end);
    if both.is_empty() {
        return None;
    }
    if !exact {
        return Some((shown, at.clone()));
    }
    let piece = shown.get(both.start - at.start..both.end - at.start)?;
    Some((piece, both))
}

/// The text `range` shows, for the clipboard: blank lines between blocks, and
/// a tab between the cells of a table.
pub(crate) fn plain(
    text: &str,
    events: &Events<'_>,
    hidden: &Hidden<'_>,
    range: &Range<usize>,
) -> String {
    let mut out = String::new();
    let mut gap: Option<Gap> = None;
    let mut cells = 0;
    visit(text, events, hidden, |part| match part {
        Part::Gap(Gap::Cell) => cells += 1,
        Part::Gap(next) => {
            if next >= Gap::Line {
                cells = 0;
            }
            if gap.is_none_or(|gap| gap < next) {
                gap = Some(next);
            }
        }
        Part::Text(shown, at, exact) => {
            let Some((piece, _)) = cut(shown, &at, exact, range) else {
                return;
            };
            if piece.is_empty() {
                return;
            }
            let gap = gap.take();
            let cells = std::mem::take(&mut cells);
            if !out.is_empty() {
                let lines = match gap {
                    Some(Gap::Blank) => 2,
                    Some(Gap::Line) => 1,
                    _ => 0,
                };
                // Code brings the end of its last line itself.
                let there = out.len() - out.trim_end_matches('\n').len();
                out.extend(std::iter::repeat_n('\n', lines - there.min(lines)));
                out.extend(std::iter::repeat_n('\t', cells));
                let apart = out.ends_with(char::is_whitespace);
                if gap == Some(Gap::Space) && !apart {
                    out.push(' ');
                }
            }
            out.push_str(piece);
        }
    });
    out.truncate(out.trim_end_matches('\n').len());
    out
}

/// The word at source byte `at` of the running text `line`, as egui finds it
/// for a double click on a label.
pub(crate) fn word_at(
    text: &str,
    events: &Events<'_>,
    hidden: &Hidden<'_>,
    line: &Range<usize>,
    at: usize,
) -> Option<Range<usize>> {
    let mut shown = String::new();
    let mut letters: Vec<Range<usize>> = Vec::new();
    visit(text, events, hidden, |part| match part {
        Part::Text(piece, from, exact) => {
            let Some((piece, from)) = cut(piece, &from, exact, line) else {
                return;
            };
            for (byte, char) in piece.char_indices() {
                shown.push(char);
                letters.push(if exact {
                    from.start + byte..from.start + byte + char.len_utf8()
                } else {
                    from.clone()
                });
            }
        }
        Part::Gap(_) => {
            if let Some(last) = letters.last().map(|last| last.end) {
                shown.push(' ');
                letters.push(last..last);
            }
        }
    });
    let before = letters.iter().filter(|letter| letter.start < at).count();
    let cursor = CCursor::new(before);
    let first = ccursor_previous_word(&shown, cursor).index.0;
    let last = ccursor_next_word(&shown, cursor).index.0;
    let start = letters.get(first)?.start;
    let end = letters.get(last.checked_sub(1)?)?.end;
    (start < end).then_some(start..end)
}
