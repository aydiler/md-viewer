use egui_commonmark_backend_extended::glue::{leading_run, BodyRow, CODE_PAD};
use std::collections::HashMap;
use std::fmt::Write;
use std::hash::{Hash, Hasher};
use std::iter::Peekable;
use std::ops::Range;

use crate::{CommonMarkCache, CommonMarkOptions};

use egui::{self, Id, Pos2, TextStyle, Ui};

use crate::List;
use egui_commonmark_backend_extended::elements::{
    at_quote_edge, blockquote, blockquote_frame, footnote_number, footnote_reference,
    footnote_rule, heading_end_spacing, heading_start_spacing, newline, paint_blockquote_bar,
    paragraph_end_spacing, rule, task_box_clicked, ImmutableCheckbox, QuoteEdge,
};
use egui_commonmark_backend_extended::html::{HtmlFragment, HtmlImage, HtmlPiece};
use egui_commonmark_backend_extended::html_table::HtmlCell;
use egui_commonmark_backend_extended::misc::*;
use egui_commonmark_backend_extended::pulldown::*;
use pulldown_cmark::{CowStr, HeadingLevel};
use unicode_segmentation::UnicodeSegmentation;

/// Search-match highlight kind for a single rendered text segment.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum HighlightKind {
    None,
    Match,
    Active,
}

impl HighlightKind {
    fn background_color(self, ui: &Ui) -> Option<egui::Color32> {
        let dark = ui.style().visuals.dark_mode;
        match self {
            HighlightKind::None => None,
            HighlightKind::Match => Some(if dark {
                egui::Color32::from_rgb(76, 70, 38)
            } else {
                egui::Color32::from_rgb(255, 229, 127)
            }),
            HighlightKind::Active => Some(if dark {
                egui::Color32::from_rgb(128, 84, 16)
            } else {
                egui::Color32::from_rgb(255, 167, 38)
            }),
        }
    }
}

/// One borrowed visible segment plus its exact identity in raw Markdown source.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EmojiTextSegment<'a> {
    rendered: &'a str,
    source_range: Range<usize>,
    raw: &'a str,
    replaced: bool,
}

/// Visit recognized `:shortcode:` replacements without allocating unchanged text.
fn visit_emoji_text_segments<'a>(
    text: &'a str,
    span: &Range<usize>,
    mut visit: impl FnMut(EmojiTextSegment<'a>),
) {
    // Transformed pulldown text cannot be mapped safely back to original source bytes.
    if text.len() != span.len() {
        visit(EmojiTextSegment {
            rendered: text,
            source_range: span.clone(),
            raw: text,
            replaced: false,
        });
        return;
    }

    let mut plain_start = 0usize;
    let mut search_from = 0usize;
    let mut replaced_any = false;

    while let Some(open_rel) = text[search_from..].find(':') {
        let open = search_from + open_rel;
        let name_start = open + 1;
        let Some(close_rel) = text[name_start..].find(':') else {
            break;
        };
        let close = name_start + close_rel;
        let name = &text[name_start..close];

        if !name.is_empty() {
            if let Some(emoji) = emojis::get_by_shortcode(name) {
                if plain_start < open {
                    visit(EmojiTextSegment {
                        rendered: &text[plain_start..open],
                        source_range: span.start + plain_start..span.start + open,
                        raw: &text[plain_start..open],
                        replaced: false,
                    });
                }

                let raw_end = close + 1;
                visit(EmojiTextSegment {
                    rendered: emoji.as_str(),
                    source_range: span.start + open..span.start + raw_end,
                    raw: &text[open..raw_end],
                    replaced: true,
                });
                replaced_any = true;
                plain_start = raw_end;
                search_from = raw_end;
                continue;
            }
        }

        // Keep unknown syntax literal while searching later openers in this event.
        search_from = name_start;
    }

    if !replaced_any {
        visit(EmojiTextSegment {
            rendered: text,
            source_range: span.clone(),
            raw: text,
            replaced: false,
        });
    } else if plain_start < text.len() {
        visit(EmojiTextSegment {
            rendered: &text[plain_start..],
            source_range: span.start + plain_start..span.end,
            raw: &text[plain_start..],
            replaced: false,
        });
    }
}

/// Only ordinary visible text may expand; image alt text and code blocks stay literal.
fn emoji_expansion_is_eligible(in_image: bool, in_code_block: bool) -> bool {
    !in_image && !in_code_block
}

/// Resolve one indivisible replacement against source-authoritative search ranges.
fn highlight_for_source_span(
    source_span: &Range<usize>,
    ranges: &[Range<usize>],
    active: Option<&Range<usize>>,
) -> HighlightKind {
    let overlaps =
        |range: &Range<usize>| range.start < source_span.end && source_span.start < range.end;

    if active.is_some_and(overlaps) {
        HighlightKind::Active
    } else if ranges.iter().any(overlaps) {
        HighlightKind::Match
    } else {
        HighlightKind::None
    }
}

/// Visit borrowed text slices tagged with exact source-range highlighting.
/// Assumes non-overlapping source ranges, matching app search production.
fn visit_highlight_segments<'a>(
    text: &'a str,
    span: &Range<usize>,
    ranges: &[Range<usize>],
    active: Option<&Range<usize>>,
    mut visit: impl FnMut(&'a str, HighlightKind),
) {
    let mut cursor = 0usize;
    let mut found = false;

    for range in ranges {
        let start = range.start.max(span.start);
        let end = range.end.min(span.end);
        if start >= end {
            continue;
        }

        let local_start = start - span.start;
        let local_end = end - span.start;
        if !text.is_char_boundary(local_start) || !text.is_char_boundary(local_end) {
            continue;
        }

        found = true;
        if local_start > cursor && text.is_char_boundary(cursor) {
            visit(&text[cursor..local_start], HighlightKind::None);
        }
        let kind = if active == Some(range) {
            HighlightKind::Active
        } else {
            HighlightKind::Match
        };
        visit(&text[local_start..local_end], kind);
        cursor = local_end;
    }

    if !found {
        visit(text, HighlightKind::None);
    } else if cursor < text.len() && text.is_char_boundary(cursor) {
        visit(&text[cursor..], HighlightKind::None);
    }
}

/// Split a long inline-code token into fixed-size chunks so the row-wrap layout
/// can put each chunk on its own row instead of overflowing the content width.
/// Short tokens (<= MAX) pass through unchanged.
///
/// Blind char-count cut (not break-friendly on `/`, `-`, etc.): variable-length
/// segments can still exceed the column at narrow widths and re-introduce the
/// original clipping bug. Fixed-size chunks always fit.
/// Split a YAML frontmatter block into top-level key/value pairs.
///
/// Deliberately not a YAML parser. VS Code renders frontmatter as a flat
/// two-column table and does not descend into nested structures; matching that
/// keeps a de-facto-standard block readable without taking on a YAML
/// dependency and its error modes. Anything that is not a top-level
/// `key: value` line — nested mappings, sequence items, folded scalars — is
/// appended to the preceding value verbatim, so no source text is dropped.
fn parse_frontmatter_pairs(raw: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();

    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }

        // A continuation line is indented, or is a sequence item, or has no
        // colon at all. Only an unindented `key:` starts a new row.
        let is_continuation =
            line.starts_with(char::is_whitespace) || line.trim_start().starts_with('-');
        let split = if is_continuation {
            None
        } else {
            line.find(':')
        };

        match split {
            Some(idx) => {
                let key = line[..idx].trim().to_owned();
                let value = line[idx + 1..].trim().to_owned();
                pairs.push((key, value));
            }
            None => {
                if let Some((_, value)) = pairs.last_mut() {
                    if !value.is_empty() {
                        value.push(' ');
                    }
                    value.push_str(line.trim());
                } else {
                    // Leading junk before any key: keep it visible rather than
                    // silently dropping it.
                    pairs.push((String::new(), line.trim().to_owned()));
                }
            }
        }
    }

    pairs
}

/// Paint a frontmatter block as a two-column key/value table.
fn render_frontmatter_table(ui: &mut Ui, raw: &str, options: &CommonMarkOptions, max_width: f32) {
    let pairs = parse_frontmatter_pairs(raw);
    if pairs.is_empty() {
        return;
    }

    let _ = options;

    // Both the key gap and the value column are derived from `max_width`, never
    // from `ui.available_width()`. That is deliberate: `max_width` comes from
    // `ContentGeometry` (#96) and is identical in the bootstrap pass that
    // records `split_points` and in the slice pass that paints. Deriving either
    // one from the ambient width makes this block's *height* differ between the
    // two passes, which collapses slice selection and blanks the rest of the
    // document — that was #167, and it is why #166's bare `Label::wrap()` had
    // to be reverted.
    const KEY_GAP: f32 = 12.0;
    // Frame::group's two inner margins plus its stroke. Deliberately generous:
    // over-reserving narrows the value column slightly, while under-reserving
    // lets it overflow the frame and clip.
    const FRAME_CHROME: f32 = 24.0;
    const MIN_VALUE_WIDTH: f32 = 80.0;

    let key_width = pairs
        .iter()
        .map(|(key, _)| {
            egui::WidgetText::from(egui::RichText::new(key).strong())
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Body,
                )
                .size()
                .x
        })
        .fold(0.0f32, f32::max);

    let item_spacing = ui.spacing().item_spacing.x;
    let value_width =
        (max_width - key_width - KEY_GAP - item_spacing - FRAME_CHROME).max(MIN_VALUE_WIDTH);

    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_max_width(max_width);
        egui::Grid::new(ui.next_auto_id())
            .num_columns(2)
            .spacing(egui::vec2(item_spacing, 4.0))
            .striped(true)
            .show(ui, |ui| {
                for (key, value) in pairs {
                    // The gap has to be produced *inside* the key cell: the
                    // grid sizes column one to its widest entry, so a long key
                    // otherwise ends flush against its value ("authorJane Doe").
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(key).strong());
                        ui.add_space(KEY_GAP);
                    });
                    // Wrap inside a scope bounded by the precomputed width. A
                    // bare `ui.label` does not wrap, so a long value grew the
                    // column past the frame, which then clipped both the value
                    // and — because the oversized block widens the content
                    // column — the prose of every block after it (#128).
                    ui.scope(|ui| {
                        ui.set_max_width(value_width);
                        ui.add(egui::Label::new(value).wrap());
                    });
                    ui.end_row();
                }
            });
    });
}

/// Inline code at most this many characters long is one label
/// (`inline_code_wrap_segments`).
const INLINE_CODE_SEGMENT_CHARS: usize = 56;

/// The widest a footnote reference's hover preview gets, in points: as
/// wide as a link's.
const FOOTNOTE_PREVIEW_WIDTH: f32 = HOVER_PREVIEW_WIDTH;

fn inline_code_wrap_segments(text: &str) -> Vec<String> {
    const MAX_SEGMENT_CHARS: usize = INLINE_CODE_SEGMENT_CHARS;

    if text.chars().count() <= MAX_SEGMENT_CHARS {
        return vec![text.to_owned()];
    }

    let mut segments = Vec::new();
    let mut current = String::with_capacity(MAX_SEGMENT_CHARS * 4);
    let mut current_len = 0;

    for ch in text.chars() {
        current.push(ch);
        current_len += 1;
        if current_len >= MAX_SEGMENT_CHARS {
            segments.push(std::mem::take(&mut current));
            current_len = 0;
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

/// Source start offsets of the blocks to lay out right to left (#108): the
/// first strong character of their text is right to left (UAX #9 rules P2/P3,
/// like HTML's `dir="auto"`), and they hold nothing the merged layout in
/// `render_rtl_block` cannot carry.
///
/// Three kinds of block are recorded, each by the source start of its opening
/// event:
/// - top-level and blockquote paragraphs and headings (`Start(Paragraph)`,
///   `Start(Heading)`);
/// - list items (`Start(Item)`), judged by their lead text: what comes before
///   the item's first nested block, or its first paragraph in a loose list;
/// - table cells (`Start(TableCell)`).
///
/// Paragraphs inside list items, footnote and definition-list bodies keep the
/// left-to-right path.
fn rtl_block_starts(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
) -> std::collections::HashSet<usize> {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let mut starts = std::collections::HashSet::new();
    // Footnote and definition-list bodies; tables hold no paragraphs.
    let mut containers = 0usize;
    let mut lists = 0usize;
    for (index, (event, span)) in events.iter().enumerate() {
        let rest = &events[index + 1..];
        match event {
            Event::Start(Tag::List(_)) => lists += 1,
            Event::End(TagEnd::List(_)) => lists = lists.saturating_sub(1),
            Event::Start(Tag::FootnoteDefinition(_) | Tag::DefinitionList) => containers += 1,
            Event::End(TagEnd::FootnoteDefinition | TagEnd::DefinitionList) => {
                containers = containers.saturating_sub(1)
            }
            Event::Start(Tag::Paragraph | Tag::Heading { .. })
                if containers == 0 && lists == 0 && block_is_rtl(rest, true, true) =>
            {
                starts.insert(span.start);
            }
            // A paragraph after an item's lead: the item itself covers its
            // first paragraph (devlog 137).
            Event::Start(Tag::Paragraph)
                if containers == 0
                    && lists > 0
                    && !matches!(
                        index.checked_sub(1).map(|i| &events[i].0),
                        Some(Event::Start(Tag::Item))
                    )
                    && block_is_rtl(rest, true, true) =>
            {
                starts.insert(span.start);
            }
            Event::Start(Tag::Item) if containers == 0 && block_is_rtl(rest, true, true) => {
                starts.insert(span.start);
            }
            // An inline formula is painted over a patch of what lies under
            // it: in a table cell, the row's stripe too (devlog 140).
            // Images in cells keep the left-to-right path: table rows reserve
            // the size an image last painted at.
            Event::Start(Tag::TableCell) if block_is_rtl(rest, true, false) => {
                starts.insert(span.start);
            }
            _ => {}
        }
    }
    starts
}

/// Source starts of the blockquotes whose first text starts with `[!`: they
/// may be alerts (`parse_alerts`), which need their first paragraph before
/// anything is laid out, so they are laid out in one piece (devlog 136).
fn alert_quote_starts(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
) -> std::collections::HashSet<usize> {
    use pulldown_cmark::{Event, Tag};
    let mut starts = std::collections::HashSet::new();
    for (index, (event, span)) in events.iter().enumerate() {
        if !matches!(event, Event::Start(Tag::BlockQuote(_))) {
            continue;
        }
        // The text `parse_alerts` reads: everything up to the first end tag
        // or line break, which pulldown-cmark may split into several events
        // (`[`, `!NOTE`, `]`).
        let mut ident = String::new();
        for (event, _) in &events[index + 1..] {
            match event {
                Event::Text(text) => ident.push_str(text),
                Event::End(_) | Event::SoftBreak | Event::HardBreak => break,
                _ => {}
            }
        }
        if ident.trim_start().starts_with("[!") {
            starts.insert(span.start);
        }
    }
    starts
}

/// The indexes `parsed_events` keeps beside a new event stream: right-to-left
/// blocks (#108), quotes that may be alerts (devlog 136), `<details>` regions
/// and heading sections (devlogs 152, 195), and footnotes (devlog 177).
#[derive(Debug, PartialEq)]
struct StreamIndexes {
    rtl: std::collections::HashSet<usize>,
    alerts: std::collections::HashSet<usize>,
    details: egui_commonmark_backend_extended::details::DetailsMap,
    footnotes: egui_commonmark_backend_extended::misc::FootnoteIndex,
    /// The text each piece of prose must share a row with (devlog 243).
    glue: std::collections::HashMap<usize, Box<str>>,
}

/// A stream with at least this many events walks its indexes on scoped
/// threads (devlog 225). Three spawns cost about 0.05 ms; the walks of a
/// 300 KB document (56,000 events) about 1 ms in a row, 0.6 ms on threads.
#[cfg(not(target_arch = "wasm32"))]
const THREADED_WALK_EVENTS: usize = 20_000;

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// Streams `stream_indexes` walked on threads, counted on the calling
    /// thread.
    static THREADED_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The indexes of `events`, parsed from `text`. The four walks only read the
/// stream, so a large one is walked on threads: `folding_map` (the longest)
/// here, the others beside it. At 3 MB that takes 5.7 ms instead of 14.2
/// (devlog 225). Without threads (wasm32, a small stream, a spawn that
/// fails) a walk runs here.
fn stream_indexes(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
    text: &str,
    details: bool,
    headings: bool,
) -> StreamIndexes {
    #[cfg(not(target_arch = "wasm32"))]
    if events.len() >= THREADED_WALK_EVENTS {
        return walk_on_threads(events, text, details, headings);
    }
    walk_in_a_row(events, text, details, headings)
}

/// [`stream_indexes`], one walk after another.
fn walk_in_a_row(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
    text: &str,
    details: bool,
    headings: bool,
) -> StreamIndexes {
    use egui_commonmark_backend_extended::{
        details::folding_map, glue::glue_index, misc::footnote_index,
    };
    StreamIndexes {
        rtl: rtl_block_starts(events),
        alerts: alert_quote_starts(events),
        details: folding_map(events, text, details, headings),
        footnotes: footnote_index(events),
        glue: glue_index(events),
    }
}

/// [`stream_indexes`] with three walks on scoped threads and `folding_map`
/// here. A walk whose thread could not be spawned runs here after it.
#[cfg(not(target_arch = "wasm32"))]
fn walk_on_threads(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
    text: &str,
    details: bool,
    headings: bool,
) -> StreamIndexes {
    use egui_commonmark_backend_extended::{
        details::folding_map, glue::glue_index, misc::footnote_index,
    };
    // A walk that panicked panics here, as it would have in a row.
    fn joined<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
        handle
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
    THREADED_WALKS.with(|count| count.set(count.get() + 1));
    std::thread::scope(|scope| {
        let spawn = |name: &str| std::thread::Builder::new().name(name.to_owned());
        let rtl = spawn("markdown-index-rtl")
            .spawn_scoped(scope, || rtl_block_starts(events))
            .ok();
        let alerts = spawn("markdown-index-alerts")
            .spawn_scoped(scope, || alert_quote_starts(events))
            .ok();
        let footnotes = spawn("markdown-index-footnotes")
            .spawn_scoped(scope, || (footnote_index(events), glue_index(events)))
            .ok();
        let details = folding_map(events, text, details, headings);
        let (footnotes, glue) =
            footnotes.map_or_else(|| (footnote_index(events), glue_index(events)), joined);
        StreamIndexes {
            rtl: rtl.map_or_else(|| rtl_block_starts(events), joined),
            alerts: alerts.map_or_else(|| alert_quote_starts(events), joined),
            details,
            footnotes,
            glue,
        }
    })
}

/// Whether the block whose content starts at `events[0]` is right to left and
/// can be merged into one galley. Stops where the block's inline content ends:
/// its end tag, or, for a list item, the first nested block. `allow_math` lets
/// inline formulas into the galley (`render_rtl_block` reserves their box).
fn block_is_rtl(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
    allow_math: bool,
    allow_images: bool,
) -> bool {
    use pulldown_cmark::{Event, Tag, TagEnd};
    use unicode_bidi::BidiClass;
    let mut first_strong_rtl = None;
    let mut links = 0usize;
    // Inside an image: its alt text is not laid out, so it sets no direction.
    let mut image_depth = 0usize;
    for (index, (event, _)) in events.iter().enumerate() {
        match event {
            // A local image's box is reserved in the galley like a formula's
            // (devlog 141), inside a link among the link's words (devlog 155).
            // A remote one may be blocked, which the left-to-right path draws
            // as a button.
            Event::Start(Tag::Image { dest_url, .. })
                if allow_images
                    && !egui_commonmark_backend_extended::misc::is_remote_image_uri(dest_url) =>
            {
                image_depth += 1
            }
            Event::End(TagEnd::Image) if image_depth > 0 => image_depth -= 1,
            _ if image_depth > 0 => {}
            Event::Start(Tag::Link { .. }) => links += 1,
            Event::End(TagEnd::Link) => links = links.saturating_sub(1),
            // A formula is painted over the box its placeholder reserves; a
            // `math_fn` callback draws widgets, which a galley cannot hold. In
            // a link, the placeholder lies inside the link's click range
            // (devlog 144).
            Event::InlineMath(_) if allow_math && cfg!(feature = "math") => {}
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell,
            ) => break,
            // A loose list item's lead text is wrapped in a paragraph.
            Event::Start(Tag::Paragraph) if index == 0 => {}
            Event::Start(
                Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::BlockQuote(_)
                | Tag::CodeBlock(_)
                | Tag::HtmlBlock
                | Tag::List(_)
                | Tag::Item
                | Tag::FootnoteDefinition(_)
                | Tag::DefinitionList
                | Tag::DefinitionListTitle
                | Tag::DefinitionListDefinition
                | Tag::Table(_)
                | Tag::TableHead
                | Tag::TableRow
                | Tag::TableCell
                | Tag::MetadataBlock(_),
            ) => break,
            Event::Text(text) if first_strong_rtl.is_none() => {
                first_strong_rtl = text
                    .chars()
                    .find_map(|c| match unicode_bidi::bidi_class(c) {
                        BidiClass::L => Some(false),
                        BidiClass::R | BidiClass::AL => Some(true),
                        _ => None,
                    });
            }
            // Inline code is not prose: it never sets the direction. A token
            // long enough to be cut into rows needs `end_row` between its
            // chunks, which one galley cannot express.
            Event::Code(text) if inline_code_wrap_segments(text).len() > 1 => return false,
            // A task item's checkbox comes first (after the paragraph start in a
            // loose list); `render_rtl_item` draws it between text and marker.
            Event::TaskListMarker(_)
                if index == 0
                    || (index == 1 && matches!(events[0].0, Event::Start(Tag::Paragraph))) => {}
            // Widgets that are not text cannot live inside a galley.
            Event::Start(Tag::Image { .. })
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::InlineHtml(_)
            | Event::Html(_)
            | Event::FootnoteReference(_)
            | Event::TaskListMarker(_)
            | Event::Rule => return false,
            _ => {}
        }
    }
    first_strong_rtl == Some(true)
}

/// Text and links of a right-to-left paragraph, collected until its end tag
/// and then drawn as one right-aligned galley (`render_rtl_block`).
#[derive(Default)]
struct RtlBlock {
    texts: Vec<egui::RichText>,
    /// The source bytes of each of `texts`, where known: the galley's rows
    /// are mapped back to them (md-viewer devlog 172).
    sources: Vec<Option<Range<usize>>>,
    /// Each link with the number of `texts` that precede it.
    links: Vec<(usize, crate::Link)>,
    /// A task item's checkbox state and the source span of its marker.
    task: Option<(bool, Range<usize>)>,
    /// Inline formulas, in order.
    math: Vec<RtlMath>,
    /// The stripe egui_extras paints under a table cell's row, if any: a
    /// formula's patch repeats it over the page background (devlog 140).
    stripe: Option<egui::Color32>,
    /// Where the rows go, if not to the right edge as right-to-left text
    /// does: a wrapped table cell's own alignment (devlog 253).
    align: Option<egui::Align>,
}

impl RtlBlock {
    /// Add a piece of text from source bytes `source`, if known.
    fn push_text(&mut self, text: egui::RichText, source: Option<Range<usize>>) {
        self.sources.resize(self.texts.len(), None);
        self.texts.push(text);
        self.sources.push(source);
    }
}

/// A piece of a right-to-left galley's text: its bytes in the galley and
/// the source bytes they came from, if known (md-viewer devlog 172).
type RtlPiece = (Range<usize>, Option<Range<usize>>);

/// A drawn right-to-left galley, where it was placed and its text pieces.
type RtlPlaced = (std::sync::Arc<egui::Galley>, egui::Rect, Vec<RtlPiece>);

/// Where a heading's fold toggle may go (devlog 195).
#[derive(Clone, Copy, Debug)]
struct FoldSpot {
    /// The heading is right to left: the toggle goes on its right.
    rtl: bool,
    /// The column edge the heading starts at.
    lead_x: f32,
    /// Top of the heading's first row.
    top: f32,
    /// Where the heading's last row ends (x, row top).
    trail: (f32, f32),
    /// Height of a row of the heading's font.
    height: f32,
}

/// The source byte of byte `byte` of a right-to-left galley whose text
/// pieces are `pieces`: exact inside a piece as long as its source, in
/// proportion inside another, and the end of the last piece before it for
/// a link's or formula's text, which has none (0 before any piece).
fn rtl_source_of(pieces: &[RtlPiece], byte: usize) -> usize {
    let Some((text, source)) = pieces
        .iter()
        .filter_map(|(text, source)| Some((text, source.as_ref()?)))
        .take_while(|(text, _)| text.start <= byte)
        .last()
    else {
        return 0;
    };
    if byte >= text.end {
        return source.end;
    }
    let into = byte - text.start;
    if text.len() == source.len() {
        source.start + into
    } else {
        source.start + into * source.len() / text.len()
    }
}

/// An inline formula inside a right-to-left block, with how many texts and
/// links precede it, so it keeps its place among them.
struct RtlMath {
    texts: usize,
    links: usize,
    latex: String,
    /// An inline image instead of a formula: its box is reserved and painted
    /// the same way (devlog 141).
    image: Option<crate::Image>,
    /// A formula inside link `links`: how many of the link's text pieces
    /// precede it (devlog 144).
    in_link: Option<usize>,
}

/// The character that reserves an inline formula's box in a right-to-left
/// galley (#108). It has no glyph in the fonts, so epaint draws a replacement
/// box for it; the formula's patch covers that, and it is transparent anyway
/// until selected.
const RTL_MATH_PLACEHOLDER: char = '\u{FFFC}';

/// A formula's placeholder glyphs in a right-to-left galley and what to paint
/// over them.
struct RtlMathSlot {
    /// Number of placeholder glyphs, in galley order.
    count: usize,
    size: egui::Vec2,
    lift: f32,
    /// `None` while the formula is still rendering: a spinner is painted.
    texture: Option<egui::TextureId>,
    /// An inline image, painted from its uri instead of `texture`.
    image: Option<crate::Image>,
}

// Without `math` every formula shows its source.
#[cfg_attr(not(feature = "math"), allow(dead_code))]
enum RtlMathPiece {
    /// Reserve `size` plus `lift` below it, as the left-to-right path does.
    Box {
        size: egui::Vec2,
        lift: f32,
        texture: Option<egui::TextureId>,
    },
    /// Show the source: the formula failed, or math is not compiled in.
    Source,
}

#[cfg(feature = "math")]
fn rtl_math_piece(
    ui: &Ui,
    cache: &mut CommonMarkCache,
    latex: &str,
    options: &CommonMarkOptions,
    width: f32,
) -> RtlMathPiece {
    use egui_commonmark_backend_extended::misc::InlineMathPiece;
    match egui_commonmark_backend_extended::misc::inline_math_piece(
        ui, cache, latex, options, width,
    ) {
        InlineMathPiece::Ready {
            texture,
            draw_size,
            lift,
        } => RtlMathPiece::Box {
            size: draw_size,
            lift,
            texture: Some(texture),
        },
        // `ui.spinner()`'s size, as the left-to-right path shows while rendering.
        InlineMathPiece::Pending => RtlMathPiece::Box {
            size: egui::Vec2::splat(ui.spacing().interact_size.y),
            lift: 0.0,
            texture: None,
        },
        InlineMathPiece::Error(_) => RtlMathPiece::Source,
    }
}

#[cfg(not(feature = "math"))]
fn rtl_math_piece(
    _ui: &Ui,
    _cache: &mut CommonMarkCache,
    _latex: &str,
    _options: &CommonMarkOptions,
    _width: f32,
) -> RtlMathPiece {
    RtlMathPiece::Source
}

/// A formula that cannot be drawn, as its source.
fn rtl_math_source(ui: &Ui, latex: &str) -> egui::RichText {
    egui::RichText::new(format!("${latex}$"))
        .monospace()
        .color(ui.visuals().warn_fg_color)
}

/// Reserve a `width` × `height` box in `job` with transparent placeholder
/// glyphs, bottom-aligned on the line like the text (`valign`). A glyph's
/// advance grows with its font size, so the size sets the width; the size is
/// capped at twice the body size, and a wider formula gets more glyphs,
/// because epaint rasterizes the replacement glyph at every size it is laid
/// out at. Letter spacing cannot do this: epaint adds it before every glyph
/// but a paragraph's first, so it does not stay with one glyph. Returns the
/// number of glyphs, or `None` if the placeholder has no advance to scale.
fn append_math_placeholder(
    ui: &Ui,
    job: &mut egui::text::LayoutJob,
    height: f32,
    width: f32,
    valign: egui::Align,
) -> Option<usize> {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let probe = ui.fonts_mut(|fonts| {
        fonts.layout_job(egui::text::LayoutJob::single_section(
            RTL_MATH_PLACEHOLDER.to_string(),
            egui::TextFormat::simple(body.clone(), egui::Color32::TRANSPARENT),
        ))
    });
    let advance = probe
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map(|glyph| glyph.advance_width)
        .filter(|advance| *advance > 0.0)?;
    let width = width.max(1.0);
    let count = (width / (2.0 * advance)).ceil().max(1.0) as usize;
    let size = body.size * width / (count as f32 * advance);
    let mut format = egui::TextFormat::simple(
        egui::FontId::new(size, body.family),
        egui::Color32::TRANSPARENT,
    );
    format.line_height = Some(height);
    format.valign = valign;
    job.append(&RTL_MATH_PLACEHOLDER.to_string().repeat(count), 0.0, format);
    Some(count)
}

/// Paint each formula over its placeholder glyphs: first a patch of the page
/// background over the whole box, because egui recolours selected glyphs and
/// the placeholders would show; then the image at the top of the box, whose
/// bottom is the row's bottom, as `render_math_with_layout` places it.
fn paint_rtl_math(
    ui: &Ui,
    cache: &mut CommonMarkCache,
    options: &CommonMarkOptions,
    galley: &egui::Galley,
    galley_pos: egui::Pos2,
    slots: Vec<RtlMathSlot>,
    stripe: Option<egui::Color32>,
) {
    // Placeholder glyphs in galley (logical) order: (left, right, top, bottom,
    // ink). The ink is the replacement box epaint draws for the glyph, which
    // can reach below the row.
    let mut glyphs = galley.rows.iter().flat_map(|row| {
        let top = galley_pos.y + row.pos.y;
        let bottom = top + row.size.y;
        let x = galley_pos.x + row.pos.x;
        row.glyphs
            .iter()
            .filter(|glyph| glyph.chr == RTL_MATH_PLACEHOLDER)
            .map(move |glyph| {
                let ink = egui::Rect::from_min_size(
                    egui::pos2(x + glyph.pos.x, top + glyph.pos.y) + glyph.uv_rect.offset,
                    glyph.uv_rect.size,
                );
                (
                    x + glyph.pos.x,
                    x + glyph.pos.x + glyph.advance_width,
                    top,
                    bottom,
                    ink,
                )
            })
    });
    for slot in slots {
        let run: Vec<_> = glyphs.by_ref().take(slot.count).collect();
        let Some(&(_, _, top, bottom, _)) = run.first() else {
            return;
        };
        // A formula fits its galley's width, so its glyphs share a row.
        let on_row: Vec<_> = run.iter().filter(|glyph| glyph.2 == top).collect();
        let (left, right) = on_row.iter().fold((f32::MAX, f32::MIN), |(l, r), glyph| {
            (l.min(glyph.0), r.max(glyph.1))
        });
        let patch = run.iter().fold(
            egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom)),
            |patch, glyph| patch.union(glyph.4),
        );
        if !ui.is_rect_visible(patch) {
            continue;
        }
        ui.painter()
            .rect_filled(patch, 0.0, ui.visuals().panel_fill);
        // In a striped table row, the stripe over the page background, as
        // egui_extras paints it under the cell.
        if let Some(stripe) = stripe {
            ui.painter().rect_filled(patch, 0.0, stripe);
        }
        let image = egui::Rect::from_min_size(
            egui::pos2(left, bottom - (slot.size.y + slot.lift)),
            slot.size,
        );
        if let Some(source) = slot.image {
            paint_rtl_image(ui, cache, options, source, image);
            continue;
        }
        match slot.texture {
            Some(texture) => egui::Image::new(egui::ImageSource::Texture(
                egui::load::SizedTexture::new(texture, slot.size),
            ))
            .paint_at(ui, image),
            None => egui::Spinner::new().paint_at(ui, image),
        }
    }
}

/// The box an inline image takes in a right-to-left galley: the size the
/// left-to-right path would give it (`Image::end`), the size it last painted
/// at while it loads, or a spinner's square before that.
fn rtl_image_size(
    ui: &Ui,
    cache: &CommonMarkCache,
    uri: &str,
    options: &CommonMarkOptions,
    width: f32,
) -> egui::Vec2 {
    let max_width = options.max_width(ui).min(width);
    egui::Image::from_uri(uri)
        .fit_to_original_size(1.0)
        .max_width(max_width)
        .load_and_calc_size(ui, egui::vec2(max_width, f32::INFINITY))
        .or_else(|| cache.observed_image_size(uri))
        .unwrap_or_else(|| egui::Vec2::splat(ui.spacing().interact_size.y))
}

/// Paint an inline image over its placeholder glyphs and give it what the
/// left-to-right path gives it (`Image::end`): a pointing hand, a click that
/// opens the image viewer, the alt text on hover, and its size recorded.
fn paint_rtl_image(
    ui: &Ui,
    cache: &mut CommonMarkCache,
    options: &CommonMarkOptions,
    source: crate::Image,
    rect: egui::Rect,
) {
    egui::Image::from_uri(&source.uri)
        .fit_to_original_size(1.0)
        .paint_at(ui, rect);
    // Recorded once the image has its own size, so measurements taken with the
    // stand-in square are redone (`observe_image_size`, #124).
    if let Ok(egui::load::TexturePoll::Ready { .. }) = ui.ctx().try_load_texture(
        &source.uri,
        egui::TextureOptions::default(),
        egui::load::SizeHint::default(),
    ) {
        cache.observe_image_size(&source.uri, rect.size());
    }
    let id = ui
        .scope_id()
        .with(("rtl_image", rect.min.x as i32, rect.min.y as i32));
    let response = ui.interact(rect, id, egui::Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        if let Ok(egui::load::TexturePoll::Ready { texture }) = ui.ctx().try_load_texture(
            &source.uri,
            egui::TextureOptions::default(),
            egui::load::SizeHint::default(),
        ) {
            cache.set_clicked_image(texture.id, texture.size);
            cache.record_image_gallery(&source.uri, options);
        }
    }
    if !source.alt_text.is_empty() && options.show_alt_text_on_hover {
        response.on_hover_ui_at_pointer(|ui| {
            for alt in source.alt_text {
                ui.label(alt);
            }
        });
    }
}

/// Draw a right-to-left paragraph or heading as one galley whose rows sit
/// flush with the right edge of the reading column (#108).
///
/// The ordinary path emits one label per text piece into a wrapping
/// left-to-right row, and egui only flows a label on from the previous one
/// in left-to-right layouts (`Label::layout_in_ui`). One galley lets epaint
/// wrap and order the whole paragraph, and `Align::RIGHT` puts every row at
/// the right edge. It stays a selectable `Label`, so selection and copy work
/// as for any other text. Links are not separate widgets here: a click is
/// hit-tested against their character ranges.
fn render_rtl_block(
    ui: &mut Ui,
    cache: &mut CommonMarkCache,
    block: RtlBlock,
    column_right: f32,
    max_width: f32,
    options: &CommonMarkOptions,
) -> Option<RtlPlaced> {
    let RtlBlock {
        texts,
        sources,
        links,
        math,
        stripe,
        align,
        ..
    } = block;
    let aligned = align.is_some();
    let align = align.unwrap_or(egui::Align::RIGHT);
    if texts.is_empty() && links.is_empty() && math.is_empty() {
        return None;
    }

    // Paragraphs and headings already start on a fresh row (`try_insert_start`,
    // `end_row` in `start_tag`), so the cursor is at the block's left edge:
    // the column, or past a blockquote's bar.
    let left = ui.cursor().left();
    let right = column_right.min(ui.max_rect().right());
    let width = (right - left).min(max_width).max(0.0);

    let valign = ui.text_valign();
    let link_color = ui.visuals().hyperlink_color;
    let mut job = egui::text::LayoutJob::default();
    // Every U+FFFC in the galley must be a formula's placeholder, so the
    // formulas can be matched to their glyphs in order. U+FFFD has the same
    // UTF-8 length, so swapping it in keeps the sections' byte ranges.
    let append = |job: &mut egui::text::LayoutJob, text: egui::RichText| {
        let from = job.text.len();
        text.append_to(job, ui.style(), egui::FontSelection::Default, valign);
        if job.text[from..].contains(RTL_MATH_PLACEHOLDER) {
            let tail = job.text[from..].replace(RTL_MATH_PLACEHOLDER, "\u{FFFD}");
            job.text.replace_range(from.., &tail);
        }
    };
    // Character range of each link inside `job.text`, with its destination.
    let mut link_spans: Vec<(Range<usize>, String)> = Vec::new();
    // A link's formulas go among its text, so the link's character range,
    // which clicks are hit-tested against, covers them (devlog 144).
    let mut push_link =
        |job: &mut egui::text::LayoutJob,
         link: crate::Link,
         formulas: Vec<RtlMath>,
         push_math: &mut dyn FnMut(&mut egui::text::LayoutJob, RtlMath)| {
            let start = job.text.chars().count();
            let mut formulas = formulas.into_iter().peekable();
            // Same look as `Link::end`. Styled before appending: `append_to` merges
            // a piece into the previous section when the formats are equal, so
            // restyling sections afterwards can miss the link entirely.
            for (index, text) in link.text.into_iter().enumerate() {
                while let Some(m) = formulas.next_if(|m| m.in_link.unwrap_or(0) <= index) {
                    push_math(job, m);
                }
                append(job, text.color(link_color).underline());
            }
            for m in formulas {
                push_math(job, m);
            }
            link_spans.push((start..job.text.chars().count(), link.destination));
        };
    let mut slots: Vec<RtlMathSlot> = Vec::new();
    let mut push_math = |job: &mut egui::text::LayoutJob, m: RtlMath| {
        if let Some(image) = m.image {
            let size = rtl_image_size(ui, cache, &image.uri, options, width);
            match append_math_placeholder(ui, job, size.y, size.x, valign) {
                Some(count) => slots.push(RtlMathSlot {
                    count,
                    size,
                    lift: 0.0,
                    texture: None,
                    image: Some(image),
                }),
                // No glyph to reserve the box with: the alt text stands in.
                None => {
                    for alt in image.alt_text {
                        append(job, alt);
                    }
                }
            }
            return;
        }
        match rtl_math_piece(ui, cache, &m.latex, options, width) {
            RtlMathPiece::Box {
                size,
                lift,
                texture,
            } => {
                if let Some(count) = append_math_placeholder(ui, job, size.y + lift, size.x, valign)
                {
                    slots.push(RtlMathSlot {
                        count,
                        size,
                        lift,
                        texture,
                        image: None,
                    });
                } else {
                    append(job, rtl_math_source(ui, &m.latex));
                }
            }
            RtlMathPiece::Source => append(job, rtl_math_source(ui, &m.latex)),
        }
    };
    // Texts, links and formulas in source order: a formula follows the texts
    // and links that preceded it.
    let mut link_math: Vec<Vec<RtlMath>> = (0..links.len()).map(|_| Vec::new()).collect();
    let mut math_outside_links = Vec::with_capacity(math.len());
    for m in math {
        match (m.in_link, link_math.get_mut(m.links)) {
            (Some(_), Some(formulas)) => formulas.push(m),
            _ => math_outside_links.push(RtlMath { in_link: None, ..m }),
        }
    }
    let mut link_math = link_math.into_iter();
    let mut links = links.into_iter().enumerate().peekable();
    let mut math = math_outside_links.into_iter().peekable();
    let text_count = texts.len();
    let mut sources = sources.into_iter();
    let mut texts = texts.into_iter();
    let mut pieces: Vec<RtlPiece> = Vec::with_capacity(text_count);
    for index in 0..=text_count {
        loop {
            let link_ready = links.peek().is_some_and(|(_, (at, _))| *at <= index);
            let math_ready = math.peek().is_some_and(|m| m.texts <= index);
            let emitted_links = links.peek().map_or(usize::MAX, |(i, _)| *i);
            if math_ready && math.peek().is_some_and(|m| m.links <= emitted_links) {
                push_math(&mut job, math.next().unwrap());
            } else if link_ready {
                let formulas = link_math.next().unwrap_or_default();
                push_link(
                    &mut job,
                    links.next().unwrap().1 .1,
                    formulas,
                    &mut push_math,
                );
            } else if math_ready {
                push_math(&mut job, math.next().unwrap());
            } else {
                break;
            }
        }
        if let Some(text) = texts.next() {
            let from = job.text.len();
            append(&mut job, text);
            pieces.push((from..job.text.len(), sources.next().flatten()));
        }
    }
    for (_, (_, link)) in links {
        let formulas = link_math.next().unwrap_or_default();
        push_link(&mut job, link, formulas, &mut push_math);
    }
    for m in math {
        push_math(&mut job, m);
    }

    job.wrap.max_width = width;
    job.halign = align;
    // Code in an aligned cell gets the chip it has in the other cells.
    let mut chips: Vec<Range<usize>> = Vec::new();
    if aligned {
        let code = ui.visuals().code_bg_color;
        for section in &mut job.sections {
            let mono = section.format.font_id.family == egui::FontFamily::Monospace;
            if mono && section.format.background == code {
                section.format.background = egui::Color32::TRANSPARENT;
                chips.push(section.byte_range.start.into()..section.byte_range.end.into());
            }
        }
    }
    let under = (!chips.is_empty()).then(|| ui.painter().add(egui::Shape::Noop));
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));

    let rect =
        egui::Rect::from_min_size(egui::pos2(left, ui.cursor().top()), egui::vec2(width, 0.0));
    let response = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(align)),
            |ui| {
                ui.set_min_width(width);
                ui.add(egui::Label::new(galley.clone()))
            },
        )
        .inner;

    // The label placed the galley's origin at the edge or middle it is
    // aligned to.
    let galley_pos = aligned_origin(&galley, response.rect);
    if let Some(under) = under {
        let color = ui.visuals().code_bg_color;
        let shapes = chips
            .iter()
            .flat_map(|bytes| letter_rects(&galley, bytes))
            .map(|(row, x)| {
                let row = &galley.rows[row];
                let (top, bottom) = row
                    .glyphs
                    .iter()
                    .filter(|glyph| x.contains(row.pos.x + glyph.pos.x + 0.5))
                    .map(|glyph| (glyph.pos.y - glyph.font_ascent, glyph.font_height))
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(top, bottom), at| {
                        (top.min(at.0), bottom.max(at.0 + at.1))
                    });
                let rect = egui::Rect::from_x_y_ranges(
                    x.expand(2.0),
                    row.pos.y + top..=row.pos.y + bottom,
                );
                let rect = rect.translate(galley_pos.to_vec2());
                egui::Shape::rect_filled(rect, CODE_CHIP_RADIUS, color)
            })
            .collect();
        ui.painter().set(under, egui::Shape::Vec(shapes));
    }
    if !slots.is_empty() {
        paint_rtl_math(ui, cache, options, &galley, galley_pos, slots, stripe);
    }

    let click_source = |pieces: &[RtlPiece]| {
        let pointer = response.interact_pointer_pos()?;
        let index: usize = galley.cursor_from_pos(pointer - galley_pos).index.into();
        let byte = galley.text().char_indices().nth(index).map(|(at, _)| at);
        let known = pieces.iter().any(|(_, source)| source.is_some());
        known.then(|| rtl_source_of(pieces, byte.unwrap_or(galley.text().len())))
    };
    if response.clicked() {
        match click_source(&pieces) {
            // The byte itself: no text to look for.
            Some(at) => {
                let click = TextClick {
                    text: String::new(),
                    at: 0,
                    source: Some(at..at),
                    y: response.interact_pointer_pos().map_or(0.0, |pos| pos.y),
                };
                ui.data_mut(|d| d.insert_temp(text_click_id(), click));
            }
            None => note_text_click(ui, &response, galley_pos, &galley, None),
        }
    }
    let placed = Some((galley.clone(), response.rect, pieces));
    if link_spans.is_empty() {
        return placed;
    }
    record_rtl_link_spans(&galley.job.text, &link_spans);
    // One galley is one widget: each link gets a stop for the keyboard and
    // for screen readers. The mouse stays with the text (md-viewer devlog 258).
    for (index, (span, destination)) in link_spans.iter().enumerate() {
        let byte = |at: usize| {
            let text = galley.text();
            text.char_indices()
                .nth(at)
                .map_or(text.len(), |(byte, _)| byte)
        };
        let bytes = byte(span.start)..byte(span.end);
        let rows: Vec<egui::Rect> = letter_rects(&galley, &bytes)
            .into_iter()
            .map(|(row, x)| {
                let y = galley.rows[row].rect().y_range();
                egui::Rect::from_x_y_ranges(x, y).translate(galley_pos.to_vec2())
            })
            .collect();
        let Some(whole) = rows.iter().copied().reduce(|a, b| a.union(b)) else {
            continue;
        };
        let stop = ui.interact(
            whole,
            response.id.with(("link", index)),
            egui::Sense::focusable_noninteractive(),
        );
        let name = &galley.text()[bytes];
        stop.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
        let asked = |i: &egui::InputState| {
            i.has_accesskit_action_request(stop.id, egui::accesskit::Action::Click)
        };
        let keys = |i: &egui::InputState| {
            i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
        };
        if stop.has_focus() {
            for row in rows {
                let ring = ui.visuals().selection.stroke;
                let ring = egui::Stroke::new(1.5, ring.color);
                ui.painter()
                    .rect_stroke(row.expand(1.0), 3.0, ring, egui::StrokeKind::Outside);
            }
        }
        if ui.input(asked) || stop.has_focus() && ui.input(keys) {
            egui_commonmark_backend_extended::misc::follow_link(ui, cache, destination);
        }
    }
    let hovered_link = response.hover_pos().and_then(|pointer| {
        let local = pointer - galley_pos;
        // Only a pointer over a row's glyphs can be on a link.
        let on_text = galley
            .rows
            .iter()
            .any(|row| row.rect().contains(local.to_pos2()));
        if !on_text {
            return None;
        }
        let index: usize = galley.cursor_from_pos(local).index.into();
        link_spans
            .iter()
            .find(|(span, _)| span.start <= index && index <= span.end)
            .map(|(_, destination)| destination.clone())
    });
    if let Some(destination) = hovered_link {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.clicked() || response.middle_clicked() {
            ui.data_mut(|d| d.remove_temp::<TextClick>(text_click_id()));
            egui_commonmark_backend_extended::misc::follow_link(ui, cache, &destination);
        }
        if cache.link_hooks().contains_key(&destination) {
            // The app describes a hook (devlog 194), as `Link::end` does.
            cache.record_hovered_link(&destination);
            if let Some(preview) = cache.link_preview(&destination).cloned() {
                response.on_hover_ui_at_pointer(|ui| show_link_preview(ui, &preview));
            }
        } else if !cache.quiet_links() {
            response.on_hover_text_at_pointer(destination);
        }
    }
    placed
}

/// Gap between the marker slot and the text, as `List::start_item` leaves.
const RTL_MARKER_GAP: f32 = 4.0;

/// Where the text of a right-to-left item at `depth` ends: left of its marker
/// slot and the gap. A left-to-right nested item sits inside its parent's
/// content area, past the parent's marker slot and gap, then its own
/// indentation spaces. A right-to-left parent reserves nothing on the left,
/// so the whole step is taken here, from the right. The item's later
/// paragraphs end here too (devlog 137).
fn rtl_item_text_right(
    ui: &Ui,
    options: &CommonMarkOptions,
    column_right: f32,
    depth: usize,
) -> f32 {
    use egui_commonmark_backend_extended::elements::{body_spaces_width, list_marker_width};
    let marker = list_marker_width(ui);
    let step = marker + RTL_MARKER_GAP + body_spaces_width(ui, options.indentation_spaces);
    let slot_right =
        column_right.min(ui.max_rect().right()) - step * depth.saturating_sub(1) as f32;
    slot_right - marker - RTL_MARKER_GAP
}

/// Draw the lead text of a right-to-left list item (#108) with its marker on
/// the right: the mirror of the left-to-right item, where indentation and the
/// marker sit on the left of the text.
#[allow(clippy::too_many_arguments)]
fn render_rtl_item(
    ui: &mut Ui,
    cache: &mut CommonMarkCache,
    block: RtlBlock,
    kind: &egui_commonmark_backend_extended::elements::ListMarkerKind,
    depth: usize,
    column_right: f32,
    max_width: f32,
    options: &CommonMarkOptions,
) -> (Option<bool>, Option<RtlPlaced>) {
    use egui_commonmark_backend_extended::elements::{
        paint_rtl_list_marker, task_box_clicked, ListMarkerKind,
    };
    let mut block = block;
    // A bullet's place is the checkbox's, as left to right.
    let mut task_marker = None;
    let mut task_source = None;
    if !options.mutable && matches!(kind, ListMarkerKind::Bullet | ListMarkerKind::BulletHollow) {
        task_marker = block.task.take().map(|(done, span)| {
            task_source = Some((span.start, done));
            ListMarkerKind::Task(done)
        });
    }
    let kind = task_marker.as_ref().unwrap_or(kind);
    let mut text_right = rtl_item_text_right(ui, options, column_right, depth);
    let slot_left = text_right + RTL_MARKER_GAP;
    let mut toggled = None;
    if let Some((mut checked, _)) = block.task.take() {
        // Mirror the left-to-right row: marker, gap, checkbox, text, with the
        // checkbox at the bottom of the item's first line. The checkbox
        // allocates at least the interact height in width and paints its square
        // at the allocation's left; left to right the rest is a pad before the
        // text. Shift the allocation right by that pad so the square ends at
        // the marker's gap and the pad falls between square and text. A child
        // ui leaves the parent's cursor alone, so the text still starts the row.
        let icon = ui.spacing().icon_width;
        let pad = if options.mutable {
            ui.spacing().interact_size.y.max(icon) - icon
        } else {
            egui_commonmark_backend_extended::elements::IMMUTABLE_CHECKBOX_GAP
        };
        let row_top = ui.cursor().top();
        let area = egui::Rect::from_min_max(
            egui::pos2(ui.max_rect().left(), row_top),
            egui::pos2(text_right + pad, row_top + body_line_height(ui, options)),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::right_to_left(egui::Align::BOTTOM)),
        );
        let response = if options.mutable {
            child.add(egui::Checkbox::without_text(&mut checked))
        } else {
            child.add(ImmutableCheckbox::without_text(&mut checked))
        };
        if options.mutable && response.clicked() {
            toggled = Some(checked);
        }
        text_right = response.rect.left() - pad;
    }
    let Some(placed) = render_rtl_block(ui, cache, block, text_right, max_width, options) else {
        return (toggled, None);
    };
    let (galley, rect) = (placed.0.clone(), placed.1);
    let (Some(row), Some(section)) = (galley.rows.first(), galley.job.sections.first()) else {
        return (toggled, Some(placed));
    };
    let Some(glyph) = row.glyphs.first() else {
        return (toggled, Some(placed));
    };
    let baseline_y = rect.top() + row.pos.y + glyph.pos.y;
    let format = section.format.clone();
    let font = format.font_id.clone();
    let reference = ui.fonts_mut(|fonts| {
        fonts.layout_job(egui::text::LayoutJob::single_section(
            "x".to_owned(),
            format,
        ))
    });
    let x_height = reference
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map_or(0.0, |glyph| glyph.uv_rect.size.y);
    let task_box = paint_rtl_list_marker(ui, slot_left, kind, baseline_y, x_height, font);
    if let (true, Some(rect), Some((source, done))) =
        (options.clickable_tasks, task_box, task_source)
    {
        if task_box_clicked(ui, rect, source, done) {
            cache.click_task(source);
        }
    }
    (toggled, Some(placed))
}

/// Whether `tag` opens inline content that can live inside an RTL galley, as
/// opposed to a block that ends a list item's lead text.
fn is_inline_tag(tag: &pulldown_cmark::Tag) -> bool {
    matches!(
        tag,
        pulldown_cmark::Tag::Emphasis
            | pulldown_cmark::Tag::Strong
            | pulldown_cmark::Tag::Strikethrough
            | pulldown_cmark::Tag::Superscript
            | pulldown_cmark::Tag::Subscript
            | pulldown_cmark::Tag::Link { .. }
            | pulldown_cmark::Tag::Image { .. }
    )
}

/// The room between a cell's label and the one `before` it (each: whether it
/// is inline code): where code meets text, so that its chip does not cover the
/// space there (md-viewer devlog 265).
fn code_gap(before: &mut Option<bool>, is_code: bool) -> f32 {
    let meets = before.replace(is_code).is_some_and(|was| was != is_code);
    if meets {
        CODE_PAD
    } else {
        0.0
    }
}

/// All of a cell's [`code_gap`]s.
fn code_gaps(cell: &[(pulldown_cmark::Event, Range<usize>)]) -> f32 {
    let mut before = None;
    cell.iter()
        .map(|(event, _)| match event {
            pulldown_cmark::Event::Text(_) => code_gap(&mut before, false),
            pulldown_cmark::Event::Code(_) => code_gap(&mut before, true),
            _ => 0.0,
        })
        .sum()
}

/// Measure a table cell's visible labels in their rendering order. The cell
/// uses a wrapping horizontal layout: every label continues the current row,
/// then uses the full column width for subsequent rows. Long code chunks call
/// `ui.end_row()` in production, so they also finish a measurement row here.
fn cell_visual_lines(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    ui: &Ui,
    column_width: f32,
    options: &CommonMarkOptions,
) -> usize {
    cell_visual_lines_with(cell, ui, column_width, options, true)
}

/// `cell_visual_lines`, with the row replay switchable so a test can compare
/// it against laying every label out.
fn cell_visual_lines_with(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    ui: &Ui,
    column_width: f32,
    options: &CommonMarkOptions,
    allow_replay: bool,
) -> usize {
    // `RichText::code().size(selected_font_size)` renders code with the body
    // size and monospace family, not with the (usually smaller) Monospace text
    // style. Keep measurement on that exact font-size path.
    let body_font = egui::TextStyle::Body.resolve(ui.style());
    let code_size = body_font.size * options.inline_code_scale;
    let code_font = egui::FontId::new(code_size, egui::FontFamily::Monospace);
    // Strong and emphasized pieces in the faces they are drawn in.
    let (mut strong, mut emphasis) = (false, false);
    let wrap_width = (column_width - TABLE_CELL_INSET).max(1.0);
    let item_spacing = ui.spacing().item_spacing.x;
    let mut remaining_width = wrap_width;
    let mut completed_lines = 0usize;
    let measure_label = |text: &str, font_id: &egui::FontId, used_width: f32| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            font_id.clone(),
            egui::Color32::WHITE,
            wrap_width,
        );
        if let Some(first_section) = job.sections.first_mut() {
            first_section.leading_space = used_width;
        }
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };

    let add_label = |text: &str,
                     font_id: &egui::FontId,
                     remaining_width: &mut f32,
                     completed_lines: &mut usize| {
        let used_width = wrap_width - *remaining_width;
        // A label at the start of a row is the unwrapped galley's paragraph,
        // so its rows can be replayed instead of laid out (devlog 102). One
        // after other content carries a leading space and is laid out.
        let replayed = (allow_replay && used_width == 0.0)
            .then(|| replay_wrap(ui, text, font_id, wrap_width))
            .flatten();
        let (rows, last_row_width) = match replayed {
            Some(wrapped) => (wrapped.rows, wrapped.last_row_width),
            None => {
                let galley = measure_label(text, font_id, used_width);
                let last = galley.rows.last().map_or(0.0, |row| row.rect().width());
                (galley.rows.len(), last)
            }
        };
        *completed_lines += rows.saturating_sub(1);
        let last_row_width = last_row_width.min(wrap_width);
        *remaining_width = (wrap_width - last_row_width - item_spacing).max(0.0);
    };

    let mut before = None;
    for (event, _) in cell {
        let gap = match event {
            pulldown_cmark::Event::Text(_) => code_gap(&mut before, false),
            pulldown_cmark::Event::Code(_) => code_gap(&mut before, true),
            _ => 0.0,
        };
        if remaining_width < wrap_width {
            remaining_width = (remaining_width - gap).max(0.0);
        }
        match event {
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Strong) => strong = true,
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Strong) => strong = false,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Emphasis) => emphasis = true,
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Emphasis) => emphasis = false,
            pulldown_cmark::Event::Text(text)
            | pulldown_cmark::Event::InlineHtml(text)
            | pulldown_cmark::Event::Html(text)
            | pulldown_cmark::Event::FootnoteReference(text) => {
                let named = egui_commonmark_backend_extended::misc::prose_font_family(
                    strong, emphasis, options,
                );
                let family = named.map_or(body_font.family.clone(), |name| {
                    egui::FontFamily::Name(name.into())
                });
                let font = egui::FontId::new(body_font.size, family);
                add_label(text, &font, &mut remaining_width, &mut completed_lines);
            }
            pulldown_cmark::Event::Code(code) => {
                let segments = inline_code_wrap_segments(code);
                let force_rows = segments.len() > 1;
                for segment in segments {
                    add_label(
                        &segment,
                        &code_font,
                        &mut remaining_width,
                        &mut completed_lines,
                    );
                    if force_rows {
                        completed_lines += 1;
                        remaining_width = wrap_width;
                    }
                }
            }
            pulldown_cmark::Event::SoftBreak | pulldown_cmark::Event::HardBreak => {
                add_label(" ", &body_font, &mut remaining_width, &mut completed_lines);
            }
            pulldown_cmark::Event::TaskListMarker(checked) => {
                add_label(
                    if *checked { "[x] " } else { "[ ] " },
                    &body_font,
                    &mut remaining_width,
                    &mut completed_lines,
                );
            }
            _ => {}
        }
    }

    (completed_lines + usize::from(remaining_width < wrap_width)).max(1)
}

thread_local! {
    /// Cells measured by `table_cell_height` on this thread, for tests.
    static TABLE_CELLS_MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many table cells this thread has measured. A table on screen measures
/// its cells once and then reuses the result (devlog 131); tests read this to
/// check that a settled table measures nothing while it scrolls.
#[doc(hidden)]
pub fn table_cells_measured_for_test() -> usize {
    TABLE_CELLS_MEASURED.with(std::cell::Cell::get)
}

thread_local! {
    /// The text and link character ranges of the latest right-to-left blocks
    /// with links laid out on this thread, for tests.
    static RTL_LINK_SPANS: std::cell::RefCell<Vec<(String, Vec<Range<usize>>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The text and the links' character ranges of the right-to-left blocks with
/// links this thread laid out last (at most 32). A click is hit-tested against
/// these ranges (devlog 144); tests read them because a headless galley
/// without the script's fonts cannot be hit-tested reliably.
#[doc(hidden)]
pub fn rtl_link_spans_for_test() -> Vec<(String, Vec<Range<usize>>)> {
    RTL_LINK_SPANS.with(|spans| spans.borrow().clone())
}

fn record_rtl_link_spans(text: &str, spans: &[(Range<usize>, String)]) {
    RTL_LINK_SPANS.with(|recorded| {
        let mut recorded = recorded.borrow_mut();
        if recorded.len() >= 32 {
            recorded.remove(0);
        }
        recorded.push((
            text.to_owned(),
            spans.iter().map(|(span, _)| span.clone()).collect(),
        ));
    });
}

thread_local! {
    /// Events laid out inside blockquotes on this thread, for tests.
    static QUOTE_EVENTS_LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many events this thread has laid out inside blockquotes. A frame lays
/// out only the blocks of a long quote near the viewport (devlog 136); tests
/// read this to check that.
#[doc(hidden)]
pub fn quote_events_laid_out_for_test() -> usize {
    QUOTE_EVENTS_LAID_OUT.with(std::cell::Cell::get)
}

fn count_quote_event() {
    QUOTE_EVENTS_LAID_OUT.with(|count| count.set(count.get() + 1));
}

thread_local! {
    /// Tables `parsed_table` parsed from their events on this thread.
    static TABLES_PARSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many tables this thread has parsed from their events. A table parses
/// once per text and then skips its events (devlog 134); tests read this to
/// check that a settled table parses nothing while it scrolls.
#[doc(hidden)]
pub fn tables_parsed_for_test() -> usize {
    TABLES_PARSED.with(std::cell::Cell::get)
}

/// The cell's events, with its text strong.
fn strong_cell<'e>(
    mut cell: Vec<(pulldown_cmark::Event<'e>, Range<usize>)>,
) -> Vec<(pulldown_cmark::Event<'e>, Range<usize>)> {
    use pulldown_cmark::{Event, Tag, TagEnd};
    // The first cell also holds the head's own start, the last one's its end.
    let from = cell
        .iter()
        .position(|(event, _)| matches!(event, Event::Start(Tag::TableCell)))
        .map_or(0, |at| at + 1);
    // Strong words in it are part of that.
    cell.retain(|(event, _)| {
        !matches!(
            event,
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong)
        )
    });
    let to = cell
        .iter()
        .position(|(event, _)| matches!(event, Event::End(TagEnd::TableCell)))
        .unwrap_or(cell.len());
    let from = from.min(to);
    let source = |at: usize| cell.get(at).map_or(0..0, |(_, span)| span.clone());
    let (first, last) = (source(from), source(to.saturating_sub(1)));
    cell.insert(to, (Event::End(TagEnd::Strong), last));
    cell.insert(from, (Event::Start(Tag::Strong), first));
    cell
}

/// How much wider strong text can be than the body text it is measured as.
const STRONG_WIDTH: f32 = 1.12;

fn strong_factor(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    options: &CommonMarkOptions,
) -> f32 {
    let strong = options.use_strong_font_family
        && cell.iter().any(|(event, _)| {
            matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Strong)
            )
        });
    if strong {
        STRONG_WIDTH
    } else {
        1.0
    }
}

/// How a cell's text follows its column's alignment.
#[derive(Debug, PartialEq)]
enum CellPlace {
    /// From the left, after this much room.
    After(f32),
    /// It wraps: each row is aligned by itself.
    Rows(egui::Align),
}

/// Where a cell's text goes for its column's alignment. A cell that wraps and
/// holds a formula or a picture stays at the left.
fn cell_place(
    ui: &Ui,
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    alignment: Option<&pulldown_cmark::Alignment>,
    column_width: f32,
    options: &CommonMarkOptions,
) -> CellPlace {
    use pulldown_cmark::{Alignment, Event, Tag, TagEnd};
    let start = CellPlace::After(0.0);
    let share = match alignment {
        Some(Alignment::Center) => 0.5,
        Some(Alignment::Right) => 1.0,
        _ => return start,
    };
    let body = egui::TextStyle::Body.resolve(ui.style());
    let code_size = body.size * options.inline_code_scale;
    let (mut strong, mut emphasis) = (false, false);
    let mut width = 0.0;
    for (event, _) in cell {
        let (text, family) = match event {
            Event::Start(Tag::Strong) => {
                strong = true;
                continue;
            }
            Event::End(TagEnd::Strong) => {
                strong = false;
                continue;
            }
            Event::Start(Tag::Emphasis) => {
                emphasis = true;
                continue;
            }
            Event::End(TagEnd::Emphasis) => {
                emphasis = false;
                continue;
            }
            Event::Start(Tag::Image { .. }) => return start,
            Event::Start(_) | Event::End(_) => continue,
            Event::InlineHtml(tag) if is_hidden_tag(tag) && !is_html_img(event) => continue,
            Event::Text(text) => {
                let named = egui_commonmark_backend_extended::misc::prose_font_family(
                    strong, emphasis, options,
                );
                let family = named.map_or(body.family.clone(), |name| {
                    egui::FontFamily::Name(name.into())
                });
                (text, family)
            }
            Event::Code(text) if text.chars().count() <= INLINE_CODE_SEGMENT_CHARS => {
                (text, egui::FontFamily::Monospace)
            }
            _ => return start,
        };
        let size = if family == egui::FontFamily::Monospace {
            code_size
        } else {
            body.size
        };
        let font = egui::FontId::new(size, family);
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_string(), font, egui::Color32::WHITE);
        width += galley.size().x + ui.spacing().item_spacing.x;
    }
    // A little for the rounding of positions.
    let room = column_width - width - code_gaps(cell) - 0.25;
    if room >= 0.0 {
        return CellPlace::After(room * share);
    }
    CellPlace::Rows(if share < 1.0 {
        egui::Align::Center
    } else {
        egui::Align::RIGHT
    })
}

/// The table whose events come next in `events` (its `Start(Table)` already
/// consumed), with those events consumed.
///
/// A table parsed from the cached event stream is kept in `cache` by its id;
/// later passes over the same text skip its events with `nth`, which
/// `SharedEvents` does without cloning them (devlog 134). Copying every event
/// of a 1 MB table into rows on every frame was most of a frame's cost.
fn parsed_table<'e>(
    cache: &mut CommonMarkCache,
    table_id: Id,
    events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
) -> std::sync::Arc<ParsedTable> {
    if let Some(parsed) = cache.parsed_table(table_id) {
        if parsed.event_count > 0 {
            let last = events.nth(parsed.event_count - 1);
            // The skip must end exactly where parsing would have: on the
            // table's own end tag. Ending a single event early leaves that
            // tag to the outer loop, which takes it for another block end.
            debug_assert!(
                matches!(
                    last,
                    Some((
                        _,
                        (pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Table), _)
                    ))
                ),
                "a cached table's skip ended on {last:?}, not on its End(Table)"
            );
        }
        return parsed;
    }
    TABLES_PARSED.with(|count| count.set(count.get() + 1));
    let mut event_count = 0usize;
    let mut ended = false;
    let mut source_range: Option<Range<usize>> = None;
    let Table { header, rows } = {
        let mut counted = events.by_ref().inspect(|(_, (event, span))| {
            event_count += 1;
            source_range = Some(match source_range.take() {
                Some(range) => range.start.min(span.start)..range.end.max(span.end),
                None => span.clone(),
            });
            ended = matches!(
                event,
                pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Table)
            );
        });
        parse_table(&mut counted)
    };
    let to_static = |row: Vec<Vec<(pulldown_cmark::Event<'e>, Range<usize>)>>| {
        row.into_iter()
            .map(|cell| {
                cell.into_iter()
                    .map(|(event, span)| (event.into_static(), span))
                    .collect::<TableCell>()
            })
            .collect::<TableRow>()
    };
    // The header's words are strong, for drawing and measuring alike.
    let header: Vec<_> = header.into_iter().map(strong_cell).collect();
    let has_header = !header.is_empty();

    let mut table_rows = Vec::with_capacity(rows.len() + usize::from(has_header));
    if has_header {
        table_rows.push(to_static(header));
    }
    // Drop trailing empty rows that pulldown_cmark sometimes appends.
    table_rows.extend(
        rows.into_iter()
            .filter(|row| !row.is_empty())
            .map(to_static),
    );
    let num_cols = table_rows.first().map_or(0, Vec::len);
    let source_range = source_range.unwrap_or(0..0);
    let mut row_starts = Vec::with_capacity(table_rows.len());
    for row in &table_rows {
        let first = row
            .iter()
            .find_map(|cell| cell.first().map(|(_, span)| span.start));
        let previous = row_starts.last().copied().unwrap_or(source_range.start);
        row_starts.push(first.unwrap_or(previous));
    }
    let parsed = std::sync::Arc::new(ParsedTable {
        rows: table_rows,
        has_header,
        num_cols,
        event_count,
        row_starts,
        source_range,
    });
    // A stream that ends inside the table gives a partial parse: use it for
    // this pass, but don't keep it.
    if ended {
        cache.store_parsed_table(table_id, std::sync::Arc::clone(&parsed));
    }
    parsed
}

/// The row of `table` that holds source offset `offset`, if the table spans
/// it (devlog 135).
fn table_row_at(table: &ParsedTable, offset: usize) -> Option<usize> {
    if !table.source_range.contains(&offset) {
        return None;
    }
    table
        .row_starts
        .partition_point(|start| *start <= offset)
        .checked_sub(1)
}

/// The screen y of row `row`'s top in a table body whose first row starts at
/// `body_top`: egui_extras' `heterogeneous_rows` places each row after the
/// rows above it and one item spacing after each (devlog 135). It skips the
/// rows outside the clip rect, so a row off screen gets no text and no other
/// position.
fn table_row_top(body_top: f32, heights: &[f32], spacing: f32, row: usize) -> f32 {
    let above: f64 = heights[..row.min(heights.len())]
        .iter()
        .map(|height| f64::from(*height + spacing))
        .sum();
    (f64::from(body_top) + above) as f32
}

/// Whether the cell is plain text and inline code that the width bounds
/// show fit on one row of `column_width`, both as one text
/// (`wrapped_text_height`) and as its labels one after another
/// (`cell_visual_lines`). Anything that can add a row or height (breaks,
/// HTML, footnote references, task markers, formulas, images, code long
/// enough to be split) is left to the measurement.
fn one_line_cell(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    ui: &Ui,
    column_width: f32,
    bounds: &mut TableWidthBounds,
) -> bool {
    let wrap_width = (column_width - TABLE_CELL_INSET).max(1.0);
    let item_spacing = ui.spacing().item_spacing.x;
    let mut as_text = 0.0;
    let mut as_labels = 0.0;
    let mut labels = 0usize;
    for (event, _) in cell {
        let (text, font) = match event {
            pulldown_cmark::Event::Text(text) => (text, &mut bounds.body),
            pulldown_cmark::Event::Code(code)
                if code.chars().count() <= INLINE_CODE_SEGMENT_CHARS =>
            {
                (code, &mut bounds.code)
            }
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { .. }) => return false,
            event if is_html_img(event) => return false,
            pulldown_cmark::Event::Start(_) | pulldown_cmark::Event::End(_) => continue,
            _ => return false,
        };
        let Some(label) = font.bound(ui, text) else {
            return false;
        };
        let Some(in_body) = bounds.body.bound(ui, text) else {
            return false;
        };
        // The bounds' margin is added once per label; that only errs
        // towards measuring.
        as_text += in_body;
        as_labels += label;
        labels += 1;
    }
    as_labels += code_gaps(cell);
    as_text <= wrap_width
        && as_labels + item_spacing * labels.saturating_sub(1) as f32 <= wrap_width
}

/// A paragraph's, or a list item's lead text's, wrapped rows as its labels
/// are laid out (md-viewer devlogs 167, 168): the screen top of each row
/// and the source byte of its first character, so a scroll anchor in a long
/// paragraph or bullet keeps the row being read.
struct ParagraphRows {
    /// The paragraph's or item's source start, which keys its rows.
    start: usize,
    /// The paragraph's or item's source end; a nested block cuts an item's
    /// lead text short (`finish_paragraph_rows`).
    end: usize,
    /// Each row's screen top and the source byte it starts at.
    rows: Vec<(f32, usize)>,
    /// The lowest row bottom so far, on screen.
    bottom: f32,
    /// It stands inside a block of the page (a nested item, an item's later
    /// paragraph): even one row says where (devlog 262).
    nested: bool,
}

impl ParagraphRows {
    /// Record the rows of a label's `galley`, painted at `galley_pos`, whose
    /// text came from source bytes `source`. A row on the top of the last
    /// one recorded continues it (the label began after other text there).
    /// A character maps to its source byte exactly when the text is as long
    /// as its source, else in proportion.
    fn add_label(&mut self, galley_pos: Pos2, galley: &egui::Galley, source: &Range<usize>) {
        let len = galley.text().len();
        let exact = len == source.len();
        self.add_rows(galley_pos.y, galley, |byte| {
            if exact || len == 0 {
                source.start + byte
            } else {
                source.start + byte * source.len() / len
            }
            .min(source.end)
        });
    }

    /// Record the rows of `galley`, painted with its top at `galley_top`,
    /// the byte each starts at in the galley's text mapped to the source by
    /// `source_of`, which must not decrease.
    fn add_rows(
        &mut self,
        galley_top: f32,
        galley: &egui::Galley,
        source_of: impl Fn(usize) -> usize,
    ) {
        let text = galley.text();
        let mut chars = 0usize;
        let mut byte_of = text.char_indices().map(|(at, _)| at).chain([text.len()]);
        let mut seen = 0usize;
        let mut byte = 0usize;
        for placed in &galley.rows {
            // Advance to the byte offset of character `chars`.
            while seen <= chars {
                match byte_of.next() {
                    Some(at) => byte = at,
                    None => break,
                }
                seen += 1;
            }
            let top = galley_top + placed.rect().top();
            let bottom = galley_top + placed.rect().bottom();
            let at = source_of(byte);
            let continues = self
                .rows
                .last()
                .is_some_and(|&(last_top, _)| (top - last_top).abs() <= 0.5);
            if !continues && at < self.end {
                self.rows.push((top, at.max(self.start)));
            }
            self.bottom = self.bottom.max(bottom);
            chars += placed.char_count_including_newline().0;
        }
    }
}

/// The source bytes of `piece`, a slice of `text`, whose source is `span`
/// byte for byte.
fn piece_span(text: &str, piece: &str, span: &Range<usize>) -> Option<Range<usize>> {
    let offset = (piece.as_ptr() as usize).checked_sub(text.as_ptr() as usize)?;
    (text.len() == span.len() && offset + piece.len() <= text.len())
        .then(|| span.start + offset..span.start + offset + piece.len())
}

const CODE_CHIP_RADIUS: f32 = 4.0;

/// What a heading keeps clear above itself besides the empty row, so that it
/// belongs to the text below it (md-viewer devlog 250).
const HEADING_LEAD: f32 = 10.0;

/// [`HEADING_LEAD`] for the heading at `source_start`, but not at the top of
/// the document. By its source, so that a pass that starts at it agrees.
fn heading_lead(source_start: usize) -> f32 {
    if source_start == 0 {
        0.0
    } else {
        HEADING_LEAD
    }
}

/// Whether `job` is one piece of inline code, as `emit_text` makes them; its
/// background is then taken off, so the label does not fill its whole line
/// box, and [`code_chip_rects`] get a rounded chip as tall as the letters
/// instead (md-viewer devlog 237). A search highlight has its own background
/// and stays.
fn take_code_chip(ui: &Ui, job: &mut egui::text::LayoutJob) -> bool {
    let [section] = job.sections.as_mut_slice() else {
        return false;
    };
    let code = section.format.background == ui.visuals().code_bg_color
        && section.format.font_id.family == egui::FontFamily::Monospace;
    if code {
        section.format.background = egui::Color32::TRANSPARENT;
    }
    code
}

/// The chip of each of the galley's rows, relative to the galley.
fn code_chip_rects(galley: &egui::Galley, pad: f32) -> impl Iterator<Item = egui::Rect> + '_ {
    galley.rows.iter().filter_map(move |row| {
        row.glyphs
            .iter()
            .map(|glyph| {
                egui::Rect::from_min_size(
                    egui::pos2(glyph.pos.x, glyph.pos.y - glyph.font_ascent),
                    egui::vec2(glyph.advance_width, glyph.font_height),
                )
            })
            .reduce(egui::Rect::union)
            .map(|rect| {
                rect.expand2(egui::vec2(pad, 0.0))
                    .translate(row.pos.to_vec2())
            })
    })
}

/// Where a galley with this alignment, laid out in `rect`, has its origin.
fn aligned_origin(galley: &egui::Galley, rect: egui::Rect) -> Pos2 {
    match galley.job.halign {
        egui::Align::Min => rect.left_top(),
        egui::Align::Center => rect.center_top(),
        egui::Align::Max => rect.right_top(),
    }
}

/// Where the letters at `bytes` of the galley's text are: a row and the
/// stretch of it, relative to the galley.
fn letter_rects(galley: &egui::Galley, bytes: &Range<usize>) -> Vec<(usize, egui::Rangef)> {
    let text = galley.text();
    let letters = |at: usize| {
        let before = text.char_indices().take_while(|(byte, _)| *byte < at);
        before.count()
    };
    let (from, to) = (letters(bytes.start), letters(bytes.end));
    let mut index = 0;
    let mut found = Vec::new();
    for (number, row) in galley.rows.iter().enumerate() {
        let length: usize = row.char_count_excluding_newline().into();
        let (first, last) = (from.max(index), to.min(index + length));
        if first < last {
            let x = |at: usize| row.pos.x + row.x_offset((at - index).into());
            let (left, right) = (x(first), x(last));
            found.push((number, egui::Rangef::new(left.min(right), left.max(right))));
        }
        index += usize::from(row.char_count_including_newline());
    }
    found
}

/// Tint the letters of a painted label that `marks` cover, if each of its
/// letters is one of `source`; without a source, all of them.
fn tint_notes(
    ui: &Ui,
    marks: &[crate::NoteMark],
    pos: Pos2,
    galley: &egui::Galley,
    source: Option<&Range<usize>>,
) {
    let whole = 0..galley.text().len();
    let source = source.cloned().unwrap_or(whole.clone());
    tint_piece(ui, marks, pos, galley, &whole, &source);
}

/// [`tint_notes`] for the piece at `bytes` of the label's text.
fn tint_piece(
    ui: &Ui,
    marks: &[crate::NoteMark],
    pos: Pos2,
    galley: &egui::Galley,
    bytes: &Range<usize>,
    source: &Range<usize>,
) {
    if marks.is_empty() || source.len() != bytes.len() {
        return;
    }
    for crate::NoteMark {
        range,
        changed,
        active,
    } in marks
    {
        let color = note_color(ui, *changed);
        let (from, to) = (range.start.max(source.start), range.end.min(source.end));
        if from >= to {
            continue;
        }
        let start = bytes.start + (from - source.start);
        for (row, x) in letter_rects(galley, &(start..start + (to - from))) {
            let row = &galley.rows[row];
            let rect = egui::Rect::from_x_y_ranges(x, row.pos.y..=row.pos.y + row.size.y);
            let rect = rect.translate(pos.to_vec2());
            ui.painter()
                .rect_filled(rect, 2.0, color.gamma_multiply(0.22));
            if *changed || *active {
                let line = egui::Stroke::new(1.5, color);
                ui.painter().hline(rect.x_range(), rect.bottom(), line);
            }
        }
    }
}

/// The colour of added and changed text.
fn change_color(ui: &Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::from_rgb(70, 160, 90)
    } else {
        egui::Color32::from_rgb(60, 170, 90)
    }
}

/// The colour of commented text and its bar.
fn note_color(ui: &Ui, changed: bool) -> egui::Color32 {
    if changed {
        change_color(ui)
    } else {
        ui.visuals().hyperlink_color
    }
}

/// A piece of a heading, which is drawn when the heading ends.
enum HeadingPiece {
    Text(egui::RichText),
    Link(crate::Link),
}

impl HeadingPiece {
    fn text(&self) -> &str {
        match self {
            Self::Text(text) => text.text(),
            Self::Link(link) => link.text.first().map_or("", |text| text.text()),
        }
    }
}

/// The glue of `piece`, a slice of `text` (devlog 243): what follows it there,
/// or `after`, what follows `text`, for the last piece.
fn glue_after_piece<'a>(text: &'a str, piece: &str, after: &'a str) -> &'a str {
    let end = (piece.as_ptr() as usize + piece.len()).wrapping_sub(text.as_ptr() as usize);
    match text.get(end..) {
        Some("") | None => after,
        Some(rest) => leading_run(rest),
    }
}

/// What `ui.add(egui::Label::new(job))` does (egui 0.37's `Label::ui`),
/// returning the galley and where it was painted, so a paragraph can record
/// its wrapped rows (md-viewer devlog 167). Prose labels are never elided,
/// so the elided tooltip is left out.
fn add_prose_label(
    ui: &mut Ui,
    job: egui::text::LayoutJob,
    glue: Option<&str>,
    body: BodyRow,
) -> (egui::Response, Pos2, std::sync::Arc<egui::Galley>) {
    let mut job = job;
    let under = take_code_chip(ui, &mut job).then(|| ui.painter().add(egui::Shape::Noop));
    // Room for the chip, so it does not cover the spaces around it. A table
    // cell was measured without.
    let pad = if glue.is_some() && under.is_some() {
        CODE_PAD
    } else {
        0.0
    };
    if pad > 0.0 {
        ui.add_space(pad);
    }
    let selectable = ui.style().interaction.selectable_labels;
    let (galley_pos, galley, response) = egui_commonmark_backend_extended::glue::layout_label(
        ui,
        job,
        None,
        selectable,
        glue,
        under.is_some().then_some(body),
    );
    if pad > 0.0 {
        ui.add_space(pad);
    }
    if let Some(under) = under {
        if ui.is_rect_visible(response.rect) {
            let color = ui.visuals().code_bg_color;
            let shapes = code_chip_rects(&galley, pad.max(2.0))
                .map(|rect| {
                    egui::Shape::rect_filled(
                        rect.translate(galley_pos.to_vec2()),
                        CODE_CHIP_RADIUS,
                        color,
                    )
                })
                .collect();
            ui.painter().set(under, egui::Shape::Vec(shapes));
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), galley.text())
    });
    if ui.is_rect_visible(response.rect) {
        let color = ui.style().visuals.text_color();
        let underline = if response.has_focus() || response.highlighted() {
            egui::Stroke::new(1.0, color)
        } else {
            egui::Stroke::NONE
        };
        if ui.style().interaction.selectable_labels {
            egui::text_selection::LabelSelectionState::label_text_selection(
                ui,
                &response,
                galley_pos,
                galley.clone(),
                color,
                underline,
            );
        } else {
            ui.painter().add(
                egui::epaint::TextShape::new(galley_pos, galley.clone(), color)
                    .with_underline(underline),
            );
        }
    }
    (response, galley_pos, galley)
}

/// A click on a piece of the document's text (md-viewer devlog 241), as the
/// label that took it knows it.
#[derive(Clone, Debug, Default)]
struct TextClick {
    /// The label's text, and the byte of the character clicked in it.
    text: String,
    at: usize,
    /// The label's source bytes, where the renderer has them.
    source: Option<Range<usize>>,
    /// The pointer's screen y.
    y: f32,
}

fn text_click_id() -> Id {
    Id::unique("egui_commonmark_text_click")
}

/// Leave a click on a label showing `galley` for `show_scrollable`, which
/// finds its source byte once the pass is over.
fn note_text_click(
    ui: &Ui,
    response: &egui::Response,
    galley_pos: Pos2,
    galley: &egui::Galley,
    source: Option<Range<usize>>,
) {
    if !response.clicked() {
        return;
    }
    let Some(pointer) = response.interact_pointer_pos() else {
        return;
    };
    let index: usize = galley.cursor_from_pos(pointer - galley_pos).index.into();
    let text = galley.text();
    let at = text
        .char_indices()
        .nth(index)
        .map_or(text.len(), |(at, _)| at);
    let click = TextClick {
        text: text.to_owned(),
        at,
        source,
        y: pointer.y,
    };
    ui.data_mut(|d| d.insert_temp(text_click_id(), click));
}

/// The source byte of `click` in `text`: where the label's text is found
/// word for word in its source, or else in its block, the one nearest the
/// row clicked. `row` holds the source bytes of that row, `block` of its
/// block.
fn text_click_source(
    text: &str,
    click: &TextClick,
    row: Option<Range<usize>>,
    block: Option<Range<usize>>,
) -> Option<usize> {
    let find = |range: Range<usize>, near: usize| {
        let found = text
            .get(range.clone())?
            .match_indices(click.text.as_str())
            .map(|(at, _)| range.start + at)
            .min_by_key(|at| at.abs_diff(near))?;
        Some(found + click.at)
    };
    if let Some(source) = click.source.clone() {
        let near = source.start;
        return find(source.clone(), near).or_else(|| {
            let at = source.start + click.at * source.len() / click.text.len().max(1);
            Some(at.min(source.end))
        });
    }
    let row = row?;
    (!click.text.is_empty())
        .then(|| block.and_then(|block| find(block, row.start)))
        .flatten()
        .or_else(|| Some(row_end(text, &row)))
}

/// The end of a row's text, before the space or line break that ends it.
fn row_end(text: &str, row: &Range<usize>) -> usize {
    text.get(row.clone())
        .map_or(row.end, |bytes| row.start + bytes.trim_end().len())
}

/// Leave a click on a code block's text for `show_scrollable`: its lines do
/// not wrap and its letters are equally wide.
fn note_code_click(ui: &Ui, response: &egui::Response, code: &str, lines: &CodeLines) {
    let count = lines.lines.len();
    if !response.clicked() || count == 0 || response.rect.height() <= 0.0 {
        return;
    }
    let Some(pointer) = response.interact_pointer_pos() else {
        return;
    };
    let local = pointer - response.rect.min;
    let row = (local.y / (response.rect.height() / count as f32)).max(0.0) as usize;
    let row = row.min(count - 1);
    let font = TextStyle::Monospace.resolve(ui.style());
    let letter = ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'm')).max(1.0);
    let column = (local.x / letter).round().max(0.0) as usize;
    let line = code.split('\n').nth(row).unwrap_or_default();
    let at = line
        .char_indices()
        .nth(column)
        .map_or(line.len(), |(at, _)| at);
    let click = TextClick {
        text: line.to_owned(),
        at,
        source: Some(lines.lines[row].clone()),
        y: pointer.y,
    };
    ui.data_mut(|d| d.insert_temp(text_click_id(), click));
}

/// A code block's lines as its text events arrive (devlog 162).
struct CodeLines {
    /// The block's source start, which keys its rows.
    start: usize,
    /// The block's source end.
    end: usize,
    /// Source bytes of each line, without its line ending.
    lines: Vec<Range<usize>>,
    /// The last line has no line ending yet: the next text continues it.
    line_open: bool,
}

impl CodeLines {
    /// The lines of `text`, whose source bytes are `span`. Code text maps to
    /// its source byte for byte, line by line (indentation is outside the
    /// span of an indented line).
    fn add_text(&mut self, text: &str, span: &Range<usize>) {
        let mut at = span.start;
        for piece in text.split_inclusive('\n') {
            let body = piece.strip_suffix('\n').unwrap_or(piece);
            let end = (at + body.len()).min(span.end);
            match self.lines.last_mut() {
                Some(last) if self.line_open => last.end = end,
                _ => self.lines.push(at.min(span.end)..end),
            }
            self.line_open = !piece.ends_with('\n');
            at += piece.len();
        }
    }
}

/// The screen y of each row's top in a table body whose first row starts at
/// `body_top`, as [`table_row_top`] gives them one at a time (devlog 157).
fn table_row_tops(body_top: f32, heights: &[f32], spacing: f32) -> Vec<f32> {
    let mut above = 0.0f64;
    heights
        .iter()
        .map(|height| {
            let top = (f64::from(body_top) + above) as f32;
            above += f64::from(*height + spacing);
            top
        })
        .collect()
}

/// Each row's source bytes: from its first cell to the end of its last
/// cell's text, so they lie on the row's own line (devlog 157).
fn table_row_sources(table: &ParsedTable) -> Vec<Range<usize>> {
    table
        .rows
        .iter()
        .zip(&table.row_starts)
        .map(|(row, &start)| {
            let end = row
                .iter()
                .rev()
                .find_map(|cell| cell.last().map(|(_, span)| span.end))
                .unwrap_or(start);
            start..end.max(start)
        })
        .collect()
}

#[cfg(test)]
fn table_cell_height(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    line_height: f32,
    cache: &CommonMarkCache,
    ui: &Ui,
    column_width: f32,
    options: &CommonMarkOptions,
) -> f32 {
    let mut bounds = TableWidthBounds::new(ui);
    bounded_table_cell_height(
        cell,
        line_height,
        cache,
        ui,
        column_width,
        options,
        &mut bounds,
    )
}

/// `table_cell_height`, with the width bounds of the table's other cells,
/// so a cell that certainly fits on one line is not shaped (devlog 160).
fn bounded_table_cell_height(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    line_height: f32,
    cache: &CommonMarkCache,
    ui: &Ui,
    column_width: f32,
    options: &CommonMarkOptions,
    bounds: &mut TableWidthBounds,
) -> f32 {
    TABLE_CELLS_MEASURED.with(|count| count.set(count.get() + 1));
    // The bounds are those of body text, and strong text is wider.
    let narrowed = column_width / strong_factor(cell, options);
    if one_line_cell(cell, ui, narrowed, bounds) {
        // What `wrapped_text_height` (one row) and `cell_visual_lines` (one
        // row, plus the item spacing) give such a cell; it has no formula
        // or image to add.
        return line_height + ui.spacing().item_spacing.y;
    }
    count_table_text_shaped();
    let text = markdown_cell_text(cell);
    let mut height = wrapped_text_height(ui, &text, column_width, line_height).max(
        line_height * cell_visual_lines(cell, ui, column_width, options) as f32
            + ui.spacing().item_spacing.y,
    );
    let has_visible_text = cell.iter().any(|(event, _)| {
        matches!(
            event,
            pulldown_cmark::Event::Text(_)
                | pulldown_cmark::Event::Code(_)
                | pulldown_cmark::Event::InlineHtml(_)
                | pulldown_cmark::Event::Html(_)
                | pulldown_cmark::Event::FootnoteReference(_)
                | pulldown_cmark::Event::TaskListMarker(_)
        )
    });
    let mut inline_math_height = 0.0;
    let mut inline_math_count = 0usize;
    // Painted size of every formula in the cell, or `None` once any of them
    // has not been rendered yet.
    let mut inline_math_sizes: Option<Vec<egui::Vec2>> = Some(Vec::new());
    for (event, _) in cell {
        // Images contribute their painted height. The URI has to be resolved
        // exactly the way the painting path does it (`Image::new` applies the
        // scheme rules), otherwise the cache lookup misses and the row silently
        // stays text-height.
        if let pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { dest_url, .. }) = event {
            let uri = crate::Image::new(dest_url, options).uri;
            let image_height = match cache.observed_image_size(&uri) {
                // Painted at least once: the width is already capped by the
                // cell, so the recorded height is what the row needs.
                Some(size) if size.y > 0.0 => size.y,
                // Not yet loaded. Reserving nothing collapses the row and the
                // image is clipped on every frame until it loads; reserving a
                // full cell width of height over-reserves for a wide thin
                // image. A square-ish guess bounded by the column keeps the
                // first frame usable, and `observe_image_size` marks the layout
                // dirty once the real size arrives so this is re-measured.
                _ => column_width.min(line_height * 8.0),
            };
            height = height.max(image_height);
        }

        if let pulldown_cmark::Event::InlineHtml(tag) = event {
            if let Some(img) = egui_commonmark_backend_extended::html::parse_img(tag) {
                let key = html_image(&img, options).size_key();
                let image_height = match cache.observed_image_size(&key) {
                    Some(size) if size.y > 0.0 => size.y,
                    _ => column_width.min(line_height * 8.0),
                };
                height = height.max(image_height);
            }
        }

        if let pulldown_cmark::Event::InlineMath(_tex) = event {
            let conservative = line_height * 2.0;
            #[cfg(feature = "math")]
            let size = crate::cached_inline_math_size(ui, cache, _tex, options);
            #[cfg(not(feature = "math"))]
            let size: Option<egui::Vec2> = {
                let _ = (cache, ui, options);
                None
            };
            match (size, inline_math_sizes.as_mut()) {
                (Some(size), Some(sizes)) => sizes.push(size),
                _ => inline_math_sizes = None,
            }
            let formula_height = size
                .map(|exact| exact.y + line_height * 0.5)
                .unwrap_or(conservative);
            inline_math_height += formula_height;
            inline_math_count += 1;
        }
    }
    if inline_math_count == 1 && !has_visible_text {
        height = height.max(inline_math_height);
    } else if let Some(row_height) = inline_math_sizes
        .filter(|sizes| !sizes.is_empty())
        .and_then(|sizes| single_row_math_cell_height(cell, &sizes, ui, column_width, line_height))
    {
        // Every formula is rendered and the whole cell fits on one row: the
        // row is as tall as its tallest piece, not the sum of them.
        height = row_height;
    } else if inline_math_count > 0 {
        // Formula widgets participate in the same horizontal wrapping flow as
        // labels. Without cached formula widths we cannot know whether each
        // formula shares a row, so reserve their heights cumulatively whenever
        // other visible content (or another formula) can force a row break.
        height +=
            inline_math_height + (ui.spacing().item_spacing.y + 1.0) * inline_math_count as f32;
    }

    height
}

/// Height of a cell that mixes text and rendered inline formulas, if all of
/// it fits on one row of `column_width`; `None` when it may wrap.
fn single_row_math_cell_height(
    cell: &[(pulldown_cmark::Event, Range<usize>)],
    math_sizes: &[egui::Vec2],
    ui: &Ui,
    column_width: f32,
    line_height: f32,
) -> Option<f32> {
    // Same rules as `cell_visual_lines`: line breaks, block content and
    // images can force a second row, so leave those to the cumulative bound.
    let breaks_row = cell.iter().any(|(event, _)| {
        matches!(
            event,
            pulldown_cmark::Event::SoftBreak
                | pulldown_cmark::Event::HardBreak
                | pulldown_cmark::Event::DisplayMath(_)
                | pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { .. })
        ) || is_html_img(event)
    });
    if breaks_row {
        return None;
    }
    let text: String = cell
        .iter()
        .filter_map(|(event, _)| match event {
            pulldown_cmark::Event::Text(value)
            | pulldown_cmark::Event::Code(value)
            | pulldown_cmark::Event::InlineHtml(value)
            | pulldown_cmark::Event::Html(value)
            | pulldown_cmark::Event::FootnoteReference(value) => Some(value.as_ref()),
            _ => None,
        })
        .collect();
    let text_width = if text.is_empty() {
        0.0
    } else {
        // Measured in the monospace font when it is code, which is wider, so
        // this errs towards "does not fit".
        let body = egui::TextStyle::Body.resolve(ui.style());
        let mono = egui::TextStyle::Monospace.resolve(ui.style());
        let width = |font| {
            ui.painter()
                .layout_no_wrap(text.clone(), font, egui::Color32::WHITE)
                .size()
                .x
        };
        width(body).max(width(mono))
    };
    let pieces = math_sizes.len() + usize::from(!text.is_empty());
    let spacing = ui.spacing().item_spacing.x * pieces.saturating_sub(1) as f32;
    let row_width =
        text_width + code_gaps(cell) + math_sizes.iter().map(|size| size.x).sum::<f32>() + spacing;
    // `wrapped_text_height` leaves the same cell inset.
    if row_width > (column_width - TABLE_CELL_INSET).max(1.0) {
        return None;
    }
    let tallest_formula = math_sizes.iter().map(|size| size.y).fold(0.0, f32::max);
    Some((tallest_formula + line_height * 0.5).max(line_height + ui.spacing().item_spacing.y))
}

fn markdown_cell_text(cell: &[(pulldown_cmark::Event, Range<usize>)]) -> String {
    let mut text = String::new();
    for (event, _) in cell {
        match event {
            pulldown_cmark::Event::InlineHtml(tag) if is_hidden_tag(tag) => {}
            pulldown_cmark::Event::Text(value)
            | pulldown_cmark::Event::Code(value)
            | pulldown_cmark::Event::InlineHtml(value)
            | pulldown_cmark::Event::Html(value)
            | pulldown_cmark::Event::FootnoteReference(value)
            | pulldown_cmark::Event::InlineMath(value)
            | pulldown_cmark::Event::DisplayMath(value) => text.push_str(value),
            pulldown_cmark::Event::SoftBreak | pulldown_cmark::Event::HardBreak => text.push('\n'),
            pulldown_cmark::Event::TaskListMarker(checked) => {
                text.push_str(if *checked { "[x] " } else { "[ ] " });
            }
            _ => {}
        }
    }
    text
}

fn markdown_table_digest(rows: &[Vec<Vec<(pulldown_cmark::Event, Range<usize>)>>]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for row in rows {
        row.len().hash(&mut hasher);
        for cell in row {
            cell.len().hash(&mut hasher);
            for (event, source) in cell {
                // Preserve formatting identity as well as visible text: the same
                // bytes can wrap differently as prose, inline code, or a link.
                let _ = write!(HasherWriter(&mut hasher), "{event:?}");
                source.start.hash(&mut hasher);
                source.end.hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

struct HasherWriter<'a, H>(&'a mut H);

impl<H: Hasher> std::fmt::Write for HasherWriter<'_, H> {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        self.0.write(value.as_bytes());
        Ok(())
    }
}

/// The gap between two pictures side by side in an HTML block: the space a
/// browser leaves for the line break between two `<img>` tags.
const HTML_IMAGE_GAP: f32 = 4.0;

/// Whether the event is an inline `<img>`, which is drawn as a picture.
fn is_html_img(event: &pulldown_cmark::Event) -> bool {
    matches!(event, pulldown_cmark::Event::InlineHtml(tag)
        if egui_commonmark_backend_extended::html::parse_img(tag).is_some())
}

/// Whether `inline_html` acts on the tag instead of showing it.
fn is_hidden_tag(tag: &str) -> bool {
    // As `settle_inline_html` leaves a pair.
    let lower = tag.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "<mark>" | "</mark>" | "<u>" | "</u>" | "</a>"
    ) || egui_commonmark_backend_extended::html::parse_img(tag).is_some()
        || egui_commonmark_backend_extended::html::is_link_tag(tag)
}

/// The image viewer's `Image` for an HTML `<img>`.
fn html_image(html: &HtmlImage, options: &CommonMarkOptions) -> crate::Image {
    let mut image = crate::Image::new(&html.src, options);
    image.width = html.width;
    image.height = html.height;
    if !html.alt.is_empty() {
        image.alt_text = vec![egui::RichText::new(&html.alt)];
    }
    image
}

/// The height a table cell with pictures or several HTML lines takes in a
/// column `column_width` wide. A picture not painted yet is guessed square.
fn html_cell_height(
    ui: &Ui,
    cache: &CommonMarkCache,
    options: &CommonMarkOptions,
    fragment: &HtmlFragment,
    column_width: f32,
    line_height: f32,
) -> f32 {
    let spacing = ui.spacing().item_spacing;
    let mut height = 0.0;
    for line in fragment.lines() {
        let mut picture_height: f32 = 0.0;
        let mut pictures_width = 0.0;
        let mut text = String::new();
        for piece in line {
            match piece {
                HtmlPiece::Image { image, .. } => {
                    let key = html_image(image, options).size_key();
                    let size = cache.observed_image_size(&key).unwrap_or_else(|| {
                        let width = image
                            .width
                            .map_or(line_height * 8.0, |w| w.points(column_width))
                            .min(column_width);
                        egui::Vec2::splat(width)
                    });
                    picture_height = picture_height.max(size.y);
                    pictures_width += size.x + spacing.x;
                }
                HtmlPiece::Text { text: piece, .. } => text.push_str(piece),
                HtmlPiece::Break => {}
            }
        }
        let text_height = if text.is_empty() {
            0.0
        } else {
            wrapped_text_height(ui, &text, column_width, line_height)
        };
        let beside = pictures_width == 0.0
            || text.is_empty()
            || pictures_width + natural_text_width(ui, &text) <= column_width;
        height += if beside {
            picture_height.max(text_height)
        } else {
            picture_height + text_height
        }
        .max(line_height)
            + spacing.y;
    }
    (height - spacing.y).max(line_height)
}

fn html_table_digest(rows: &[(bool, &[HtmlCell])]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (is_header, row) in rows {
        is_header.hash(&mut hasher);
        row.hash(&mut hasher);
    }
    hasher.finish()
}

fn natural_text_width(ui: &Ui, text: &str) -> f32 {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    text.lines()
        .map(|line| {
            ui.painter()
                .layout_no_wrap(line.to_owned(), font_id.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max)
        + TABLE_WIDTH_MARGIN
}

thread_local! {
    /// Turns the table width bounds off on this thread, for tests that
    /// compare against shaping every cell.
    static TABLE_WIDTH_BOUNDS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Table cell texts shaped to measure them on this thread, for tests.
    static TABLE_TEXTS_SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Make tables on this thread shape every cell, as before the width bounds
/// (devlog 160), so a test can compare the two.
#[doc(hidden)]
pub fn set_table_width_bounds_for_test(enabled: bool) {
    TABLE_WIDTH_BOUNDS_OFF.with(|off| off.set(!enabled));
}

/// How many table cell texts this thread has shaped to measure a column's
/// width or a row's height. A cell that a width bound settles is not shaped.
#[doc(hidden)]
pub fn table_texts_shaped_for_test() -> usize {
    TABLE_TEXTS_SHAPED.with(std::cell::Cell::get)
}

fn count_table_text_shaped() {
    TABLE_TEXTS_SHAPED.with(|count| count.set(count.get() + 1));
}

/// Characters whose unwrapped width is at most the sum of their advances:
/// scripts that shape one glyph per character without reordering, joining or
/// marks (Latin, Greek, Cyrillic, CJK, kana, Hangul syllables) and common
/// punctuation. Symbols are left out on purpose: an emoji presentation can
/// move them to another face (`crates/epaint/PATCH.md`).
fn shapes_one_glyph_per_char(c: char) -> bool {
    matches!(c,
        ' '..='~'
        | '\u{A0}'..='\u{AC}'
        | '\u{AE}'..='\u{24F}'
        | '\u{370}'..='\u{377}'
        | '\u{37A}'..='\u{3FF}'
        | '\u{400}'..='\u{482}'
        | '\u{48A}'..='\u{52F}'
        | '\u{2010}'..='\u{2027}'
        | '\u{2030}'..='\u{205E}'
        | '\u{3001}'..='\u{3029}'
        | '\u{3041}'..='\u{3096}'
        | '\u{30A1}'..='\u{30FA}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{FF01}'..='\u{FF60}')
}

/// Whether a table's desired column widths are the largest of its cells'
/// width bounds rather than of their shaped widths (devlog 160): when it is
/// too large for the height optimizer (`optimize_fitted_widths` gives up
/// below one measurement per column), so its widths are the fitted ones and
/// a desired width at most `WIDTH_BOUND_SLACK` and `WIDTH_BOUND_MARGIN`
/// higher moves them by about as much. A smaller table lays out as when
/// every cell was shaped.
fn bounded_desired_widths(table_rows: usize, columns: usize) -> bool {
    MAX_TABLE_MEASURED_CELLS / table_rows.max(1) < columns
}

/// Relative and absolute slack of a width bound over the sum of advances:
/// kerning, which shaping applies and the advances do not, and the rounding
/// of glyph positions to pixels.
const WIDTH_BOUND_SLACK: f32 = 0.01;
const WIDTH_BOUND_MARGIN: f32 = 1.0;

/// Upper bounds on the unwrapped width of text in one font, from the
/// characters' advances, so that a table need not shape a cell to know it is
/// narrower than something (devlog 160). Shaping a 1 MB table's every cell
/// was most of the second it took to open.
struct WidthBound {
    font_id: egui::FontId,
    /// Advance of each ASCII character; `NAN` until looked up.
    ascii: [f32; 128],
    /// Advance of other characters, `None` without a glyph.
    other: HashMap<char, Option<f32>>,
    enabled: bool,
}

impl WidthBound {
    fn new(font_id: egui::FontId) -> Self {
        Self {
            font_id,
            ascii: [f32::NAN; 128],
            other: HashMap::new(),
            enabled: !TABLE_WIDTH_BOUNDS_OFF.with(std::cell::Cell::get),
        }
    }

    fn advance(&mut self, ui: &Ui, c: char) -> Option<f32> {
        let look_up = |font_id: &egui::FontId| {
            ui.fonts_mut(|fonts| {
                fonts
                    .has_glyph(font_id, c)
                    .then(|| fonts.glyph_width(font_id, c))
            })
        };
        if c.is_ascii() {
            let slot = &mut self.ascii[c as usize];
            if slot.is_nan() {
                *slot = look_up(&self.font_id).unwrap_or(f32::INFINITY);
            }
            return slot.is_finite().then_some(*slot);
        }
        *self
            .other
            .entry(c)
            .or_insert_with(|| look_up(&self.font_id))
    }

    /// At least the width `layout_no_wrap` gives `text` in this font, or
    /// `None` when that cannot be bounded without shaping: several lines,
    /// characters outside `shapes_one_glyph_per_char`, or one with no glyph.
    fn bound(&mut self, ui: &Ui, text: &str) -> Option<f32> {
        if !self.enabled {
            return None;
        }
        self.sum(ui, text)
            .map(|sum| sum * (1.0 + WIDTH_BOUND_SLACK) + WIDTH_BOUND_MARGIN)
    }

    /// The characters' advances together, or `None` as for [`Self::bound`].
    fn sum(&mut self, ui: &Ui, text: &str) -> Option<f32> {
        let mut sum = 0.0;
        for c in text.chars() {
            if !shapes_one_glyph_per_char(c) {
                return None;
            }
            sum += self.advance(ui, c)?;
        }
        Some(sum)
    }
}

/// The width bounds a table's cells are measured with: body text, and code
/// in the monospace family at body size (`cell_visual_lines`).
struct TableWidthBounds {
    body: WidthBound,
    code: WidthBound,
}

impl TableWidthBounds {
    fn new(ui: &Ui) -> Self {
        let body = egui::TextStyle::Body.resolve(ui.style());
        let code = egui::FontId::new(body.size, egui::FontFamily::Monospace);
        Self {
            body: WidthBound::new(body),
            code: WidthBound::new(code),
        }
    }
}

/// The largest `exact` value over `items`, starting from `floor`, computing
/// `exact` only for items whose `bound` (an upper bound on `exact`, `None`
/// for unknown) exceeds the largest value found so far. Same result as
/// computing every item.
fn max_by_bounds<T>(
    items: impl Iterator<Item = T>,
    floor: f32,
    mut bound: impl FnMut(&T) -> Option<f32>,
    mut exact: impl FnMut(&T) -> f32,
) -> f32 {
    let mut bounded: Vec<(f32, T)> = items
        .map(|item| (bound(&item).unwrap_or(f32::INFINITY), item))
        .collect();
    bounded.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut max = floor;
    for (bound, item) in &bounded {
        if *bound <= max {
            break;
        }
        max = max.max(exact(item));
    }
    max
}

/// Width needed to keep the widest Unicode word on one line.
///
/// Body content may wrap aggressively, but a short table header such as
/// `Required` should not be forced into `Require` / `d`. Unicode word
/// boundaries keep CJK headers breakable while treating shaped scripts and
/// combining sequences as words rather than splitting scalar values.
fn unbreakable_text_width(ui: &Ui, text: &str) -> f32 {
    text.unicode_words()
        .map(|word| natural_text_width(ui, word))
        .fold(40.0, f32::max)
}

/// Words at most this many characters long are kept whole where the table has
/// the room; a longer one is an address or the like.
const WHOLE_WORD_CHARS: usize = 20;

/// Width a column needs so that no word of `text` with at most `longest`
/// characters is cut in two (`Sad` / `dle`), from the characters' advances:
/// nothing is shaped. `None` when those cannot tell.
fn word_floor(
    ui: &Ui,
    bounds: &mut TableWidthBounds,
    text: &str,
    longest: usize,
    factor: f32,
) -> Option<f32> {
    let mut floor = 0.0_f32;
    // Rows break after a hyphen too, which stays with its word.
    for word in text
        .split_whitespace()
        .flat_map(|word| word.split_inclusive('-'))
    {
        if word.chars().count() <= longest {
            let width = bounds.body.sum(ui, word)?;
            floor = floor.max((width + WIDTH_BOUND_MARGIN) * factor + TABLE_CELL_INSET);
        }
    }
    Some(floor)
}

/// `minimums` with the columns in which `floors` keeps the words whole, as
/// many as the budget has room for, those that need the least more first.
/// Where all fit only without the minimums' spare room, that goes.
fn with_whole_words(minimums: &[f32], floors: &[f32], desired: &[f32], budget: f32) -> Vec<f32> {
    // Never more than the column wants.
    let floors: Vec<f32> = floors
        .iter()
        .zip(desired)
        .map(|(floor, desired)| floor.min(*desired))
        .collect();
    let both = floors.iter().zip(minimums).map(|(a, b)| a.max(*b));
    if both.sum::<f32>() > budget && floors.iter().sum::<f32>() <= budget {
        return floors;
    }
    let mut widths = minimums.to_vec();
    let mut raises: Vec<(f32, usize)> = minimums
        .iter()
        .enumerate()
        .map(|(column, minimum)| (floors[column] - minimum, column))
        .filter(|(raise, _)| *raise > 0.0)
        .collect();
    raises.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut room = budget - minimums.iter().sum::<f32>();
    for (raise, column) in raises {
        if raise > room {
            break;
        }
        room -= raise;
        widths[column] += raise;
    }
    widths
}

/// Inline code at most this many characters long sets a minimum column width.
/// Longer code still wraps: a path-length floor would force horizontal
/// scrolling on ordinary tables, and `inline_code_wrap_segments` already
/// chunks code past 56 characters on purpose.
const INLINE_CODE_FLOOR_CHARS: usize = 20;

/// Width a table column needs so the cell's short inline code is not cut
/// mid-identifier (`budget_` / `mb`). Measured the way the cell paints code:
/// monospace family at body size (see `cell_visual_lines`), plus the same
/// padding `natural_text_width` adds. Zero when the cell has no short code.
#[cfg(test)]
fn inline_code_floor(ui: &Ui, cell: &[(pulldown_cmark::Event, Range<usize>)]) -> f32 {
    short_inline_code(cell)
        .map(|code| inline_code_width(ui, code))
        .fold(0.0, f32::max)
}

/// The cell's inline code spans short enough to set a column floor.
fn short_inline_code<'c>(
    cell: &'c [(pulldown_cmark::Event, Range<usize>)],
) -> impl Iterator<Item = &'c str> + 'c {
    cell.iter().filter_map(|(event, _)| match event {
        pulldown_cmark::Event::Code(code) if code.chars().count() <= INLINE_CODE_FLOOR_CHARS => {
            Some(code.as_ref())
        }
        _ => None,
    })
}

/// The floor one short code span sets (`inline_code_floor`).
fn inline_code_width(ui: &Ui, code: &str) -> f32 {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let code_font = egui::FontId::new(body.size, egui::FontFamily::Monospace);
    ui.painter()
        .layout_no_wrap(code.to_owned(), code_font, egui::Color32::WHITE)
        .size()
        .x
        + TABLE_WIDTH_MARGIN
}

fn wrapped_text_height(ui: &Ui, text: &str, column_width: f32, line_height: f32) -> f32 {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    if let Some(wrapped) = replay_wrap(
        ui,
        text,
        &font_id,
        (column_width - TABLE_CELL_INSET).max(1.0),
    ) {
        return line_height * wrapped.rows as f32;
    }
    let galley = ui.painter().layout(
        text.to_owned(),
        font_id,
        egui::Color32::WHITE,
        (column_width - TABLE_CELL_INSET).max(1.0),
    );
    line_height * galley.rows.len().max(1) as f32
}

/// Rows, and the width of the last row, that `text` lays out to at
/// `wrap_width` (as `Painter::layout` or a `LayoutJob::simple` without leading
/// space lays it out), computed without laying it out at that width.
///
/// The table column optimizer measures every cell at many candidate widths
/// (devlog 102), and each measurement shaped the text again only to count its
/// rows. Shaping does not depend on the wrap width; only line breaking does.
/// So this takes the glyphs of the unwrapped galley (already built, and cached
/// for the frame, by `natural_text_width`) and replays epaint's own line
/// breaking over them: `rows_from_paragraphs` and `line_break` with
/// `RowBreakCandidates` in `epaint/src/text/text_layout.rs`, which are the same
/// in the vendored and the crates.io epaint 0.37. A change there must be
/// mirrored here; `replay_wrap_matches_a_full_layout` compares the two.
///
/// `None` (lay it out in full) for text with a newline, which is several
/// paragraphs, and for text with right-to-left characters, whose glyphs bidi
/// reordering moves. A leading space is not supported either: glyph x
/// positions are rounded from a fractional cursor, so an indented layout is
/// not the unwrapped one shifted.
fn replay_wrap(ui: &Ui, text: &str, font_id: &egui::FontId, wrap_width: f32) -> Option<WrapReplay> {
    if text.contains('\n')
        || text.chars().any(|c| {
            matches!(
                unicode_bidi::bidi_class(c),
                unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL
            )
        })
    {
        return None;
    }
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), font_id.clone(), egui::Color32::WHITE);
    let [row] = galley.rows.as_slice() else {
        return None;
    };
    // The same job `Painter::layout` builds, for its effective wrap width
    // (`max_width + 0.5` with `round_output_to_gui`).
    let wrap = egui::text::LayoutJob::simple(
        String::new(),
        font_id.clone(),
        egui::Color32::WHITE,
        wrap_width,
    )
    .effective_wrap_width();
    let glyphs = &row.glyphs;
    // `rows_from_paragraphs`: an empty paragraph, or one that fits, is one row
    // as wide as the paragraph.
    if glyphs.is_empty() || row.size.x <= wrap {
        return Some(WrapReplay {
            rows: 1,
            last_row_width: if glyphs.is_empty() { 0.0 } else { row.size.x },
        });
    }
    // `line_break`, counting rows instead of building them.
    let mut candidates = BreakCandidates::default();
    let mut first_row_indentation = glyphs[0].pos.x;
    let mut row_start_x = 0.0;
    let mut row_start_idx = 0;
    let mut rows = 0;
    for i in 0..glyphs.len() {
        let potential_row_width = glyphs[i].max_x() - row_start_x;
        if wrap < potential_row_width {
            if first_row_indentation > 0.0 && !candidates.has_word_boundary() {
                rows += 1;
                row_start_x += first_row_indentation;
                first_row_indentation = 0.0;
            } else if let Some(last_kept_index) = candidates.get() {
                rows += 1;
                row_start_idx = last_kept_index + 1;
                row_start_x = glyphs[row_start_idx].pos.x;
                candidates.forget_before(row_start_idx);
            }
        }
        candidates.add(i, &glyphs[i..]);
    }
    // The final row spans from its first glyph to the end of the last one.
    let mut last_row_width = 0.0;
    if row_start_idx < glyphs.len() {
        rows += 1;
        let last = glyphs.last().expect("non-empty");
        last_row_width = last.max_x() - glyphs[row_start_idx].pos.x;
    }
    Some(WrapReplay {
        rows,
        last_row_width,
    })
}

/// What `replay_wrap` reports: the galley's row count and its last row's
/// `rect().width()`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WrapReplay {
    rows: usize,
    last_row_width: f32,
}

/// epaint's `RowBreakCandidates` (`break_anywhere` off, as `Painter::layout`
/// leaves it), for `replay_wrap`.
#[derive(Default)]
struct BreakCandidates {
    space: Option<usize>,
    cjk: Option<usize>,
    pre_cjk: Option<usize>,
    dash: Option<usize>,
    punctuation: Option<usize>,
    any: Option<usize>,
}

impl BreakCandidates {
    fn add(&mut self, index: usize, glyphs: &[egui::epaint::text::Glyph]) {
        let chr = glyphs[0].chr;
        const NON_BREAKING_SPACE: char = '\u{A0}';
        if chr.is_whitespace() && chr != NON_BREAKING_SPACE {
            self.space = Some(index);
        } else if epaint_is_cjk(chr)
            && (glyphs.len() == 1 || epaint_is_cjk_break_allowed(glyphs[1].chr))
        {
            self.cjk = Some(index);
        } else if chr == '-' {
            self.dash = Some(index);
        } else if chr.is_ascii_punctuation() {
            self.punctuation = Some(index);
        } else if glyphs.len() > 1 && epaint_is_cjk(glyphs[1].chr) {
            self.pre_cjk = Some(index);
        }
        self.any = Some(index);
    }

    fn word_boundary(&self) -> Option<usize> {
        [self.space, self.cjk, self.pre_cjk]
            .into_iter()
            .max()
            .flatten()
    }

    fn has_word_boundary(&self) -> bool {
        self.word_boundary().is_some()
    }

    fn get(&self) -> Option<usize> {
        self.word_boundary()
            .or(self.dash)
            .or(self.punctuation)
            .or(self.any)
    }

    fn forget_before(&mut self, index: usize) {
        for candidate in [
            &mut self.space,
            &mut self.cjk,
            &mut self.pre_cjk,
            &mut self.dash,
            &mut self.punctuation,
            &mut self.any,
        ] {
            if candidate.is_some_and(|i| i < index) {
                *candidate = None;
            }
        }
    }
}

/// epaint's `is_cjk` (`epaint/src/text/unicode.rs`, crate-private).
fn epaint_is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{2B740}'..='\u{2B81F}').contains(&c)
        || ('\u{3040}'..='\u{309F}').contains(&c)
        || ('\u{30A0}'..='\u{30FF}').contains(&c)
}

/// epaint's `is_cjk_break_allowed` (`epaint/src/text/unicode.rs`, crate-private).
fn epaint_is_cjk_break_allowed(c: char) -> bool {
    !")]｝〕〉》」』】〙〗〟'\"｠»ヽヾーァィゥェォッャュョヮヵヶぁぃぅぇぉっゃゅょゎゕゖㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ々〻‐゠–〜?!‼⁇⁈⁉・、:;,。.！％），．：；？］”’…".contains(c)
}

pub(crate) fn body_line_height(ui: &Ui, options: &CommonMarkOptions) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let natural = ui.text_style_height(&egui::TextStyle::Body).max(font.size);
    let line_height = options
        .typography
        .resolve_line_height(font.size)
        // A configured line box can be smaller than the glyphs, but a fixed
        // table row must still reserve their natural painted height.
        .map_or(natural, |configured| configured.max(natural));
    // epaint 0.37 snaps every laid-out row height to the pixel grid
    // (`round_to_pixel(max_row_height)` in `text_layout`), so a 19.5 pt line
    // box paints 20 pt rows at 1x. Reserve what paint will use, or a cell of
    // n rows comes up n/2 px short and its last line is clipped.
    let pixels_per_point = ui.ctx().pixels_per_point();
    (line_height * pixels_per_point).round() / pixels_per_point
}

/// Blend max-min fairness with proportional content demand while fitting the
/// available width. The fair component prevents one outlier from starving its
/// neighbors; the proportional component preserves meaningful differences
/// between wider columns. If hard minimums do not fit, horizontal scrolling
/// remains available.
fn fit_column_widths(desired: &[f32], available: f32, minimums: &[f32]) -> Vec<f32> {
    if desired.is_empty() {
        return Vec::new();
    }
    assert_eq!(desired.len(), minimums.len());
    let minimums: Vec<f64> = minimums
        .iter()
        .map(|width| width.max(40.0) as f64)
        .collect();
    let desired: Vec<f64> = desired
        .iter()
        .zip(&minimums)
        .map(|(width, minimum)| (*width as f64).max(*minimum))
        .collect();
    let available = available as f64;
    let desired_total = desired.iter().sum::<f64>();
    if desired_total <= available {
        if desired_total > 0.0 {
            let scale = available / desired_total;
            return desired
                .into_iter()
                .map(|width| (width * scale) as f32)
                .collect();
        }
        let per_col = (available / desired.len() as f64) as f32;
        return vec![per_col; desired.len()];
    }
    let minimum_total = minimums.iter().sum::<f64>();
    if available <= minimum_total {
        return minimums.into_iter().map(|width| width as f32).collect();
    }

    // Reserve every header floor first, then distribute the remaining space
    // fairly across each column's unmet demand. With equal floors this is the
    // original max-min water filling translated by that common floor.
    let headrooms: Vec<f64> = desired
        .iter()
        .zip(&minimums)
        .map(|(wanted, minimum)| wanted - minimum)
        .collect();
    let surplus = available - minimum_total;
    let mut sorted = headrooms.clone();
    sorted.sort_by(f64::total_cmp);
    let mut remaining = surplus;
    let mut active = sorted.len();
    let mut fair_cap = 0.0;
    for wanted in sorted {
        let equal_share = remaining / active as f64;
        if wanted <= equal_share {
            remaining -= wanted;
            active -= 1;
            fair_cap = wanted;
        } else {
            fair_cap = equal_share;
            break;
        }
    }

    // Proportional allocation above the hard minimum is continuous and keeps
    // meaningful differences in unmet demand. Blend mostly toward fairness so
    // a very large outlier cannot dominate.
    const FAIR_WEIGHT: f64 = 0.6;
    let proportional_scale = surplus / (desired_total - minimum_total);

    minimums
        .into_iter()
        .zip(headrooms)
        .map(|(minimum, headroom)| {
            let fair = minimum + headroom.min(fair_cap);
            let proportional = minimum + proportional_scale * headroom;
            (FAIR_WEIGHT * fair + (1.0 - FAIR_WEIGHT) * proportional) as f32
        })
        .collect()
}

#[derive(Clone, Debug)]
struct HeightAwareTableLayout {
    key: u64,
    /// The visible column budget the widths were fitted to (devlog 161).
    budget: f32,
    widths: Vec<f32>,
}

/// Row heights measured at one set of column widths, keyed by those widths
/// and the measuring ui's item spacing.
type MeasuredRowHeights = (Vec<u32>, std::sync::Arc<Vec<f32>>);

/// A markdown table's measurements, kept across frames so a settled table
/// does work only for the rows on screen (devlog 131). Every value is a pure
/// function of the table's content, the text style and the column widths, so
/// the measuring pass and the painted pass may share it, unlike the stored
/// column widths (devlog 122).
#[derive(Clone, Debug, Default)]
struct TableMeasurements {
    /// The parsed document's content hash and the table's id. Any change to
    /// the document text changes it.
    content_id: u64,
    /// Fonts, line height, zoom, async layout revision and math scale
    /// (`table_style_key`).
    style_key: u64,
    /// `markdown_table_digest` of the table's own events. It keys the column
    /// optimizer, so an edit elsewhere in the document recomputes it once and
    /// gets the same value: the optimizer's widths, and the widths the user
    /// dragged, survive.
    digest: Option<u64>,
    /// Minimum and desired column widths.
    column_widths: Option<(Vec<f32>, Vec<f32>)>,
    /// Per column, the width its words need (`word_floor`).
    word_floors: Option<Vec<f32>>,
    /// Heights the table reserves its outer height from.
    reserved_heights: Option<MeasuredRowHeights>,
    /// Heights the body lays its rows out with (the widths egui_extras
    /// resolved this frame, which differ from the reserved ones during a
    /// column drag).
    body_heights: Option<MeasuredRowHeights>,
}

impl TableMeasurements {
    /// Give the body the reserved heights when they were measured for the
    /// body's own widths, as on a table's first frame, instead of measuring
    /// every row a second time (devlog 142).
    fn reuse_reserved_for_body(&mut self, key: &[u32]) {
        let body_matches = self
            .body_heights
            .as_ref()
            .is_some_and(|(cached, _)| row_keys_match(cached, key));
        if body_matches {
            return;
        }
        if let Some((cached, heights)) = &self.reserved_heights {
            if row_keys_match(cached, key) {
                self.body_heights = Some((cached.clone(), std::sync::Arc::clone(heights)));
            }
        }
    }

    /// The cached measurements for `content_id` and `style_key`, keeping what
    /// is still valid: the digest survives a style change, nothing survives a
    /// content change.
    fn load(ui: &Ui, cache_id: Id, content_id: u64, style_key: u64) -> Self {
        let cached = ui.data(|data| data.get_temp::<Self>(cache_id));
        match cached {
            Some(cached) if cached.content_id == content_id && cached.style_key == style_key => {
                cached
            }
            Some(cached) if cached.content_id == content_id => Self {
                content_id,
                style_key,
                digest: cached.digest,
                ..Default::default()
            },
            _ => Self {
                content_id,
                style_key,
                ..Default::default()
            },
        }
    }
}

/// Identifies a table's content: the cached parse's content hash (any edit
/// to the document changes it) and the table's id.
fn table_content_id(content_hash: u64, table_id: Id) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content_hash.hash(&mut hasher);
    table_id.hash(&mut hasher);
    hasher.finish()
}

/// How far a column width may move and still reuse the row heights measured
/// at the old one. egui_extras hands back the stored widths a float ulp or so
/// off on a table's third and fourth frames; at 1 MB of table, re-measuring
/// every row for that took 0.5 s (devlog 142). No text wraps differently over
/// a hundredth of a point.
const ROW_HEIGHT_WIDTH_TOLERANCE: f32 = 0.01;

/// Whether row heights measured for `cached` serve `key`: the same item
/// spacing, and every column width within `ROW_HEIGHT_WIDTH_TOLERANCE`.
fn row_keys_match(cached: &[u32], key: &[u32]) -> bool {
    let (Some((cached_spacing, cached_widths)), Some((spacing, widths))) =
        (cached.split_last(), key.split_last())
    else {
        return cached == key;
    };
    cached_spacing == spacing
        && cached_widths.len() == widths.len()
        && cached_widths.iter().zip(widths).all(|(a, b)| {
            (f32::from_bits(*a) - f32::from_bits(*b)).abs() <= ROW_HEIGHT_WIDTH_TOLERANCE
        })
}

/// Key for the row heights measured at `widths` in `ui`: the widths, then
/// the item spacing.
fn row_heights_key(ui: &Ui, widths: &[f32]) -> Vec<u32> {
    widths
        .iter()
        .map(|width| width.to_bits())
        .chain(std::iter::once(ui.spacing().item_spacing.y.to_bits()))
        .collect()
}

/// The row heights cached in `slot` for `key`, or `measure`d and stored.
/// Without a slot (no cached parse to key the table by) it measures every
/// time, as before the cache.
fn cached_row_heights(
    slot: Option<&mut Option<MeasuredRowHeights>>,
    key: Vec<u32>,
    measure: impl FnOnce() -> Vec<f32>,
) -> std::sync::Arc<Vec<f32>> {
    let Some(slot) = slot else {
        return std::sync::Arc::new(measure());
    };
    if let Some((cached_key, heights)) = slot.as_ref() {
        if row_keys_match(cached_key, &key) {
            return std::sync::Arc::clone(heights);
        }
    }
    let heights = std::sync::Arc::new(measure());
    *slot = Some((key, std::sync::Arc::clone(&heights)));
    heights
}

#[derive(Clone, Copy, Debug)]
struct TableHeightScore {
    row_max_total: f32,
    cell_total: f32,
}

fn table_height_score(
    widths: &[f32],
    row_count: usize,
    measurements: &mut HashMap<(usize, u32), Vec<f32>>,
    measurement_limit: usize,
    measure_column: &mut impl FnMut(usize, f32) -> Vec<f32>,
) -> Option<TableHeightScore> {
    let mut row_maxima = vec![0.0_f32; row_count];
    let mut cell_total = 0.0;
    for (column, &width) in widths.iter().enumerate() {
        let measurement_key = (column, width.to_bits());
        if !measurements.contains_key(&measurement_key) && measurements.len() >= measurement_limit {
            return None;
        }
        let heights = measurements
            .entry(measurement_key)
            .or_insert_with(|| measure_column(column, width));
        for (row, &height) in heights.iter().enumerate().take(row_count) {
            row_maxima[row] = row_maxima[row].max(height);
            cell_total += height;
        }
    }
    Some(TableHeightScore {
        row_max_total: row_maxima.into_iter().sum(),
        cell_total,
    })
}

fn reduces_table_height(candidate: TableHeightScore, current: TableHeightScore) -> bool {
    const MEANINGFUL_HEIGHT: f32 = 0.25;
    candidate.row_max_total < current.row_max_total - MEANINGFUL_HEIGHT
}

fn better_table_height(candidate: TableHeightScore, current: TableHeightScore) -> bool {
    const MEANINGFUL_HEIGHT: f32 = 0.25;
    reduces_table_height(candidate, current)
        || ((candidate.row_max_total - current.row_max_total).abs() <= MEANINGFUL_HEIGHT
            && candidate.cell_total < current.cell_total - MEANINGFUL_HEIGHT)
}

fn columns_at_row_max(
    widths: &[f32],
    row_count: usize,
    measurements: &HashMap<(usize, u32), Vec<f32>>,
) -> Vec<bool> {
    const MEANINGFUL_HEIGHT: f32 = 0.25;
    let mut row_maxima = vec![0.0_f32; row_count];
    for (column, width) in widths.iter().enumerate() {
        let heights = &measurements[&(column, width.to_bits())];
        for (row, height) in heights.iter().enumerate().take(row_count) {
            row_maxima[row] = row_maxima[row].max(*height);
        }
    }

    widths
        .iter()
        .enumerate()
        .map(|(column, width)| {
            measurements[&(column, width.to_bits())]
                .iter()
                .enumerate()
                .take(row_count)
                .any(|(row, height)| *height >= row_maxima[row] - MEANINGFUL_HEIGHT)
        })
        .collect()
}

/// Refine the deterministic natural-width allocation using the row heights
/// that the production table renderer will actually reserve. Width moves are
/// bounded and quantized, so the work stays predictable even for large tables.
fn optimize_fitted_widths(
    baseline: &[f32],
    desired: &[f32],
    minimums: &[f32],
    row_count: usize,
    mut measure_column: impl FnMut(usize, f32) -> Vec<f32>,
) -> Vec<f32> {
    let mut measurements = HashMap::new();
    optimize_fitted_widths_with_cache(
        baseline,
        desired,
        minimums,
        row_count,
        &mut measurements,
        &mut measure_column,
    )
}

fn optimize_fitted_widths_with_cache(
    baseline: &[f32],
    desired: &[f32],
    minimums: &[f32],
    row_count: usize,
    measurements: &mut HashMap<(usize, u32), Vec<f32>>,
    measure_column: &mut impl FnMut(usize, f32) -> Vec<f32>,
) -> Vec<f32> {
    const WIDTH_STEP: f32 = 8.0;
    const MAX_PASSES: usize = 8;
    const MAX_PAIR_STEPS: usize = 8;

    if baseline.len() < 2
        || baseline.len() != desired.len()
        || baseline.len() != minimums.len()
        || row_count == 0
    {
        return baseline.to_vec();
    }

    let can_transfer = (0..baseline.len()).any(|donor| {
        baseline[donor] > minimums[donor] + 0.01
            && (0..baseline.len()).any(|receiver| {
                receiver != donor
                    && baseline[receiver] + 0.01 < desired[receiver].max(minimums[receiver])
            })
    });
    if !can_transfer {
        return baseline.to_vec();
    }

    let mut widths = baseline.to_vec();
    let measurement_budget = MAX_TABLE_MEASURED_CELLS / row_count;
    if measurement_budget < baseline.len() {
        return baseline.to_vec();
    }
    // Phase 2 reuses measurements shared with earlier width candidates, but
    // every candidate receives the same bounded allowance for new layouts.
    let measurement_limit = measurements.len().saturating_add(measurement_budget);
    let mut score = table_height_score(
        &widths,
        row_count,
        measurements,
        measurement_limit,
        measure_column,
    )
    .expect("the baseline fits the checked measurement budget");
    let mut best_widths = widths.clone();
    let mut used_neutral_move = false;

    for _ in 0..MAX_PASSES {
        // Widening a column that is below every current row maximum cannot
        // reduce table height. Recompute after each accepted move so a column
        // that becomes the new maximum remains eligible on the next pass.
        let relevant_receivers = columns_at_row_max(&widths, row_count, measurements);
        let mut best: Option<(TableHeightScore, usize, usize, f32)> = None;
        for donor in 0..widths.len() {
            let donor_room = widths[donor] - minimums[donor];
            if donor_room <= 0.01 {
                continue;
            }
            for receiver in 0..widths.len() {
                if donor == receiver || !relevant_receivers[receiver] {
                    continue;
                }
                let receiver_room = desired[receiver].max(minimums[receiver]) - widths[receiver];
                let max_transfer = donor_room.min(receiver_room);
                if max_transfer <= 0.01 {
                    continue;
                }

                // Wrapping height is a staircase: one quantum can sit on a
                // flat section even though a later quantum removes a line.
                // Check every 8 px step through the bounded 64 px window.
                for step in 1..=MAX_PAIR_STEPS {
                    let transfer = WIDTH_STEP * step as f32;
                    if transfer > max_transfer + 0.01 {
                        break;
                    }
                    let mut candidate_widths = widths.clone();
                    candidate_widths[donor] -= transfer;
                    candidate_widths[receiver] += transfer;
                    let Some(candidate) = table_height_score(
                        &candidate_widths,
                        row_count,
                        measurements,
                        measurement_limit,
                        measure_column,
                    ) else {
                        return best_widths;
                    };
                    if !better_table_height(candidate, score) {
                        continue;
                    }
                    let replace = best.is_none_or(|(best_score, best_donor, best_receiver, _)| {
                        better_table_height(candidate, best_score)
                            || (!better_table_height(best_score, candidate)
                                && (donor, receiver) < (best_donor, best_receiver))
                    });
                    if replace {
                        best = Some((candidate, donor, receiver, transfer));
                    }
                }
            }
        }

        let Some((next_score, donor, receiver, transfer)) = best else {
            break;
        };
        let reduces_rows = reduces_table_height(next_score, score);
        // Cross at most one flat step (enough for two tied row maxima). If the
        // following move still does not reduce the sum of row maxima, stop and
        // return the last primary improvement. Exhausting the measurement
        // budget follows the same rollback path above. Wider plateaus remain
        // deliberately out of scope for this bounded Phase 1 heuristic.
        if !reduces_rows && used_neutral_move {
            break;
        }
        widths[donor] -= transfer;
        widths[receiver] += transfer;
        score = next_score;
        if reduces_rows {
            best_widths.clone_from(&widths);
            used_neutral_move = false;
        } else {
            used_neutral_move = true;
        }
    }
    best_widths
}

/// Room between a table cell's text and its column's lines, left and right.
const TABLE_CELL_PAD_X: i8 = 10;
/// Room above and below a table cell's text.
const TABLE_CELL_PAD_Y: i8 = 5;
/// The width a cell's padding takes from its column.
const TABLE_CELL_INSET: f32 = 2.0 * TABLE_CELL_PAD_X as f32;
/// The height a cell's padding adds to its row.
const TABLE_ROW_INSET: f32 = 2.0 * TABLE_CELL_PAD_Y as f32;
/// What a column gets beyond its widest text: the padding and some slack.
const TABLE_WIDTH_MARGIN: f32 = TABLE_CELL_INSET + 8.0;
const TABLE_OVERFLOW_STEP: f32 = 32.0;
const TABLE_OVERFLOW_MAX: f32 = 160.0;
const TABLE_OVERFLOW_FRACTION: f32 = 0.30;
const TABLE_OVERFLOW_KNEE: f32 = 0.90;
const MAX_TABLE_MEASURED_CELLS: usize = 4_096;

/// Trailing breathing room below the last block, in body-line heights. Added
/// after the event loop so the scrollable extent ends with padding instead of
/// the final line sitting flush against the pane bottom, and added again when
/// a bottom slice raises the extent floor, so the measured and learned
/// extents stay consistent. Scales with the body font to stay proportional
/// at every text size.
const TRAILING_PADDING_BODY_LINES: f32 = 2.0;

/// What a measuring run must achieve before it may stop at a block boundary
/// (progressive measurement, devlog 103): reach `min_y`, then spend `budget`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MeasureStop {
    /// Content y the run must pass before it may stop.
    pub(crate) min_y: f32,
    pub(crate) budget: MeasureBudget,
    /// A source offset to measure past (`to_source`). The budget is then a
    /// cap rather than a minimum: the run stops once the measured part ends
    /// past the offset, or once the budget is spent.
    src_target: Option<usize>,
    /// Safe block boundaries passed so far in this run.
    blocks: usize,
    /// Content y the run stops at, whatever else it was to do: the
    /// measurement from the top stays clear of a place laid out ahead of it
    /// (md-viewer devlog 231).
    max_y: f32,
    /// Whether `reached` has answered yes. A run that stops at the end of a
    /// layout chunk (`MEASURE_CHUNK`) instead continues in the next chunk.
    satisfied: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum MeasureBudget {
    /// Stop as soon as `min_y` is reached.
    Nothing,
    /// Stop after this many block boundaries (deterministic, for tests).
    Blocks(usize),
    /// Stop once this instant has passed.
    #[cfg(not(target_arch = "wasm32"))]
    Until(std::time::Instant),
}

impl MeasureBudget {
    /// A time budget from now. `std::time::Instant` panics on wasm32, so the
    /// web build measures a fixed number of blocks per chunk instead.
    fn millis(ms: u64) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::Until(std::time::Instant::now() + std::time::Duration::from_millis(ms))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self::Blocks((ms as usize) * 8)
        }
    }
}

/// Time budget for the first frame of a progressively measured document.
const FIRST_FRAME_MEASURE_MS: u64 = 8;
/// Time budget per later frame while measurement continues.
const CONTINUE_MEASURE_MS: u64 = 4;
/// Time budget per frame while the measured part has not reached a source
/// offset the caller asked for (`measure_to_source`, a navigation target).
/// Large enough to reach a target in a 5 MB document within a few seconds,
/// small enough that the window keeps repainting meanwhile.
const TARGET_MEASURE_MS: u64 = 32;
/// Time cap for measuring toward a scroll anchor on a bootstrap pass (devlog
/// 157), on top of what the pass measures anyway. Past it the anchor's block
/// is measured on later frames at `TARGET_MEASURE_MS`.
const ANCHOR_MEASURE_MS: u64 = 100;
/// Passes in a row that may discard their output to move the view to its
/// anchor (devlog 157). Past that, a move waits for the next frame, so a
/// layout that never settles cannot double every frame's work.
const MAX_ANCHOR_DISCARDS: u32 = 3;

/// Whether a requested navigation target lies past the measured part.
fn target_ahead(frontier_src_end: usize, target: Option<usize>) -> bool {
    target.is_some_and(|target| frontier_src_end < target)
}

/// Budget for one later frame of progressive measurement: larger while a
/// requested target lies past the measured part. The block-count test hook
/// scales by the same ratio as the time budget, so tests can observe it.
fn continue_budget(
    options: &CommonMarkOptions,
    frontier_src_end: usize,
    target: Option<usize>,
) -> MeasureBudget {
    let ahead = target_ahead(frontier_src_end, target);
    match options.progressive_measure_blocks {
        Some(blocks) if ahead => MeasureBudget::Blocks(
            blocks.max(1) * (TARGET_MEASURE_MS / CONTINUE_MEASURE_MS) as usize,
        ),
        _ if ahead => progressive_budget(options, TARGET_MEASURE_MS),
        _ => progressive_budget(options, CONTINUE_MEASURE_MS),
    }
}

/// Width of a change bar and its gap to the content column (devlog 157). The
/// app leaves an 8 pt margin left of the column, also at full width.
const CHANGE_BAR_WIDTH: f32 = 3.0;
const CHANGE_BAR_GAP: f32 = 3.0;
/// How strong the bars of the changes not looked at stay.
const OTHER_CHANGE: f32 = 0.45;

/// Paint the bars and wedges of `marks` (sorted source ranges) for the
/// measured `blocks` (on screen, and the one just above it):
/// - a bar beside a block that a range overlaps, or that text was removed
///   from inside of (an empty range within it);
/// - a wedge at the top of the block that follows an empty range lying
///   between two blocks, before the document's first block, or after its
///   last (`at_end`: the last of `blocks` is the document's last), below it.
///
/// With an `active` mark its bar or wedge is larger and the others paler.
///
/// `origin` is the screen y of content y 0.
fn paint_change_marks(
    ui: &Ui,
    marks: &[Range<usize>],
    active: Option<&Range<usize>>,
    blocks: &[MeasuredBlock],
    at_end: bool,
    content_left: f32,
    wide: &[egui::Rect],
    origin: f32,
) {
    let (Some(first), Some(last)) = (blocks.first(), blocks.last()) else {
        return;
    };
    let dark = ui.visuals().dark_mode;
    let bar = change_color(ui);
    let removed = if dark {
        egui::Color32::from_rgb(200, 90, 90)
    } else {
        egui::Color32::from_rgb(210, 70, 70)
    };
    // A block runs to where the next one starts, past the empty row its end
    // newline leaves; half a body line short of that the bar ends at its
    // text, and two changed blocks in a row keep a gap between their bars.
    let half_row = 0.5 * ui.text_style_height(&TextStyle::Body);
    let painter = ui.painter();
    for block in blocks {
        let source = &block.source;
        let from = marks.partition_point(|mark| mark.end <= source.start);
        let touched = marks[from..]
            .iter()
            .take_while(|mark| mark.start < source.end)
            .any(|mark| !mark.is_empty() || mark.start > source.start);
        if touched {
            let bottom = (block.bottom - half_row).max(block.top + half_row);
            let rows = egui::Rangef::new(origin + block.top, origin + bottom);
            let right = bar_right(content_left, wide, rows);
            let left = right - CHANGE_BAR_WIDTH;
            let rect = egui::Rect::from_x_y_ranges(left..=right, rows);
            // An empty range counts inside the block, as above.
            let is_active = |mark: &Range<usize>| {
                mark.start < source.end && (mark.end > source.start || mark.start > source.start)
            };
            match active {
                Some(mark) if is_active(mark) => {
                    let wide = rect.with_min_x(left - CHANGE_BAR_WIDTH);
                    painter.rect_filled(wide, 1.0, bar);
                }
                Some(_) => {
                    painter.rect_filled(rect, 1.0, bar.gamma_multiply(OTHER_CHANGE));
                }
                None => {
                    painter.rect_filled(rect, 1.0, bar);
                }
            }
        }
    }
    // The document's first block starts at the top: text removed before it
    // (blank lines and front matter come before its own start) is marked too.
    let from = if first.top <= 0.0 {
        0
    } else {
        marks.partition_point(|mark| mark.start < first.source.start)
    };
    for mark in marks[from..]
        .iter()
        .take_while(|mark| at_end || mark.start <= last.source.end)
        .filter(|mark| mark.is_empty())
    {
        let next = blocks.partition_point(|block| block.source.start < mark.start);
        // Inside the block before it: that block has a bar.
        let between = next == 0 || blocks[next - 1].source.end <= mark.start;
        if !between {
            continue;
        }
        let y = origin + blocks.get(next).map_or(last.bottom, |block| block.top);
        let right = bar_right(content_left, wide, egui::Rangef::new(y, y + 8.0));
        let left = right - CHANGE_BAR_WIDTH;
        let (size, color) = match active {
            Some(active) if active == mark => (2.0, removed),
            Some(_) => (1.0, removed.gamma_multiply(OTHER_CHANGE)),
            None => (1.0, removed),
        };
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(left - 2.0 * size, y - 4.0 * size),
                egui::pos2(right, y),
                egui::pos2(left - 2.0 * size, y + 4.0 * size),
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
}

/// Where a bar beside the block in `rows` ends: left of the text, or of a
/// block there that reaches past it.
fn bar_right(content_left: f32, wide: &[egui::Rect], rows: egui::Rangef) -> f32 {
    let beside = wide.iter().filter(|block| {
        let shared = block.y_range().intersection(rows);
        shared.span() > 0.5 * block.height().min(rows.span())
    });
    beside
        .map(|block| block.left())
        .fold(content_left, f32::min)
        - CHANGE_BAR_GAP
}

/// A bar beside each block on screen that one of
/// `marks` touches. `origin` is the screen y of content y 0.
fn paint_note_marks(
    ui: &Ui,
    cache: &CommonMarkCache,
    blocks: &[MeasuredBlock],
    content_left: f32,
    wide: &[egui::Rect],
    origin: f32,
) {
    let marks = cache.note_marks();
    let half_row = 0.5 * ui.text_style_height(&TextStyle::Body);
    for block in blocks {
        let source = &block.source;
        let mut touching = marks
            .iter()
            .filter(|mark| mark.range.start < source.end && mark.range.end > source.start);
        // The bar of a change stands in the same place.
        let has_bar = cache
            .change_marks()
            .iter()
            .any(|mark| mark.start < source.end && mark.end > source.start);
        if let Some(first) = touching.next().filter(|_| !has_bar) {
            let changed = first.changed && touching.all(|mark| mark.changed);
            let bottom = (block.bottom - half_row).max(block.top + half_row);
            let rows = egui::Rangef::new(origin + block.top, origin + bottom);
            let right = bar_right(content_left, wide, rows);
            let rect = egui::Rect::from_x_y_ranges(right - CHANGE_BAR_WIDTH..=right, rows);
            ui.painter().rect_filled(rect, 1.0, note_color(ui, changed));
        }
    }
}

/// Cap for measuring toward a scroll anchor on a bootstrap pass. The
/// block-count test hook scales by the same ratio as the time budget.
fn anchor_budget(options: &CommonMarkOptions) -> MeasureBudget {
    match options.progressive_measure_blocks {
        Some(blocks) => MeasureBudget::Blocks(
            blocks.max(1) * (ANCHOR_MEASURE_MS / CONTINUE_MEASURE_MS) as usize,
        ),
        None => MeasureBudget::millis(ANCHOR_MEASURE_MS),
    }
}

fn progressive_budget(options: &CommonMarkOptions, ms: u64) -> MeasureBudget {
    match options.progressive_measure_blocks {
        Some(blocks) => MeasureBudget::Blocks(blocks.max(1)),
        None => MeasureBudget::millis(ms),
    }
}

/// Whether the layout measured for `old` holds for `new` as far as these two
/// events go. A `Start` carries its whole block's range, so an edit inside a
/// block moves the end of every enclosing `Start` while the events before the
/// edit lay out the same: `Start`s with the same tag and start are the same
/// here, and the edit itself, or the `End` whose range moved, differs.
fn same_for_layout(
    (old, old_span): &(pulldown_cmark::Event<'_>, Range<usize>),
    (new, new_span): &(pulldown_cmark::Event<'_>, Range<usize>),
) -> bool {
    match (old, new) {
        (pulldown_cmark::Event::Start(old), pulldown_cmark::Event::Start(new)) => {
            old == new && old_span.start == new_span.start
        }
        _ => old == new && old_span == new_span,
    }
}

/// Where a new text first differs from the measured one, in source bytes: the
/// start of an event, or the end of a block whose `End` differs (an item
/// appended to a list ends the old list where the new one goes on).
fn change_position((event, span): &(pulldown_cmark::Event<'_>, Range<usize>)) -> usize {
    if matches!(event, pulldown_cmark::Event::End(_)) {
        span.end
    } else {
        span.start
    }
}

/// Whether `event` may be laid out differently once a link hook in `hooks`
/// is registered or removed: its text spells the destination, which prose
/// and inline code then link (`registered_auto_link_ranges`,
/// `registered_exact_auto_link`), or it links there. A wikilink's hook
/// `[[target]]` is matched by its target. Errs on the side of yes.
fn mentions_any_hook(
    event: &pulldown_cmark::Event<'_>,
    hooks: &std::collections::BTreeSet<String>,
) -> bool {
    use pulldown_cmark::{Event, Tag};
    let text: &str = match event {
        Event::Text(text)
        | Event::Code(text)
        | Event::Html(text)
        | Event::InlineHtml(text)
        | Event::InlineMath(text)
        | Event::DisplayMath(text) => text,
        Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => dest_url,
        _ => return false,
    };
    hooks.iter().any(|hook| {
        let needle = crate::wikilink_target(hook).unwrap_or(hook);
        !needle.is_empty() && text.contains(needle)
    })
}

/// The source start of each region's opening unit or heading, by region
/// index; `None` for a region that never closed (plain HTML).
fn region_starts(
    map: &egui_commonmark_backend_extended::details::DetailsMap,
) -> Vec<Option<usize>> {
    let mut starts = vec![None; map.regions.len()];
    for (&start, unit) in &map.units {
        if let Some(slot) = unit.opens.and_then(|index| starts.get_mut(index)) {
            *slot = Some(start);
        }
    }
    for (&start, &index) in &map.headings {
        if let Some(slot) = starts.get_mut(index) {
            *slot = Some(start);
        }
    }
    starts
}

/// The split point up to which the layout measured for `sc.events` holds for
/// `new_events` too (md-viewer devlog 228), or `None` when none does.
///
/// It is the last split point before the first event that differs, so even
/// the event a block peeks at past its end is the same, and whose measured
/// part ends at or before every source byte that changes what the text
/// before it looks like:
/// - the opening unit of a `<details>` region, in either text, that reaches
///   the change: whether it pairs, and its key, can depend on the text after;
/// - the region (heading or opening unit) of an outermost closed body found
///   in one text's `closed` list and not the other's: a fold that changed,
///   or one whose body moved.
///
/// - the footnotes a text ends with, when only one of the two does.
///
/// It also lies at or before the first event that mentions a link hook in
/// `changed_hooks`, which the caller registered or removed since the layout
/// was measured.
///
/// Everything else the layout of a block reads is in its own events or in
/// those before it.
fn reusable_prefix(
    sc: &ScrollableCache,
    new_events: &EventStream,
    new_details: &egui_commonmark_backend_extended::details::DetailsMap,
    new_closed: &[Range<usize>],
    changed_hooks: &std::collections::BTreeSet<String>,
) -> Option<usize> {
    let old = sc.events.events();
    let new = new_events.events();
    let first_change = old
        .iter()
        .zip(new)
        .position(|(old, new)| !same_for_layout(old, new))
        .unwrap_or(old.len().min(new.len()));
    if first_change == 0 {
        return None;
    }
    let changed_at = [old.get(first_change), new.get(first_change)]
        .into_iter()
        .flatten()
        .map(change_position)
        .min()
        .unwrap_or(usize::MAX);
    // A split point at the first event that mentions a changed hook may
    // stay: the block it starts is measured again.
    let last_split = if changed_hooks.is_empty() {
        first_change - 1
    } else {
        new[..first_change]
            .iter()
            .position(|(event, _)| mentions_any_hook(event, changed_hooks))
            .unwrap_or(first_change - 1)
    };
    let mut limit = usize::MAX;
    // The line above the last footnotes comes and goes with the text after
    // them (devlog 262).
    let apart = [old, new].map(egui_commonmark_backend_extended::misc::footnotes_apart);
    if apart[0] != apart[1] {
        limit = apart.into_iter().flatten().min().unwrap_or(limit);
    }
    let old_details = sc.details_map.as_ref();
    for map in [old_details, new_details] {
        for (region, start) in map.regions.iter().zip(region_starts(map)) {
            if let (None, Some(start)) = (region.heading, start) {
                if region.closer.unwrap_or(region.body.end) >= changed_at {
                    limit = limit.min(start);
                }
            }
        }
    }
    let old_closed: std::collections::HashSet<&Range<usize>> = sc.details_closed.iter().collect();
    let new_closed_set: std::collections::HashSet<&Range<usize>> = new_closed.iter().collect();
    for (closed, other, map) in [
        (&old_closed, &new_closed_set, old_details),
        (&new_closed_set, &old_closed, new_details),
    ] {
        let changed: Vec<&Range<usize>> = closed
            .iter()
            .filter(|body| !other.contains(*body))
            .copied()
            .collect();
        if changed.is_empty() {
            continue;
        }
        let mut start_of_body: HashMap<&Range<usize>, usize> = HashMap::new();
        for (region, start) in map.regions.iter().zip(region_starts(map)) {
            if let Some(start) = start {
                let slot = start_of_body.entry(&region.body).or_insert(start);
                *slot = (*slot).min(start);
            }
        }
        for body in changed {
            // A body no region has (it cannot happen) keeps nothing.
            limit = limit.min(start_of_body.get(body).copied().unwrap_or(0));
        }
    }
    sc.split_points
        .iter()
        .rev()
        .map(|(index, _, _)| *index)
        .filter(|&index| index > 0 && index <= last_split)
        .find(|index| {
            sc.split_frontiers
                .get(index)
                .is_some_and(|frontier| frontier.src_end <= limit)
        })
}

/// Bytes of `range` outside the closed bodies `closed` (sorted, disjoint):
/// the bytes that are shown.
fn shown_bytes(range: Range<usize>, closed: &[Range<usize>]) -> usize {
    let hidden: usize = closed
        .iter()
        .map(|body| {
            body.end
                .min(range.end)
                .saturating_sub(body.start.max(range.start))
        })
        .sum();
    range.len().saturating_sub(hidden)
}

/// `y` rounded to the physical pixel grid, so a layout placed there has the
/// pixel phase of one placed at a whole pixel.
fn on_pixel_grid(ui: &Ui, y: f32) -> f32 {
    let pixels_per_point = ui.ctx().pixels_per_point();
    (y * pixels_per_point).round() / pixels_per_point
}

/// What to do with a scroll anchor the measurement from the top has not
/// reached (md-viewer devlog 231).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaceDecision {
    /// Its place is laid out ahead of the measurement.
    Made,
    /// The measurement is close enough to measure on to it now.
    MeasureMain,
    /// Neither: the anchor waits for the measurement, as before.
    NoPlace,
}

/// A place starts at a top-level block no more than this many screens of
/// text before its anchor (md-viewer devlog 231); an anchor deeper into one
/// block waits for the measurement.
const PLACE_MAX_LEAD_SCREENS: f32 = 8.0;

/// Screens between the measured part and a place's start (md-viewer devlog
/// 231): the measurement stays `PLACE_CLEARANCE_SCREENS` clear of the place,
/// so an offset the app takes from it is told apart from one in the place.
const PLACE_MIN_GAP_SCREENS: f32 = 4.0;
const PLACE_CLEARANCE_SCREENS: f32 = 3.0;
/// An offset the app asks for this many screens or more above a place's top
/// is in the measured layout's coordinates, and the view leaves the place.
const PLACE_LEAVE_SCREENS: f32 = 2.0;
/// Screens of a place kept laid out above the view (md-viewer devlog 231),
/// so a key's step up stays in it, and how many screens of text one step of
/// laying it out upward takes, at most so many steps a pass.
const PLACE_ABOVE_SCREENS: f32 = 2.0;
const PLACE_EXTEND_SCREENS: f32 = 3.0;
const PLACE_EXTENSIONS_PER_PASS: usize = 4;

/// The measurement from the top covers this many screens past the text at
/// the top of the view before the view leaves a place for it (md-viewer
/// devlog 231).
const PLACE_EXIT_SCREENS: f32 = 3.0;

/// Where the view must start for `anchor` in layout `sc` (the measured
/// layout or a place), once that layout has measured it (devlog 157).
fn anchor_target_in(sc: &ScrollableCache, anchor: ScrollAnchor, view_height: f32) -> Option<f32> {
    match anchor {
        // The row in a table, so a table edited above the row being read
        // keeps that row in place.
        ScrollAnchor::Source { source, delta } => sc
            .measured_unit_span(source)
            .map(|(top, bottom)| top + delta.min(bottom - top)),
        // The extent floor has the trailing padding: `leave_room_at_end`.
        ScrollAnchor::End => sc.measure_frontier.is_none().then(|| {
            sc.page_size.map_or(0.0, |size| {
                deepest_offset(size.y, sc.observed_extent_bottom, view_height)
            })
        }),
        _ => None,
    }
}

/// Give a layout measured to its end the padding below the last block, for a
/// view that follows the end. The extent floor is reset with every layout and
/// otherwise learned from a pass that shows the end: the view would stop short
/// of the padding, or bounce by it (md-viewer devlog 264).
fn leave_room_at_end(sc: &mut ScrollableCache, padding: f32) {
    if let (None, Some(size)) = (sc.measure_frontier.as_ref(), sc.page_size) {
        sc.observed_extent_bottom = sc.observed_extent_bottom.max(size.y + padding);
    }
}

fn trailing_padding(ui: &Ui) -> f32 {
    TRAILING_PADDING_BODY_LINES * ui.text_style_height(&TextStyle::Body)
}

/// Decide the next move of the place `sc` shows (md-viewer devlog 231), for
/// the next pass to make: out of the place, once the measured layout covers
/// `view_top` (the place's unit at the top of the view) and a few screens
/// past it; to where the measurement put the place's start, once both have a
/// split point in common; down, when the measurement reached the clearance
/// above the place without reaching its start.
fn steer_place(
    ui: &Ui,
    sc: &mut ScrollableCache,
    view_top: Option<&MeasuredBlock>,
    view_height: f32,
) {
    let Some(place) = sc.place.as_ref() else {
        return;
    };
    if place.pending.is_some() || !place.entered {
        return;
    }
    let mut decision = None;
    if let Some(unit) = view_top {
        if let Some((top, _)) = sc.measured_unit_span(unit.source.start) {
            if sc
                .measure_frontier
                .is_none_or(|frontier| frontier.y >= top + PLACE_EXIT_SCREENS * view_height)
            {
                decision = Some(PlaceMove {
                    by: top - unit.top,
                    exit: true,
                    aligns: false,
                });
            }
        }
    }
    if decision.is_none() && !place.aligned {
        let common = place
            .layout
            .split_points
            .iter()
            .find_map(|(index, _, end)| {
                sc.split_points
                    .binary_search_by_key(index, |(main_index, _, _)| *main_index)
                    .ok()
                    .map(|at| sc.split_points[at].2.y - end.y)
            });
        if let Some(by) = common {
            decision = Some(PlaceMove {
                by,
                exit: false,
                aligns: true,
            });
        } else if let Some(frontier) = sc.measure_frontier {
            let limit = place.origin_y - PLACE_CLEARANCE_SCREENS * view_height;
            if frontier.y >= limit && frontier.src_end < place.start_src {
                let points_per_byte =
                    frontier.y / shown_bytes(0..frontier.src_end, &sc.details_closed).max(1) as f32;
                let rest = shown_bytes(frontier.src_end..place.start_src, &sc.details_closed);
                let origin = on_pixel_grid(
                    ui,
                    frontier.y
                        + rest as f32 * points_per_byte
                        + PLACE_MIN_GAP_SCREENS * view_height,
                );
                decision = Some(PlaceMove {
                    by: (origin - place.origin_y).max(on_pixel_grid(ui, view_height)),
                    exit: false,
                    aligns: false,
                });
            }
        }
    }
    if let (Some(place), Some(decision)) = (sc.place.as_mut(), decision) {
        place.pending = Some(decision);
        ui.ctx().request_repaint();
    }
}

/// Extent of a partly measured document, extrapolated from the measured part
/// by source length. Never less than what is already measured.
fn estimated_extent(
    frontier: MeasureFrontier,
    total_src_len: usize,
    closed: &[Range<usize>],
) -> f32 {
    // The bodies of closed `<details>` regions have bytes but no height: the
    // ratio counts the bytes that are shown, on both sides (devlog 152).
    let hidden_before = |end: usize| -> usize {
        closed
            .iter()
            .map(|range| range.end.min(end).saturating_sub(range.start.min(end)))
            .sum()
    };
    let shown_total = total_src_len.saturating_sub(hidden_before(total_src_len));
    let shown_measured = frontier
        .src_end
        .saturating_sub(hidden_before(frontier.src_end))
        .max(1);
    let ratio = (shown_total as f32 / shown_measured as f32).max(1.0);
    frontier.y * ratio
}

impl MeasureStop {
    pub(crate) fn new(min_y: f32, budget: MeasureBudget) -> Self {
        Self {
            min_y,
            budget,
            src_target: None,
            blocks: 0,
            max_y: f32::INFINITY,
            satisfied: false,
        }
    }

    /// The same rule, stopping at the first boundary at or past content y
    /// `max_y` too.
    fn below(self, max_y: f32) -> Self {
        Self { max_y, ..self }
    }

    /// Measure until the block that holds source offset `target` is measured
    /// (the measured part ends past it, which `measured_block_top` needs), or
    /// until `cap` is spent, whichever comes first.
    pub(crate) fn to_source(target: usize, cap: MeasureBudget) -> Self {
        Self {
            src_target: Some(target),
            ..Self::new(0.0, cap)
        }
    }

    /// Measure the whole document: never satisfied, so only the end of the
    /// stream stops it.
    fn everything() -> Self {
        Self::new(f32::INFINITY, MeasureBudget::Nothing)
    }

    /// Called at every safe block boundary with the content y after it and
    /// the source offset where the measured part then ends.
    fn reached(&mut self, y: f32, src_end: usize) -> bool {
        self.blocks += 1;
        if y >= self.max_y {
            self.satisfied = true;
            return true;
        }
        let spent = match self.budget {
            MeasureBudget::Nothing => true,
            MeasureBudget::Blocks(n) => self.blocks >= n,
            #[cfg(not(target_arch = "wasm32"))]
            MeasureBudget::Until(deadline) => std::time::Instant::now() >= deadline,
        };
        if let Some(target) = self.src_target {
            let capped = !matches!(self.budget, MeasureBudget::Nothing) && spent;
            self.satisfied = src_end > target || capped;
            return self.satisfied;
        }
        if y < self.min_y {
            return false;
        }
        self.satisfied = spent;
        self.satisfied
    }
}

/// Screen y at which the measuring passes lay out content y 0 (a resumed
/// chunk sits at `measure_origin_for`). They run in invisible children that
/// the parent never allocates, so the position has two jobs:
///
/// - Keep f32 exact. egui snaps layout to a 1/32 pt grid and to physical
///   pixels, which f32 holds exactly only near the origin. A pass laid out
///   where the content actually is (millions of points down a large
///   document, or minus the scroll offset) rounded every row, and the error
///   added up to hundreds of points two million points down (devlog 122). A
///   chunk spans less than `2 * MEASURE_CHUNK` plus one block, so it stays
///   below 2^17. An origin at -2^18 was tried and put headings 150 pt off
///   again in `tests/far_positions.rs`: stay positive and small.
/// - Stay off screen. egui hit-tests an invisible ui's widgets too, so a
///   measuring copy of a link laid out under the pointer takes the click
///   meant for the painted one. Below the window, every widget's interact
///   rect is clipped to nothing.
const MEASURE_ORIGIN_Y: f32 = 32_768.0;

/// Content height one measuring child lays out before the next child starts
/// afresh near `MEASURE_ORIGIN_Y`, from the frontier it reached.
const MEASURE_CHUNK: f32 = 32_768.0;

/// Screen y for a measuring child that resumes at content y `row_top`: the
/// content y modulo `MEASURE_CHUNK`, so the child sits at the same fraction of
/// a pixel as a single pass from the document top would put that row. egui
/// snaps some sizes to physical pixels, so a child shifted by half a pixel
/// lays the same block out a few points taller or shorter.
fn measure_origin_for(row_top: f64) -> f32 {
    MEASURE_ORIGIN_Y + row_top.rem_euclid(f64::from(MEASURE_CHUNK)) as f32
}

/// Tolerance (in points) when deciding whether a slice reached the measured
/// document bottom: the viewport's bottom edge may exceed `page_size` by up
/// to this much and still count as non-overshoot. Without it, float drift
/// between the measured extent and the viewport edge would classify a legit
/// bottom paint as an overshoot and the extent floor would never learn from
/// it — leaving the true document tail unreachable.
const OVERSHOOT_EPSILON: f32 = 1.0;

/// Deepest scroll offset for a document of measured height `page_height`
/// whose extent floor is `extent_floor` (`ScrollableCache::observed_extent_bottom`),
/// shown in a viewport `viewport_height` tall.
fn deepest_offset(page_height: f32, extent_floor: f32, viewport_height: f32) -> f32 {
    (page_height.max(extent_floor) - viewport_height).max(0.0)
}

fn table_floors_overflow(minimum_total: f32, visible_column_budget: f32) -> bool {
    minimum_total > visible_column_budget + 0.01
}

fn overflow_candidates(minimum_total: f32, desired_total: f32) -> Vec<f32> {
    let cap = TABLE_OVERFLOW_MAX
        .min(TABLE_OVERFLOW_FRACTION * minimum_total)
        .min((desired_total - minimum_total).max(0.0));
    let mut candidates = vec![0.0];
    let mut added = TABLE_OVERFLOW_STEP;
    while added < cap - 0.01 {
        candidates.push(added);
        added += TABLE_OVERFLOW_STEP;
    }
    if cap > 0.01 {
        candidates.push(cap);
    }
    candidates
}

fn select_overflow_knee(
    candidates: &[(f32, Vec<f32>, TableHeightScore)],
) -> Option<&(f32, Vec<f32>, TableHeightScore)> {
    let baseline = candidates.first()?;
    let best = candidates.iter().min_by(|left, right| {
        left.2
            .row_max_total
            .total_cmp(&right.2.row_max_total)
            .then_with(|| left.2.cell_total.total_cmp(&right.2.cell_total))
            .then_with(|| left.0.total_cmp(&right.0))
    })?;
    if !reduces_table_height(best.2, baseline.2) {
        return Some(baseline);
    }
    let target = baseline.2.row_max_total
        - TABLE_OVERFLOW_KNEE * (baseline.2.row_max_total - best.2.row_max_total);
    candidates
        .iter()
        .find(|candidate| candidate.2.row_max_total <= target + 0.25)
        .or(Some(best))
}

/// When header-word floors already overflow the visible column budget, score
/// a small bounded set of wider layouts and select the first one at the 90%
/// row-height knee. The viewport itself remains unchanged and scrollable.
fn optimize_table_widths(
    baseline: &[f32],
    desired: &[f32],
    minimums: &[f32],
    visible_column_budget: f32,
    row_count: usize,
    mut measure_column: impl FnMut(usize, f32) -> Vec<f32>,
) -> Vec<f32> {
    let minimum_total = minimums.iter().map(|width| width.max(40.0)).sum::<f32>();
    let desired_total = desired
        .iter()
        .zip(minimums)
        .map(|(wanted, minimum)| wanted.max(*minimum).max(40.0))
        .sum::<f32>();
    if !table_floors_overflow(minimum_total, visible_column_budget) || row_count == 0 {
        return optimize_fitted_widths(baseline, desired, minimums, row_count, measure_column);
    }

    let mut measurements = HashMap::new();
    let mut scored = Vec::new();
    for added in overflow_candidates(minimum_total, desired_total) {
        let fitted = fit_column_widths(desired, minimum_total + added, minimums);
        let widths = optimize_fitted_widths_with_cache(
            &fitted,
            desired,
            minimums,
            row_count,
            &mut measurements,
            &mut measure_column,
        );
        let measurement_limit = measurements
            .len()
            .saturating_add(MAX_TABLE_MEASURED_CELLS / row_count);
        let Some(score) = table_height_score(
            &widths,
            row_count,
            &mut measurements,
            measurement_limit,
            &mut measure_column,
        ) else {
            // This can only fail when one complete score exceeds the fixed
            // per-candidate budget, a table-wide condition that is identical
            // for every candidate. It therefore fails on candidate zero (or
            // never) and is a fail-closed guard, not a curve-based early exit.
            break;
        };
        scored.push((added, widths, score));
    }

    select_overflow_knee(&scored)
        .map(|candidate| candidate.1.clone())
        .unwrap_or_else(|| baseline.to_vec())
}

fn table_layout_key(
    ui: &Ui,
    desired: &[f32],
    minimums: &[f32],
    line_height: f32,
    content_digest: u64,
    layout_revision: u64,
    math_scale: f32,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    desired.len().hash(&mut hasher);
    for width in desired {
        width.to_bits().hash(&mut hasher);
    }
    for width in minimums {
        width.to_bits().hash(&mut hasher);
    }
    // The visible column budget is deliberately NOT part of this key: it is
    // derived from the pane width, and hashing it made every sidebar resize
    // count as a layout change — re-deriving (and resetting) column widths
    // the user had arranged. Column widths persist across pane-width changes
    // and the outer horizontal scroller absorbs any overflow; this key only
    // guards inputs that genuinely change measured heights. Before a table is
    // first painted there is nothing to keep, and the cache follows the
    // budget instead (`cached_height_aware_widths`, devlog 161).
    hash_table_style(&mut hasher, ui, line_height, layout_revision, math_scale);
    content_digest.hash(&mut hasher);
    hasher.finish()
}

/// Everything besides content and column widths that a table's measurements
/// depend on: line height, body and monospace fonts, zoom, the async layout
/// revision (an image or formula that finished loading) and the math scale.
fn table_style_key(ui: &Ui, line_height: f32, layout_revision: u64, math_scale: f32) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hash_table_style(&mut hasher, ui, line_height, layout_revision, math_scale);
    hasher.finish()
}

fn hash_table_style(
    hasher: &mut impl Hasher,
    ui: &Ui,
    line_height: f32,
    layout_revision: u64,
    math_scale: f32,
) {
    line_height.to_bits().hash(hasher);
    let body_font = egui::TextStyle::Body.resolve(ui.style());
    let monospace_font = egui::TextStyle::Monospace.resolve(ui.style());
    body_font.size.to_bits().hash(hasher);
    let _ = write!(HasherWriter(&mut *hasher), "{:?}", body_font.family);
    monospace_font.size.to_bits().hash(hasher);
    let _ = write!(HasherWriter(&mut *hasher), "{:?}", monospace_font.family);
    ui.ctx().pixels_per_point().to_bits().hash(hasher);
    layout_revision.hash(hasher);
    math_scale.to_bits().hash(hasher);
}

/// The column widths for a table's layout `key`, fitted to
/// `visible_column_budget` and kept while the key holds. `painted`: the table
/// has been painted (it has a last visible bound). Once it has, a budget
/// change keeps the widths: `bound_changed` refits them, and a reader's
/// arrangement survives a sidebar drag (see `table_layout_key`). Before that,
/// widths fitted to another budget are fitted again. Measuring passes lay a
/// table out ahead of its first paint, and at startup they can do so while
/// the pane is still settling (the zoom and the window size arrive over the
/// first frames); the widths of such a passing width were kept and painted,
/// a table narrower than the column (devlog 161).
fn cached_height_aware_widths(
    ui: &Ui,
    table_id: Id,
    key: u64,
    painted: bool,
    baseline: &[f32],
    desired: &[f32],
    minimums: &[f32],
    visible_column_budget: f32,
    row_count: usize,
    measure_column: impl FnMut(usize, f32) -> Vec<f32>,
) -> (Vec<f32>, bool) {
    let cache_id = table_id.with("_height_aware_widths");
    let previous = ui.data(|data| data.get_temp::<HeightAwareTableLayout>(cache_id));
    if let Some(cached) = &previous {
        if cached.key == key && (painted || (cached.budget - visible_column_budget).abs() <= 1.0) {
            return (cached.widths.clone(), false);
        }
    }
    let had_previous_layout = previous.is_some();

    let widths = optimize_table_widths(
        baseline,
        desired,
        minimums,
        visible_column_budget,
        row_count,
        measure_column,
    );
    ui.data_mut(|data| {
        data.insert_temp(
            cache_id,
            HeightAwareTableLayout {
                key,
                budget: visible_column_budget,
                widths: widths.clone(),
            },
        );
    });
    (widths, had_previous_layout)
}

/// Fit columns inside the table's outer width contract.
///
/// The group frame contributes padding and a stroke on both sides. Those are
/// part of the table's visible width, so only the remaining space belongs to
/// columns and their separators.
/// The outline around a table. Its margins are half the item spacing, so the
/// lines between rows and columns, drawn in the middle of that spacing, meet
/// it.
fn table_frame_style(ui: &Ui, lines_only: bool) -> egui::Frame {
    let spacing = ui.spacing().item_spacing;
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(
        (spacing.x * 0.5).round() as i8,
        (spacing.y * 0.5).round() as i8,
    ));
    if lines_only {
        return frame;
    }
    frame
        .corner_radius(TABLE_CORNER_RADIUS)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
}

/// Hide the lines between a table's columns, which egui_extras draws in the
/// ui's own line style; one still shows under the pointer, to drag it.
/// Returns the style for the lines between rows.
fn table_line_style(ui: &mut Ui, lines_only: bool) -> egui::Stroke {
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    if lines_only {
        ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
    }
    line
}

const TABLE_CORNER_RADIUS: u8 = 6;

/// Fill the header rows and draw a line under every row but the last, in the
/// `under` placeholder below the table's text. `body` is the framed table's
/// content rect; the columns' lines are egui_extras' own. Only the rows in
/// view add shapes.
fn paint_table_grid(
    ui: &Ui,
    under: egui::layers::ShapeIdx,
    body: egui::Rect,
    heights: &[f32],
    header_rows: usize,
    line: egui::Stroke,
    lines_only: bool,
) {
    if !ui.is_visible() {
        return;
    }
    let spacing = ui.spacing().item_spacing;
    let visuals = ui.visuals();
    let outer = body.expand2(egui::vec2(
        (spacing.x * 0.5).round(),
        (spacing.y * 0.5).round(),
    ));
    let clip = ui.clip_rect();
    let tops = table_row_tops(body.top(), heights, spacing.y);
    let row_bottom = |row: usize| tops[row] + heights[row] + spacing.y * 0.5;
    let mut shapes = Vec::new();
    let last_header = header_rows.min(heights.len()).checked_sub(1);
    if let Some(last) = last_header.filter(|_| !lines_only) {
        let bottom = if last + 1 == heights.len() {
            outer.bottom()
        } else {
            row_bottom(last)
        };
        let fill = egui::Rect::from_min_max(outer.min, egui::pos2(outer.right(), bottom));
        if fill.intersects(clip) {
            shapes.push(egui::Shape::rect_filled(
                fill,
                egui::CornerRadius {
                    nw: TABLE_CORNER_RADIUS,
                    ne: TABLE_CORNER_RADIUS,
                    sw: 0,
                    se: 0,
                },
                visuals.faint_bg_color,
            ));
        }
    }
    let lines = heights.len() - usize::from(!lines_only && !heights.is_empty());
    for row in 0..lines {
        let y = row_bottom(row);
        if y > clip.bottom() {
            break;
        }
        if y >= clip.top() {
            // Alone, without a frame, the lines need to be a little stronger,
            // and the head's, which has no fill, the strongest.
            let color = match lines_only {
                true if Some(row) == last_header => visuals.weak_text_color(),
                true => line.color.lerp_to_gamma(visuals.text_color(), 0.12),
                false => line.color,
            };
            let line = egui::Stroke::new(line.width, color);
            shapes.push(egui::Shape::hline(outer.x_range(), y, line));
        }
    }
    ui.painter().set(under, egui::Shape::Vec(shapes));
}

fn framed_table_widths(
    ui: &Ui,
    desired: &[f32],
    minimums: &[f32],
    table_bound: f32,
    lines_only: bool,
) -> (egui::Frame, Vec<f32>, f32) {
    let frame = table_frame_style(ui, lines_only);
    let column_space = ui.spacing().item_spacing.x * desired.len().saturating_sub(1) as f32;
    let frame_width = frame.total_margin().sum().x;
    let column_budget = (table_bound - frame_width - column_space).max(0.0);
    let widths = fit_column_widths(desired, column_budget, minimums);
    (frame, widths, column_budget)
}

/// Shadow the column widths `TableBuilder` resolved this frame so
/// so layout decisions (height measurement, resets) use what rendered.
/// Remember a table's rendered column widths for the next frame. A measuring
/// pass (an invisible ui) does not: it lays the table out ahead of the painted
/// one in the same frame, and the painted table must start from the state a
/// first paint has. Seeded with the measuring pass's widths, it derived drag
/// caps from them while its own egui_extras state was still fresh, and every
/// column came out 2 pt narrower (devlog 122).
fn store_table_column_widths(ui: &Ui, table_id: Id, widths: &[f32]) {
    if !ui.is_visible() {
        return;
    }
    ui.data_mut(|data| {
        data.insert_temp(table_id.with("_column_widths"), widths.to_vec());
    });
}

/// Remember the bound a table was laid out against, to notice a pane-width
/// change on the next frame. Not from a measuring pass, for the reason in
/// [`store_table_column_widths`].
fn store_table_bound(ui: &Ui, table_id: Id, bound: f32) {
    if !ui.is_visible() {
        return;
    }
    ui.data_mut(|data| data.insert_temp(table_id.with("_last_table_bound"), bound));
}

/// Diagnostic instrument for issue #140 (intermittent one-frame blank pane).
///
/// Inert unless `MDV_DIAG_SLICE` is set: the variable is read once and cached,
/// so a normal build pays one relaxed bool load per painted slice.
///
/// It reports, for every frame, where the viewport slice is *placed*
/// (`first_end_y`) against the viewport that frame actually shows. That is the
/// shape the issue's candidate path would produce — a slice selected correctly
/// from a stale scroll offset but positioned at its pre-shrink coordinate, so
/// nothing lands on screen.
///
/// It deliberately reports **every** frame rather than only suspicious ones.
/// A probe that prints only on failure cannot distinguish "did not happen"
/// from "was not running", and the value of this instrument is that its
/// silence means something.
///
/// This asserts nothing about the cause. It is an observation channel for the
/// next real reproduction; the product fix belongs to whatever it captures.
fn diag_report_slice(first_end_y: f32, viewport_top: f32, viewport_bottom: f32, events: usize) {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("MDV_DIAG_SLICE").is_some()) {
        return;
    }
    // A slice legitimately starts above the viewport: it resumes at the last
    // complete block before it, which on a long document can be far up. Only a
    // start below the viewport, or absurdly far above it, indicates the slice
    // was placed outside what the frame shows.
    const IMPLAUSIBLE_LEAD: f32 = 20_000.0;
    let off_screen = first_end_y > viewport_bottom || first_end_y < viewport_top - IMPLAUSIBLE_LEAD;
    eprintln!(
        "DIAG slice first_end_y={first_end_y:.0} viewport=[{viewport_top:.0},{viewport_bottom:.0}] \
events={events}{}",
        if off_screen { " OFF-SCREEN" } else { "" }
    );
}

/// Diagnostic instrument for issue #140, companion to [`diag_report_slice`].
///
/// Inert unless `MDV_DIAG_SPLIT` is set. Where `diag_report_slice` reports
/// where a slice is *placed*, this reports how its event range was *chosen* —
/// the split-point table and both `partition_point` results that select it.
///
/// #140's candidate path is a stored scroll offset that briefly exceeds the
/// document's updated extent after an asynchronous layout change, so the two
/// values that decide that are printed side by side: the viewport the frame
/// shows, and `page_size.y`, the extent the bootstrap pass measured. When the
/// former runs past the latter the line is marked `OFFSET>EXTENT`.
///
/// It earned its place on #167, where `MDV_DIAG_SLICE` correctly reported no
/// off-screen placement in either the working or the broken run — a true
/// negative that excluded the placement hypothesis but could not say what was
/// wrong. This probe showed it in one frame: `below` had collapsed to 1, so
/// the range ended at event 11 of 63 and everything below the frontmatter
/// table went unpainted.
///
/// The summary line prints on **every** frame, so its silence means the probe
/// was not running rather than that nothing happened. The full table is
/// expensive on a long document, so it is dumped only when the selection looks
/// degenerate — an empty range, or one that stops at the first split point
/// while more of the document lies inside the viewport.
#[allow(clippy::too_many_arguments)]
fn diag_report_split(
    split_points: &[(usize, Pos2, Pos2)],
    above: usize,
    below: usize,
    first_event_index: usize,
    last_event_index: usize,
    total_events: usize,
    viewport_min_y: f32,
    viewport_max_y: f32,
    extent_y: f32,
) {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("MDV_DIAG_SPLIT").is_some()) {
        return;
    }
    let overshoot = viewport_max_y > extent_y;
    eprintln!(
        "DIAG split viewport=[{viewport_min_y:.0},{viewport_max_y:.0}] extent={extent_y:.0} \
above={above} below={below} events=[{first_event_index},{last_event_index})/{total_events} \
sp={}{}",
        split_points.len(),
        if overshoot { " OFFSET>EXTENT" } else { "" }
    );

    // A range that selects nothing, or that stops at the very first boundary
    // while the viewport plainly reaches further, is the shape #167 produced.
    let degenerate =
        first_event_index >= last_event_index || (below <= 1 && split_points.len() > 2);
    if degenerate {
        for (i, (event_index, start, end)) in split_points.iter().enumerate() {
            eprintln!(
                "  sp[{i}] ev={event_index} start.y={:.1} end.y={:.1}",
                start.y, end.y
            );
        }
    }
}

fn markdown_table_id(source_id: Id, source_start: usize) -> Id {
    source_id.with("_markdown_table").with(source_start)
}

fn content_relative_y(screen_y: f32, render_origin_y: f32, slice_start_y: f32) -> f32 {
    // The difference first: it is small and exact, so the sum rounds once.
    slice_start_y + (screen_y - render_origin_y)
}

fn record_active_search_content_y(
    cache: &mut CommonMarkCache,
    screen_y: f32,
    render_origin_y: f32,
    slice_start_y: f32,
) {
    cache.record_active_search_content_y(content_relative_y(
        screen_y,
        render_origin_y,
        slice_start_y,
    ));
}

/// A top-level blockquote whose frame is open while its events are laid out
/// one at a time (devlog 136). A pass that starts or stops between two of its
/// top-level blocks opens or closes the frame there.
/// A top-level list item whose wrapping flow is open while its events are
/// laid out one at a time (devlog 151). A pass that starts or stops between
/// two of its nested items opens or closes the flow there.
struct OpenItem {
    ui: Ui,
    /// The flow's left edge, from the left of the ui it was opened in.
    flow_left: f32,
}

struct OpenQuote {
    prepared: egui::containers::frame::Prepared,
    /// Placeholder for the bar, painted behind the content once the frame
    /// closes and its height is known.
    bar: egui::layers::ShapeIdx,
    /// Nothing of the quote was laid out yet.
    at_start: bool,
    /// Tags open inside the quote: 0 between two of its top-level blocks.
    depth: usize,
}

/// Newline logic is constructed by the following:
/// All elements try to insert a newline before them (if they are allowed)
/// and end their own line.
struct Newline {
    /// Whether a newline should not be inserted before a widget. This is only for
    /// the first widget.
    should_not_start_newline_forced: bool,
    /// Whether an element should insert a newline before it
    should_start_newline: bool,
    /// Whether an element should end it's own line using a newline
    /// This will have to be set to false in cases such as when blocks are within
    /// a list.
    should_end_newline: bool,
    /// only false when the widget is the last one.
    should_end_newline_forced: bool,
}

impl Default for Newline {
    fn default() -> Self {
        Self {
            should_not_start_newline_forced: true,
            should_start_newline: true,
            should_end_newline: true,
            should_end_newline_forced: true,
        }
    }
}

impl Newline {
    pub fn can_insert_end(&self) -> bool {
        self.should_end_newline && self.should_end_newline_forced
    }

    pub fn can_insert_start(&self) -> bool {
        self.should_start_newline && !self.should_not_start_newline_forced
    }

    pub fn try_insert_start(&self, ui: &mut Ui) {
        if self.can_insert_start() {
            newline(ui);
        }
    }

    pub fn try_insert_end(&self, ui: &mut Ui) {
        if self.can_insert_end() {
            newline(ui);
        }
    }
}

#[derive(Default)]
struct DefinitionList {
    is_first_item: bool,
    is_def_list_def: bool,
}

pub struct CommonMarkViewerInternal {
    /// The open link holds a formula of a right-to-left block (devlog 144).
    link_has_math: bool,
    /// What follows the piece of text being drawn without a space, to stay on
    /// a row with its last word (devlog 243). Set per text or code event, and
    /// read again when a link that ends with that text is drawn.
    glue: String,
    curr_table: usize,
    curr_code_block: usize,
    source_id: Option<Id>,
    text_style: Style,
    list: List,
    link: Option<Link>,
    image: Option<Image>,
    line: Newline,
    code_block: Option<CodeBlock>,
    /// The open code block's source start and the source bytes of each of
    /// its lines so far, for a scroll anchor that keeps a line (devlog 162).
    code_lines: Option<CodeLines>,
    /// The open paragraph's wrapped rows so far, for a scroll anchor that
    /// keeps a row (md-viewer devlog 167); `None` when they are recorded
    /// already or not recorded for this paragraph.
    paragraph_rows: Option<ParagraphRows>,
    /// Text with a comment, tinted where it is painted (devlog 245).
    note_marks: Vec<crate::NoteMark>,

    /// Only populated if the html_fn option has been set
    html_block: String,
    /// `link` was opened by an inline `<a href>`, so `</a>` or the end of
    /// its block closes it.
    html_link: bool,
    is_list_item: bool,
    def_list: DefinitionList,
    is_table: bool,
    /// A `$$…$$` formula was the last thing drawn.
    after_display_math: bool,
    /// The open heading's [`heading_lead`].
    current_heading_lead: f32,
    /// Of the table being drawn, by column.
    table_alignments: Vec<pulldown_cmark::Alignment>,
    is_blockquote: bool,
    /// Inside a footnote definition, which turns the newline rules off for
    /// its body: no split point there (devlog 138).
    in_footnote: bool,
    /// Set by `process_event` before a footnote definition starts when the
    /// definition has a reference: `Some(false)`, and `Some(true)` once its
    /// number is clicked (devlog 177).
    footnote_back: Option<bool>,
    /// The footnote definition's first paragraph has ended. The definition
    /// turns the newline rules off so that paragraph sits on the number's
    /// row; its later blocks get them back (devlog 138).
    footnote_lead_done: bool,
    /// The top-level blockquote being laid out a block at a time: its frame
    /// stays open across events (devlog 136).
    open_quote: Option<OpenQuote>,
    /// The top-level list item being laid out an event at a time: its flow
    /// stays open across events (devlog 151).
    open_item: Option<OpenItem>,
    /// The open item ended with the last event: the boundary after it is
    /// the one between two top-level items (devlog 132).
    item_just_closed: bool,
    /// The last event consumed a `<details>` unit (devlog 152): the source
    /// end of what it took. The boundary after it is a block end, and its
    /// split index is the next event's.
    details_unit_end: Option<usize>,
    /// Where `<details>` regions keep their open state in egui temp data
    /// when there is no `source_id`: the ui `show()` started in.
    details_base: Option<Id>,
    /// The foldable heading being laid out (devlog 195): its section's
    /// region and whether it is open, from its `Start(Heading)` to its
    /// `End(Heading)`.
    fold_heading: Option<(usize, bool)>,
    /// Left and right screen x of the pane a painted pass shows, the
    /// scrollbar gutter left out: where a heading's fold toggle fits in the
    /// margin beside the column (devlog 195).
    pane_x: Option<(f32, f32)>,
    /// List-item and definition flows being laid out; a quote inside one is
    /// laid out in one piece.
    nested_flows: usize,
    checkbox_events: Vec<CheckboxClickEvent>,

    /// Track current heading for position recording
    current_heading_y: Option<f32>,
    current_heading_source_start: Option<usize>,
    current_heading_text: String,
    /// Accumulate heading RichText fragments for single render at end
    current_heading_rich_texts: Vec<egui::RichText>,
    /// Links inside the current heading, each with the number of
    /// `current_heading_rich_texts` fragments that precede it. They are drawn
    /// in order with the text when the heading ends, so they flow inline at
    /// the heading's position instead of where the cursor stood mid-heading.
    current_heading_links: Vec<(usize, crate::Link)>,
    /// The current heading is right to left (`rtl_block_starts`).
    current_heading_rtl: bool,
    /// Inline formulas of the current right-to-left heading.
    current_heading_math: Vec<RtlMath>,
    /// `Some` while inside a right-to-left paragraph.
    rtl_paragraph: Option<RtlBlock>,
    /// Whether the table cell's last label is inline code ([`code_gap`]).
    cell_code: Option<bool>,
    /// The ui and row top of a row that an inline image made taller than a
    /// line of text. Text added to that row is top-aligned, where the text
    /// before the image sits (`inline_text_valign`, devlog 150).
    tall_image_row: Option<(Id, f32)>,
    /// The marker and depth of the right-to-left list item whose lead text is
    /// being collected in `rtl_paragraph`.
    rtl_item: Option<(
        egui_commonmark_backend_extended::elements::ListMarkerKind,
        usize,
    )>,
    /// Set for the `Tag::Item` about to start when it is right to left.
    next_item_rtl: bool,
    /// For each open list item, innermost last, whether it is laid out right
    /// to left: an item's later right-to-left paragraphs end at its text's
    /// edge (devlog 137).
    item_rtl: Vec<bool>,
    /// Content-space Y of the first event rendered by the current slice.
    slice_start_y: f32,
    /// Screen-space Y of the root UI for the current full or sliced render.
    /// Nested table/list/blockquote UIs must not replace this origin when
    /// converting navigation positions into document coordinates.
    render_origin_y: f32,
    /// Right edge of the reading column for the current pass. Wide unwrapped
    /// widgets (inline math images) expand the enclosing ui's max_rect to the
    /// pane, so flow sub-UIs must not derive their bound from `max_rect` —
    /// they read this instead. `INFINITY` keeps the old behavior if unset.
    column_right: f32,
    /// Width kept free at the right of the renderer's own scroll area for a
    /// floating scrollbar, which egui draws on top of the content (devlog
    /// 111). Zero outside `show_scrollable` and for a solid bar, which egui
    /// already makes room for.
    scrollbar_gutter: f32,
    /// Raw text of the frontmatter block being collected. `Some` only between
    /// `Tag::MetadataBlock` and its end, so ordinary text is unaffected.
    frontmatter: Option<String>,
    /// This pass lays out the reader's place ahead of the measurement
    /// (md-viewer devlog 231): split points, frontiers and rows go to the
    /// place layout, and no heading or search position is recorded, since
    /// those are trusted as measured from the top.
    place_pass: bool,
}

pub(crate) struct CheckboxClickEvent {
    pub(crate) checked: bool,
    pub(crate) span: Range<usize>,
}

impl CommonMarkViewerInternal {
    pub fn new() -> Self {
        Self {
            curr_table: 0,
            curr_code_block: 0,
            source_id: None,
            text_style: Style::default(),
            list: List::default(),
            link: None,
            image: None,
            line: Newline::default(),
            is_list_item: false,
            def_list: Default::default(),
            code_block: None,
            code_lines: None,
            paragraph_rows: None,
            note_marks: Vec::new(),
            html_block: String::new(),
            html_link: false,
            is_table: false,
            after_display_math: false,
            current_heading_lead: 0.0,
            table_alignments: Vec::new(),
            is_blockquote: false,
            in_footnote: false,
            footnote_back: None,
            footnote_lead_done: false,
            open_quote: None,
            open_item: None,
            item_just_closed: false,
            details_unit_end: None,
            details_base: None,
            fold_heading: None,
            pane_x: None,
            nested_flows: 0,
            checkbox_events: Vec::new(),
            frontmatter: None,
            current_heading_y: None,
            current_heading_source_start: None,
            current_heading_text: String::new(),
            current_heading_rich_texts: Vec::new(),
            current_heading_links: Vec::new(),
            current_heading_rtl: false,
            link_has_math: false,
            glue: String::new(),
            current_heading_math: Vec::new(),
            rtl_paragraph: None,
            cell_code: None,
            tall_image_row: None,
            rtl_item: None,
            next_item_rtl: false,
            item_rtl: Vec::new(),
            slice_start_y: 0.0,
            render_origin_y: 0.0,
            column_right: f32::INFINITY,
            scrollbar_gutter: 0.0,
            place_pass: false,
        }
    }
}

impl CommonMarkViewerInternal {
    /// Continue a top-level list from a boundary between two of its items,
    /// as recorded in `ScrollableCache::item_resumes` (devlog 132). The next
    /// item's row is already open, and the pass is not at the document top.
    fn restore_item_resume(&mut self, resume: ItemResume) {
        self.list = List::resumed_top_level(resume.current_number);
        self.line.should_start_newline = resume.should_start_newline;
        self.line.should_end_newline = resume.should_end_newline;
        self.line.should_not_start_newline_forced = false;
    }

    /// Continue a top-level item from a boundary between two of its nested
    /// items, as recorded in `ScrollableCache::nested_item_resumes` (devlog
    /// 145): both list levels, the newline rules, and the item's flow,
    /// reopened at its left edge with the next nested item's row open.
    fn resume_nested_item(&mut self, ui: &mut Ui, resume: NestedItemResume) {
        self.list = List::resumed_nested(resume.outer_number, resume.nested_number);
        self.line.should_start_newline = resume.should_start_newline;
        self.line.should_end_newline = resume.should_end_newline;
        self.line.should_not_start_newline_forced = false;
        self.item_rtl = vec![false];
        let left = ui.max_rect().left() + resume.flow_left;
        self.open_item_flow(ui, left);
    }

    /// Open a top-level item's flow at `left`: the same rect and layout
    /// `item_list_wrapping` gives a collected item. `scope_builder` is
    /// `new_child`, the contents, then `advance_cursor_after_rect`;
    /// `close_item_flow` does the last step.
    fn open_item_flow(&mut self, ui: &mut Ui, left: f32) {
        let flow_rect = egui::Rect::from_min_max(
            egui::pos2(left, ui.cursor().top()),
            egui::pos2(
                self.column_right.min(ui.max_rect().right()).max(left),
                ui.max_rect().bottom(),
            ),
        );
        let child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(flow_rect)
                .layout(egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true)),
        );
        self.nested_flows += 1;
        self.open_item = Some(OpenItem {
            ui: child,
            flow_left: left - ui.max_rect().left(),
        });
    }

    /// Close the open item's flow: the parent's cursor goes on below it. The
    /// item may go on in another pass.
    fn close_item_flow(&mut self, ui: &mut Ui) {
        if let Some(item) = self.open_item.take() {
            ui.advance_cursor_after_rect(item.ui.min_rect());
            self.nested_flows -= 1;
        }
    }

    /// Lay out one event of the open item in its flow, as `item_list_wrapping`
    /// lays out the events it collects. Nested items are collected and laid
    /// out whole there, so the first `End(Item)` that reaches this is the open
    /// item's own, and closes it.
    #[allow(clippy::too_many_arguments)]
    fn item_event<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        let Some(mut item) = self.open_item.take() else {
            return;
        };
        let ends_item = matches!(
            event,
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Item)
        );
        self.process_event(
            &mut item.ui,
            events,
            event,
            src_span,
            cache,
            options,
            max_width,
        );
        self.open_item = Some(item);
        if ends_item {
            self.close_item_flow(ui);
            self.item_just_closed = true;
        }
    }

    /// Continue a top-level blockquote from a boundary between two of its
    /// blocks: reopen its frame, whose bar runs on from the pass's top
    /// without an inset (devlog 136).
    fn resume_quote(&mut self, ui: &mut Ui) {
        self.open_quote_frame(ui, false);
    }

    /// `from_start`: at the quote's first block, not further in.
    fn open_quote_frame(&mut self, ui: &mut Ui, from_start: bool) {
        let bar = ui.painter().add(egui::Shape::Noop);
        let prepared = blockquote_frame(from_start).begin(ui);
        self.is_blockquote = true;
        self.text_style.quote = true;
        self.open_quote = Some(OpenQuote {
            prepared,
            bar,
            at_start: from_start,
            depth: 0,
        });
    }

    /// Close the open quote's frame and paint its bar. `ended` is false when
    /// the pass stops inside the quote: the bar then runs to the frame's
    /// bottom, where the next pass's part continues it.
    fn close_quote_frame(&mut self, ui: &mut Ui, ended: bool) {
        let Some(quote) = self.open_quote.take() else {
            return;
        };
        let accent = ui.visuals().weak_text_color();
        let rect = quote.prepared.end(ui).rect;
        paint_blockquote_bar(ui, quote.bar, rect, accent);
        self.text_style.quote = false;
        if !ended {
            self.is_blockquote = false;
        }
    }

    /// Lay out one event of the open quote in its frame, as `blockquote()`
    /// lays out the events it collects; `End(BlockQuote)` closes the quote.
    #[allow(clippy::too_many_arguments)]
    fn quote_event<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        let Some(mut quote) = self.open_quote.take() else {
            return;
        };
        // A `<details>` unit in the quote (devlog 164): balanced, so the
        // quote's depth stays, and never the quote's end.
        if options.details
            && matches!(
                &event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::HtmlBlock)
            )
        {
            let details = cache.details();
            if let Some(unit) = details.unit(src_span.start).cloned() {
                self.details_block(
                    &mut quote.prepared.content_ui,
                    events,
                    &unit,
                    &details,
                    cache,
                    options,
                    max_width,
                );
                self.open_quote = Some(quote);
                return;
            }
        }
        count_quote_event();
        let is_inner_quote = matches!(
            event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::BlockQuote(_))
        );
        // Its own: `whole_quote` takes those of the quotes inside.
        let ends_quote = matches!(
            event,
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::BlockQuote(_))
        );
        match &event {
            pulldown_cmark::Event::Start(_) => quote.depth += 1,
            pulldown_cmark::Event::End(_) => quote.depth = quote.depth.saturating_sub(1),
            _ => {}
        }
        let table_source_start = matches!(
            &event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Table(_))
        )
        .then_some(src_span.start);
        let edge = quote_edge(std::mem::take(&mut quote.at_start), events.peek());
        at_quote_edge(edge, || {
            self.event(
                &mut quote.prepared.content_ui,
                event,
                src_span,
                cache,
                options,
                max_width,
            )
        });
        // A table is `table()`'s, as in `process_event`: it takes the
        // table's events, its `End(Table)` included, draws it and leaves
        // table mode. Without it the cells were drawn as one run of text and
        // `is_table` stayed set for the rest of the document (devlog 229).
        if table_source_start.is_some() {
            self.table(
                events,
                cache,
                options,
                &mut quote.prepared.content_ui,
                max_width,
                table_source_start,
            );
            quote.depth = quote.depth.saturating_sub(1);
        }
        // A quote in the quote is laid out whole, its end included (devlog
        // 265).
        if is_inner_quote {
            self.whole_quote(
                events,
                max_width,
                cache,
                options,
                &mut quote.prepared.content_ui,
            );
            self.is_blockquote = true;
            quote.depth = quote.depth.saturating_sub(1);
        }
        // A list item or definition inside the quote sets the flag that asks
        // for an item or definition flow, but events inside a quote never
        // reach those flows. Left set, it laid the block after the quote,
        // and in practice the rest of the document, out as one such flow
        // with no split point in it; a pass starting inside the quote after
        // the list would not have it set at all (devlog 136).
        self.is_list_item = false;
        self.def_list.is_def_list_def = false;
        self.open_quote = Some(quote);
        if ends_quote {
            self.close_quote_frame(ui, true);
            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }
            self.line.try_insert_end(ui);
            self.is_blockquote = false;
        }
    }
}

/// The edge of its quote an event is at: its first one, or the one before
/// `next`, the quote's end.
fn quote_edge(first: bool, next: Option<&EventIteratorItem<'_>>) -> Option<QuoteEdge> {
    if first {
        return Some(QuoteEdge::Top);
    }
    matches!(
        next,
        Some((
            _,
            (
                pulldown_cmark::Event::End(pulldown_cmark::TagEnd::BlockQuote(_)),
                _
            )
        ))
    )
    .then_some(QuoteEdge::Bottom)
}

/// How far a floating scrollbar reaches into a scroll area's content: the
/// bar plus its margins. A solid bar takes its room before the content is
/// laid out, so it needs none.
fn floating_scrollbar_reach(scroll: &egui::style::ScrollStyle) -> f32 {
    if scroll.floating {
        scroll.bar_inner_margin + scroll.bar_width + scroll.bar_outer_margin
    } else {
        0.0
    }
}

/// Hash the layout-affecting render context.
///
/// `split_points` cache y-positions, which become invalid when anything that
/// affects layout changes. The previous code (parsers/pulldown.rs invalidation
/// block) only watched `available_size`, so zooming (Ctrl++/-) or toggling
/// dark mode would leave stale split_points in place and the viewport-skip
/// math would render the wrong content range.
fn compute_layout_signature(ui: &egui::Ui, options: &CommonMarkOptions) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // Width drives wrap and is the dominant layout input. Quantize to the
    // nearest pixel so sub-pixel float jitter from per-frame egui rounding
    // (very common during image/font async loading) doesn't invalidate the
    // cache. Real width changes (resize, zoom) flip the int bucket; tiny
    // float fluctuations don't.
    (ui.available_width().round() as i32).hash(&mut h);
    // Body / monospace text heights — quantize to 0.1 px for the same
    // reason. A real font/zoom change shifts heights by multiple px; sub-
    // pixel rounding from per-frame ppp resolution stays in one bucket.
    ((ui.text_style_height(&egui::TextStyle::Body) * 10.0).round() as i32).hash(&mut h);
    ((ui.text_style_height(&egui::TextStyle::Monospace) * 10.0).round() as i32).hash(&mut h);
    // Theme doesn't change widget heights, but it does change the resolved
    // syntect theme — invalidating here keeps split_points and the syntect
    // cache (added later) coherent.
    ui.style().visuals.dark_mode.hash(&mut h);
    // Caller-configured constraints that affect block widths.
    options.default_width.hash(&mut h);
    options.indentation_spaces.hash(&mut h);
    // Formula size changes rendered formula extents, so split_points measured
    // at the old scale are stale. Quantized like the heights above.
    ((options.math_scale * 100.0).round() as i32).hash(&mut h);
    (options.side_room.round() as i32).hash(&mut h);
    options.wide.map(|room| room.round() as i32).hash(&mut h);
    ((options.title_scale * 100.0).round() as i32).hash(&mut h);
    h.finish()
}

/// Whether a TagEnd marks a safe block-level boundary for viewport-skip.
///
/// At a block end the renderer's transient inline state (heading rich-text
/// accumulator, list nesting, emphasis flags) is neutral, so a future frame
/// can start rendering from the next event without losing context.
///
/// Inline ends (Emphasis, Strong, Link, Image, Superscript, Subscript) are
/// rejected — splitting mid-paragraph would orphan inline formatting state.
/// Table-internal ends (TableHead, TableRow, TableCell) are rejected because
/// tables are pre-parsed and rendered as a single atomic unit.
fn is_block_end_tag(tag: &pulldown_cmark::TagEnd) -> bool {
    use pulldown_cmark::TagEnd;
    matches!(
        tag,
        TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::Table
            | TagEnd::HtmlBlock
            | TagEnd::MetadataBlock(_)
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
    )
}

/// Find source-visible references that the host registered as local links.
/// The host can therefore restrict auto-linking to paths that actually exist.
fn registered_auto_link_ranges(
    text: &str,
    hooks: &std::collections::HashMap<String, bool>,
) -> Vec<(Range<usize>, String)> {
    let is_path_char = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/');
    let mut matches = Vec::new();

    for destination in hooks.keys() {
        // A wikilink's hook belongs to its link alone, not to text that
        // spells the same brackets.
        if destination.is_empty()
            || destination.starts_with('#')
            || crate::wikilink_target(destination).is_some()
        {
            continue;
        }
        for (start, _) in text.match_indices(destination) {
            let end = start + destination.len();
            let left_ok = text[..start]
                .chars()
                .next_back()
                .is_none_or(|ch| !is_path_char(ch));
            let right_ok = text[end..]
                .chars()
                .next()
                .is_none_or(|ch| !is_path_char(ch));
            if left_ok && right_ok {
                matches.push((start..end, destination.clone()));
            }
        }
    }

    // Prefer a longer registered path when two candidates start at the same
    // byte, then discard any remaining overlap.
    dedupe_link_ranges(matches)
}

/// GFM "extended autolinks" (#209): bare `https://`, `http://` and `www.`
/// URLs in prose. pulldown-cmark only recognizes the `<https://...>` form.
///
/// Follows the GitHub Flavored Markdown spec: the link must start the text or
/// follow whitespace or one of `* _ ~ (`; it needs a valid domain (at least
/// one `.`, no `_` in the last two labels); it runs to whitespace or `<`; and
/// trailing `?!.,:*_~'"`, an unmatched `)` and an `&entity;` suffix are not
/// part of it. Email addresses are found by `email_autolink_ranges`.
fn bare_url_ranges(text: &str) -> Vec<(Range<usize>, String)> {
    const PREFIXES: [&str; 3] = ["https://", "http://", "www."];
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    let mut skip_until = 0;

    for (start, ch) in text.char_indices() {
        let prev_ch = prev.replace(ch);
        if start < skip_until || !matches!(ch, 'h' | 'H' | 'w' | 'W') {
            continue;
        }
        if !prev_ch.is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | '~' | '(')) {
            continue;
        }
        let Some(prefix) = PREFIXES.iter().find(|p| {
            bytes
                .get(start..start + p.len())
                .is_some_and(|b| b.eq_ignore_ascii_case(p.as_bytes()))
        }) else {
            continue;
        };

        let end = text[start..]
            .find(|c: char| c.is_whitespace() || c == '<')
            .map_or(text.len(), |i| start + i);
        let mut candidate = &text[start..end];

        // Trailing punctuation, unmatched `)` and `&entity;` are not part of the link.
        loop {
            let before = candidate.len();
            if let Some(stripped) = candidate.strip_suffix(|c: char| "?!.,:*_~'\"".contains(c)) {
                candidate = stripped;
            } else if candidate.ends_with(')')
                && candidate.matches(')').count() > candidate.matches('(').count()
            {
                candidate = &candidate[..candidate.len() - 1];
            } else if let Some(body) = candidate.strip_suffix(';') {
                if let Some(amp) = body.rfind('&') {
                    let name = &body[amp + 1..];
                    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()) {
                        candidate = &candidate[..amp];
                    }
                }
            }
            if candidate.len() == before {
                break;
            }
        }

        let after_prefix = if prefix.starts_with('w') {
            0
        } else {
            prefix.len()
        };
        let domain_end = candidate[after_prefix..]
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')))
            .map_or(candidate.len(), |i| after_prefix + i);
        let domain = &candidate[after_prefix..domain_end];
        let labels: Vec<&str> = domain.split('.').collect();
        let valid_domain = labels.len() >= 2
            && labels.iter().all(|l| !l.is_empty())
            && labels[labels.len() - 2..].iter().all(|l| !l.contains('_'));
        if !valid_domain {
            continue;
        }

        let destination = if after_prefix == 0 {
            format!("http://{candidate}")
        } else {
            candidate.to_owned()
        };
        out.push((start..start + candidate.len(), destination));
        skip_until = start + candidate.len();
    }
    out
}

/// Find plain email addresses in prose and pair each with a `mailto:`
/// destination.
///
/// Follows GitHub Flavored Markdown's extended email autolink: a local part of
/// `[A-Za-z0-9.+_-]` not preceded by another such character or `/`, an `@`,
/// then a domain of `[A-Za-z0-9_-]` labels joined by `.`, with at least one
/// `.`. A trailing `.` is not part of the link, and an address whose last
/// character is `-` or `_` is not linked at all.
fn email_autolink_ranges(text: &str) -> Vec<(Range<usize>, String)> {
    fn is_local(b: u8) -> bool {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_')
    }
    fn is_domain(b: u8) -> bool {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
    }

    let bytes = text.as_bytes();
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    let mut search_from = 0;

    while let Some(offset) = text[search_from..].find('@') {
        let at = search_from + offset;
        search_from = at + 1;

        let mut start = at;
        while start > 0 && is_local(bytes[start - 1]) {
            start -= 1;
        }
        if start == at || (start > 0 && bytes[start - 1] == b'/') {
            continue;
        }
        if out.last().is_some_and(|(range, _)| start < range.end) {
            continue;
        }

        let mut end = at + 1;
        while end < bytes.len() && is_domain(bytes[end]) {
            end += 1;
        }
        while end > at + 1 && bytes[end - 1] == b'.' {
            end -= 1;
        }
        let domain = &text[at + 1..end];
        if !domain.contains('.')
            || domain.split('.').any(str::is_empty)
            || domain.ends_with(['-', '_'])
        {
            continue;
        }

        let address = &text[start..end];
        out.push((start..end, format!("mailto:{address}")));
        search_from = end;
    }
    out
}

/// Order link candidates by start (longer first on ties) and drop overlaps,
/// so a span is never claimed by two links.
fn dedupe_link_ranges(mut matches: Vec<(Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
    matches.sort_by(|(left_range, _), (right_range, _)| {
        left_range
            .start
            .cmp(&right_range.start)
            .then_with(|| right_range.len().cmp(&left_range.len()))
    });
    let mut last_end = 0;
    matches.retain(|(range, _)| {
        if range.start < last_end {
            false
        } else {
            last_end = range.end;
            true
        }
    });
    matches
}

fn registered_exact_auto_link(
    text: &str,
    hooks: &std::collections::HashMap<String, bool>,
) -> Option<String> {
    // `[[note]]` in inline code is the syntax shown, not a link.
    (!text.is_empty()
        && !text.starts_with('#')
        && crate::wikilink_target(text).is_none()
        && hooks.contains_key(text))
    .then(|| text.to_owned())
}

/// The empty row a layout from the document's top starts with
/// (`CommonMarkOptions::top_padding`).
fn top_padding(ui: &mut Ui, options: &CommonMarkOptions) {
    if options.top_padding > 0.0 {
        ui.set_row_height(options.top_padding);
        ui.end_row();
        ui.set_row_height(body_row_height(ui, options));
    }
}

/// The height a row of the reading column starts at: the body font's own
/// height, but never more than the body line height the text is laid out
/// with (issue #369). egui's `Label` gives a label's first row at least the
/// current row's height (`first_row_min_height`), while its wrapped rows take
/// the line height. With a font taller than its line height (a system
/// sans-serif whose ascent and descent come to more than 1.5 em), every label
/// that starts partway along a row got a first row taller than the row it
/// joins, and its text, centred in it, sat lower than the words before it:
/// the text after each line break of a hard-wrapped paragraph dropped.
fn body_row_height(ui: &Ui, options: &CommonMarkOptions) -> f32 {
    let natural = ui.text_style_height(&TextStyle::Body);
    let body_size = TextStyle::Body.resolve(ui.style()).size;
    options
        .typography
        .resolve_line_height(body_size)
        .map_or(natural, |line| natural.min(line))
}

impl CommonMarkViewerInternal {
    /// Compute a hash of the text content for event cache lookup.
    /// The parsed event stream for `text`: the cached one when the text is
    /// unchanged, otherwise a fresh parse stored in the cache together with
    /// its right-to-left block starts. `show` and `show_scrollable` both go
    /// through here, so a document is parsed once and both hold the same
    /// stream (devlog 110).
    fn parsed_events(
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
    ) -> ParsedEvents {
        let content_hash = Self::hash_content(text);
        if let Some(events) = cache.cached_events_shared(content_hash) {
            return events;
        }
        let math_enabled = options.math_fn.is_some() || cfg!(feature = "math");
        // LaTeX-style \(...\) / \[...\] support (#60): delimiters are
        // rewritten pre-parse on an in-memory copy and ranges are mapped
        // back, so they stay valid against the original text.
        // The events borrow their texts from the stream's own copy of the
        // text (devlog 226).
        let stream = super::latex_delimiters::parse_events(
            text,
            math_enabled,
            options.render_frontmatter,
            options.wikilinks,
        );
        let indexes = stream_indexes(
            stream.events(),
            text,
            options.details,
            options.heading_folding,
        );
        cache.set_rtl_block_starts(indexes.rtl);
        cache.set_alert_quote_starts(indexes.alerts);
        cache.set_details(indexes.details);
        cache.set_footnotes(indexes.footnotes);
        cache.set_glue(indexes.glue);
        let events = std::sync::Arc::new(stream);
        cache.set_cached_events_shared(content_hash, std::sync::Arc::clone(&events));
        events
    }

    fn hash_content(text: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    }

    /// Lay out `events` in order, recording a split point at every safe block
    /// boundary when `split_points_id` is set. This is the measuring loop of
    /// the bootstrap pass, shared with progressive measurement (devlog 103).
    ///
    /// `first_index` is the stream index of the first event yielded, and
    /// `origin_screen_y` is the screen y that corresponds to content y
    /// `origin_content_y`: 0 and the column's top for a full bootstrap, the
    /// frontier for a measurement that resumes part-way.
    ///
    /// With a `stop` rule the run may end after any safe boundary once the
    /// rule is satisfied; it then returns where measurement must resume.
    /// It returns `None` when the stream was laid out to its end.
    #[allow(clippy::too_many_arguments)]
    fn run_events<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        first_index: usize,
        event_count: usize,
        origin_screen_y: f32,
        origin_content_y: f64,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
        split_points_id: Option<Id>,
        mut stop: Option<&mut MeasureStop>,
        chunk_end: f32,
    ) -> Option<MeasureFrontier> {
        let content_y = |screen_y: f32| {
            (f64::from((screen_y - origin_screen_y).max(0.0)) + origin_content_y) as f32
        };
        self.item_just_closed = false;
        self.details_unit_end = None;
        let details = options.details.then(|| cache.details());
        while let Some((index, (e, src_span))) = events.next() {
            // Inside an open quote or item, blocks are laid out in its frame
            // or flow.
            let start_position = match (&self.open_item, &self.open_quote) {
                (Some(item), _) => item.ui.next_widget_position(),
                (None, Some(quote)) => quote.prepared.content_ui.next_widget_position(),
                (None, None) => ui.next_widget_position(),
            };
            let src_end = src_span.end;
            // Add a viewport-skip waypoint at every block-level end (not
            // just list-internal ends as the original code did). Without
            // this, docs whose content is mostly headings + paragraphs
            // produce empty split_points, the viewport-skip math falls
            // back to Pos2::ZERO, and rendered content overlaps. This is
            // the root cause of the "buggy in scenarios more complex
            // than the example application" warning on show_scrollable.
            let is_block_end = matches!(
                &e,
                pulldown_cmark::Event::End(end) if is_block_end_tag(end)
            );
            // `table()` consumes the complete table, including its End
            // event, from `events`. The outer loop therefore never sees
            // TagEnd::Table and must record that block boundary from its
            // Start event after processing finishes.
            let is_inner_quote = self.open_quote.is_some()
                && matches!(
                    &e,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::BlockQuote(_))
                );
            let is_atomic_table = matches!(
                &e,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Table(_))
            );
            // Likewise `Start(Item)` consumes its whole item, nested lists
            // included. Between two items of a top-level list the loop can
            // split too, given the list state to resume with (devlog 132).
            let is_item_start =
                matches!(&e, pulldown_cmark::Event::Start(pulldown_cmark::Tag::Item));

            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            self.process_event(ui, events, e, src_span, cache, options, max_width);
            // A `<details>` unit took its events, and a closed region its body
            // too: the boundary after them is a block end (devlog 152).
            let details_unit_end = self.details_unit_end.take();
            let is_details_unit = details_unit_end.is_some();
            let src_end = details_unit_end.unwrap_or(src_end);
            // A block that only closes regions draws nothing, so a pass that
            // started there would give the next block one row too many: no
            // boundary before it.
            let next_is_bare_closer = details.as_ref().is_some_and(|details| {
                matches!(
                    events.peek(),
                    Some((
                        _,
                        (pulldown_cmark::Event::Start(pulldown_cmark::Tag::HtmlBlock), span)
                    )) if details.unit(span.start).is_some_and(|unit| unit.is_bare_closer())
                )
            });

            // Defense in depth: only add a split point when we're at a
            // block end (or just consumed an atomic table) AND outside any
            // stateful container (list, table, blockquote). The
            // viewport-skip path in `show_scrollable`
            // recreates the renderer with `CommonMarkViewerInternal::new`
            // each frame, so the transient state of `self.list`,
            // `self.is_table`, and `self.is_blockquote` is *not* replayed
            // when iteration jumps in via `skip(first_event_index)`. A
            // split point inside one of those containers would land
            // iteration mid-state — for lists this fires
            // `List::start_item` on an empty stack and panics
            // (`lib.rs:566 unreachable!()`); for tables / blockquotes it
            // would visually corrupt rendering. The container-state
            // check below must run after `process_event` (above) since
            // that's where the start/end of these containers updates
            // `self.list` / `self.is_table` / `self.is_blockquote`. Two
            // exceptions record what a pass needs to start there: the
            // boundary between two items of a top-level list
            // (`item_boundary` below, devlog 132) and the one between two
            // top-level blocks of a top-level quote (`quote_boundary`, devlog
            // 136).
            // A footnote definition turns the newline rules off for its
            // body, which a pass starting inside it would not know: it is
            // one block (devlog 138).
            let safe_for_split = (is_block_end || is_atomic_table || is_details_unit)
                && !next_is_bare_closer
                && !self.list.is_inside_a_list()
                && !self.is_table
                && !self.is_blockquote
                && !self.in_footnote;
            // Between two items of a top-level list. A pass that starts here
            // gets the list back from `item_resumes`. An item laid out whole
            // ends with its `Start(Item)`; an open item ends when its flow
            // closes (devlog 151).
            let item_done = (is_item_start && self.open_item.is_none())
                || std::mem::take(&mut self.item_just_closed);
            let item_boundary = item_done
                && self.open_item.is_none()
                && self.list.depth() == 1
                && !self.is_table
                && !self.is_blockquote
                && !self.in_footnote
                && matches!(
                    events.peek(),
                    Some((
                        _,
                        (pulldown_cmark::Event::Start(pulldown_cmark::Tag::Item), _)
                    ))
                );
            // Between two nested items of an open top-level item: a pass that
            // starts here rebuilds both list levels and reopens the item's
            // flow (`nested_item_resumes`, devlog 151). Deeper levels stay
            // inside their nested item.
            let nested_item_boundary = is_item_start
                && self.open_item.is_some()
                && self.list.depth() == 2
                && !self.is_table
                && matches!(
                    events.peek(),
                    Some((
                        _,
                        (pulldown_cmark::Event::Start(pulldown_cmark::Tag::Item), _)
                    ))
                );
            // Between two top-level blocks of a top-level quote, whose frame
            // is open. A pass that starts here reopens it
            // (`quote_boundaries`, devlog 136). A table in the quote is
            // atomic here too: `table()` took its end (devlog 229).
            // A quote in it is laid out whole, its end taken (devlog 265).
            let quote_boundary = (is_block_end || is_atomic_table || is_inner_quote)
                && self
                    .open_quote
                    .as_ref()
                    .is_some_and(|quote| quote.depth == 0)
                && !self.list.is_inside_a_list()
                && !self.is_table
                && !matches!(
                    events.peek(),
                    None | Some((
                        _,
                        (
                            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::BlockQuote(_)),
                            _
                        )
                    ))
                );

            if let Some(source_id) = split_points_id {
                if item_boundary {
                    // The next item's row opens here rather than in its
                    // `start_item`, so the boundary is that row's top.
                    self.list.open_next_item_row(ui);
                }
                if nested_item_boundary {
                    if let Some(item) = self.open_item.as_mut() {
                        self.list.open_next_item_row(&mut item.ui);
                    }
                }
                let item_row_boundary = item_boundary || nested_item_boundary;
                if safe_for_split || item_row_boundary || quote_boundary {
                    // An item has no leading newline: it starts at the top
                    // of the row opened for it, where a pass resuming there
                    // must start too. Other blocks open their own row, and
                    // their boundary is where the bootstrap's cursor stands.
                    let end_position =
                        if let (true, Some(item)) = (nested_item_boundary, &self.open_item) {
                            egui::pos2(item.ui.cursor().left(), item.ui.cursor().top())
                        } else if item_boundary {
                            egui::pos2(ui.cursor().left(), ui.cursor().top())
                        } else if let Some(quote) = &self.open_quote {
                            // The quote's paragraphs keep their newlines, so the
                            // boundary is where a top-level one's would be.
                            quote.prepared.content_ui.next_widget_position()
                        } else {
                            ui.next_widget_position()
                        };
                    let split_index = if is_atomic_table
                        || is_inner_quote
                        || item_row_boundary
                        || is_details_unit
                    {
                        events
                            .peek()
                            .map(|(next_index, _)| *next_index)
                            .unwrap_or(event_count)
                    } else {
                        index.saturating_add(1)
                    };
                    let end_y = content_y(end_position.y);
                    // Where a measuring run that stopped here would resume.
                    // Inside a quote the next block continues the frame's
                    // row, not the outer ui's, which still stands where the
                    // quote began.
                    let (row, min_rect) = match (&self.open_item, &self.open_quote) {
                        (Some(item), _) => (item.ui.cursor(), item.ui.min_rect()),
                        (None, Some(quote)) => (
                            quote.prepared.content_ui.cursor(),
                            quote.prepared.content_ui.min_rect(),
                        ),
                        (None, None) => (ui.cursor(), ui.min_rect()),
                    };
                    let frontier_here = MeasureFrontier {
                        event_index: split_index,
                        y: end_y,
                        src_end,
                        row_top: f64::from(row.top() - origin_screen_y) + origin_content_y,
                        min_rect_bottom: f64::from(min_rect.bottom() - origin_screen_y)
                            + origin_content_y,
                    };
                    let scroll_cache = layout_cache(cache, &source_id, self.place_pass);
                    let split_point_exists = scroll_cache
                        .split_points
                        .iter()
                        .any(|(i, _, _)| *i == split_index);

                    if !split_point_exists {
                        let relative_start =
                            egui::pos2(start_position.x, content_y(start_position.y));
                        let relative_end = egui::pos2(end_position.x, end_y);
                        // Resume after this complete block. Starting at
                        // its End tag would omit the matching Start state.
                        scroll_cache
                            .split_points
                            .push((split_index, relative_start, relative_end));
                    }
                    // Every split point is a place to resume measuring: a new
                    // text that keeps the events before one keeps the layout
                    // up to it (md-viewer devlog 228).
                    scroll_cache
                        .split_frontiers
                        .entry(split_index)
                        .or_insert(frontier_here);
                    if quote_boundary {
                        scroll_cache.quote_boundaries.insert(split_index);
                    }
                    if let (true, Some(item)) = (nested_item_boundary, &self.open_item) {
                        scroll_cache.nested_item_resumes.insert(
                            split_index,
                            NestedItemResume {
                                outer_number: self.list.outer_number(),
                                nested_number: self.list.current_number(),
                                flow_left: item.flow_left,
                                should_start_newline: self.line.should_start_newline,
                                should_end_newline: self.line.should_end_newline,
                            },
                        );
                    }
                    if item_boundary {
                        scroll_cache.item_resumes.insert(
                            split_index,
                            ItemResume {
                                current_number: self.list.current_number(),
                                should_start_newline: self.line.should_start_newline,
                                should_end_newline: self.line.should_end_newline,
                            },
                        );
                    }

                    if split_index < event_count {
                        // Ask the stop first: it counts every boundary.
                        let satisfied = stop
                            .as_deref_mut()
                            .is_some_and(|stop| stop.reached(end_y, src_end));
                        if satisfied || end_y >= chunk_end {
                            if index == first_index {
                                self.line.should_not_start_newline_forced = false;
                            }
                            self.close_item_flow(ui);
                            self.close_quote_frame(ui, false);
                            return Some(frontier_here);
                        }
                    }
                }
            }

            if index == first_index {
                self.line.should_not_start_newline_forced = false;
            }
        }
        self.close_item_flow(ui);
        self.close_quote_frame(ui, false);
        None
    }

    /// Be aware that this acquires egui::Context internally.
    /// If split Id is provided then split points will be populated
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
        split_points_id: Option<Id>,
    ) -> (egui::InnerResponse<()>, Vec<CheckboxClickEvent>) {
        if options.folding() {
            // `<details>` state lives under the ui this frame starts in, and
            // last frame's summary clicks apply before anything reads it.
            if self.source_id.is_none() {
                self.details_base = Some(ui.scope_id());
            }
            // The events may not be parsed yet: restored fold states wait
            // for a pass that knows the regions.
            let _ = self.apply_details_changes(ui, options, cache, &[], false);
        }
        self.show_measuring(
            ui,
            cache,
            options,
            text,
            split_points_id,
            None,
            f32::INFINITY,
        )
    }

    /// [`Self::show`], optionally stopping at the first safe block boundary
    /// that satisfies `stop` or lies at or past content y `chunk_end`. A run
    /// that stops records the frontier and an estimated extent in the scroll
    /// cache instead of the measured one (progressive measurement, devlog
    /// 103).
    #[allow(clippy::too_many_arguments)]
    fn show_measuring(
        &mut self,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
        split_points_id: Option<Id>,
        stop: Option<&mut MeasureStop>,
        chunk_end: f32,
    ) -> (egui::InnerResponse<()>, Vec<CheckboxClickEvent>) {
        self.slice_start_y = 0.0;
        let max_width = options.max_width(ui);
        let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);

        // Parse once per content change; the scroll cache shares this stream.
        let events_data = Self::parsed_events(cache, options, text);

        // Left edge of the scroll area's content ui. The content column's own
        // left edge is recorded relative to this so a viewport slice can be
        // placed at the same column (see `ContentGeometry`).
        let scroll_area_left = ui.max_rect().left();
        self.pane_x = Some((
            scroll_area_left,
            ui.max_rect().right() - self.scrollbar_gutter,
        ));
        // Nothing may lay out past what is actually visible. `ui.clip_rect()`
        // cannot be the bound here: the CentralPanel clips its content to the
        // whole window (only side panels clip to their own rect), and the
        // vertical ScrollArea passes that X extent straight through to its
        // content (only the *scrolled* dimension gets tightened in
        // `ScrollArea::begin`). `max_rect` *is* the viewport, so cap the
        // document column at its right edge.
        // In the renderer's own scroll area, also keep clear of a floating
        // scrollbar, which egui paints over the content's right edge.
        let max_width = max_width
            .min((ui.max_rect().right() - self.scrollbar_gutter - scroll_area_left).max(0.0));
        // Center the content column in the viewport: allocate the bootstrap
        // region at a centered left edge. The margin is recorded below as
        // `left_offset` (`content_origin_x - scroll_area_left`) and the
        // viewport-slice pass re-anchors slices at the same column, so the
        // two passes stay aligned. Zero margin in full-width mode and when
        // the pane is narrower than the column.
        // Centred as before, but never so far right that the column reaches
        // into the scrollbar gutter: Full Width keeps its left edge and the
        // gutter stays on the right, while a narrower reading column with
        // room on both sides does not move (devlog 111).
        let column_margin = ((ui.available_width() - max_width) / 2.0)
            .min(ui.available_width() - self.scrollbar_gutter - max_width)
            .max(0.0);
        let column_rect = egui::Rect::from_min_size(
            egui::pos2(ui.cursor().left() + column_margin, ui.cursor().top()),
            egui::vec2(max_width, 0.0),
        );
        self.column_right = column_rect.right();
        let re = ui.scope_builder(
            egui::UiBuilder::new().max_rect(column_rect).layout(layout),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.set_row_height(body_row_height(ui, options));
                let content_origin_y = ui.next_widget_position().y;
                let content_origin_x = ui.max_rect().left();
                self.render_origin_y = content_origin_y;
                top_padding(ui, options);

                // Iterate the cached events by reference and clone them one at a
                // time; the whole stream used to be copied here with `to_vec`.
                let event_count = events_data.len();
                let mut events = SharedEvents::new(events_data.events(), 0, event_count).peekable();
                let frontier = self.run_events(
                    ui,
                    &mut events,
                    0,
                    event_count,
                    content_origin_y,
                    0.0,
                    cache,
                    options,
                    max_width,
                    split_points_id,
                    stop,
                    chunk_end,
                );
                drop(events);

                if frontier.is_none() {
                    // Trailing breathing room below the last block: see
                    // TRAILING_PADDING_BODY_LINES.
                    let body_height = ui.text_style_height(&TextStyle::Body);
                    ui.add_space(TRAILING_PADDING_BODY_LINES * body_height);
                }

                if let Some(source_id) = split_points_id {
                    let content_height = match frontier {
                        Some(frontier) => estimated_extent(
                            frontier,
                            text.len(),
                            &scroll_cache(cache, &source_id).details_closed,
                        ),
                        None => (ui.next_widget_position().y - content_origin_y).max(0.0),
                    };
                    let scroll_cache = scroll_cache(cache, &source_id);
                    scroll_cache.measure_frontier = frontier;
                    scroll_cache.page_size = Some(egui::vec2(max_width, content_height));
                    // Capture the column this pass wrapped at, so slices reproduce
                    // it instead of deriving a different width from their own ui.
                    scroll_cache.content_geometry = Some(ContentGeometry {
                        width: max_width,
                        left_offset: content_origin_x - scroll_area_left,
                    });
                }
            },
        );

        (re, std::mem::take(&mut self.checkbox_events))
    }

    /// Measure the document from its top in invisible children laid out near
    /// `MEASURE_ORIGIN_Y`, until `stop` is satisfied (all of it without one).
    /// Records split points, heading positions, the column geometry and the
    /// extent (or the frontier and an estimate) exactly as a visible bootstrap
    /// pass at offset 0 would, without laying anything out millions of points
    /// from the screen origin.
    #[allow(clippy::too_many_arguments)]
    fn measure_document(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
        source_id: Id,
        stop: Option<MeasureStop>,
    ) {
        let mut stop = stop.unwrap_or_else(MeasureStop::everything);
        // A fresh renderer: the caller's renderer paints the viewport slice
        // next, and must start with the state a slice expects.
        let mut measurer = CommonMarkViewerInternal::new();
        measurer.source_id = Some(source_id);
        measurer.scrollbar_gutter = self.scrollbar_gutter;
        // Same width and layout as the scroll area's content ui, so the column
        // geometry recorded here is the one the slice reuses.
        let origin = egui::pos2(ui.max_rect().left(), MEASURE_ORIGIN_Y);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(origin, ui.max_rect().size()))
                .layout(*ui.layout())
                .id_salt(source_id.with("bootstrap_measure"))
                .invisible(),
        );
        measurer.show_measuring(
            &mut child,
            cache,
            options,
            text,
            Some(source_id),
            Some(&mut stop),
            MEASURE_CHUNK,
        );
        let sc = scroll_cache(cache, &source_id);
        if sc.measure_frontier.is_none() {
            // The extent a scroll area reports for this layout: the bottom of
            // the laid-out content, as `measure_from_frontier` records it.
            if let Some(page_size) = &mut sc.page_size {
                page_size.y = child.min_rect().bottom() - origin.y;
            }
            return;
        }
        if stop.satisfied {
            return;
        }
        let Some(geometry) = sc.content_geometry else {
            return;
        };
        self.measure_from_frontier(
            ui,
            cache,
            options,
            source_id,
            ui.max_rect().left() + geometry.left_offset,
            geometry.width,
            text.len(),
            &mut stop,
            false,
        );
    }

    /// Continue measuring a progressively measured document from its
    /// frontier until `stop` is satisfied or the stream ends (devlog 103).
    ///
    /// The events are laid out in invisible children that the parent does not
    /// allocate, in the recorded column, each starting near the screen origin
    /// (`measure_origin_for`) and covering at most `MEASURE_CHUNK` of content
    /// before the next one starts from the frontier the previous one reached. Recorded positions
    /// are the child's offsets plus the frontier's content y, added once
    /// (devlog 122). A fresh renderer keeps the slice renderer's list, line
    /// and heading state untouched; it starts at a safe block boundary, like a
    /// slice does. With `place`, the frontier and everything recorded are
    /// the place layout's (md-viewer devlog 231).
    #[allow(clippy::too_many_arguments)]
    fn measure_from_frontier(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        source_id: Id,
        content_left: f32,
        max_width: f32,
        total_src_len: usize,
        stop: &mut MeasureStop,
        place: bool,
    ) {
        let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);
        while let Some(frontier) = layout_cache(cache, &source_id, place).measure_frontier {
            // Start on the bootstrap's own cursor row at the frontier, reaching
            // as far down as its laid-out content, so the next block's leading
            // newline and a heading's `end_row` move the cursor exactly as
            // they do in a full bootstrap.
            let rect = egui::Rect::from_min_size(
                egui::pos2(content_left, measure_origin_for(frontier.row_top)),
                egui::vec2(max_width, 0.0),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(layout)
                    .id_salt(source_id.with("progressive_measure"))
                    .invisible(),
            );
            child.spacing_mut().item_spacing.x = 0.0;
            child.set_row_height(0.0);
            child.expand_to_include_y(
                rect.top() + (frontier.min_rect_bottom - frontier.row_top) as f32,
            );

            let mut measurer = CommonMarkViewerInternal::new();
            measurer.source_id = Some(source_id);
            measurer.place_pass = place;
            measurer.column_right = content_left + max_width;
            measurer.scrollbar_gutter = self.scrollbar_gutter;
            measurer.slice_start_y = frontier.row_top as f32;
            measurer.render_origin_y = rect.top();
            // The bootstrap clears this after event 0: a resumed run is never
            // at the document top, so its first block opens with a newline too.
            measurer.line.should_not_start_newline_forced = false;
            if let Some(resume) = layout_cache(cache, &source_id, place)
                .item_resumes
                .get(&frontier.event_index)
                .copied()
            {
                measurer.restore_item_resume(resume);
            }
            if layout_cache(cache, &source_id, place)
                .quote_boundaries
                .contains(&frontier.event_index)
            {
                // The frame's content starts on the frontier's row and
                // reaches as far down as the bootstrap's did, as the child's
                // does above.
                measurer.resume_quote(&mut child);
                if let Some(quote) = measurer.open_quote.as_mut() {
                    quote.prepared.content_ui.expand_to_include_y(
                        rect.top() + (frontier.min_rect_bottom - frontier.row_top) as f32,
                    );
                }
            }
            if let Some(resume) = layout_cache(cache, &source_id, place)
                .nested_item_resumes
                .get(&frontier.event_index)
                .copied()
            {
                // Likewise for the item's flow (devlog 151).
                measurer.resume_nested_item(&mut child, resume);
                if let Some(item) = measurer.open_item.as_mut() {
                    item.ui.expand_to_include_y(
                        rect.top() + (frontier.min_rect_bottom - frontier.row_top) as f32,
                    );
                }
            }

            let events_data = std::sync::Arc::clone(&layout_cache(cache, &source_id, place).events);
            let event_count = events_data.len();
            let start = frontier.event_index.min(event_count);
            let mut events = SharedEvents::new(events_data.events(), start, event_count).peekable();
            let next = measurer.run_events(
                &mut child,
                &mut events,
                start,
                event_count,
                rect.top(),
                frontier.row_top,
                cache,
                options,
                max_width,
                Some(source_id),
                Some(&mut *stop),
                (frontier.row_top + f64::from(MEASURE_CHUNK)) as f32,
            );
            drop(events);

            drop(events_data);
            let sc = layout_cache(cache, &source_id, place);
            match next {
                Some(next) => {
                    sc.measure_frontier = Some(next);
                    if let Some(page_size) = &mut sc.page_size {
                        page_size.y = estimated_extent(next, total_src_len, &sc.details_closed);
                    }
                }
                None => {
                    // The extent a full bootstrap reports is its ScrollArea's
                    // content size: the bottom of the laid-out content. (Its
                    // trailing `add_space` is horizontal in this wrapping
                    // layout and adds no height.)
                    let bottom = (f64::from(child.min_rect().bottom() - rect.top())
                        + frontier.row_top) as f32;
                    sc.measure_frontier = None;
                    sc.observed_extent_bottom = 0.0;
                    if let Some(page_size) = &mut sc.page_size {
                        page_size.y = bottom;
                    }
                }
            }
            if stop.satisfied {
                return;
            }
        }
    }

    /// Decide where to show a scroll anchor that the measurement from the
    /// top has not reached (md-viewer devlog 231), and lay its place out when
    /// that is the answer: from the top-level block start about a screen
    /// (and what the anchor keeps above its text) before the anchor, at a
    /// content y estimated from the measured part's points per shown byte.
    #[allow(clippy::too_many_arguments)]
    fn make_place(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        source_id: Id,
        content_left: f32,
        max_width: f32,
        total_src_len: usize,
        anchor: ScrollAnchor,
        view_height: f32,
    ) -> PlaceDecision {
        let (anchor_src, above) = match anchor {
            ScrollAnchor::Source { source, delta } => (source, view_height + (-delta).max(0.0)),
            ScrollAnchor::End => (total_src_len, 2.0 * view_height),
            _ => return PlaceDecision::NoPlace,
        };
        let details = cache.details();
        let sc = scroll_cache(cache, &source_id);
        let Some(frontier) = sc.measure_frontier else {
            return PlaceDecision::NoPlace;
        };
        if frontier.src_end > anchor_src || view_height <= 0.0 {
            return PlaceDecision::MeasureMain;
        }
        let closed = sc.details_closed.clone();
        let points_per_byte = frontier.y / shown_bytes(0..frontier.src_end, &closed).max(1) as f32;
        if !points_per_byte.is_finite() || points_per_byte <= 0.0 {
            return PlaceDecision::MeasureMain;
        }
        let starts = sc.top_level_starts();
        let valid = |&(index, src): &(usize, usize)| {
            index > 0
                && !closed.iter().any(|body| body.contains(&src))
                && !details.unit(src).is_some_and(|unit| unit.is_bare_closer())
        };
        let before = |src: usize| starts.partition_point(|&(_, start)| start <= src);
        // The anchor's own top-level block: a place starts no further back
        // than a few screens before the anchor, or it lays out more than a
        // frame can (a document that is one long list).
        let Some(&own) = starts[..before(anchor_src)]
            .iter()
            .rev()
            .find(|start| valid(start))
        else {
            return PlaceDecision::MeasureMain;
        };
        let screen_bytes = view_height / points_per_byte;
        if shown_bytes(own.1..anchor_src, &closed) as f32 > PLACE_MAX_LEAD_SCREENS * screen_bytes {
            return PlaceDecision::NoPlace;
        }
        let wanted_src = anchor_src.saturating_sub((above / points_per_byte) as usize);
        let start = starts[..before(wanted_src)]
            .iter()
            .rev()
            .find(|start| valid(start))
            .copied()
            .filter(|start| start.1 > own.1.saturating_sub((4.0 * screen_bytes) as usize))
            .unwrap_or(own);
        // The measured part within a few screens of the start: measuring on
        // to the anchor is quicker than a place.
        if start.1 <= frontier.src_end {
            return PlaceDecision::MeasureMain;
        }
        let gap = shown_bytes(frontier.src_end..start.1, &closed) as f32 * points_per_byte;
        if gap < PLACE_MIN_GAP_SCREENS * view_height {
            return PlaceDecision::MeasureMain;
        }
        let origin_y = on_pixel_grid(ui, frontier.y + gap);
        let place = PlaceLayout::new(sc, start.0, start.1, origin_y, max_width);
        sc.place = Some(Box::new(place));
        let mut stop = MeasureStop::to_source(anchor_src, MeasureBudget::Nothing);
        self.measure_place(
            ui,
            cache,
            options,
            source_id,
            content_left,
            max_width,
            total_src_len,
            &mut stop,
        );
        PlaceDecision::Made
    }

    /// Lay the place out from its start (md-viewer devlog 231) until `stop`:
    /// the first chunk as a viewport slice that starts at a split point does
    /// (row height, the first block's newline), then on from its frontier.
    #[allow(clippy::too_many_arguments)]
    fn measure_place(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        source_id: Id,
        content_left: f32,
        max_width: f32,
        total_src_len: usize,
        stop: &mut MeasureStop,
    ) {
        let Some((start_index, origin_y)) = scroll_cache(cache, &source_id)
            .place
            .as_ref()
            .map(|place| (place.start_index, place.origin_y))
        else {
            return;
        };
        let events_data = std::sync::Arc::clone(&scroll_cache(cache, &source_id).events);
        let event_count = events_data.len();
        let rect = egui::Rect::from_min_size(
            egui::pos2(content_left, measure_origin_for(f64::from(origin_y))),
            egui::vec2(max_width, 0.0),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true))
                .id_salt(source_id.with("place_measure"))
                .invisible(),
        );
        child.spacing_mut().item_spacing.x = 0.0;
        let starts_with_heading = matches!(
            events_data.get(start_index),
            Some((
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. }),
                _
            ))
        );
        let row_height = if starts_with_heading {
            0.0
        } else {
            body_row_height(&child, options)
        };
        child.set_row_height(row_height);
        let mut measurer = CommonMarkViewerInternal::new();
        measurer.source_id = Some(source_id);
        measurer.place_pass = true;
        measurer.column_right = content_left + max_width;
        measurer.scrollbar_gutter = self.scrollbar_gutter;
        measurer.slice_start_y = origin_y;
        measurer.render_origin_y = rect.top();
        let start = start_index.min(event_count);
        let mut events = SharedEvents::new(events_data.events(), start, event_count).peekable();
        let next = measurer.run_events(
            &mut child,
            &mut events,
            start,
            event_count,
            rect.top(),
            f64::from(origin_y),
            cache,
            options,
            max_width,
            Some(source_id),
            Some(&mut *stop),
            origin_y + MEASURE_CHUNK,
        );
        drop(events);
        drop(events_data);
        let sc = layout_cache(cache, &source_id, true);
        match next {
            Some(next) => {
                sc.measure_frontier = Some(next);
                if let Some(page_size) = &mut sc.page_size {
                    page_size.y = estimated_extent(next, total_src_len, &sc.details_closed);
                }
            }
            None => {
                sc.measure_frontier = None;
                if let Some(page_size) = &mut sc.page_size {
                    page_size.y = child.min_rect().bottom() - rect.top() + origin_y;
                }
            }
        }
        if next.is_some() && !stop.satisfied {
            self.measure_from_frontier(
                ui,
                cache,
                options,
                source_id,
                content_left,
                max_width,
                total_src_len,
                stop,
                true,
            );
        }
    }

    /// Keep two screens of the place laid out above the view (md-viewer
    /// devlog 231): lay out the blocks from an earlier top-level start up to
    /// the place's start in a place of their own, and put them on top of the
    /// place, ending where it starts. When that start is close to the
    /// measured part instead, measure on from there to the text on screen
    /// and a few screens past it: the view then leaves the place
    /// (`steer_place`), and this pass, which may show nothing above the
    /// place, is discarded.
    #[allow(clippy::too_many_arguments)]
    fn extend_place_up(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        source_id: Id,
        content_left: f32,
        max_width: f32,
        total_src_len: usize,
        viewport: egui::Rect,
    ) {
        let wanted_top = viewport.min.y - PLACE_ABOVE_SCREENS * viewport.height();
        let details = cache.details();
        for _ in 0..PLACE_EXTENSIONS_PER_PASS {
            let sc = scroll_cache(cache, &source_id);
            let Some(place) = sc.place.as_ref() else {
                return;
            };
            if place.origin_y <= wanted_top || place.start_index == 0 || place.pending.is_some() {
                return;
            }
            let (start_index, start_src, origin_y, aligned) = (
                place.start_index,
                place.start_src,
                place.origin_y,
                place.aligned,
            );
            let closed = sc.details_closed.clone();
            let main_end = sc
                .measure_frontier
                .map_or(total_src_len, |frontier| frontier.src_end);
            let main_points_per_byte = sc.measure_frontier.map_or(0.0, |frontier| {
                frontier.y / shown_bytes(0..frontier.src_end, &closed).max(1) as f32
            });
            // The place's own text tells best how tall the text before it is.
            let place_points_per_byte = place
                .layout
                .measure_frontier
                .map(|frontier| (frontier.y - origin_y, frontier.src_end))
                .or_else(|| {
                    place
                        .layout
                        .page_size
                        .map(|size| (size.y - origin_y, total_src_len))
                })
                .map(|(height, end)| height / shown_bytes(start_src..end, &closed).max(1) as f32)
                .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
                .unwrap_or(main_points_per_byte);
            let starts = sc.top_level_starts();
            let back = (PLACE_EXTEND_SCREENS * viewport.height()
                / place_points_per_byte.max(f32::EPSILON)) as usize;
            let target_src = start_src.saturating_sub(back.max(1));
            let candidate = starts[..starts.partition_point(|&(index, _)| index < start_index)]
                .iter()
                .rev()
                .find(|&&(index, src)| {
                    src <= target_src
                        && index > 0
                        && !closed.iter().any(|body| body.contains(&src))
                        && !details.unit(src).is_some_and(|unit| unit.is_bare_closer())
                })
                .copied();
            let close = aligned
                || candidate.is_none_or(|(_, src)| {
                    src <= main_end
                        || (shown_bytes(main_end..src, &closed) as f32) * main_points_per_byte
                            < PLACE_CLEARANCE_SCREENS * viewport.height()
                });
            if close {
                self.measure_main_to_view(
                    ui,
                    cache,
                    options,
                    source_id,
                    content_left,
                    max_width,
                    total_src_len,
                    viewport,
                );
                ui.ctx()
                    .request_discard("the view leaves the reader's place");
                return;
            }
            let Some((new_index, new_src)) = candidate else {
                return;
            };
            // Lay the blocks out in a place of their own, at about the right
            // height above, so their pixel phase is about the one they get.
            let estimate = shown_bytes(new_src..start_src, &closed) as f32 * place_points_per_byte;
            let place = sc.place.take().expect("checked above");
            let scratch = PlaceLayout::new(
                sc,
                new_index,
                new_src,
                on_pixel_grid(ui, origin_y - estimate),
                max_width,
            );
            sc.place = Some(Box::new(scratch));
            // Up to the boundary at the place's start, and a block past it.
            let mut stop = MeasureStop::to_source(start_src, MeasureBudget::Nothing);
            self.measure_place(
                ui,
                cache,
                options,
                source_id,
                content_left,
                max_width,
                total_src_len,
                &mut stop,
            );
            let sc = scroll_cache(cache, &source_id);
            let scratch = sc.place.take().expect("laid out above");
            sc.place = Some(place);
            let Some(&(_, scratch_start, scratch_end)) = scratch
                .layout
                .split_points
                .iter()
                .find(|(index, _, _)| *index == start_index)
            else {
                // No boundary at the place's start (it is never cut there):
                // nothing to put on top.
                return;
            };
            let by = on_pixel_grid(ui, origin_y - scratch_end.y);
            let mut above = scratch.layout;
            above.shift(by);
            let place = sc.place.as_mut().expect("put back above");
            let layout = &mut place.layout;
            let mut split_points: Vec<_> = above
                .split_points
                .iter()
                .copied()
                .filter(|(index, _, _)| *index < start_index)
                .collect();
            split_points.push((start_index, scratch_start + egui::vec2(0.0, by), {
                let mut end = scratch_end;
                end.y = origin_y;
                end
            }));
            split_points.extend(layout.split_points.iter().skip(1).copied());
            layout.split_points = split_points;
            for (index, frontier) in above.split_frontiers {
                if index <= start_index {
                    layout.split_frontiers.entry(index).or_insert(frontier);
                }
            }
            for (start, rows) in above.block_rows {
                if start < start_src {
                    layout.block_rows.insert(start, rows);
                }
            }
            for (start, place) in above.wide_blocks {
                if start < start_src {
                    layout.wide_blocks.insert(start, place);
                }
            }
            for (index, resume) in above.item_resumes {
                if index < start_index {
                    layout.item_resumes.insert(index, resume);
                }
            }
            for (index, resume) in above.nested_item_resumes {
                if index < start_index {
                    layout.nested_item_resumes.insert(index, resume);
                }
            }
            for index in above.quote_boundaries {
                if index < start_index {
                    layout.quote_boundaries.insert(index);
                }
            }
            place.start_index = new_index;
            place.start_src = new_src;
            place.origin_y = layout.split_points[0].2.y;
        }
    }

    /// Measure the measured layout on, whatever its clearance below a place,
    /// to the place's first unit on screen and a few screens past it
    /// (md-viewer devlog 231), so the view can leave the place for it.
    #[allow(clippy::too_many_arguments)]
    fn measure_main_to_view(
        &self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        source_id: Id,
        content_left: f32,
        max_width: f32,
        total_src_len: usize,
        viewport: egui::Rect,
    ) {
        let Some(unit) = layout_cache(cache, &source_id, true)
            .measured_units(viewport.min.y..viewport.max.y)
            .into_iter()
            .next()
        else {
            return;
        };
        if scroll_cache(cache, &source_id)
            .measure_frontier
            .is_some_and(|frontier| frontier.src_end <= unit.source.start)
        {
            self.measure_from_frontier(
                ui,
                cache,
                options,
                source_id,
                content_left,
                max_width,
                total_src_len,
                &mut MeasureStop::to_source(unit.source.start, MeasureBudget::Nothing),
                false,
            );
        }
        let sc = scroll_cache(cache, &source_id);
        if let (Some((top, _)), Some(_)) = (
            sc.measured_unit_span(unit.source.start),
            sc.measure_frontier,
        ) {
            let wanted = top + (PLACE_EXIT_SCREENS + 0.5) * viewport.height();
            self.measure_from_frontier(
                ui,
                cache,
                options,
                source_id,
                content_left,
                max_width,
                total_src_len,
                &mut MeasureStop::new(wanted, MeasureBudget::Nothing),
                false,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show_scrollable(
        &mut self,
        source_id: Id,
        ui: &mut egui::Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        text: &str,
        content_version: Option<u64>,
        pending_scroll_offset: Option<f32>,
        force_full_render: bool,
        measure_to_source: Option<usize>,
        scroll_anchor: Option<ScrollAnchor>,
        scroll_source: Option<egui::scroll_area::ScrollSource>,
    ) -> egui::scroll_area::ScrollAreaOutput<()> {
        self.source_id = Some(source_id);
        self.scrollbar_gutter = floating_scrollbar_reach(&ui.spacing().scroll) + options.side_room;
        let available_size = ui.available_size();
        let scroll_id = source_id.with("_scroll_area");
        let layout_sig = compute_layout_signature(ui, options);
        let layout_revision = cache.layout_revision();
        // Moves of the place's coordinates made by this frame's earlier
        // passes (md-viewer devlog 231): egui runs a frame's passes on the
        // same input, so an offset given again is in the coordinates the
        // caller saw before them.
        let frame_nr = ui.ctx().cumulative_frame_nr();
        let place_shift = scroll_cache(cache, &source_id)
            .place_shift
            .filter(|(nr, _)| *nr == frame_nr)
            .map_or(0.0, |(_, by)| by);
        let pending_scroll_offset = pending_scroll_offset.map(|offset| offset + place_shift);
        // A layout kept aside at a view-mode switch comes back under its own
        // signature, and the one in use is kept aside when the app asked for
        // it (md-viewer devlog 230). Before the text is judged: a layout of
        // an older text keeps what is before its first change (devlog 228).
        // The active match's position was the other layout's.
        if cache.restore_or_park_layout(source_id, layout_sig) {
            cache.forget_active_search_y();
        }

        // Ensure parsed events are cached on the ScrollableCache, keyed by a
        // content version. The caller can provide a monotonic version (bumped
        // on every reload) — when omitted we fall back to hashing the content,
        // which still beats reparsing but is O(N) per frame for the hash.
        // The big win either way is avoiding pulldown_cmark::Parser::new_ext +
        // collect on every frame (~52 ms at 100k lines).
        let version = content_version.unwrap_or_else(|| Self::hash_content(text));
        let mut layout_invalidated = false;
        // Content changed: take the stream `show()` parses and caches, so
        // the slice path and the bootstrap index the very same events. They
        // used to parse separately and had to be kept byte-identical by hand;
        // when they diverged, split points indexed an unrelated stream and
        // `List::start_item` panicked (devlog 027). One parse per change
        // also halves the work on a large document (devlog 110).
        let new_events = {
            let sc = scroll_cache(cache, &source_id);
            sc.events.is_empty() || sc.content_version != version
        }
        .then(|| Self::parsed_events(cache, options, text));
        // `<details>` (devlog 152): last frame's summary clicks, and a jump
        // target inside a closed region, change the open state now, before
        // any pass of this frame reads it.
        // A new scroll anchor (a Back/Forward place, devlog 192) is a jump
        // too: a folded section holding it unfolds (devlog 195).
        let new_anchor_source = match scroll_anchor {
            Some(anchor @ ScrollAnchor::Source { source, .. })
                if scroll_cache(cache, &source_id)
                    .anchor
                    .is_none_or(|state| state.anchor != anchor) =>
            {
                Some(source)
            }
            _ => None,
        };
        let (details_digest, details_closed, details_toggled) = if options.folding() {
            let reveal: Vec<usize> = [measure_to_source, new_anchor_source]
                .into_iter()
                .flatten()
                .collect();
            self.apply_details_changes(ui, options, cache, &reveal, true)
        } else {
            (0, Vec::new(), false)
        };
        // A region the reader opened or closed is their move, as a scroll is:
        // a scroll anchor lets go, or it would push the summary just clicked
        // away from the pointer to keep its own block in place.
        if details_toggled {
            if let Some(state) = scroll_cache(cache, &source_id).anchor.as_mut() {
                state.status = ScrollAnchorStatus::Released;
                state.pending_move = None;
            }
        }
        // Where the layout kept from the last text ends, when a new text
        // keeps its start (md-viewer devlog 228).
        let mut kept_prefix: Option<MeasureFrontier> = None;
        {
            let new_details = new_events.is_some().then(|| cache.details());
            let sc = scroll_cache(cache, &source_id);
            // A new version of the very text laid out (md-viewer devlog 230:
            // a view-mode switch bumps it, since the editor may have changed
            // the text) parses to the stream in use: the whole layout stands.
            // A hook changed meanwhile still re-lays its mentions out below.
            let same_stream = new_events.as_ref().is_some_and(|events| {
                std::sync::Arc::ptr_eq(events, &sc.events) && sc.changed_hooks.is_empty()
            });
            if same_stream {
                sc.content_version = version;
            } else if let (Some(events), Some(new_details)) = (new_events, new_details) {
                layout_invalidated = true;
                // Content changed — cached split_points y-coords are no
                // longer valid past the first changed event. Keep the
                // layout before it when one under this signature exists,
                // else drop it all so the first post-change frame falls into
                // the bootstrap branch below.
                let changed_hooks = std::mem::take(&mut sc.changed_hooks);
                let cut = (options.progressive_measure
                    && sc.layout_signature == layout_sig
                    && sc.layout_revision == layout_revision
                    && sc.page_size.is_some()
                    && sc.content_geometry.is_some())
                .then(|| {
                    reusable_prefix(sc, &events, &new_details, &details_closed, &changed_hooks)
                })
                .flatten();
                sc.events = events;
                sc.top_level_starts = None;
                sc.details_map = new_details;
                sc.content_version = version;
                kept_prefix = cut.and_then(|cut| sc.keep_layout_before(cut));
                if kept_prefix.is_some() {
                    // The regions before the cut were judged above.
                    sc.details_digest = details_digest;
                } else {
                    sc.forget_layout();
                }
            }
            // Width/zoom/theme change: y-coordinates are invalid for the
            // new layout, even though parsed events are still good.
            if sc.layout_signature != layout_sig {
                layout_invalidated = true;
                sc.layout_signature = layout_sig;
                sc.forget_layout();
                kept_prefix = None;
                sc.available_size = available_size;
            }
            if sc.layout_revision != layout_revision {
                layout_invalidated = true;
                sc.layout_revision = layout_revision;
                sc.forget_layout();
                kept_prefix = None;
            }
            sc.details_closed = details_closed;
            // A region opened or closed: what follows it moved. Not
            // `mark_layout_changed`, which every table's cached measurements
            // are keyed on.
            if sc.details_digest != details_digest {
                layout_invalidated = true;
                sc.details_digest = details_digest;
                sc.forget_layout();
                kept_prefix = None;
            }
            // The block being edited in place, or its height, changed.
            if let Some(kept) = sc.take_block_gap(options.block_gap) {
                layout_invalidated = true;
                kept_prefix = kept;
            }
            // The kept part's extent, extrapolated over the new text as while
            // a document is measured progressively.
            if let (Some(frontier), Some(page_size)) = (kept_prefix, sc.page_size.as_mut()) {
                page_size.y = estimated_extent(frontier, text.len(), &sc.details_closed);
            }
            // An unknown navigation target may require painting every event
            // so its precise position can be measured. Scrolling to an
            // already cached Y must not take this path: nested virtualized
            // widgets can report different off-screen heights during a
            // nonzero-offset full paint and overwrite valid coordinates.
            //
            // Keep the already-valid split points: this bootstrap is needed
            // to paint every event for the jump, not to recompute geometry.
            // The push site deduplicates by event index, so the full render
            // can still refresh page_size without rebuilding the split list.
            if force_full_render {
                sc.page_size = None;
                sc.observed_extent_bottom = 0.0;
                sc.measure_frontier = None;
                sc.place = None;
            }
            // A requested offset past the estimated extent of a progressively
            // measured document would be clamped against an estimate: measure
            // all of it now, as a full bootstrap at that offset (today's
            // behaviour). Offsets inside the estimate (Page Down, a fragment
            // near the top) are handled by the viewport pass's catch-up.
            // While a place shows, the extent is the place's (md-viewer devlog
            // 231): a key's step stays inside it, and an offset past it drops
            // the place too. Other offsets while it shows are judged below.
            if let (Some(_), Some(offset), Some(page_size)) =
                (sc.measure_frontier, pending_scroll_offset, sc.page_size)
            {
                // As the last pass reported it, a pending move's room included.
                let extent = sc.place.as_ref().map_or(page_size.y, |place| {
                    let layout = &place.layout;
                    layout
                        .page_size
                        .map_or(0.0, |size| size.y)
                        .max(layout.observed_extent_bottom)
                        + place.pending.map_or(0.0, |by| by.by.abs())
                });
                if offset + available_size.y > extent {
                    sc.page_size = None;
                    sc.observed_extent_bottom = 0.0;
                    sc.measure_frontier = None;
                    sc.place = None;
                }
            }
        }
        // Header positions are content-keyed; new content means the cached
        // y values point at the wrong headings. Done outside the `sc` borrow
        // scope above so `cache` is reborrowable. The active search match's
        // position belongs to the old layout too: a jump to an unchanged match
        // would otherwise scroll to where it used to be (devlog 130).
        if layout_invalidated {
            match kept_prefix {
                // Positions are keyed by the heading's source start, the same
                // in both texts before the cut.
                Some(frontier) => cache.keep_header_positions_before(frontier.src_end),
                None => cache.clear_header_positions(),
            }
            cache.forget_active_search_y();
        }

        // The bar shows only when the document is taller than the pane, as
        // long as it cannot change the column width. A floating bar that
        // allocates no width (egui's default style, and md-viewer's) is drawn
        // over the gutter the column leaves for it either way
        // (`scrollbar_gutter`, devlog 111), so the column is the same with or
        // without it, and a short document has no bar that scrolls nothing
        // (devlog 148). A bar that takes width (solid, or floating with a
        // `floating_allocated_width`) stays permanent (b84b163): a
        // needed-only one appearing/disappearing at the scroll edges flips
        // the column width, which flips the layout signature and re-measures
        // the document — two nearby extents alternating is visible as flicker
        // at the bottom.
        let bar_visibility = if ui.spacing().scroll.allocated_width() <= 0.0 {
            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        } else {
            egui::scroll_area::ScrollBarVisibility::AlwaysVisible
        };

        // Helper: build the renderer-owned ScrollArea with caller config.
        let make_scroll_area = |pending_scroll_offset: Option<f32>| {
            let mut sa = egui::ScrollArea::vertical()
                .id_salt(scroll_id)
                .auto_shrink([false, true])
                .scroll_bar_visibility(bar_visibility);
            if let Some(offset) = pending_scroll_offset {
                sa = sa.vertical_scroll_offset(offset);
            }
            if let Some(src) = scroll_source {
                sa = sa.scroll_source(src);
            }
            sa
        };

        // Bootstrap once after content/layout invalidation. It records safe
        // top-level block boundaries and content-relative positions. Normal
        // frames then paint only the viewport slice between clean boundaries.
        //
        // The bootstrap measures in invisible children near the screen origin
        // (`measure_document`), inside this frame's viewport pass, which then
        // paints the slice like any other frame. It used to lay the document
        // out visibly where the scroll area put it: millions of points down a
        // large document, or minus a requested offset, where f32 rounds every
        // row (devlog 122).
        //
        // With progressive measurement the first frame stops once two screens
        // are measured and its time budget is spent; the rest is measured by
        // later frames (devlog 103). A requested offset or a forced full
        // render needs the whole document, so those still measure it all.
        let bootstrap = scroll_cache(cache, &source_id).page_size.is_none();
        // The first pass on a new text, whether it measures from the top or
        // from the end of the kept layout (md-viewer devlog 228): it measures
        // what the view and the anchor need, nothing more.
        let first_pass = bootstrap || kept_prefix.is_some();
        let bootstrap_stop = (bootstrap
            && options.progressive_measure
            && pending_scroll_offset.is_none()
            && !force_full_render)
            .then(|| {
                MeasureStop::new(
                    2.0 * available_size.y,
                    progressive_budget(options, FIRST_FRAME_MEASURE_MS),
                )
            });
        // A requested offset waits for the next frame on a bootstrap frame:
        // the extent it must be clamped against is measured inside this
        // frame's scroll area, after the offset would have been applied.
        let (pending_scroll_offset, deferred_offset) = if bootstrap {
            (None, pending_scroll_offset)
        } else {
            (pending_scroll_offset, None)
        };

        // Scroll anchor (devlog 157). It outlives a content change, which
        // resets everything above. The reader's own moves release it: a pass
        // that starts away from where the last one left the view, an explicit
        // offset, another column width. Its move for this pass applies on a
        // bootstrap pass too: images first seen in the last pass invalidate
        // the layout again, and `pending_clamp` waits for a measured extent.
        let scroll_state_id = ui.make_persistent_id(egui::IdSalt::new(scroll_id));
        let mut stored_offset = egui::scroll_area::State::load(ui.ctx(), scroll_state_id)
            .map(|state| state.unclamped_offset().y);
        // The reader's place (md-viewer devlog 231). An offset the app asks
        // for is in its coordinates when it is near or in it (a key's step
        // from where the view is), else in the measured layout's (a heading,
        // match or change the measurement found, all well above the place):
        // the view then leaves the place there. A move of the place's
        // coordinates decided by the last pass happens now, before anything
        // reads them, with every offset kept in them.
        let mut pending_scroll_offset = pending_scroll_offset;
        let mut place_offset = None;
        {
            let sc = scroll_cache(cache, &source_id);
            if let Some(mut place) = sc.place.take() {
                let keep = match pending_scroll_offset {
                    None => true,
                    Some(offset) => {
                        place.entered
                            && offset >= place.origin_y - PLACE_LEAVE_SCREENS * available_size.y
                    }
                };
                if let (true, Some(by)) = (keep, place.pending.take()) {
                    sc.place_shift = Some((frame_nr, place_shift + by.by));
                    let by_offset = |offset: f32| offset + by.by;
                    stored_offset = Some(stored_offset.map_or(by.by, by_offset));
                    pending_scroll_offset = pending_scroll_offset.map(by_offset);
                    place_offset = stored_offset;
                    sc.pending_clamp = sc.pending_clamp.map(by_offset);
                    if let Some(state) = sc.anchor.as_mut() {
                        state.pending_move = state.pending_move.map(by_offset);
                        state.rest = state.rest.map(by_offset);
                    }
                    if !by.exit {
                        place.shift(by.by);
                        place.aligned |= by.aligns;
                        sc.place = Some(place);
                    }
                } else if keep {
                    sc.place = Some(place);
                }
            }
        }
        let anchor_move = {
            let explicit_offset = pending_scroll_offset.is_some() || deferred_offset.is_some();
            let sc = scroll_cache(cache, &source_id);
            match scroll_anchor {
                None => {
                    sc.anchor = None;
                    None
                }
                Some(anchor) => {
                    if sc.anchor.is_none_or(|state| state.anchor != anchor) {
                        sc.anchor = Some(AnchorState::new(anchor, layout_sig));
                    }
                    let state = sc.anchor.as_mut().expect("set above");
                    let moved_away = state.pending_move.is_none()
                        && state
                            .rest
                            .zip(stored_offset)
                            .is_some_and(|(rest, stored)| (rest - stored).abs() > 0.5);
                    if moved_away || explicit_offset || state.layout_signature != layout_sig {
                        state.status = ScrollAnchorStatus::Released;
                        state.pending_move = None;
                    }
                    state.pending_move.take()
                }
            }
        };
        // The pass that laid a place out started in the measured layout's
        // coordinates; the anchor's move takes the view into the place now.
        // Without that move the view is still in the measured layout.
        {
            let sc = scroll_cache(cache, &source_id);
            if let Some(place) = sc.place.as_mut().filter(|place| !place.entered) {
                if anchor_move.is_some() && pending_scroll_offset.is_none() {
                    place.entered = true;
                } else {
                    sc.place = None;
                }
            }
        }
        // Where the anchor needs measuring to: its block, or the end.
        let anchor_source = scroll_cache(cache, &source_id)
            .anchor
            .filter(|state| state.active())
            .and_then(|state| match state.anchor {
                ScrollAnchor::Source { source, .. } => Some(source),
                ScrollAnchor::End => Some(text.len()),
                _ => None,
            });
        let measure_target = [measure_to_source, anchor_source]
            .into_iter()
            .flatten()
            .min();

        // Clamp a persisted or requested offset that starts its window beyond
        // the measured content end BEFORE the viewport is computed from it.
        // egui's `show_viewport` loads the stored offset in `begin` and hands
        // the closure `ZERO + state.offset` unclamped, so a document that
        // shrank since the offset was written (async image decode, font
        // fallback) selected a slice for a window past the last block and
        // painted nothing for exactly one frame — the post-render clamp below
        // only corrected the following frame (#140).
        //
        // The guard fires only when the offset outruns the content outright.
        // Near-bottom offsets stay untouched: clamping against an estimated
        // scrollable maximum here would fight the scrollbar allowance egui
        // animates, and the window of an offset within the content still
        // shows the document tail. For a deep overshoot, snapping to the
        // deepest position is the behaviour the shrink asks for — the reader
        // was at a tail that no longer exists.
        // `ScrollArea::id_salt` wraps its argument in `IdSalt::new` and the
        // state id is `ui.make_persistent_id(that)` — mirror that exactly or
        // `State::load` finds nothing and this clamp silently never fires.
        //
        // egui 0.37 keeps `State::offset` private, so the clamp goes through
        // the ScrollArea's `vertical_scroll_offset` builder, which `begin`
        // applies before the viewport is computed — the same point the old
        // direct `State` write took effect. An explicit pending offset (outline
        // click, search jump) wins; a clamp carried over from last frame's
        // overshoot check comes next.
        //
        // A bootstrap frame has no extent yet to clamp against; the scroll
        // area clamps the offset once the measured extent is set.
        let pending_scroll_offset = match scroll_cache(cache, &source_id).page_size {
            None => {
                // A bootstrap pass never takes `pending_clamp`; one left over
                // would undo the anchor's move on the next pass.
                if anchor_move.is_some() {
                    scroll_cache(cache, &source_id).pending_clamp = None;
                }
                pending_scroll_offset.or(anchor_move)
            }
            Some(page_size) => {
                let sc = scroll_cache(cache, &source_id);
                // The extent of the layout the view is in: a place's while
                // one is shown (md-viewer devlog 231).
                let view = sc.view_layout();
                let page_size = view.page_size.unwrap_or(page_size);
                let deepest_scroll = deepest_offset(
                    page_size.y,
                    view.observed_extent_bottom,
                    ui.available_height(),
                );
                let carried = sc.pending_clamp.take();
                let stored_overshoot = egui::scroll_area::State::load(ui.ctx(), scroll_state_id)
                    .is_some_and(|state| state.unclamped_offset().y > page_size.y);
                // A requested offset never goes past the deepest position.
                // egui 0.37 treats an offset past its bounds as overscroll and
                // springs back with a velocity, and clamping the offset
                // afterwards leaves that velocity: a jump to a heading near the
                // end slid a few hundred points back up (devlog 122). Carried
                // and stored offsets keep the old rule below: pinning those to
                // the measured bottom would grow the extent by the trailing
                // padding on every scroll to the end.
                pending_scroll_offset
                    .map(|offset| offset.min(deepest_scroll))
                    .or(anchor_move)
                    .or(place_offset)
                    .or(carried)
                    .or(stored_overshoot.then_some(deepest_scroll))
                    .map(|offset| {
                        if offset > page_size.y {
                            deepest_scroll
                        } else {
                            offset
                        }
                    })
            }
        };

        let num_rows = scroll_cache(cache, &source_id).events.len();
        // The offset this pass starts from, when one is set rather than kept.
        let requested_offset = pending_scroll_offset;
        let mut anchor_target = None;

        let fade = ui.spacing().scroll.fade;
        if options.fade_x.is_some() {
            ui.spacing_mut().scroll.fade.strength = 0.0;
        }
        let bar_opacity = ui.spacing().scroll.active_handle_opacity;
        ui.spacing_mut().scroll.active_handle_opacity *= options.bar_opacity;
        let out = make_scroll_area(pending_scroll_offset).show_viewport(ui, |ui, viewport| {
            ui.spacing_mut().scroll.fade = fade;
            ui.spacing_mut().scroll.active_handle_opacity = bar_opacity;
            // The cursor inside show_viewport is viewport-relative; adding
            // this offset recovers content-relative heading/search positions.
            cache.set_scroll_offset(viewport.min.y);
            if bootstrap {
                self.measure_document(ui, cache, options, text, source_id, bootstrap_stop);
            }
            // While the reader's place is shown, the view paints the place's
            // layout and the measurement from the top goes on unseen
            // (md-viewer devlog 231).
            let mut in_place = scroll_cache(cache, &source_id).place.is_some();
            let Some(page_size) = scroll_cache(cache, &source_id).view_layout().page_size else {
                unreachable!("measure_document records an extent")
            };
            ui.set_height(page_size.y);
            let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);
            // Lay the slice out at the column the bootstrap pass measured.
            // Deriving it from this ui instead yields a different available
            // width — the bootstrap and viewport passes reserve scrollbar
            // space differently — so the slice wrapped at a different column
            // than the pass that produced `page_size` and `split_points`.
            let recorded_geometry = scroll_cache(cache, &source_id).content_geometry;
            let max_width = recorded_geometry
                .map(|geometry| geometry.width)
                .unwrap_or_else(|| options.max_width(ui));
            let content_left =
                ui.max_rect().left() + recorded_geometry.map_or(0.0, |g| g.left_offset);
            self.pane_x = Some((
                ui.max_rect().left(),
                ui.max_rect().right() - self.scrollbar_gutter,
            ));
            // Same visible-edge cap as the bootstrap pass (see there for why
            // this is `max_rect`, not `clip_rect`): the recorded width is
            // relative to the content column, and re-anchoring it at
            // `content_left` (which carries the content margin / indentation)
            // used to extend the slice past the pane and over the sidebar.
            let max_width = max_width.min((ui.max_rect().right() - content_left).max(0.0));
            self.column_right = content_left + max_width;

            // Scroll anchor (devlog 157): the first pass on a new text (a
            // bootstrap, or one after a kept layout) measures toward it right
            // away, up to a cap. One the measurement has not reached then has
            // its place laid out ahead of it (md-viewer devlog 231), before
            // the catch-up below would measure toward an offset the anchor's
            // move replaces.
            if let Some(state) = scroll_cache(cache, &source_id)
                .anchor
                .filter(|state| state.active())
            {
                if !in_place {
                    if let (true, Some(wanted_src)) = (first_pass, anchor_source) {
                        if scroll_cache(cache, &source_id)
                            .measure_frontier
                            .is_some_and(|frontier| frontier.src_end <= wanted_src)
                        {
                            self.measure_from_frontier(
                                ui,
                                cache,
                                options,
                                source_id,
                                content_left,
                                max_width,
                                text.len(),
                                &mut MeasureStop::to_source(wanted_src, anchor_budget(options)),
                                false,
                            );
                        }
                    }
                    // Not measured after this pass's budget: lay its place out
                    // ahead of the measurement (md-viewer devlog 231), or
                    // measure on to it when it is close.
                    let measured = anchor_target_in(
                        scroll_cache(cache, &source_id),
                        state.anchor,
                        viewport.height(),
                    )
                    .is_some();
                    if !measured && options.progressive_measure {
                        match self.make_place(
                            ui,
                            cache,
                            options,
                            source_id,
                            content_left,
                            max_width,
                            text.len(),
                            state.anchor,
                            viewport.height(),
                        ) {
                            PlaceDecision::Made => in_place = true,
                            PlaceDecision::MeasureMain => {
                                if let Some(wanted_src) = anchor_source {
                                    self.measure_from_frontier(
                                        ui,
                                        cache,
                                        options,
                                        source_id,
                                        content_left,
                                        max_width,
                                        text.len(),
                                        &mut MeasureStop::to_source(
                                            wanted_src,
                                            MeasureBudget::Nothing,
                                        ),
                                        false,
                                    );
                                }
                            }
                            PlaceDecision::NoPlace => {}
                        }
                    }
                }
            }
            // A place laid out in this pass is entered by the next one: this
            // pass's view is still the measured layout's, and is discarded.
            let entering = scroll_cache(cache, &source_id)
                .place
                .as_ref()
                .is_some_and(|place| !place.entered);
            // Above the place's top: the blocks before its start, laid out and
            // put on top of it, or, with the measurement close, the
            // measurement on to the view, which then leaves the place.
            if in_place && !entering {
                self.extend_place_up(
                    ui,
                    cache,
                    options,
                    source_id,
                    content_left,
                    max_width,
                    text.len(),
                    viewport,
                );
            }

            // Progressive measurement (devlog 103): before choosing the slice,
            // make sure the measured part reaches a screen past the viewport,
            // so a scrollbar drag or End into the estimated region paints real
            // content. This lays out only the distance actually travelled.
            // The place catches up the same way, below its start.
            if let (Some(frontier), false) = (
                layout_cache(cache, &source_id, in_place).measure_frontier,
                entering,
            ) {
                let wanted = viewport.max.y + viewport.height();
                if frontier.y < wanted {
                    self.measure_from_frontier(
                        ui,
                        cache,
                        options,
                        source_id,
                        content_left,
                        max_width,
                        text.len(),
                        &mut MeasureStop::new(wanted, MeasureBudget::Nothing),
                        in_place,
                    );
                }
            }
            let frontier_index = layout_cache(cache, &source_id, in_place)
                .measure_frontier
                .map(|frontier| frontier.event_index);

            let (
                first_event_index,
                first_end_y,
                events_range,
                diag_viewport_min_y,
                diag_viewport_max_y,
                slice_reached_end,
            ) = {
                let scroll_cache = layout_cache(cache, &source_id, in_place);

                // Resume after the last complete block above the viewport.
                // Re-rendering an additional fully off-screen table here is
                // unsafe: egui_extras virtualizes all of its heterogeneous
                // rows and can report a collapsed height for that table.
                let above = scroll_cache
                    .split_points
                    .partition_point(|(_, _, end)| end.y < viewport.min.y);
                let (first_event_index, _, first_end_position) = if above >= 1 {
                    scroll_cache.split_points[above - 1]
                } else if scroll_cache.starts_at_first_split {
                    // A place starts at its first split point.
                    scroll_cache.split_points[0]
                } else {
                    (0, Pos2::ZERO, Pos2::ZERO)
                };

                let below = scroll_cache
                    .split_points
                    .partition_point(|(_, start, _)| start.y <= viewport.max.y);
                let last_split = scroll_cache.split_points.get(below + 1);
                let last_event_index = last_split.map(|(index, _, _)| *index).unwrap_or(num_rows);
                // Never paint past the measured part: past the last split
                // point the slice would otherwise run to the document's end.
                let last_event_index = frontier_index
                    .map_or(last_event_index, |frontier| last_event_index.min(frontier));

                // The slice iterates the shared stream in place: copying its
                // events cost a frame as much as the slice held, a whole
                // table for a table on screen (devlog 134).
                let range_end = last_event_index
                    .min(scroll_cache.events.len())
                    .max(first_event_index);
                let events_range = (
                    std::sync::Arc::clone(&scroll_cache.events),
                    first_event_index..range_end,
                );

                diag_report_split(
                    &scroll_cache.split_points,
                    above,
                    below,
                    first_event_index,
                    last_event_index,
                    scroll_cache.events.len(),
                    viewport.min.y,
                    viewport.max.y,
                    page_size.y,
                );

                (
                    first_event_index,
                    first_end_position.y,
                    events_range,
                    viewport.min.y,
                    viewport.max.y,
                    last_event_index >= num_rows,
                )
            };

            // A slice that starts between two items of a top-level list
            // continues that list (devlog 132).
            let item_resume = layout_cache(cache, &source_id, in_place)
                .item_resumes
                .get(&first_event_index)
                .copied();
            let resumes_quote = layout_cache(cache, &source_id, in_place)
                .quote_boundaries
                .contains(&first_event_index);
            // One that starts between two nested items of a top-level item
            // continues that item (devlog 151).
            let nested_item_resume = layout_cache(cache, &source_id, in_place)
                .nested_item_resumes
                .get(&first_event_index)
                .copied();

            // Match egui's show_rows strategy: size the parent to the full
            // document, then place only the visible slice in an absolute child.
            //
            // The rect is zero-height on purpose, mirroring the bootstrap's
            // `allocate_ui_with_layout(vec2(max_width, 0.0), ..)`: the child
            // grows downward from `slice_top` with its content. Bounding it at
            // the slice's recorded end instead made content that needed more
            // room than the bound overflow the ui, which inflated the reported
            // extent and let the scroll offset run past the real document.
            let content_top = ui.max_rect().top();
            let slice_top = content_top + first_end_y;
            diag_report_slice(
                first_end_y,
                diag_viewport_min_y,
                diag_viewport_max_y,
                events_range.1.len(),
            );

            let slice_rect = egui::Rect::from_min_size(
                egui::pos2(content_left, slice_top),
                egui::vec2(max_width, 0.0),
            );

            // An explicit scope id: every `new_child` advances the parent's
            // automatic ids, and a measuring child is laid out before the
            // slice on some frames (the bootstrap, a catch-up) but not on
            // others. With derived ids the slice's widgets changed ids between
            // such frames, and a press on a link in one frame did not belong
            // to the link the next frame drew, so the click was lost.
            // A slice of the place records its rows there, and no heading or
            // match positions: those stay the measured layout's.
            self.place_pass = in_place;
            let background = options.text_clicks.then(|| {
                ui.data_mut(|d| d.remove_temp::<TextClick>(text_click_id()));
                // Below the document's own widgets, which come after it. Not
                // focusable: Tab must not stop at it.
                ui.interact(
                    ui.clip_rect(),
                    source_id.with("text_clicks"),
                    egui::Sense::CLICK,
                )
            });
            cache.set_block_gap_rect(None);
            self.note_marks = cache.note_marks().to_vec();
            let slice_re = ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(slice_rect)
                    .layout(layout)
                    .scope_id(source_id.with("viewport_slice")),
                |ui| {
                    self.slice_start_y = first_end_y;
                    self.render_origin_y = ui.min_rect().top();
                    if let Some(resume) = item_resume {
                        self.restore_item_resume(resume);
                    }
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // A heading starts with `end_row`, which adds the row's
                    // height. The measuring child starts on a row of no
                    // height, so a slice that starts with a heading does too,
                    // or it lays the heading out a body row lower than measured
                    // and records that position for outline jumps (devlog 153).
                    // At the document's top the slice is the whole layout's
                    // start, which the measurement matches already.
                    let starts_with_heading = events_range.1.start > 0
                        && matches!(
                            events_range.0.get(events_range.1.start),
                            Some((
                                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. }),
                                _
                            ))
                        );
                    ui.set_row_height(if starts_with_heading {
                        0.0
                    } else {
                        body_row_height(ui, options)
                    });
                    if events_range.1.start == 0 {
                        top_padding(ui, options);
                    }
                    // After the spacing: the quote's frame takes its style.
                    if resumes_quote {
                        self.resume_quote(ui);
                    }
                    if let Some(resume) = nested_item_resume {
                        self.resume_nested_item(ui, resume);
                    }

                    let (slice_events, slice_range) = &events_range;
                    let mut events = SharedEvents::new(
                        slice_events.events(),
                        slice_range.start,
                        slice_range.end,
                    )
                    .peekable();

                    while let Some((index, (event, src_span))) = events.next() {
                        if events.peek().is_none() {
                            self.line.should_end_newline_forced = false;
                        }
                        self.process_event(
                            ui,
                            &mut events,
                            event,
                            src_span,
                            cache,
                            options,
                            max_width,
                        );
                        // Mirror the bootstrap pass, which clears this after
                        // its own first event. A slice starting part-way into
                        // the document never sees index 0, so the flag stayed
                        // set and the slice's first block did not open its own
                        // row — the block was placed after the leading inline
                        // space instead, which is why a table rendered
                        // horizontally offset from where the bootstrap
                        // measured it.
                        if index == first_event_index {
                            self.line.should_not_start_newline_forced = false;
                        }
                    }
                    // A slice that ends inside a quote or item closes its
                    // frame or flow there.
                    self.close_item_flow(ui);
                    self.close_quote_frame(ui, false);
                },
            );
            self.place_pass = false;
            if let Some(background) = background {
                let row_at = |cache: &mut CommonMarkCache, y: f32| {
                    let y = y - content_top;
                    scroll_cache(cache, &source_id)
                        .view_layout()
                        .measured_units(viewport.min.y.min(y)..y + 1.0)
                        .pop()
                        .map(|unit| unit.source)
                };
                let click = ui.data_mut(|d| d.remove_temp::<TextClick>(text_click_id()));
                let at = if let Some(click) = click {
                    let row = row_at(cache, click.y);
                    let block = row.as_ref().and_then(|row| {
                        scroll_cache(cache, &source_id).top_level_block(row.start, BlockPick::At)
                    });
                    text_click_source(text, &click, row, block)
                } else if let Some(pos) = background
                    .interact_pointer_pos()
                    .filter(|_| background.clicked())
                {
                    row_at(cache, pos.y).map(|row| {
                        if pos.x < content_left {
                            row.start
                        } else {
                            row_end(text, &row)
                        }
                    })
                } else {
                    None
                };
                if let Some(at) = at {
                    cache.click_text(at);
                }
            }

            let wide = cache.take_wide_blocks();
            // What the last reload changed (devlog 157): bars left of the
            // column beside the blocks on screen that a change touches.
            if !cache.change_marks().is_empty() {
                // From a screen above, so the block before the first one on
                // screen tells whether text was removed right above it.
                let sc = scroll_cache(cache, &source_id).view_layout();
                let blocks = sc.measured_blocks(viewport.min.y - viewport.height()..viewport.max.y);
                // Text removed after the last block is marked below it.
                let at_end = sc.measure_frontier.is_none()
                    && blocks.last().is_some_and(|block| {
                        sc.events
                            .events()
                            .last()
                            .is_some_and(|(_, span)| span.end <= block.source.end)
                    });
                paint_change_marks(
                    ui,
                    cache.change_marks(),
                    cache.active_change(),
                    &blocks,
                    at_end,
                    content_left,
                    &wide,
                    ui.max_rect().top(),
                );
            }

            if cache.note_bars() && !cache.note_marks().is_empty() {
                let blocks = scroll_cache(cache, &source_id)
                    .view_layout()
                    .measured_blocks(viewport.min.y..viewport.max.y);
                paint_note_marks(ui, cache, &blocks, content_left, &wide, ui.max_rect().top());
            }

            // Progressive measurement: spend this frame's budget measuring on
            // from the frontier, then come back for more. A navigation target
            // past the frontier gets a larger budget (`measure_to_source`).
            // A bootstrap frame has spent its budget already, and so has the
            // first one after a kept layout, on what the view needs.
            //
            // While a place is shown, the measurement heads for the text on
            // screen, and stays clear of the place until it reaches the
            // place's start (md-viewer devlog 231).
            let view_top = (in_place && !entering)
                .then(|| {
                    layout_cache(cache, &source_id, true)
                        .measured_units(viewport.min.y..viewport.max.y)
                        .into_iter()
                        .next()
                })
                .flatten();
            let place_limit = scroll_cache(cache, &source_id)
                .place
                .as_ref()
                .filter(|place| !place.aligned)
                .map(|place| {
                    (
                        place.start_src,
                        place.origin_y - PLACE_CLEARANCE_SCREENS * viewport.height(),
                    )
                });
            if let Some(frontier) = scroll_cache(cache, &source_id).measure_frontier {
                if !first_pass {
                    let target = [
                        measure_target,
                        view_top.as_ref().map(|unit| unit.source.start),
                    ]
                    .into_iter()
                    .flatten()
                    .min();
                    let budget = continue_budget(options, frontier.src_end, target);
                    let mut stop = MeasureStop::new(0.0, budget);
                    let mut blocked = false;
                    if let Some((start_src, limit)) = place_limit {
                        if frontier.src_end < start_src {
                            stop = stop.below(limit);
                            blocked = frontier.y >= limit;
                        }
                    }
                    if !blocked {
                        self.measure_from_frontier(
                            ui,
                            cache,
                            options,
                            source_id,
                            content_left,
                            max_width,
                            text.len(),
                            &mut stop,
                            false,
                        );
                    }
                }
                ui.ctx().request_repaint();
            }

            // Scroll anchor (devlog 157): measure to its block, then find
            // where the view must start for it. The first pass on a new text
            // (a bootstrap, or one after a kept layout) measures toward it
            // right away, up to a cap; later passes at the target budget
            // above. Then a screen or two past the target, so the
            // estimated extent lets the next pass scroll there.
            if let Some(state) = scroll_cache(cache, &source_id)
                .anchor
                .filter(|state| state.active())
            {
                if matches!(state.anchor, ScrollAnchor::End) {
                    let padding = trailing_padding(ui);
                    leave_room_at_end(layout_cache(cache, &source_id, in_place), padding);
                }
                anchor_target = anchor_target_in(
                    layout_cache(cache, &source_id, in_place),
                    state.anchor,
                    viewport.height(),
                );
                if let Some(target) = anchor_target {
                    let wanted = target + 2.0 * viewport.height();
                    if layout_cache(cache, &source_id, in_place)
                        .measure_frontier
                        .is_some_and(|frontier| frontier.y < wanted)
                    {
                        self.measure_from_frontier(
                            ui,
                            cache,
                            options,
                            source_id,
                            content_left,
                            max_width,
                            text.len(),
                            &mut MeasureStop::new(wanted, MeasureBudget::Nothing),
                            in_place,
                        );
                    }
                }
            }

            // Where the place goes next (md-viewer devlog 231): out, once the
            // measurement covers the text on screen; to where the measurement
            // put its start, once it got there; or down, when the measurement
            // ran into the clearance above it before reaching its start.
            if in_place {
                steer_place(
                    ui,
                    scroll_cache(cache, &source_id),
                    view_top.as_ref(),
                    viewport.height(),
                );
            }

            // Extent floor. The bootstrap's `page_size` is the base measurement, but
            // async-grown content (math textures) and the slice pass's relayout
            // can paint the tail deeper than measured; the reported extent must
            // follow the painted reality or the last lines are unreachable. The
            // floor only learns from NON-OVERSHOOT bottom slices, and the
            // overshoot test is against the bootstrap's `page_size` and the
            // padding alone — never against the mutable floor: the floor grows to bless
            // whatever offset an over-eager scroll reached, and the guard would
            // then accept the next over-scroll too (a ratchet). With the
            // page_size anchor, an over-scroll can raise the extent at most
            // once (the one legit latch at the measured bottom), and the
            // overshoot's own paint is span-neutral (it moves up with the
            // child origin), so it cannot feed back. The child's coordinates
            // are absolute, so content y = child y minus the child's origin.
            let child_origin = ui.max_rect().top();
            // The layout the view is in: a place laid out in this pass is the
            // next pass's (md-viewer devlog 231).
            let page_size_y = layout_cache(cache, &source_id, in_place)
                .page_size
                .as_ref()
                .map_or(0.0, |s| s.y);
            let mut reported_extent = {
                let sc = layout_cache(cache, &source_id, in_place);
                page_size_y.max(sc.observed_extent_bottom)
            };
            // A view that follows the end shows the padding too.
            let padding = trailing_padding(ui);
            let deepest = page_size_y + padding + OVERSHOOT_EPSILON;
            if slice_reached_end && !entering && viewport.max.y <= deepest {
                let content_bottom = slice_re.response.rect.bottom() - child_origin;
                let floor = content_bottom + padding;
                if floor > reported_extent {
                    layout_cache(cache, &source_id, in_place).observed_extent_bottom = floor;
                    reported_extent = floor;
                }
            }
            // A move of the place's coordinates for the next pass: its offset
            // must fit this pass's extent, or the scroll area springs back.
            if let Some(by) = scroll_cache(cache, &source_id)
                .place
                .as_ref()
                .and_then(|place| place.pending)
            {
                reported_extent = reported_extent.max(viewport.max.y + by.by);
            }
            if reported_extent > 0.0 {
                // The child's min_rect spans from its origin (pane top minus
                // the scroll offset — negative when scrolled) to the deepest
                // painted widget, and `content_size` is that span. Raising the
                // extent must therefore target the ABSOLUTE y of the content
                // bottom (`child_origin + extent`), not the extent itself:
                // expanding to the bare extent counted the scrolled-out gap
                // between the origin and the paint as content, so content_size
                // grew with the scroll offset and the overshoot clamp — fed by
                // content_size — never clamped: scrolling past the bottom kept
                // "extending" the document.
                let cursor_top = ui.next_widget_position().y;
                let target_abs = child_origin + reported_extent;
                ui.set_height((target_abs - cursor_top).max(0.0));
            }
        });
        if let Some(x) = options.fade_x {
            ui.spacing_mut().scroll.fade = fade;
            egui_commonmark_backend_extended::misc::paint_page_fades(ui, &out, &fade, x);
        }
        // The absolutely positioned slice preserves the bootstrap content extent.

        // Scroll-overshoot clamp. The bound must be the extent the frame actually
        // reports (`content_size`), not the cached `page_size`: content that
        // grew after measurement (async math textures) is taller than
        // `page_size`, and clamping against the stale value snaps the offset
        // back every frame — the reader cannot reach the document bottom.
        if bootstrap {
            scroll_cache(cache, &source_id).available_size = available_size;
        }
        let real_max_scroll = (out.content_size.y - out.inner_rect.height()).max(0.0);
        // Applied next frame through the offset builder (see above); the old
        // direct `State` store also only took effect on the next frame.
        if out.state.unclamped_offset().y > real_max_scroll {
            scroll_cache(cache, &source_id).pending_clamp = Some(real_max_scroll);
            ui.ctx().request_repaint();
        }
        if let Some(offset) = deferred_offset {
            let sc = scroll_cache(cache, &source_id);
            let page_height = sc.page_size.map_or(0.0, |size| size.y);
            let deepest = deepest_offset(
                page_height,
                sc.observed_extent_bottom,
                out.inner_rect.height(),
            );
            sc.pending_clamp = Some(offset.min(deepest));
            ui.ctx().request_repaint();
        }
        // Scroll anchor (devlog 157): a pass that ended away from where it
        // started was moved by the reader. Otherwise the next pass starts at
        // the anchor's target, and this pass's output is discarded so the view
        // at the old offset is never shown.
        let end = out.state.unclamped_offset().y;
        let begin = requested_offset.or(stored_offset).unwrap_or(0.0);
        let sc = scroll_cache(cache, &source_id);
        if let Some(state) = sc.anchor.as_mut().filter(|state| state.active()) {
            if (end - begin.clamp(0.0, real_max_scroll)).abs() > 0.5 {
                state.status = ScrollAnchorStatus::Released;
            } else if let Some(target) = anchor_target {
                state.status = ScrollAnchorStatus::Placed;
                let target = target.clamp(0.0, real_max_scroll);
                if (target - end).abs() > 0.5 {
                    state.pending_move = Some(target);
                    state.moves_in_a_row += 1;
                    if state.moves_in_a_row <= MAX_ANCHOR_DISCARDS {
                        ui.ctx().request_discard("scroll anchor");
                    }
                    ui.ctx().request_repaint();
                } else {
                    state.moves_in_a_row = 0;
                }
            }
            state.rest = Some(end);
        }
        out
        // No trailing invalidation needed — layout_signature is checked at
        // the top of show_scrollable, so a width/zoom/theme change in the
        // same frame falls into the bootstrap branch above immediately
        // instead of one frame later.
    }

    #[allow(clippy::too_many_arguments)]
    fn process_event<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if self.open_item.is_some() {
            self.item_event(ui, events, event, src_span, cache, options, max_width);
            return;
        }
        if self.open_quote.is_some() {
            self.quote_event(ui, events, event, src_span, cache, options, max_width);
            return;
        }
        if let Some(gap) = options
            .block_gap
            .filter(|gap| gap.source == src_span.start && self.nested_flows == 0)
        {
            if self.leave_gap(ui, events, &event, &src_span, gap, cache, options) {
                return;
            }
        }
        if options.details
            && matches!(
                &event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::HtmlBlock)
            )
        {
            let details = cache.details();
            if let Some(unit) = details.unit(src_span.start).cloned() {
                self.details_block(ui, events, &unit, &details, cache, options, max_width);
                return;
            }
        }
        // A foldable heading (devlog 195): `end_tag` draws its toggle, and a
        // folded section's events are skipped once the heading ends, as a
        // closed `<details>` body is.
        if options.heading_folding
            && matches!(
                &event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. })
            )
        {
            let details = cache.details();
            self.fold_heading = details.heading_region(src_span.start).map(|index| {
                (
                    index,
                    self.details_open(ui, options, &details.regions[index]),
                )
            });
        }
        let heading_end = matches!(
            &event,
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Heading(_))
        );
        let mut folded_end = None;
        if let (true, Some((index, false))) = (heading_end, self.fold_heading) {
            let body_events = cache.details().regions[index].body_events;
            if let Some((_, (_, span))) = events.nth(body_events.saturating_sub(1)) {
                folded_end = Some(span.end.max(src_span.end));
            }
            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }
        }
        let table_source_start = matches!(
            &event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Table(_))
        )
        .then_some(src_span.start);
        let quote_source_start = matches!(
            &event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::BlockQuote(_))
        )
        .then_some(src_span.start);
        self.event(ui, event, src_span, cache, options, max_width);
        if heading_end {
            self.fold_heading = None;
            // The boundary after a folded section is a block end whose split
            // index is the next event's, as after a closed `<details>`.
            if folded_end.is_some() && !self.list.is_inside_a_list() && !self.is_blockquote {
                self.details_unit_end = folded_end;
            }
        }

        self.def_list_def_wrapping(events, max_width, cache, options, ui);
        self.item_list_wrapping(events, max_width, cache, options, ui);
        self.table(events, cache, options, ui, max_width, table_source_start);
        self.blockquote(events, max_width, cache, options, ui, quote_source_start);
    }

    /// Leave room for an editor instead of drawing the top-level block that
    /// `event` starts (md-viewer devlog 241), with the spacing the block has.
    /// Its events are consumed, a folded section's too. Returns whether it
    /// was one.
    #[allow(clippy::too_many_arguments)]
    fn leave_gap<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        event: &pulldown_cmark::Event,
        src_span: &Range<usize>,
        gap: BlockGap,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) -> bool {
        let Some(source_id) = self.source_id else {
            return false;
        };
        let sc = scroll_cache(cache, &source_id);
        let starts = sc.top_level_starts();
        let Ok(block) = starts.binary_search_by_key(&src_span.start, |(_, start)| *start) else {
            return false;
        };
        let next = starts
            .get(block + 1)
            .map_or(sc.events.len(), |(index, _)| *index);
        let mut rest = next.saturating_sub(starts[block].0 + 1);
        let mut end = src_span.end;
        let heading = matches!(
            event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. })
        );
        if heading && options.heading_folding {
            let details = cache.details();
            if let Some(index) = details.heading_region(src_span.start) {
                let region = &details.regions[index];
                if !self.details_open(ui, options, region) {
                    rest += region.body_events;
                    end = end.max(region.body.end);
                }
            }
        }
        if rest > 0 {
            events.nth(rest - 1);
        }
        if events.peek().is_none() {
            self.line.should_end_newline_forced = false;
        }
        if heading {
            ui.end_row();
            if !self.place_pass {
                let key =
                    egui_commonmark_backend_extended::misc::header_position_key(src_span.start);
                let y =
                    content_relative_y(ui.cursor().top(), self.render_origin_y, self.slice_start_y);
                cache.record_header_content_y(&key, y);
            }
            heading_start_spacing(ui, &options.typography);
        } else {
            self.line.try_insert_start(ui);
        }
        let left = ui.cursor().left();
        let width = (self.column_right - left).max(0.0);
        let size = egui::vec2(width, gap.height);
        let rect = if heading {
            // In a child of its own, as `end_tag` draws a heading: egui
            // centres such a child's row on the cursor's, which moves it up.
            let mut place = ui.available_rect_before_wrap();
            place.min.y += heading_lead(src_span.start);
            ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
                let at = ui.cursor().min;
                ui.allocate_rect(egui::Rect::from_min_size(at, size), egui::Sense::hover())
                    .rect
            })
            .inner
        } else {
            ui.allocate_exact_size(size, egui::Sense::hover()).0
        };
        if ui.is_visible() {
            cache.set_block_gap_rect(Some(rect));
        }
        if heading {
            heading_end_spacing(ui, &options.typography);
        }
        self.line.try_insert_end(ui);
        if matches!(
            event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Paragraph)
        ) {
            paragraph_end_spacing(ui, &options.typography);
        }
        self.details_unit_end = Some(end);
        true
    }

    fn def_list_def_wrapping<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        if self.def_list.is_def_list_def {
            self.def_list.is_def_list_def = false;
            self.nested_flows += 1;

            let item_events = delayed_events(events, |tag| {
                matches!(tag, pulldown_cmark::TagEnd::DefinitionListDefinition)
            });

            let mut events_iter = item_events.into_iter().enumerate().peekable();

            self.line.try_insert_start(ui);

            // Proccess a single event separately so that we do not insert spaces where we do not
            // want them
            self.line.should_start_newline = false;
            if let Some((_, (e, src_span))) = events_iter.next() {
                self.process_event(ui, &mut events_iter, e, src_span, cache, options, max_width);
            }

            ui.label(" ".repeat(options.indentation_spaces));
            self.line.should_start_newline = true;
            self.line.should_end_newline = false;
            // Required to ensure that the content is aligned with the identation.
            // Bounded flow scope: see the list-item path for why this must not be
            // a bare `horizontal_wrapped`.
            let def_flow_rect = egui::Rect::from_min_max(
                egui::pos2(ui.cursor().left(), ui.cursor().top()),
                egui::pos2(
                    self.column_right
                        .min(ui.max_rect().right())
                        .max(ui.cursor().left()),
                    ui.max_rect().bottom(),
                ),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(def_flow_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true)),
                |ui| {
                    while let Some((_, (e, src_span))) = events_iter.next() {
                        self.process_event(
                            ui,
                            &mut events_iter,
                            e,
                            src_span,
                            cache,
                            options,
                            max_width,
                        );
                    }
                },
            );
            self.line.should_end_newline = true;

            // Only end the definition items line if it is not the last element in the list
            if !matches!(
                events.peek(),
                Some((
                    _,
                    (
                        pulldown_cmark::Event::End(pulldown_cmark::TagEnd::DefinitionList),
                        _
                    )
                ))
            ) {
                self.line.try_insert_end(ui);
            }
            self.nested_flows -= 1;
        }
    }

    fn item_list_wrapping<'e>(
        &mut self,
        events: &mut impl Iterator<Item = EventIteratorItem<'e>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        // A left-to-right top-level item outside other flows keeps its flow
        // open and is laid out an event at a time, so a pass can start or stop
        // between its nested items (devlog 151).
        if self.is_list_item
            && self.list.depth() == 1
            && self.nested_flows == 0
            && !self.is_table
            && !self.is_blockquote
            && !self.in_footnote
            && self.open_quote.is_none()
            && self.rtl_item.is_none()
            && self.item_rtl.last() == Some(&false)
        {
            self.is_list_item = false;
            let left = ui.cursor().left();
            self.open_item_flow(ui, left);
            return;
        }
        if self.is_list_item {
            self.is_list_item = false;
            self.nested_flows += 1;

            let item_events = delayed_events_list_item(events);
            let mut events_iter = item_events.into_iter().enumerate().peekable();

            // Required to ensure that the content of the list item is aligned with
            // the * or - when wrapping. `horizontal_wrapped` sizes its child from
            // `next_space`, which on some pane/scrollbar states hands the flow a
            // max_rect wider than the reading column; egui's main-wrap label path
            // then re-wraps every segment at that full width and rows overhang the
            // column into the sidebar. Bound the flow to the enclosing column
            // explicitly: same layout, but a max_rect that cannot exceed the
            // parent's right edge.
            let flow_rect = egui::Rect::from_min_max(
                egui::pos2(ui.cursor().left(), ui.cursor().top()),
                egui::pos2(
                    self.column_right
                        .min(ui.max_rect().right())
                        .max(ui.cursor().left()),
                    ui.max_rect().bottom(),
                ),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(flow_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true)),
                |ui| {
                    while let Some((_, (e, src_span))) = events_iter.next() {
                        self.process_event(
                            ui,
                            &mut events_iter,
                            e,
                            src_span,
                            cache,
                            options,
                            max_width,
                        );
                    }
                },
            );
            self.nested_flows -= 1;
        }
    }

    fn blockquote<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
        quote_source_start: Option<usize>,
    ) {
        if self.is_blockquote {
            // A top-level quote that is no alert keeps its frame open and is
            // laid out one event at a time, so a pass can start or stop
            // between its blocks (devlog 136). Alerts need their first
            // paragraph up front; a quote inside a list item or definition
            // stays inside that flow's single pass, and so does one whose
            // newline rules a footnote definition changed, which a pass
            // starting inside it would not know.
            if self.nested_flows == 0
                && !self.list.is_inside_a_list()
                && !self.in_footnote
                && self.line.should_start_newline
                && self.line.should_end_newline
                && quote_source_start.is_some_and(|start| !cache.is_alert_quote(start))
            {
                self.line.try_insert_start(ui);
                self.line.should_not_start_newline_forced = false;
                self.open_quote_frame(ui, true);
                return;
            }
            self.whole_quote(events, max_width, cache, options, ui);
        }
    }

    /// Lay out the quote whose start was just taken up to its own end, quotes
    /// inside it included.
    fn whole_quote<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        max_width: f32,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
    ) {
        let outer_text = self.text_style.quote;
        let mut depth = 1usize;
        let mut collected_events = Vec::new();
        while depth > 0 {
            let Some((_, event)) = events.next() else {
                break;
            };
            match &event.0 {
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::BlockQuote(_)) => depth += 1,
                pulldown_cmark::Event::End(pulldown_cmark::TagEnd::BlockQuote(_)) => depth -= 1,
                _ => {}
            }
            collected_events.push(event);
        }
        self.line.try_insert_start(ui);

        // Currently the blockquotes are made in such a way that they need a newline at the end
        // and the start so when this is the first element in the markdown the newline must be
        // manually enabled
        self.line.should_not_start_newline_forced = false;
        if let Some(alert) = parse_alerts(&options.alerts, &mut collected_events) {
            egui_commonmark_backend_extended::alert_ui(alert, ui, |ui| {
                self.quote_events(ui, collected_events, cache, options, max_width, false);
            })
        } else {
            blockquote(ui, ui.visuals().weak_text_color(), |ui| {
                self.text_style.quote = true;
                self.quote_events(ui, collected_events, cache, options, max_width, true);
                self.text_style.quote = outer_text;
            });
        }

        if events.peek().is_none() {
            self.line.should_end_newline_forced = false;
        }

        // As the last block of an outer quote it is at that one's edge.
        at_quote_edge(quote_edge(false, events.peek()), || {
            self.line.try_insert_end(ui);
        });
        self.is_blockquote = false;
    }

    fn table<'e>(
        &mut self,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        ui: &mut Ui,
        max_width: f32,
        source_start: Option<usize>,
    ) {
        if self.is_table {
            self.line.try_insert_start(ui);

            let id = markdown_table_id(
                self.source_id.unwrap_or_else(|| ui.scope_id()),
                source_start.unwrap_or(self.curr_table),
            );
            self.curr_table += 1;

            // Consume events into header/rows up front so we know the column count
            // (TableBuilder requires the column count declared before rendering).
            // A settled table skips its events and reuses its rows (devlog 134).
            let parsed = parsed_table(cache, id, events);
            let table_rows: &[TableRow] = &parsed.rows;
            // The header row when there is one, its cells, and the body rows.
            let header: &[TableCell] = if parsed.has_header {
                &table_rows[0]
            } else {
                &[]
            };
            let rows = &table_rows[usize::from(parsed.has_header)..];
            let num_cols = parsed.num_cols;
            let line_h = body_line_height(ui, options);

            if num_cols == 0 {
                self.is_table = false;
                if events.peek().is_none() {
                    self.line.should_end_newline_forced = false;
                }
                self.line.try_insert_end(ui);
                return;
            }
            let cell_h = line_h + ui.spacing().item_spacing.y;
            // Outer ScrollArea::horizontal handles the case where columns
            // (auto-sized to content) total wider than the parent ui; without it,
            // narrow windows clip the rightmost columns. Plain vertical wheel
            // remains with the outer document scroller (#22); Shift+wheel opts in
            // to horizontal table scrolling: egui turns it into a horizontal
            // delta (`horizontal_scroll_modifier`), which this ScrollArea consumes.
            // ui.vertical(...) is essential: TableBuilder's body() positions itself
            // relative to the parent's cursor, but the parent here is a horizontal-
            // flow Ui from the markdown renderer. Without the vertical scope the
            // body's first row overlaps the header row.
            //
            // The caller chooses whether `table_max_width` is the capped reading
            // width or the full content pane. Horizontal scrolling keeps columns
            // reachable when their minimum widths exceed that bound (#64, #110).
            let table_bound = options
                .table_max_width
                .map(|w| w as f32)
                .unwrap_or(max_width);
            // In the renderer's own scroll area the column already ends at the
            // floating scrollbar's gutter, but the caller's bound is the whole
            // pane: cap the table at the column so its frame is not laid out
            // under the bar and clipped (devlog 111). Elsewhere a table may
            // still reach past the pane as before.
            let table_bound = if self.scrollbar_gutter > 0.0 {
                table_bound.min((ui.max_rect().right() - ui.cursor().left()).max(0.0))
            } else {
                table_bound
            };
            // Measurements of every row are kept across frames: a settled
            // table measures nothing while it scrolls, only the rows on
            // screen are laid out (devlog 131). Without a cached parse to key
            // them by, everything is measured every frame as before.
            let measurements_id = id.with("_measurements");
            let mut measurements = cache.cached_content_hash().map(|content_hash| {
                TableMeasurements::load(
                    ui,
                    measurements_id,
                    table_content_id(content_hash, id),
                    table_style_key(ui, line_h, cache.layout_revision(), options.math_scale),
                )
            });
            let mut width_bounds = TableWidthBounds::new(ui);
            let cached_column_widths = measurements
                .as_ref()
                .and_then(|measured| measured.column_widths.clone());
            let (minimum_widths, desired_widths) = match cached_column_widths {
                Some(widths) => widths,
                None => {
                    // A cell is shaped only when its width bound says it may
                    // be the widest so far (devlog 160).
                    let column_cells = |column: usize| {
                        std::iter::once(header.get(column))
                            .chain(rows.iter().map(move |row| row.get(column)))
                            .flatten()
                    };
                    let minimum_widths: Vec<f32> = (0..num_cols)
                        .map(|column| {
                            let header_floor = header
                                .get(column)
                                .map(|cell| {
                                    unbreakable_text_width(ui, &markdown_cell_text(cell))
                                        * strong_factor(cell, options)
                                })
                                .unwrap_or(40.0);
                            // Short inline code anywhere in the column is a floor too,
                            // or a narrow column cuts identifiers mid-word.
                            max_by_bounds(
                                column_cells(column).flat_map(|cell| short_inline_code(cell)),
                                header_floor,
                                |code| {
                                    width_bounds
                                        .code
                                        .bound(ui, code)
                                        .map(|width| width + TABLE_WIDTH_MARGIN)
                                },
                                |code| {
                                    count_table_text_shaped();
                                    inline_code_width(ui, code)
                                },
                            )
                        })
                        .collect();
                    // Every cell of the column, header included.
                    let desired_widths: Vec<f32> = (0..num_cols)
                        .map(|column| {
                            // A long column takes each cell's bound as its
                            // width: a column of dates or amounts has every
                            // bound a little above the widest exact width, so
                            // pruning shapes all of it.
                            if bounded_desired_widths(table_rows.len(), num_cols) {
                                return column_cells(column)
                                    .map(|cell| {
                                        let text = markdown_cell_text(cell);
                                        let width = width_bounds.body.bound(ui, &text).map_or_else(
                                            || natural_text_width(ui, &text),
                                            |width| width + TABLE_WIDTH_MARGIN,
                                        );
                                        width * strong_factor(cell, options) + code_gaps(cell)
                                    })
                                    .fold(40.0, f32::max);
                            }
                            max_by_bounds(
                                column_cells(column).map(|cell| {
                                    let factor = strong_factor(cell, options);
                                    (markdown_cell_text(cell), factor, code_gaps(cell))
                                }),
                                40.0,
                                |(text, factor, gaps)| {
                                    width_bounds
                                        .body
                                        .bound(ui, text)
                                        .map(|width| (width + TABLE_WIDTH_MARGIN) * factor + gaps)
                                },
                                |(text, factor, gaps)| {
                                    count_table_text_shaped();
                                    natural_text_width(ui, text) * factor + gaps
                                },
                            )
                        })
                        .collect();
                    if let Some(measured) = measurements.as_mut() {
                        measured.column_widths =
                            Some((minimum_widths.clone(), desired_widths.clone()));
                    }
                    (minimum_widths, desired_widths)
                }
            };
            let content_digest = match measurements.as_mut() {
                Some(measured) => *measured
                    .digest
                    .get_or_insert_with(|| markdown_table_digest(table_rows)),
                None => markdown_table_digest(table_rows),
            };
            // One that needs more than the text's width takes all the room
            // past it, so it ends where wide pictures and diagrams do
            // (md-viewer devlogs 261, 262).
            let column = table_bound;
            let table_bound = match self.wide_here(ui, options, max_width) {
                wide if wide > 0.0 => {
                    let spare = framed_table_widths(
                        ui,
                        &desired_widths,
                        &minimum_widths,
                        column,
                        options.table_lines_only,
                    )
                    .2;
                    let needed = column - spare + desired_widths.iter().sum::<f32>();
                    if needed > column + 0.5 {
                        column + wide
                    } else {
                        column
                    }
                }
                _ => column,
            };
            let past = {
                let [left, right] = options.wide;
                (table_bound - column) * left / (left + right).max(1.0)
            };
            // Words stay whole where all columns have the room for that; a
            // table is not made to scroll for it (md-viewer devlog 261).
            let word_floors = measurements
                .as_ref()
                .and_then(|measured| measured.word_floors.clone())
                .unwrap_or_else(|| {
                    let floors: Vec<f32> = (0..num_cols)
                        .map(|column| {
                            let mut floor = 40.0_f32;
                            let header = header.get(column);
                            let cells = header.into_iter().map(|cell| (cell, usize::MAX));
                            let body = rows.iter().filter_map(|row| row.get(column));
                            for (cell, longest) in
                                cells.chain(body.map(|cell| (cell, WHOLE_WORD_CHARS)))
                            {
                                let text = markdown_cell_text(cell);
                                let factor = strong_factor(cell, options);
                                let words =
                                    word_floor(ui, &mut width_bounds, &text, longest, factor);
                                // Code, or words only shaping can measure.
                                floor = match words {
                                    Some(words) if short_inline_code(cell).next().is_none() => {
                                        floor.max(words)
                                    }
                                    _ => {
                                        floor.max(words.unwrap_or(0.0)).max(minimum_widths[column])
                                    }
                                };
                            }
                            floor
                        })
                        .collect();
                    if let Some(measured) = measurements.as_mut() {
                        measured.word_floors = Some(floors.clone());
                    }
                    floors
                });
            let column_budget = framed_table_widths(
                ui,
                &desired_widths,
                &minimum_widths,
                table_bound,
                options.table_lines_only,
            )
            .2;
            let minimum_widths = with_whole_words(
                &minimum_widths,
                &word_floors,
                &desired_widths,
                column_budget,
            );
            let (table_frame, baseline_widths, visible_column_budget) = framed_table_widths(
                ui,
                &desired_widths,
                &minimum_widths,
                table_bound,
                options.table_lines_only,
            );
            let layout_key = table_layout_key(
                ui,
                &desired_widths,
                &minimum_widths,
                line_h,
                content_digest,
                cache.layout_revision(),
                options.math_scale,
            );
            // Set by a visible pass only: whether the table has been painted.
            let last_bound = ui.data(|data| data.get_temp::<f32>(id.with("_last_table_bound")));
            let (initial_widths, height_layout_changed) = cached_height_aware_widths(
                ui,
                id,
                layout_key,
                last_bound.is_some(),
                &baseline_widths,
                &desired_widths,
                &minimum_widths,
                visible_column_budget,
                table_rows.len(),
                |column, width| {
                    table_rows
                        .iter()
                        .map(|row| {
                            row.get(column).map_or(0.0, |cell| {
                                bounded_table_cell_height(
                                    cell,
                                    line_h,
                                    cache,
                                    ui,
                                    width,
                                    options,
                                    &mut width_bounds,
                                )
                            })
                        })
                        .collect()
                },
            );
            // The document ui is allocated at the prose width, and a child ui
            // can never exceed its parent's allocation — so a wider viewport
            // must be carved out explicitly. egui does not clamp an explicit
            // child max_rect to the parent, which lets the table scope span
            // the full pane while prose keeps the reading width. Anchor at
            // the current cursor, not max_rect, or the table would repaint on
            // top of everything above it.
            // Widths fitted for another font are as wrong as for another pane:
            // capped at the new one's needs, they came out short of the bound
            // (devlog 262).
            let look = {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut look = DefaultHasher::new();
                egui::TextStyle::Body.resolve(ui.style()).hash(&mut look);
                options.table_lines_only.hash(&mut look);
                look.finish()
            };
            let look_id = id.with("_last_table_look");
            let last_look = ui.data(|data| data.get_temp::<u64>(look_id));
            let bound_changed = last_bound.map_or(false, |last| (last - table_bound).abs() > 1.0)
                || last_look.is_some_and(|last| last != look);
            store_table_bound(ui, id, table_bound);
            if ui.is_visible() {
                ui.data_mut(|data| data.insert_temp(look_id, look));
            }

            // Column widths persist across stable panes, but reflow and scale
            // when the display or pane width changes (window resize, full width toggle,
            // or sidebar adjustments).
            let last_widths = ui.data(|data| data.get_temp::<Vec<f32>>(id.with("_column_widths")));
            let initial_widths = if bound_changed {
                baseline_widths.clone()
            } else {
                last_widths.clone().unwrap_or(initial_widths)
            };
            // Cap separator drags at the pane edge: egui_extras grows the
            // dragged column without shrinking its neighbours, so an
            // unbounded drag pushed the columns to its right under the
            // sidebar. A column may grow only into space the others are not
            // using (floored at its own minimum); with no last frame there
            // is no cap — fresh tables fit their budget anyway.
            //
            // The space is the budget the fitted widths fill
            // (`framed_table_widths`). It used to be computed again here
            // with the frame's stroke subtracted a second time
            // (`total_margin()` already includes it), so a table filling its
            // pane got every cap 2 pt under its column, egui_extras clamped
            // the widths to them, and every column shrank on the next frame
            // (devlog 123).
            let column_caps = last_widths.filter(|_| !bound_changed).map(|widths| {
                let total: f32 = widths.iter().sum();
                (0..initial_widths.len())
                    .map(|column| {
                        let others = total - widths.get(column).copied().unwrap_or(0.0);
                        let minimum = minimum_widths.get(column).copied().unwrap_or(40.0);
                        (visible_column_budget - others).max(minimum)
                    })
                    .collect::<Vec<f32>>()
            });
            let mut table_scope_rect = ui.cursor();
            table_scope_rect.min.x -= past;
            // Carve out a viewport wider than the prose column (#64), but
            // never wider than what is visible. The bound must be
            // `max_rect`, not `clip_rect`: the inherited clip is window-wide
            // (the CentralPanel is not clipped to its own rect, and the
            // document ScrollArea passes that X extent through), so a
            // clip-based cap never bites. Floor at `min.x` keeps the rect
            // non-inverted in degenerately narrow panes; the horizontal
            // ScrollArea still pans the columns within whatever width
            // remains.
            table_scope_rect.max.x = (table_scope_rect.min.x + table_bound)
                .min(ui.max_rect().right() + (table_bound - column - past))
                .max(table_scope_rect.min.x);
            // Reserve the table's own height rather than "everything below the
            // cursor".
            //
            // egui_extras accounts for the rows it skips only once its loop
            // reaches the first *visible* row (`heterogeneous_rows` ->
            // `add_buffer`). A table lying entirely above the visible range
            // never gets there and reserves nothing, collapsing to zero height.
            // Every block below it then lays out too high, so a paint made
            // while scrolled measures the document shorter — and any position
            // recorded during such a paint (heading y for outline clicks) is
            // compressed by the same factor.
            let reserved_row_heights = cached_row_heights(
                measurements
                    .as_mut()
                    .map(|measured| &mut measured.reserved_heights),
                row_heights_key(ui, &initial_widths),
                || {
                    table_rows
                        .iter()
                        .map(|row| {
                            row.iter()
                                .enumerate()
                                .map(|(column, cell)| {
                                    bounded_table_cell_height(
                                        cell,
                                        line_h,
                                        cache,
                                        ui,
                                        initial_widths.get(column).copied().unwrap_or(40.0),
                                        options,
                                        &mut width_bounds,
                                    )
                                })
                                .fold(cell_h, f32::max)
                                + TABLE_ROW_INSET
                        })
                        .collect()
                },
            );
            let group_frame = table_frame_style(ui, options.table_lines_only);
            let reserved_height = reserved_row_heights.iter().sum::<f32>()
                + ui.spacing().item_spacing.y * reserved_row_heights.len().saturating_sub(1) as f32
                + f32::from(group_frame.inner_margin.top)
                + f32::from(group_frame.inner_margin.bottom)
                + group_frame.stroke.width * 2.0;
            table_scope_rect.max.y = table_scope_rect.min.y + reserved_height;
            // Whether egui_extras lays out the table's last row this pass.
            let last_row_laid_out = std::cell::Cell::new(false);
            // The rows' record, inserted once the table's bottom is known.
            let row_record: std::cell::RefCell<Option<(usize, BlockRows)>> =
                std::cell::RefCell::new(None);
            // `scope_builder`, but with the cursor advanced by the table's own
            // height: see below.
            let mut table_ui = ui.new_child(egui::UiBuilder::new().max_rect(table_scope_rect));
            {
                let ui = &mut table_ui;
                egui::ScrollArea::horizontal()
                        .id_salt(id.with("_scroll"))
                        .max_width(table_bound)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                table_frame.show(ui, |ui| {
 let lines_only = options.table_lines_only;
 let line = table_line_style(ui, lines_only);
                                    let under = ui.painter().add(egui::Shape::Noop);
 let body_min = ui.cursor().min;
                                    let mut row_heights = Vec::new();
                                    let reset_column_widths = height_layout_changed || bound_changed;
                                    let mut builder = egui_extras::TableBuilder::new(ui)
                                        .id_salt(id.with("_wrapped"))
                                        .striped(false)
                                        .resizable(true)
                                        .vscroll(false)
                                        // Shrink horizontally to the columns' content so a
                                        // table narrower than the panel hugs its columns
                                        // instead of stretching the bordered frame full width
                                        // with an empty gap after the last column (#47). The
                                        // outer ScrollArea still bounds wide tables at
                                        // max_width and provides horizontal scroll.
                                        .auto_shrink([true, true])
                                        .min_scrolled_height(0.0)
                                        .cell_layout(egui::Layout::left_to_right(egui::Align::Min));
                                    for (column, width) in initial_widths.into_iter().enumerate() {
                                        let mut column_width = egui_extras::Column::initial(width)
                                            .resizable(true)
                                            .clip(true)
                                            .at_least(minimum_widths[column]);
                                        if let Some(max) =
                                            column_caps.as_ref().and_then(|caps| caps.get(column))
                                        {
                                            column_width = column_width.at_most(*max);
                                        }
                                        builder = builder.column(column_width);
                                    }
                                    if reset_column_widths {
                                        builder.reset();
                                    }
                                    builder.body(|mut body| {
                                        let widths = body.widths().to_vec();
                                        let heights = {
                                            let measure_ui = body.ui_mut();
                                            let key = row_heights_key(measure_ui, &widths);
                                            if let Some(measured) = measurements.as_mut() {
                                                measured.reuse_reserved_for_body(&key);
                                            }
                                            cached_row_heights(
                                                measurements
                                                    .as_mut()
                                                    .map(|measured| &mut measured.body_heights),
                                                key,
                                                || {
                                                    let mut bounds =
                                                        TableWidthBounds::new(measure_ui);
                                                    table_rows
                                                        .iter()
                                                        .map(|row| {
                                                            row.iter()
                                                                .enumerate()
                                                                .map(|(column, cell)| {
                                                                    bounded_table_cell_height(
                                                                        cell,
                                                                        line_h,
                                                                        cache,
                                                                        measure_ui,
                                                                        widths
                                                                            .get(column)
                                                                            .copied()
                                                                            .unwrap_or(40.0),
                                                                        options,
                                                                        &mut bounds,
                                                                    )
                                                                })
                                                                .fold(cell_h, f32::max)
 + TABLE_ROW_INSET
                                                        })
                                                        .collect()
                                                },
                                            )
                                        };
                                        store_table_column_widths(body.ui_mut(), id, &widths);
                                        row_heights = heights.to_vec();
                                        // Where each row lies, for a scroll
                                        // anchor in the table (devlog 157):
                                        // once per layout, like split points.
                                        if self.source_id.is_some() {
                                            let body_ui = body.ui_mut();
                                            let tops = table_row_tops(
                                                body_ui.available_rect_before_wrap().top(),
                                                &heights,
                                                body_ui.spacing().item_spacing.y,
                                            );
                                            let (origin, slice_start) =
                                                (self.render_origin_y, self.slice_start_y);
                                            *row_record.borrow_mut() = Some((
                                                parsed.source_range.start,
                                                BlockRows {
                                                    sources: table_row_sources(&parsed),
                                                    tops: tops
                                                        .into_iter()
                                                        .map(|top| {
                                                            content_relative_y(top, origin, slice_start)
                                                        })
                                                        .collect(),
                                                    end: parsed.source_range.end,
                                                    bottom: 0.0,
                                                },
                                            ));
                                        }
                                        // A find-bar match in a row egui_extras
                                        // skips still needs a position: record
                                        // its text's top. A row that is laid out
                                        // overwrites it with its text's own.
                                        if let Some(row) = cache
                                            .active_search_range()
                                            .and_then(|range| table_row_at(&parsed, range.start))
                                        {
                                            let body_ui = body.ui_mut();
                                            let top = table_row_top(
                                                body_ui.available_rect_before_wrap().top(),
                                                &heights,
                                                body_ui.spacing().item_spacing.y,
                                                row,
                                            ) + TABLE_ROW_INSET * 0.5;
                                            if !self.place_pass {
                                                record_active_search_content_y(
                                                    cache,
                                                    top,
                                                    self.render_origin_y,
                                                    self.slice_start_y,
                                                );
                                            }
                                        }
                                        body.heterogeneous_rows(heights.iter().copied(), |mut row_ui| {
                                            if row_ui.index() + 1 == table_rows.len() {
                                                last_row_laid_out.set(true);
                                            }
                                            let row = &table_rows[row_ui.index()];
                                            // Only the header row is filled
                                            // (`paint_table_grid`).
                                            let striped_row = row_ui.index() == 0 && !lines_only;
                                                                                                for (column, col) in row.iter().enumerate() {

                                                    row_ui.col(|ui| {
                                                        ui.style_mut().wrap_mode =
                                                            Some(egui::TextWrapMode::Wrap);
                                                        ui.set_width(ui.max_rect().width());
                                                        egui::Frame::NONE
                                                            .inner_margin(egui::Margin::symmetric(TABLE_CELL_PAD_X, TABLE_CELL_PAD_Y))
                                                            .show(ui, |ui| {
                                                                let col_w = ui.available_width();
                                                                ui.set_width(col_w);
                                                                // Isolate the wrapping cursor from the
                                                                // preallocated TableBuilder row height.
                                                                // Otherwise egui uses that entire height as
                                                                // the first text line's minimum height and
                                                                // later inline widgets overflow the row.
                                                                // A right-to-left cell (#108) collects its
                                                                // text and draws it as one galley at the
                                                                // cell's right edge.
                                                                // The first cell of a row also carries the
                                                                // row's (or head's) start event.
                                                                let rtl = col.iter().find_map(|(e, span)| {
                                                                    matches!(
                                                                        e,
                                                                        pulldown_cmark::Event::Start(
                                                                            pulldown_cmark::Tag::TableCell
                                                                        )
                                                                    )
                                                                    .then(|| cache.is_rtl_block(span.start))
                                                                }) == Some(true);
                                                                if rtl {
                                                                    self.rtl_paragraph = Some(RtlBlock {
                                                                        stripe: striped_row.then(|| {
                                                                            ui.visuals().faint_bg_color
                                                                        }),
                                                                        ..RtlBlock::default()
                                                                    });
                                                                }
                                                                                                                                self.cell_code = None;
let place = if rtl {
    CellPlace::After(0.0)
} else {
    let alignment = self.table_alignments.get(column);
    cell_place(ui, col, alignment, col_w, options)
};
let indent = match place {
    CellPlace::After(room) => room,
    CellPlace::Rows(align) => {
        self.rtl_paragraph = Some(RtlBlock {
            align: Some(align),
            ..RtlBlock::default()
        });
        0.0
    }
};
                                                                ui.horizontal_wrapped(|ui| {
                                                                    if indent > 0.0 {
                                                                        ui.add_space(indent);
                                                                    }
                                                                    for (e, src_span) in col {
                                                                        let tmp_start =
                                                                            std::mem::replace(
                                                                                &mut self
                                                                                    .line
                                                                                    .should_start_newline,
                                                                                false,
                                                                            );
                                                                        let tmp_end =
                                                                            std::mem::replace(
                                                                                &mut self
                                                                                    .line
                                                                                    .should_end_newline,
                                                                                false,
                                                                            );
                                                                        self.event(
                                                                            ui,
                                                                            e.clone(),
                                                                            src_span.clone(),
                                                                            cache,
                                                                            options,
                                                                            col_w,
                                                                        );
                                                                        self.line
                                                                            .should_start_newline =
                                                                            tmp_start;
                                                                        self.line.should_end_newline =
                                                                            tmp_end;
                                                                    }
                                                                    if let Some(block) =
                                                                        self.rtl_paragraph.take()
                                                                    {
                                                                        // The width the cell's labels wrap at.
                                                                        let cell_right =
                                                                            ui.cursor().left() + col_w;
                                                                        let placed = render_rtl_block(
                                                                            ui, cache, block,
                                                                            cell_right, col_w,
                                                                            options,
                                                                        );
if let Some((galley, rect, pieces)) = placed {
    let pos = aligned_origin(&galley, rect);
    for (bytes, source) in &pieces {
        if let Some(source) = source {
            tint_piece(ui, &self.note_marks, pos, &galley, bytes, source);
        }
    }
}
                                                                    }
                                                                });
                                                            });
                                                    });
                                                }
                                        });
                                    });
                                    let body = egui::Rect::from_min_max(body_min, ui.min_rect().max);
                                    paint_table_grid(ui, under, body, &row_heights, 1, line, lines_only);
                                });
                            });
                        });
            }
            // egui_extras' `heterogeneous_rows` adds one item spacing after the
            // last row when it skips that row and none when it lays it out, so
            // the table took 3 pt more whenever its last row was off screen and
            // the block after it moved with the scroll position. Allocate what
            // the laid-out table takes (devlog 139).
            let mut table_rect = table_ui.min_rect();
            if !last_row_laid_out.get() && !table_rows.is_empty() {
                table_rect.max.y -= ui.spacing().item_spacing.y;
            }
            if table_bound > column {
                cache.note_wide_block(ui, table_rect);
                let x = ui.cursor().left();
                table_rect.min.x = x;
                table_rect.max.x = x + column;
            }
            ui.advance_cursor_after_rect(table_rect);
            if let Some((key, _)) = row_record.borrow().as_ref() {
                self.record_wide_block(cache, *key);
            }
            if let (Some(source_id), Some((key, mut rows))) =
                (self.source_id, row_record.into_inner())
            {
                rows.bottom = content_relative_y(
                    table_rect.bottom(),
                    self.render_origin_y,
                    self.slice_start_y,
                );
                layout_cache(cache, &source_id, self.place_pass)
                    .block_rows
                    .entry(key)
                    .or_insert(rows);
            }
            if let Some(measured) = measurements {
                ui.data_mut(|data| data.insert_temp(measurements_id, measured));
            }
            self.is_table = false;
            if events.peek().is_none() {
                self.line.should_end_newline_forced = false;
            }

            self.line.try_insert_end(ui);
        }
    }

    fn event(
        &mut self,
        ui: &mut Ui,
        event: pulldown_cmark::Event,
        src_span: Range<usize>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if std::mem::take(&mut self.after_display_math) {
            match event {
                pulldown_cmark::Event::SoftBreak => {
                    self.after_display_math = true;
                    return;
                }
                pulldown_cmark::Event::End(_) => {}
                _ => ui.end_row(),
            }
        }
        match event {
            pulldown_cmark::Event::Start(tag) => {
                let rtl = matches!(
                    tag,
                    pulldown_cmark::Tag::Paragraph | pulldown_cmark::Tag::Heading { .. }
                ) && cache.is_rtl_block(src_span.start);
                let is_heading = matches!(tag, pulldown_cmark::Tag::Heading { .. });
                // A right-to-left item's lead text ends at its first nested
                // block; the opening paragraph of a loose item is the lead.
                let opens_lead = matches!(tag, pulldown_cmark::Tag::Paragraph)
                    && self
                        .rtl_paragraph
                        .as_ref()
                        .is_some_and(|block| block.texts.is_empty() && block.links.is_empty());
                if self.rtl_item.is_some() && !is_inline_tag(&tag) && !opens_lead {
                    self.finish_rtl_item(ui, cache, options, max_width);
                }
                self.next_item_rtl =
                    matches!(tag, pulldown_cmark::Tag::Item) && cache.is_rtl_block(src_span.start);
                // A block ends the text whose rows are being recorded: an
                // item's lead text stops at its first nested block (devlog
                // 168). A paragraph holds no block, so it is never cut.
                if !is_inline_tag(&tag) {
                    self.finish_paragraph_rows(cache, Some(src_span.start));
                }
                let item = matches!(tag, pulldown_cmark::Tag::Item);
                let paragraph = matches!(tag, pulldown_cmark::Tag::Paragraph) || item;
                // A definition's number leads back to a reference (devlog
                // 177); `start_tag` draws it without the cache at hand.
                let back_label = match &tag {
                    pulldown_cmark::Tag::FootnoteDefinition(label)
                        if cache.footnotes().references.contains_key(label.as_ref()) =>
                    {
                        Some(label.to_string())
                    }
                    _ => None,
                };
                self.footnote_back = back_label.as_ref().map(|_| false);
                // A Markdown link would replace one an inline `<a>` left open.
                if matches!(tag, pulldown_cmark::Tag::Link { .. }) {
                    self.close_html_link(ui, cache, options);
                }
                if matches!(tag, pulldown_cmark::Tag::FootnoteDefinition(_)) {
                    if cache.footnotes().apart == Some(src_span.start) {
                        self.line.try_insert_start(ui);
                        footnote_rule(ui, self.line.can_insert_end());
                        // Nor does a slice begin with the footnote now.
                        self.line.should_not_start_newline_forced = false;
                    }
                }
                self.start_tag(ui, tag, src_span.clone(), options);
                if let (Some(label), Some(true)) = (back_label, self.footnote_back.take()) {
                    cache.follow_footnote_back(&label);
                }
                // A paragraph of prose, or a list item's lead text, records
                // its wrapped rows once per layout (devlogs 167, 168), like a
                // code block's lines; right to left from its galley (devlog
                // 172), the lead paragraph of a right-to-left item too.
                if paragraph && !self.is_table {
                    let recorded = self.source_id.is_some_and(|source_id| {
                        layout_cache(cache, &source_id, self.place_pass)
                            .block_rows
                            .contains_key(&src_span.start)
                    });
                    if self.source_id.is_some() && !recorded {
                        self.paragraph_rows = Some(ParagraphRows {
                            start: src_span.start,
                            end: src_span.end,
                            rows: Vec::new(),
                            bottom: f32::NEG_INFINITY,
                            nested: self.list.depth() > usize::from(item),
                        });
                    }
                }
                if rtl {
                    if is_heading {
                        self.current_heading_rtl = true;
                    } else {
                        self.rtl_paragraph = Some(RtlBlock::default());
                    }
                }
            }
            pulldown_cmark::Event::End(tag) => {
                self.end_tag(ui, tag, cache, options, max_width);
                self.record_wide_block(cache, src_span.start);
            }
            pulldown_cmark::Event::Text(text) => {
                // Inside a frontmatter block the text is metadata, not prose:
                // collect it and paint the whole block at TagEnd instead.
                if let Some(buffer) = self.frontmatter.as_mut() {
                    buffer.push_str(&text);
                } else {
                    self.glue.clear();
                    self.glue.push_str(cache.glue_after(src_span.start));
                    self.event_text_with_highlights(text, &src_span, cache, ui, options);
                }
            }
            pulldown_cmark::Event::Code(text) => {
                self.glue.clear();
                self.glue.push_str(cache.glue_after(src_span.start));
                // A bare local Markdown filename is often written as inline code.
                // Preserve the code styling, but give an exact registered path the
                // same click behavior as its plain-text counterpart.
                let auto_link = self
                    .link
                    .is_none()
                    .then(|| registered_exact_auto_link(&text, cache.link_hooks()))
                    .flatten();
                self.text_style.code = true;
                let segments = inline_code_wrap_segments(&text);
                let wrap = segments.len() > 1;
                // For non-wrapped inline code, derive an interior span (strip equal
                // backticks on each side) so search highlights line up with the visible
                // code text. Wrapped (>56 char) code skips highlighting in v1.
                let interior_span = if !wrap && src_span.len() >= text.len() {
                    let delim_total = src_span.len() - text.len();
                    // None around `<kbd>`'s words.
                    if delim_total % 2 == 0 {
                        let bt = delim_total / 2;
                        Some((src_span.start + bt)..(src_span.end - bt))
                    } else {
                        None
                    }
                } else {
                    None
                };
                for segment in segments {
                    if let Some(destination) = auto_link.as_ref() {
                        self.link = Some(crate::Link {
                            destination: destination.clone(),
                            text: Vec::new(),
                        });
                    }
                    if let Some(ref span) = interior_span {
                        // Inline code stays source-literal while retaining byte-range highlights.
                        self.event_literal_text_with_highlights(
                            segment.into(),
                            span,
                            cache,
                            ui,
                            options,
                        );
                    } else {
                        self.event_text(segment.into(), ui, options);
                    }
                    if auto_link.is_some() {
                        if let Some(link) = self.link.take() {
                            if self.rtl_paragraph.is_some() {
                                self.finish_link(link, ui, cache, options);
                            } else {
                                self.finish_link(link, ui, cache, options);
                            }
                        }
                    }
                    if wrap {
                        ui.end_row();
                    }
                }
                self.text_style.code = false;
            }
            pulldown_cmark::Event::InlineHtml(text) => {
                self.inline_html(text, ui, cache, options);
            }

            pulldown_cmark::Event::Html(text) => {
                // Always accumulate HTML blocks for table detection
                self.html_block.push_str(&text);
            }
            pulldown_cmark::Event::FootnoteReference(footnote) => {
                // A reference leads to its definition and shows its text on
                // hover (devlog 177).
                let footnotes = cache.footnotes();
                let definition = footnotes.definitions.get(footnote.as_ref());
                let response = footnote_reference(ui, &footnote, definition.is_some());
                egui_commonmark_backend_extended::elements::paint_focus_ring(ui, &response);
                if let Some(definition) = definition {
                    let beside = cache.footnote_beside(src_span.start);
                    if beside.is_some() && response.hovered() {
                        cache.hover_footnote(src_span.start);
                    }
                    if beside == Some(true) || beside.is_some() && response.hovered() {
                        cache.note_lit_footnote(ui, response.rect);
                        ui.painter().rect_filled(
                            response.rect.expand2(egui::vec2(1.0, 0.0)),
                            3.0,
                            ui.visuals().hyperlink_color.gamma_multiply(0.3),
                        );
                    }
                    let response = if beside.is_some() {
                        response
                    } else {
                        response.on_hover_ui(|ui| {
                            ui.set_max_width(FOOTNOTE_PREVIEW_WIDTH);
                            ui.label(&definition.preview);
                        })
                    };
                    if response.clicked() {
                        cache.follow_footnote_reference(&footnote, src_span.start);
                    }
                }
            }
            pulldown_cmark::Event::SoftBreak => {
                if let Some(block) = self.rtl_paragraph.as_mut() {
                    block.push_text(egui::RichText::new(" "), None);
                } else {
                    // A space in the text's own style (issue #369). A bare
                    // `ui.label(" ")` had egui's style, without the body line
                    // height: with a font taller than that line height it
                    // stretched the row, and the next label, which starts its
                    // first row at the row's height, sat lower. Its source is
                    // the break's one byte, so rows and highlights map as
                    // for any text.
                    self.event_text_with_highlights(" ".into(), &src_span, cache, ui, options);
                }
            }
            pulldown_cmark::Event::HardBreak => {
                if let Some(block) = self.rtl_paragraph.as_mut() {
                    block.push_text(egui::RichText::new("\n"), None);
                } else {
                    newline(ui)
                }
            }
            pulldown_cmark::Event::Rule => {
                self.line.try_insert_start(ui);
                rule(ui, self.line.can_insert_end());
            }
            pulldown_cmark::Event::TaskListMarker(mut checkbox) => {
                let rtl_lead = self
                    .rtl_item
                    .is_some()
                    .then_some(())
                    .and(self.rtl_paragraph.as_mut())
                    .filter(|block| {
                        block.texts.is_empty() && block.links.is_empty() && block.task.is_none()
                    });
                if let Some(block) = rtl_lead {
                    block.task = Some((checkbox, src_span));
                } else if !options.mutable
                    && self
                        .list
                        .mark_task(checkbox, options.clickable_tasks.then_some(src_span.start))
                {
                    // Drawn in the bullet's place with the item's first text.
                } else if options.mutable {
                    if ui
                        .add(egui::Checkbox::without_text(&mut checkbox))
                        .clicked()
                    {
                        self.checkbox_events.push(CheckboxClickEvent {
                            checked: checkbox,
                            span: src_span,
                        });
                    }
                } else {
                    let response = ui.add(ImmutableCheckbox::without_text(&mut checkbox));
                    let mut rect = response.rect;
                    rect.set_width(ui.spacing().icon_width);
                    let rect = egui::Rect::from_center_size(
                        rect.center(),
                        egui::Vec2::splat(rect.width()),
                    );
                    if options.clickable_tasks
                        && task_box_clicked(ui, rect, src_span.start, checkbox)
                    {
                        cache.click_task(src_span.start);
                    }
                }
            }
            pulldown_cmark::Event::InlineMath(tex) => {
                if self.text_style.heading.is_some() && self.current_heading_rtl {
                    // Placed inside the heading's galley at its end.
                    let in_link = self.link.as_ref().map(|link| link.text.len());
                    self.link_has_math |= in_link.is_some();
                    self.current_heading_math.push(RtlMath {
                        texts: self.current_heading_rich_texts.len(),
                        links: self.current_heading_links.len(),
                        latex: tex.to_string(),
                        image: None,
                        in_link,
                    });
                } else if let Some(block) = self.rtl_paragraph.as_mut() {
                    // Placed inside the block's galley (`render_rtl_block`);
                    // inside a link, among the link's text (devlog 144).
                    let in_link = self.link.as_ref().map(|link| link.text.len());
                    self.link_has_math |= in_link.is_some();
                    block.math.push(RtlMath {
                        texts: block.texts.len(),
                        links: block.links.len(),
                        latex: tex.to_string(),
                        image: None,
                        in_link,
                    });
                } else {
                    #[cfg(feature = "math")]
                    {
                        crate::render_math(ui, cache, &tex, true, options);
                    }
                    #[cfg(not(feature = "math"))]
                    if let Some(math_fn) = options.math_fn {
                        math_fn(ui, &tex, true);
                    }
                }
            }
            pulldown_cmark::Event::DisplayMath(tex) => {
                // Display math (`$$…$$`) is a block: force it onto its own line
                // even when the source keeps it in the same paragraph as the
                // preceding text (`obeys\n$$…$$`). Without the breaks it flows to
                // the right of that text and, being taller than a line, gets
                // pushed down by the row's bottom-alignment.
                if ui.cursor().left() > ui.max_rect().left() + 0.5 {
                    ui.end_row();
                }
                #[cfg(feature = "math")]
                {
                    crate::render_math(ui, cache, &tex, false, options);
                }
                #[cfg(not(feature = "math"))]
                if let Some(math_fn) = options.math_fn {
                    math_fn(ui, &tex, false);
                }
                // What follows in the paragraph starts a row of its own; the
                // paragraph's end does already.
                self.after_display_math = true;
            }
        }
    }

    fn event_text(&mut self, text: CowStr, ui: &mut Ui, options: &CommonMarkOptions) {
        self.emit_text(text, None, None, HighlightKind::None, "", ui, options);
    }

    /// How a text label about to be added to `ui`'s current row is aligned
    /// vertically: top in a row an inline image made taller than the text, so
    /// the words after the image stay on the line of the words before it and
    /// of links, else the ui's own (devlog 150). egui lays a label out in the
    /// row's height so far, and the words before the image saw a one-line row.
    /// A row that a formula made taller keeps the ui's alignment, which the
    /// formula's baseline is placed for.
    fn inline_text_valign(&self, ui: &Ui) -> egui::Align {
        if self.tall_image_row == Some((ui.scope_id(), ui.cursor().top())) {
            egui::Align::TOP
        } else {
            ui.text_valign()
        }
    }

    /// Where body text on `ui`'s current row stands.
    fn body_row(&self, ui: &Ui, options: &CommonMarkOptions) -> BodyRow {
        BodyRow {
            size: egui::TextStyle::Body.resolve(ui.style()).size,
            line_height: body_line_height(ui, options),
            valign: self.inline_text_valign(ui),
        }
    }

    /// The alignment of a label about to be added: a subscript stands at the
    /// row's bottom.
    fn piece_valign(&self, ui: &Ui) -> egui::Align {
        if self.text_style.script == Some(Script::Sub) {
            egui::Align::BOTTOM
        } else {
            self.inline_text_valign(ui)
        }
    }

    /// Render text while optionally retaining a different raw spelling for heading identity.
    fn emit_text(
        &mut self,
        text: CowStr,
        raw_heading_text: Option<&str>,
        source: Option<Range<usize>>,
        hl: HighlightKind,
        glue: &str,
        ui: &mut Ui,
        options: &CommonMarkOptions,
    ) {
        let bg = hl.background_color(ui);
        let mut rich_text = if bg.is_some() && self.text_style.code {
            // egui's RichText renderer overrides `background_color` with the theme's
            // `code_bg_color` whenever `.code()` is set (widget_text.rs:421). To make
            // our search highlight visible inside inline code, build the RichText
            // manually with a monospace font instead of calling `.code()` — that gives
            // the visual effect of code (monospace + slightly larger weight) while
            // letting our background_color survive.
            let mut t = egui::RichText::new(text.as_ref()).text_style(egui::TextStyle::Monospace);
            if self.text_style.strong {
                t = t.strong();
            }
            if self.text_style.emphasis {
                t = t.italics();
            }
            if self.text_style.strikethrough {
                t = t.strikethrough();
            }
            if self.text_style.quote {
                t = t.weak();
            }
            self.text_style.with_code_color(t, options)
        } else {
            self.text_style.to_richtext_with_options(ui, &text, options)
        };
        if let Some(bg) = bg {
            rich_text = rich_text.background_color(bg);
        }
        if let Some(image) = &mut self.image {
            image.alt_text.push(rich_text);
        } else if let Some(block) = &mut self.code_block {
            // Code blocks render via syntect after end_tag; highlight inside code
            // blocks is a v2 feature (would need syntect integration). Just collect text.
            block.content.push_str(&text);
        } else if let Some(link) = &mut self.link {
            link.text.push(rich_text);
        } else if self.text_style.heading.is_some() {
            self.current_heading_text
                .push_str(raw_heading_text.unwrap_or(&text));
            // Accumulate RichText - will render all at once in end_tag(Heading)
            self.current_heading_rich_texts.push(rich_text);
        } else if let Some(block) = self.rtl_paragraph.as_mut() {
            // Drawn as one right-aligned galley at TagEnd::Paragraph.
            block.push_text(rich_text, source);
        } else if self.is_table {
            // A cell's row wraps like prose (`inline_text_valign`).
            let mut job = egui::text::LayoutJob::default();
            rich_text.append_to(
                &mut job,
                ui.style(),
                egui::FontSelection::Default,
                self.piece_valign(ui),
            );
            let gap = code_gap(&mut self.cell_code, self.text_style.code);
            // At a row's end there is nothing to keep apart; a space that does
            // not fit would start the next row.
            if gap > 0.0
                && ui.cursor().left() > ui.max_rect().left() + 0.5
                && ui.available_size_before_wrap().x > gap
            {
                ui.add_space(gap);
            }
            // Wraps: the cell's ui sets that wrap mode.
            // Its row height was measured without glue.
            let (response, pos, galley) =
                add_prose_label(ui, job, None, self.body_row(ui, options));
            tint_notes(ui, &self.note_marks, pos, &galley, source.as_ref());
            note_text_click(ui, &response, pos, &galley, source);
        } else {
            // The item's first text decides where its deferred marker paints:
            // mirror exactly the job `ui.label` is about to build (same format,
            // same valign) so the marker's reference galley matches the real
            // layout, and flush with no widget in between.
            let mut job = egui::text::LayoutJob::default();
            rich_text.clone().append_to(
                &mut job,
                ui.style(),
                egui::FontSelection::Default,
                self.piece_valign(ui),
            );
            let format = job.sections.first().map(|section| section.format.clone());
            // A click on its checkbox is passed on at the item's end.
            self.list.flush_pending_markers(ui, format);
            // Pin the wrap width to the reading column explicitly instead of
            // trusting the ambient ui width: prose may never overflow the
            // column, whatever ui state the bootstrap/slice passes hand down.
            job.wrap.max_width = options.max_width(ui).min(ui.available_width());
            let (response, galley_pos, galley) =
                add_prose_label(ui, job, Some(glue), self.body_row(ui, options));
            tint_notes(ui, &self.note_marks, galley_pos, &galley, source.as_ref());
            note_text_click(ui, &response, galley_pos, &galley, source.clone());
            if let (Some(rows), Some(source)) = (self.paragraph_rows.as_mut(), source) {
                rows.add_label(galley_pos, &galley, &source);
            }
        }
    }

    /// Render source-literal text while preserving fine-grained search highlighting.
    fn event_literal_text_with_highlights(
        &mut self,
        text: CowStr,
        span: &Range<usize>,
        cache: &mut CommonMarkCache,
        ui: &mut Ui,
        options: &CommonMarkOptions,
    ) {
        // Emit borrowed slices directly; record captured active Y after cache borrows end.
        let mut active_y = None;
        let glue = std::mem::take(&mut self.glue);
        visit_highlight_segments(
            &text,
            span,
            cache.search_ranges(),
            cache.active_search_range(),
            |segment_text, hl| {
                if hl == HighlightKind::Active {
                    active_y = Some(ui.cursor().top());
                }
                let source = piece_span(&text, segment_text, span);
                let glue = glue_after_piece(&text, segment_text, &glue);
                self.emit_text(segment_text.into(), None, source, hl, glue, ui, options);
            },
        );
        self.glue = glue;
        if let (Some(y), false) = (active_y, self.place_pass) {
            record_active_search_content_y(cache, y, self.render_origin_y, self.slice_start_y);
        }
    }

    /// Expand eligible emoji shortcodes, then preserve source-based search semantics.
    /// Draw a finished link, or, inside a heading, keep it for the heading's
    /// single inline render in `end_tag(Heading)`.
    /// Draw the collected lead text of an open right-to-left list item, if any.
    fn finish_rtl_item(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        let Some((kind, depth)) = self.rtl_item.take() else {
            return;
        };
        let block = self.rtl_paragraph.take().unwrap_or_default();
        let span = block.task.as_ref().map(|(_, span)| span.clone());
        let (toggled, placed) = render_rtl_item(
            ui,
            cache,
            block,
            &kind,
            depth,
            self.column_right,
            max_width,
            options,
        );
        self.add_rtl_rows(placed);
        if let (Some(checked), Some(span)) = (toggled, span) {
            self.checkbox_events
                .push(CheckboxClickEvent { checked, span });
        }
    }

    fn finish_link(
        &mut self,
        link: crate::Link,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) {
        if self.text_style.heading.is_some() {
            self.current_heading_links
                .push((self.current_heading_rich_texts.len(), link));
        } else if let Some(block) = self.rtl_paragraph.as_mut() {
            block.links.push((block.texts.len(), link));
        } else {
            let glue = (!self.is_table).then_some(self.glue.as_str());
            link.end_before(ui, cache, glue, Some(self.body_row(ui, options)));
        }
    }

    fn event_text_with_highlights(
        &mut self,
        text: CowStr,
        span: &Range<usize>,
        cache: &mut CommonMarkCache,
        ui: &mut Ui,
        options: &CommonMarkOptions,
    ) {
        if self.code_block.is_some() {
            if let Some(lines) = self.code_lines.as_mut() {
                lines.add_text(&text, span);
            }
        }
        // Existing Markdown links already own their text, while headings and
        // image alt text have specialized accumulation semantics. Auto-link
        // only ordinary visible prose whose bytes map exactly to source.
        if self.link.is_none()
            && self.image.is_none()
            && self.code_block.is_none()
            && text.len() == span.len()
        {
            let mut links = registered_auto_link_ranges(&text, cache.link_hooks());
            links.extend(bare_url_ranges(&text));
            links.extend(email_autolink_ranges(&text));
            let links = dedupe_link_ranges(links);
            if !links.is_empty() {
                let mut cursor = 0;
                let glue = std::mem::take(&mut self.glue);
                for (range, destination) in links {
                    if cursor < range.start {
                        self.event_text_segment_with_highlights(
                            (&text[cursor..range.start]).into(),
                            &(span.start + cursor..span.start + range.start),
                            cache,
                            ui,
                            options,
                        );
                    }

                    let rest = &text[range.end..];
                    self.glue = if rest.is_empty() {
                        glue.clone()
                    } else {
                        leading_run(rest).to_owned()
                    };
                    self.link = Some(crate::Link {
                        destination,
                        text: Vec::new(),
                    });
                    self.event_text_segment_with_highlights(
                        (&text[range.clone()]).into(),
                        &(span.start + range.start..span.start + range.end),
                        cache,
                        ui,
                        options,
                    );
                    if let Some(link) = self.link.take() {
                        self.finish_link(link, ui, cache, options);
                    }
                    cursor = range.end;
                    self.glue.clear();
                }
                self.glue = glue;
                if cursor < text.len() {
                    self.event_text_segment_with_highlights(
                        (&text[cursor..]).into(),
                        &(span.start + cursor..span.end),
                        cache,
                        ui,
                        options,
                    );
                }
                return;
            }
        }

        self.event_text_segment_with_highlights(text, span, cache, ui, options);
    }

    /// Expand emoji shortcodes and apply source-based highlights to one plain
    /// or auto-linked visible text segment.
    fn event_text_segment_with_highlights(
        &mut self,
        text: CowStr,
        span: &Range<usize>,
        cache: &mut CommonMarkCache,
        ui: &mut Ui,
        options: &CommonMarkOptions,
    ) {
        if !emoji_expansion_is_eligible(self.image.is_some(), self.code_block.is_some()) {
            self.event_text(text, ui, options);
            return;
        }

        // Emit borrowed source slices and static emoji strings directly.
        let mut active_y = None;
        let glue = std::mem::take(&mut self.glue);
        visit_emoji_text_segments(&text, span, |segment| {
            let glue = if segment.source_range.end == span.end {
                glue.as_str()
            } else {
                ""
            };
            if segment.replaced {
                // Replacement glyphs are indivisible, but overlap uses raw source range.
                let hl = highlight_for_source_span(
                    &segment.source_range,
                    cache.search_ranges(),
                    cache.active_search_range(),
                );
                if hl == HighlightKind::Active {
                    active_y = Some(ui.cursor().top());
                }
                self.emit_text(
                    segment.rendered.into(),
                    Some(segment.raw),
                    Some(segment.source_range.clone()),
                    hl,
                    glue,
                    ui,
                    options,
                );
                return;
            }

            // Plain source-preserving segments retain exact highlight splitting.
            visit_highlight_segments(
                segment.rendered,
                &segment.source_range,
                cache.search_ranges(),
                cache.active_search_range(),
                |segment_text, hl| {
                    if hl == HighlightKind::Active {
                        active_y = Some(ui.cursor().top());
                    }
                    let source = piece_span(segment.rendered, segment_text, &segment.source_range);
                    let glue = glue_after_piece(segment.rendered, segment_text, glue);
                    self.emit_text(segment_text.into(), None, source, hl, glue, ui, options);
                },
            );
        });
        self.glue = glue;
        if let (Some(y), false) = (active_y, self.place_pass) {
            record_active_search_content_y(cache, y, self.render_origin_y, self.slice_start_y);
        }
    }

    fn start_tag(
        &mut self,
        ui: &mut Ui,
        tag: pulldown_cmark::Tag,
        source: Range<usize>,
        options: &CommonMarkOptions,
    ) {
        let source_start = source.start;
        // A footnote definition's later blocks are laid out on rows of their
        // own: its first paragraph sits on the number's row with the newline
        // rules off, and they stayed off for the whole definition, so every
        // later paragraph and quoted line ran on in that row (devlog 138).
        if self.in_footnote
            && self.footnote_lead_done
            && !self.line.should_start_newline
            && !self.list.is_inside_a_list()
            && matches!(
                tag,
                pulldown_cmark::Tag::Paragraph
                    | pulldown_cmark::Tag::Heading { .. }
                    | pulldown_cmark::Tag::BlockQuote(_)
                    | pulldown_cmark::Tag::CodeBlock(_)
                    | pulldown_cmark::Tag::List(_)
                    | pulldown_cmark::Tag::Table(_)
                    | pulldown_cmark::Tag::HtmlBlock
            )
        {
            self.line.should_start_newline = true;
            self.line.should_end_newline = true;
            // End the first paragraph's row, as its closing newline would.
            newline(ui);
        }
        match tag {
            pulldown_cmark::Tag::Paragraph => {
                // An item's content is one wrapping row and lists turn the
                // paragraph newlines off, so a paragraph that follows other
                // content in the item (its first paragraph, a nested list)
                // would continue that row. End it and leave the blank row two
                // top-level paragraphs get: the closing and the opening
                // newline (devlog 133). An item's first paragraph, and one
                // after a code block (which ends its own row), start at the
                // flow's left edge and need nothing.
                if self.list.is_inside_a_list() && ui.cursor().left() > ui.max_rect().left() + 0.5 {
                    newline(ui);
                    newline(ui);
                }
                self.line.try_insert_start(ui);
            }
            pulldown_cmark::Tag::Heading { level, .. } => {
                self.current_heading_lead = heading_lead(source_start);
                // End current row to ensure heading starts at left edge
                ui.end_row();
                // Record position BEFORE spacing for scroll navigation
                self.current_heading_y = Some(ui.cursor().top());
                self.current_heading_source_start = Some(source_start);
                self.current_heading_text.clear();
                // Add extra spacing above headings if configured
                heading_start_spacing(ui, &options.typography);
                self.text_style.heading = Some(match level {
                    HeadingLevel::H1 => 0,
                    HeadingLevel::H2 => 1,
                    HeadingLevel::H3 => 2,
                    HeadingLevel::H4 => 3,
                    HeadingLevel::H5 => 4,
                    HeadingLevel::H6 => 5,
                });
            }

            // deliberately not using the built in alerts from pulldown-cmark as
            // the markdown itself cannot be localized :( e.g: [!TIP]
            pulldown_cmark::Tag::BlockQuote(_) => {
                // As for a code block, below: under the item's text.
                if self.list.is_inside_a_list() {
                    ui.end_row();
                }
                self.is_blockquote = true;
            }
            pulldown_cmark::Tag::CodeBlock(c) => {
                // List items render in one horizontal_wrapped row; end it before a block widget.
                if self.list.is_inside_a_list() {
                    ui.end_row();
                }

                match c {
                    pulldown_cmark::CodeBlockKind::Fenced(lang) => {
                        self.code_block = Some(crate::CodeBlock {
                            lang: Some(lang.to_string()),
                            content: "".to_string(),
                        });
                    }
                    pulldown_cmark::CodeBlockKind::Indented => {
                        self.code_block = Some(crate::CodeBlock {
                            lang: None,
                            content: "".to_string(),
                        });
                    }
                }
                self.code_lines = Some(CodeLines {
                    start: source_start,
                    end: source.end,
                    lines: Vec::new(),
                    line_open: false,
                });
                self.line.try_insert_start(ui);
            }

            pulldown_cmark::Tag::List(point) => {
                if !self.list.is_inside_a_list() && self.line.can_insert_start() {
                    newline(ui);
                }

                if let Some(number) = point {
                    self.list.start_level_with_number(number);
                } else {
                    self.list.start_level_without_number();
                }
                self.line.should_start_newline = false;
                self.line.should_end_newline = false;
            }

            pulldown_cmark::Tag::Item => {
                self.is_list_item = true;
                let rtl = std::mem::take(&mut self.next_item_rtl);
                self.item_rtl.push(rtl);
                if let Some(kind) = self.list.start_item(ui, options, rtl) {
                    self.rtl_item = Some((kind, self.list.depth()));
                    self.rtl_paragraph = Some(RtlBlock::default());
                }
            }

            pulldown_cmark::Tag::FootnoteDefinition(note) => {
                self.in_footnote = true;
                self.footnote_lead_done = false;
                self.line.try_insert_start(ui);

                self.line.should_start_newline = false;
                self.line.should_end_newline = false;
                let linked = self.footnote_back.is_some();
                if footnote_number(ui, &note, linked).clicked() && linked {
                    self.footnote_back = Some(true);
                }
            }
            pulldown_cmark::Tag::Table(alignments) => {
                self.is_table = true;
                self.table_alignments = alignments;
            }
            pulldown_cmark::Tag::TableHead => {}
            pulldown_cmark::Tag::TableRow => {}
            pulldown_cmark::Tag::TableCell => {}
            pulldown_cmark::Tag::Emphasis => {
                self.text_style.emphasis = true;
            }
            pulldown_cmark::Tag::Strong => {
                self.text_style.strong = true;
            }
            pulldown_cmark::Tag::Strikethrough => {
                self.text_style.strikethrough = true;
            }
            pulldown_cmark::Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                let destination = match link_type {
                    pulldown_cmark::LinkType::WikiLink { .. } => {
                        crate::wikilink_destination(&dest_url)
                    }
                    _ => dest_url.to_string(),
                };
                self.link = Some(crate::Link {
                    destination,
                    text: Vec::new(),
                });
            }
            pulldown_cmark::Tag::Image { dest_url, .. } => {
                self.image = Some(crate::Image::new(&dest_url, options));
            }
            pulldown_cmark::Tag::HtmlBlock => {
                self.line.try_insert_start(ui);
            }
            pulldown_cmark::Tag::MetadataBlock(_) => {
                self.line.try_insert_start(ui);
                self.frontmatter = Some(String::new());
            }

            pulldown_cmark::Tag::DefinitionList => {
                self.line.try_insert_start(ui);
                self.def_list.is_first_item = true;
            }
            pulldown_cmark::Tag::DefinitionListTitle => {
                // we disable newline as the first title should not insert a newline
                // as we have already done that upon the DefinitionList Tag
                if !self.def_list.is_first_item {
                    self.line.try_insert_start(ui)
                } else {
                    self.def_list.is_first_item = false;
                }
            }
            pulldown_cmark::Tag::DefinitionListDefinition => {
                self.def_list.is_def_list_def = true;
            }
            // Not yet supported
            pulldown_cmark::Tag::Superscript => {
                self.text_style.script = Some(Script::Super);
            }
            pulldown_cmark::Tag::Subscript => {
                self.text_style.script = Some(Script::Sub);
            }
        }
    }

    fn end_tag(
        &mut self,
        ui: &mut Ui,
        tag: pulldown_cmark::TagEnd,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if !matches!(
            tag,
            pulldown_cmark::TagEnd::Emphasis
                | pulldown_cmark::TagEnd::Strong
                | pulldown_cmark::TagEnd::Strikethrough
                | pulldown_cmark::TagEnd::Superscript
                | pulldown_cmark::TagEnd::Subscript
                | pulldown_cmark::TagEnd::Link
                | pulldown_cmark::TagEnd::Image
        ) {
            self.close_html_link(ui, cache, options);
        }
        match tag {
            pulldown_cmark::TagEnd::Paragraph => {
                if self.rtl_item.is_some() {
                    self.finish_rtl_item(ui, cache, options, max_width);
                } else if let Some(block) = self.rtl_paragraph.take() {
                    // A paragraph after a right-to-left item's lead ends at
                    // the item text's edge, left of its marker (devlog 137).
                    let right = if self.item_rtl.last() == Some(&true) {
                        rtl_item_text_right(ui, options, self.column_right, self.list.depth())
                    } else {
                        self.column_right
                    };
                    let placed = render_rtl_block(ui, cache, block, right, max_width, options);
                    self.add_rtl_rows(placed);
                }
                self.finish_paragraph_rows(cache, None);
                self.line.try_insert_end(ui);
                // Add extra paragraph spacing if configured
                paragraph_end_spacing(ui, &options.typography);
                if self.in_footnote && !self.list.is_inside_a_list() {
                    self.footnote_lead_done = true;
                }
            }
            pulldown_cmark::TagEnd::Heading { .. } => {
                // The fold toggle's row (devlog 195): the heading font's
                // height, at the top of the heading's first row.
                let lead = std::mem::take(&mut self.current_heading_lead);
                let fold_row = self.fold_heading.is_some().then(|| {
                    let probe = self.text_style.to_richtext_with_options(ui, "x", options);
                    let height = ui.fonts_mut(|fonts| probe.font_height(fonts, ui.style()));
                    (ui.available_rect_before_wrap().top() + lead, height)
                });
                let mut fold_spot: Option<FoldSpot> = None;
                // Render all accumulated heading fragments at once, positioned at left edge
                if std::mem::take(&mut self.current_heading_rtl) {
                    let block = RtlBlock {
                        texts: std::mem::take(&mut self.current_heading_rich_texts),
                        links: std::mem::take(&mut self.current_heading_links),
                        math: std::mem::take(&mut self.current_heading_math),
                        ..RtlBlock::default()
                    };
                    let placed =
                        render_rtl_block(ui, cache, block, self.column_right, max_width, options);
                    if let (Some((galley, rect, _)), Some((_, height))) = (&placed, fold_row) {
                        // The galley's origin is its right edge.
                        let origin = rect.right_top();
                        let last = galley.rows.last().map(|row| row.rect());
                        fold_spot = Some(FoldSpot {
                            rtl: true,
                            lead_x: rect.right(),
                            top: rect.top(),
                            trail: last.map_or((rect.left(), rect.top()), |row| {
                                (origin.x + row.left(), origin.y + row.top())
                            }),
                            height,
                        });
                    }
                } else if !self.current_heading_rich_texts.is_empty()
                    || !self.current_heading_links.is_empty()
                {
                    let available = ui.available_rect_before_wrap();
                    let left_edge = ui.min_rect().left();
                    let heading_rect = egui::Rect::from_min_size(
                        egui::pos2(left_edge, available.top() + lead),
                        egui::vec2(
                            available.width() + (available.left() - left_edge),
                            available.height() - lead,
                        ),
                    );
                    let rich_texts = std::mem::take(&mut self.current_heading_rich_texts);
                    let links = std::mem::take(&mut self.current_heading_links);
                    // Its pieces have no source: a comment tints all of them.
                    let heading_noted = self.current_heading_source_start.and_then(|start| {
                        let end = start + self.current_heading_text.len();
                        let mark = self
                            .note_marks
                            .iter()
                            .find(|mark| mark.range.start <= end && mark.range.end > start)?;
                        Some(crate::NoteMark {
                            range: 0..usize::MAX,
                            changed: mark.changed,
                            active: mark.active,
                        })
                    });
                    // The heading's pieces in order, and the text of each, to
                    // keep a word with what follows it (devlog 243).
                    let mut pieces = Vec::with_capacity(rich_texts.len() + links.len());
                    let mut links = links.into_iter().peekable();
                    for (index, text) in rich_texts.into_iter().enumerate() {
                        while let Some((_, link)) = links.next_if(|(at, _)| *at <= index) {
                            pieces.push(HeadingPiece::Link(link));
                        }
                        pieces.push(HeadingPiece::Text(text));
                    }
                    pieces.extend(links.map(|(_, link)| HeadingPiece::Link(link)));
                    let glue: Vec<String> = pieces
                        .iter()
                        .skip(1)
                        .map(|piece| leading_run(piece.text()).to_owned())
                        .chain([String::new()])
                        .collect();
                    let style = self.text_style.clone();
                    let end =
                        ui.scope_builder(egui::UiBuilder::new().max_rect(heading_rect), |ui| {
                            // The line its links and code stand on.
                            let mut probe = egui::text::LayoutJob::default();
                            style.to_richtext_with_options(ui, "x", options).append_to(
                                &mut probe,
                                ui.style(),
                                egui::FontSelection::Default,
                                ui.text_valign(),
                            );
                            let line_height = probe.sections[0].format.line_height;
                            let row = BodyRow {
                                size: probe.sections[0].format.font_id.size,
                                line_height: line_height
                                    .unwrap_or_else(|| body_line_height(ui, options)),
                                valign: ui.text_valign(),
                            };
                            for (piece, glue) in pieces.into_iter().zip(&glue) {
                                let rt = match piece {
                                    HeadingPiece::Text(text) => text,
                                    HeadingPiece::Link(link) => {
                                        link.end_before(ui, cache, Some(glue), Some(row));
                                        continue;
                                    }
                                };
                                // Headings wrap at the reading column too, not
                                // the pane width (same pin as prose).
                                let mut job = egui::text::LayoutJob::default();
                                rt.append_to(
                                    &mut job,
                                    ui.style(),
                                    egui::FontSelection::Default,
                                    ui.text_valign(),
                                );
                                job.wrap.max_width = max_width.min(ui.available_width());
                                let (response, pos, galley) =
                                    add_prose_label(ui, job, Some(glue), row);
                                if let Some(mark) = &heading_noted {
                                    tint_notes(ui, std::slice::from_ref(mark), pos, &galley, None);
                                }
                                note_text_click(ui, &response, pos, &galley, None);
                            }
                            // The end of the heading's last row.
                            (ui.cursor().left(), ui.cursor().top())
                        });
                    if let Some((top, height)) = fold_row {
                        fold_spot = Some(FoldSpot {
                            rtl: false,
                            lead_x: left_edge,
                            top,
                            trail: end.inner,
                            height,
                        });
                    }
                }
                if let (Some((index, open)), Some(spot)) = (self.fold_heading, fold_spot) {
                    self.heading_fold_toggle(ui, cache, options, index, open, spot);
                }
                // Record under a source-stable key shared with the Outline parser.
                if let Some(y) = self.current_heading_y.take() {
                    if let Some(source_start) = self.current_heading_source_start.take() {
                        let key = egui_commonmark_backend_extended::misc::header_position_key(
                            source_start,
                        );
                        // `y` (== `ui.cursor().top()` at heading start) is a
                        // SCREEN-y coordinate. The click handler uses the
                        // cached value with `ScrollArea::vertical_scroll_offset(N)`,
                        // which interprets N as a CONTENT-y (where 0 is the
                        // top of the ScrollArea's content layout). Subtract the
                        // root render origin, which tracks the current scroll
                        // offset but stays stable across nested table, list,
                        // and blockquote UIs. This cancels out both the panel
                        // chrome and any active scroll offset. A viewport slice
                        // starts at `slice_start_y` rather than document y=0,
                        // so add that origin back before updating the cache.
                        //
                        // Empirical verification on Recent-Changes.md:
                        // - At scroll=0: title cursor=323, render origin=44
                        //   → content_y = 279
                        // - After click to scroll=273: cursor=50,
                        //   render origin=-229 → content_y = 279
                        // - Same heading, same content_y, regardless of scroll
                        //
                        // Previously stored `cur_offset + cursor.y` which gave
                        // 323 (off by 44 = panel chrome height), so scrolling
                        // to (323-50)=273 landed 44 px past the heading.
                        let content_y =
                            content_relative_y(y, self.render_origin_y, self.slice_start_y);
                        // Always refresh with current layout, not first-paint
                        // value. First-paint pinning produced increasing
                        // overshoot for deeper headers — the first frame
                        // renders before async font fallbacks (Noto) finish
                        // loading; once fonts settle, line widths shrink/grow
                        // by a few px per line, and the cumulative drift
                        // moves every heading's true y by an amount that
                        // scales linearly with its depth in the doc. The
                        // pinned cache then sends outline-clicks to the
                        // stale (under-shot) position. Updating each paint
                        // keeps the click target in sync with the current
                        // rendered layout.
                        if !self.place_pass {
                            cache.record_header_content_y(&key, content_y);
                        }
                    }
                }
                self.current_heading_source_start = None;
                self.current_heading_text.clear();
                // Add extra spacing below headings if configured
                heading_end_spacing(ui, &options.typography);
                self.line.try_insert_end(ui);
                self.text_style.heading = None;
            }
            pulldown_cmark::TagEnd::BlockQuote(_) => {}
            pulldown_cmark::TagEnd::CodeBlock => {
                self.end_code_block(ui, cache, options, max_width);

                // Keep any following list-item text below the completed block widget.
                if self.list.is_inside_a_list() {
                    ui.end_row();
                }
            }

            pulldown_cmark::TagEnd::List(_) => {
                if self.list.is_last_level() {
                    self.line.should_start_newline = true;
                    self.line.should_end_newline = true;
                }

                self.list.end_level(ui, self.line.can_insert_end());

                if !self.list.is_inside_a_list() {
                    // Reset all the state and make it ready for the next list that occurs
                    self.list = List::default();
                }
            }
            pulldown_cmark::TagEnd::Item => {
                // A tight item's lead text that ran to the item's end;
                // right to left, its galley is drawn first (devlog 172).
                self.finish_rtl_item(ui, cache, options, max_width);
                self.finish_paragraph_rows(cache, None);
                self.item_rtl.pop();
                // The item is over without ever painting text — a code block,
                // nested list or math block came first, say — so align its
                // deferred marker with whatever line the content produced
                // rather than leaving the reserved slot empty.
                self.list.flush_pending_markers(ui, None);
                if let Some(source) = self.list.take_clicked_task() {
                    cache.click_task(source);
                }
            }
            pulldown_cmark::TagEnd::FootnoteDefinition => {
                self.in_footnote = false;
                // A later block got the newline rules back and ended its
                // own row; end it only once.
                let row_ended = self.line.should_end_newline;
                self.line.should_start_newline = true;
                self.line.should_end_newline = true;
                if !row_ended {
                    self.line.try_insert_end(ui);
                }
            }
            // `table()` takes a table's events, this end included, on every
            // path that lays a table out; were one to reach `event()` again,
            // table mode ends here instead of lasting to the end of the
            // document (devlog 229). No path reaches it now.
            pulldown_cmark::TagEnd::Table => {
                self.is_table = false;
            }
            pulldown_cmark::TagEnd::TableHead => {}
            pulldown_cmark::TagEnd::TableRow => {}
            pulldown_cmark::TagEnd::TableCell => {
                // Ensure space between cells
                ui.label("  ");
            }
            pulldown_cmark::TagEnd::Emphasis => {
                self.text_style.emphasis = false;
            }
            pulldown_cmark::TagEnd::Strong => {
                self.text_style.strong = false;
            }
            pulldown_cmark::TagEnd::Strikethrough => {
                self.text_style.strikethrough = false;
            }
            pulldown_cmark::TagEnd::Link => {
                let has_math = std::mem::take(&mut self.link_has_math);
                if let Some(link) = self.link.take() {
                    // A linked image has already rendered its image widget and
                    // leaves no text in the surrounding Link. Rendering an
                    // empty Label here resets egui's wrapped-row cursor to the
                    // row start, so the next inline image is painted on top of
                    // the previous one. Empty links have no visible widget to
                    // render; keep the cursor where the image left it. A link
                    // of nothing but a formula in a right-to-left block still
                    // holds the formula (devlog 144).
                    if !link.text.is_empty() || has_math {
                        self.finish_link(link, ui, cache, options);
                    }
                }
            }
            pulldown_cmark::TagEnd::Image => {
                if let Some(image) = self.image.take() {
                    // In a right-to-left block the image is placed inside the
                    // block's galley, among its words (devlog 141).
                    // Inside a link it goes among the link's words (devlog
                    // 155). Its own click opens the image viewer, as in
                    // left-to-right text; a link holding nothing but the
                    // image is dropped there too, and the image laid out where
                    // the link was.
                    let in_link = self.link.as_ref().map(|link| link.text.len());
                    if self.text_style.heading.is_some() && self.current_heading_rtl {
                        self.current_heading_math.push(RtlMath {
                            texts: self.current_heading_rich_texts.len(),
                            links: self.current_heading_links.len(),
                            latex: String::new(),
                            image: Some(image),
                            in_link,
                        });
                    } else if let Some(block) = self.rtl_paragraph.as_mut() {
                        block.math.push(RtlMath {
                            texts: block.texts.len(),
                            links: block.links.len(),
                            latex: String::new(),
                            image: Some(image),
                            in_link,
                        });
                    } else {
                        // With room at the right only, there are notes: they
                        // stay by their lines, and a click enlarges it.
                        let wide = if options.wide[0] > 0.0 {
                            self.wide_here(ui, options, max_width)
                        } else {
                            0.0
                        };
                        image.end_wide(ui, cache, options, wide);
                        // egui grows a row only downward: the words before
                        // a taller image keep the row's top, and the words
                        // after it go there too (devlog 150).
                        let row = ui.cursor();
                        if row.height() > body_line_height(ui, options) + 0.5 {
                            self.tall_image_row = Some((ui.scope_id(), row.top()));
                        }
                    }
                }
            }
            pulldown_cmark::TagEnd::HtmlBlock => {
                if !self.html_block.is_empty() {
                    let html = std::mem::take(&mut self.html_block);
                    self.render_html_text(ui, cache, html, options, max_width, false);
                }
            }

            pulldown_cmark::TagEnd::MetadataBlock(_) => {
                if let Some(raw) = self.frontmatter.take() {
                    render_frontmatter_table(ui, &raw, options, max_width);
                    self.line.try_insert_end(ui);
                }
            }

            pulldown_cmark::TagEnd::DefinitionList => self.line.try_insert_end(ui),
            pulldown_cmark::TagEnd::DefinitionListTitle
            | pulldown_cmark::TagEnd::DefinitionListDefinition => {}
            pulldown_cmark::TagEnd::Superscript | pulldown_cmark::TagEnd::Subscript => {
                self.text_style.script = None;
            }
        }
    }

    /// Store the closing paragraph's or item lead text's wrapped rows
    /// (devlogs 167, 168) when it has two or more: one row is a unit
    /// already. `end` is where the text ends when a block cuts it short
    /// (an item's nested list), else the paragraph's or item's own end.
    /// Record the rows of a right-to-left paragraph's or item's galley, as
    /// `emit_text` does a left-to-right label's (md-viewer devlog 172).
    ///
    /// Rows are found by counting each row's glyphs, one per character. With
    /// stock epaint 0.37, which has no bidi layout, a right-to-left galley
    /// has more glyphs than characters; its rows are then not recorded, and
    /// the block stays one unit, as before.
    fn add_rtl_rows(&mut self, placed: Option<RtlPlaced>) {
        let (Some(rows), Some((galley, rect, pieces))) = (self.paragraph_rows.as_mut(), placed)
        else {
            return;
        };
        let glyphs: usize = galley
            .rows
            .iter()
            .map(|row| row.char_count_including_newline().0)
            .sum();
        if glyphs != galley.text().chars().count() {
            self.paragraph_rows = None;
            return;
        }
        rows.add_rows(rect.top(), &galley, |byte| rtl_source_of(&pieces, byte));
    }

    fn finish_paragraph_rows(&mut self, cache: &mut CommonMarkCache, end: Option<usize>) {
        let (Some(mut rows), Some(source_id)) = (self.paragraph_rows.take(), self.source_id) else {
            return;
        };
        if let Some(end) = end {
            rows.end = rows.end.min(end);
            rows.rows.retain(|&(_, at)| at < end);
        }
        if rows.rows.len() < if rows.nested { 1 } else { 2 } {
            return;
        }
        let (origin, slice_start) = (self.render_origin_y, self.slice_start_y);
        let mut sources = Vec::with_capacity(rows.rows.len());
        for (index, &(_, at)) in rows.rows.iter().enumerate() {
            let next = rows.rows.get(index + 1).map_or(rows.end, |&(_, next)| next);
            sources.push(at..next.max(at));
        }
        layout_cache(cache, &source_id, self.place_pass)
            .block_rows
            .entry(rows.start)
            .or_insert_with(|| BlockRows {
                tops: rows
                    .rows
                    .iter()
                    .map(|&(top, _)| content_relative_y(top, origin, slice_start))
                    .collect(),
                sources,
                end: rows.end,
                bottom: content_relative_y(rows.bottom, origin, slice_start),
            });
    }

    /// Remember where the block just drawn is in the layout if it reached past
    /// the text. Once per layout, like split points.
    fn record_wide_block(&self, cache: &mut CommonMarkCache, start: usize) {
        let Some(rect) = cache.take_last_wide_block() else {
            return;
        };
        let Some(source_id) = self.source_id else {
            return;
        };
        let content_y = |y| content_relative_y(y, self.render_origin_y, self.slice_start_y);
        let place = WidePlace {
            top: content_y(rect.top()),
            bottom: content_y(rect.bottom()),
            right: rect.right() - self.column_right,
        };
        layout_cache(cache, &source_id, self.place_pass)
            .wide_blocks
            .entry(start)
            .or_insert(place);
    }

    /// How much wider than the text what comes next may be: only
    /// what starts a row of the page itself, not of a list or quote.
    fn wide_here(&self, ui: &Ui, options: &CommonMarkOptions, max_width: f32) -> f32 {
        let left = self.column_right - max_width;
        if (ui.cursor().left() - left).abs() < 1.0 {
            options.wide.iter().sum()
        } else {
            0.0
        }
    }

    fn end_code_block(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if let Some(block) = self.code_block.take() {
            let id = ui.scope_id().with("_code_block").with(self.curr_code_block);
            self.curr_code_block += 1;
            // Inside `show_scrollable` the column already leaves a gutter for
            // a floating scrollbar, so the copy button need not keep clear of
            // the bar itself (devlog 112). Written on every pass so the flag
            // never outlives the gutter.
            ui.data_mut(|d| {
                d.insert_temp(
                    egui_commonmark_backend_extended::elements::scrollbar_clear_id(id),
                    self.scrollbar_gutter > 0.0,
                )
            });
            // In a list no empty row keeps the block clear of the text above
            // and below it.
            let gap = if self.list.is_inside_a_list() { 6 } else { 0 };
            let width = if block.lang.as_deref() == Some("mermaid") {
                max_width + self.wide_here(ui, options, max_width)
            } else {
                max_width
            };
            let code = egui::Frame::new()
                .outer_margin(egui::Margin::symmetric(0, gap))
                .show(ui, |ui| block.end(ui, cache, options, width, id))
                .inner;
            if let (Some(code), Some(lines)) = (&code, &self.code_lines) {
                note_code_click(ui, code, &block.content, lines);
            }
            let text_rect = code.map(|code| code.rect);
            // Where each line lies, for a scroll anchor in the block (devlog
            // 162): code does not wrap, so its lines split the text's rect
            // evenly. Once per layout, like split points.
            if let (Some(source_id), Some(rect), Some(lines)) =
                (self.source_id, text_rect, self.code_lines.take())
            {
                let count = lines.lines.len();
                if count > 0 && rect.height() > 0.0 {
                    let row = rect.height() / count as f32;
                    let (origin, slice_start) = (self.render_origin_y, self.slice_start_y);
                    layout_cache(cache, &source_id, self.place_pass)
                        .block_rows
                        .entry(lines.start)
                        .or_insert_with(|| BlockRows {
                            tops: (0..count)
                                .map(|line| {
                                    content_relative_y(
                                        rect.top() + row * line as f32,
                                        origin,
                                        slice_start,
                                    )
                                })
                                .collect(),
                            sources: lines.lines,
                            end: lines.end,
                            bottom: content_relative_y(rect.bottom(), origin, slice_start),
                        });
                }
            }
            self.code_lines = None;
            self.line.try_insert_end(ui);
        }
    }

    /// Lay out one `<details>` unit (devlog 152). The caller took its
    /// `Start(HtmlBlock)`; the rest of its events are consumed here and never
    /// dispatched, so the HTML-block fallback does not print the tags.
    ///
    /// An open region follows the HTML-block rule (a newline before the
    /// summary row, none after), so its body sits right under the summary. A
    /// closed one is one block, like a paragraph: its body is skipped, and so
    /// is a closing block that only closes.
    #[allow(clippy::too_many_arguments)]
    fn details_block<'e>(
        &mut self,
        ui: &mut Ui,
        events: &mut Peekable<impl Iterator<Item = EventIteratorItem<'e>>>,
        unit: &egui_commonmark_backend_extended::details::DetailsUnit,
        details: &egui_commonmark_backend_extended::details::DetailsMap,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        if unit.event_count > 1 {
            let last = events.nth(unit.event_count - 2);
            debug_assert!(
                matches!(
                    last,
                    Some((
                        _,
                        (
                            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::HtmlBlock),
                            _
                        )
                    ))
                ),
                "a <details> unit ended on {last:?}, not on its End(HtmlBlock)"
            );
        }
        let mut consumed_end = unit.source_end;
        if let Some(html) = &unit.trailing_html {
            // HTML after `</details>`, outside the regions the block closes.
            self.line.try_insert_start(ui);
            self.render_html_text(ui, cache, html.clone(), options, max_width, true);
        }
        if let Some(index) = unit.opens {
            let region = &details.regions[index];
            let open = self.details_open(ui, options, region);
            self.line.try_insert_start(ui);
            // In a tight list item the block follows the item's text with no
            // paragraph end between, on the same row (devlog 164): the
            // summary starts the row below.
            if ui.cursor().left() > ui.max_rect().left() + 0.5 {
                newline(ui);
            }
            self.details_summary_row(ui, cache, region, open, options);
            if open {
                if let Some(raw) = &region.raw_body {
                    // Not `try_insert_start`: a pass that starts at this
                    // region still has its first-block flag set here.
                    newline(ui);
                    self.render_html_text(ui, cache, raw.clone(), options, max_width, true);
                    // The block holds the whole region, so it ends like a
                    // closed one: GitHub gives every `<details>` the margin
                    // of a paragraph.
                    if events.peek().is_none() {
                        self.line.should_end_newline_forced = false;
                    }
                    self.line.try_insert_end(ui);
                }
            } else {
                let closer = region
                    .closer
                    .and_then(|start| details.unit(start))
                    .filter(|closer| closer.is_bare_closer());
                let skip = region.body_events + closer.map_or(0, |closer| closer.event_count);
                if skip > 0 {
                    let last = events.nth(skip - 1);
                    debug_assert!(
                        closer.is_none()
                            || matches!(
                                last,
                                Some((
                                    _,
                                    (
                                        pulldown_cmark::Event::End(
                                            pulldown_cmark::TagEnd::HtmlBlock
                                        ),
                                        _
                                    )
                                ))
                            ),
                        "a closed <details> skip ended on {last:?}, not on its closer"
                    );
                    if let Some((_, (_, span))) = &last {
                        consumed_end = consumed_end.max(span.end);
                    }
                }
                if events.peek().is_none() {
                    self.line.should_end_newline_forced = false;
                }
                self.line.try_insert_end(ui);
            }
        }
        // A unit inside a list item or quote is part of the block run_events
        // is laying out, which ends elsewhere (devlog 164).
        if !self.list.is_inside_a_list() && !self.is_blockquote {
            self.details_unit_end = Some(consumed_end);
        }
    }

    /// The `<details>` unit an HTML block starting at `source_start` opens,
    /// when it and, closed, its body and bare closer lie within the next
    /// `remaining` events (devlog 164), those collected of a quote that is
    /// laid out whole; one that ran past them stays plain HTML.
    fn details_unit_within(
        cache: &CommonMarkCache,
        source_start: usize,
        remaining: usize,
    ) -> Option<(
        egui_commonmark_backend_extended::details::DetailsUnit,
        std::sync::Arc<egui_commonmark_backend_extended::details::DetailsMap>,
    )> {
        let details = cache.details();
        let unit = details.unit(source_start)?.clone();
        let closed_body = unit.opens.map_or(0, |index| {
            let region = &details.regions[index];
            let closer = region
                .closer
                .and_then(|start| details.unit(start))
                .filter(|closer| closer.is_bare_closer())
                .map_or(0, |closer| closer.event_count);
            region.body_events + closer
        });
        (unit.event_count - 1 + closed_body <= remaining).then_some((unit, details))
    }

    /// Lay out a quote's collected events, `<details>` units included.
    #[allow(clippy::too_many_arguments)]
    fn quote_events(
        &mut self,
        ui: &mut Ui,
        collected: Vec<(pulldown_cmark::Event<'_>, Range<usize>)>,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        max_width: f32,
        count: bool,
    ) {
        let total = collected.len();
        let mut events = collected.into_iter().enumerate().peekable();
        while let Some((index, (event, src_span))) = events.next() {
            if options.details
                && matches!(
                    &event,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::HtmlBlock)
                )
            {
                if let Some((unit, details)) =
                    Self::details_unit_within(cache, src_span.start, total - index - 1)
                {
                    self.details_block(ui, &mut events, &unit, &details, cache, options, max_width);
                    continue;
                }
            }
            if count {
                count_quote_event();
            }
            let table_source_start = matches!(
                &event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Table(_))
            )
            .then_some(src_span.start);
            let is_inner_quote = matches!(
                &event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::BlockQuote(_))
            );
            // An alert's title comes before its first block.
            let edge = quote_edge(count && index == 0, events.peek());
            at_quote_edge(edge, || {
                self.event(ui, event, src_span, cache, options, max_width)
            });
            // As in `quote_event` (devlog 229). The collected events end
            // with the quote's own `End(BlockQuote)`, so `table()` never sees
            // them run out and leaves the document's newline rules alone.
            if table_source_start.is_some() {
                self.table(
                    &mut events,
                    cache,
                    options,
                    ui,
                    max_width,
                    table_source_start,
                );
            }
            if is_inner_quote {
                self.whole_quote(&mut events, max_width, cache, options, ui);
                self.is_blockquote = true;
            }
        }
    }

    /// The egui temp data id that holds a region's open state: under the
    /// document's source id, which every pass of `show_scrollable` carries,
    /// or under the ui `show()` started in.
    fn details_id(&self, ui: &Ui, options: &CommonMarkOptions, key: u64) -> Id {
        let base = self
            .source_id
            .or(self.details_base)
            .unwrap_or_else(|| ui.scope_id())
            .with("_details");
        // A caller that shows several documents under one id keeps each
        // one's choices apart (devlog 195).
        match options.fold_scope {
            Some(scope) => base.with(scope).with(key),
            None => base.with(key),
        }
    }

    /// Whether a region is open: the reader's choice, else the tag's `open`.
    /// Only read during a frame, so every pass of a frame agrees; changes are
    /// applied when the next frame starts (`apply_details_changes`).
    fn details_open(
        &self,
        ui: &Ui,
        options: &CommonMarkOptions,
        region: &egui_commonmark_backend_extended::details::DetailsRegion,
    ) -> bool {
        let id = self.details_id(ui, options, region.key);
        ui.ctx()
            .data(|data| data.get_temp::<bool>(id))
            .unwrap_or(region.default_open)
    }

    /// Apply last frame's summary clicks, and open every closed region whose
    /// body holds `reveal` (a heading or find-bar target, so the jump lands on
    /// visible text). Returns a digest of the regions' states, which makes the
    /// measured layout stale when it changes, and the source bytes of the
    /// outermost closed bodies, which have no height.
    ///
    /// Fold states restored by the app (`CommonMarkCache::restore_fold_states`,
    /// devlog 200) are written first, for the regions the document has; with
    /// no regions they wait, unless `regions_known` says the events are
    /// parsed. The reader's choices are recorded in the cache whenever the
    /// digest changes (`CommonMarkCache::fold_states`).
    fn apply_details_changes(
        &self,
        ui: &Ui,
        options: &CommonMarkOptions,
        cache: &mut CommonMarkCache,
        reveal: &[usize],
        regions_known: bool,
    ) -> (u64, Vec<Range<usize>>, bool) {
        let details = cache.details();
        let seed = cache.take_fold_seed();
        let toggles = cache.take_details_toggles();
        let toggled = !toggles.is_empty();
        let fold_all = cache.take_fold_all();
        if let Some(seed) = seed {
            if details.regions.is_empty() {
                if !regions_known {
                    cache.defer_fold_seed(seed);
                }
            } else {
                let keys: std::collections::HashSet<u64> =
                    details.regions.iter().map(|region| region.key).collect();
                ui.ctx().data_mut(|data| {
                    for (key, open) in seed {
                        if keys.contains(&key) {
                            data.insert_temp(self.details_id(ui, options, key), open);
                        }
                    }
                });
            }
        }
        if toggled {
            ui.ctx().data_mut(|data| {
                for (id, open) in toggles {
                    data.insert_temp(id, open);
                }
            });
        }
        // Fold All / Unfold All: every heading section, before the reveal
        // below, so a jump target still opens what holds it.
        if let Some(open) = fold_all {
            ui.ctx().data_mut(|data| {
                for region in details.regions.iter().filter(|r| r.heading.is_some()) {
                    data.insert_temp(self.details_id(ui, options, region.key), open);
                }
            });
        }
        if details.regions.is_empty() {
            if regions_known {
                cache.record_fold_states(0, Vec::new);
            }
            return (0, Vec::new(), toggled);
        }
        for &offset in reveal {
            for index in details.regions_holding(offset) {
                let region = &details.regions[index];
                if !self.details_open(ui, options, region) {
                    let id = self.details_id(ui, options, region.key);
                    ui.ctx().data_mut(|data| data.insert_temp(id, true));
                }
            }
        }
        let open: Vec<bool> = details
            .regions
            .iter()
            .map(|region| self.details_open(ui, options, region))
            .collect();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (region, open) in details.regions.iter().zip(&open) {
            region.key.hash(&mut hasher);
            open.hash(&mut hasher);
        }
        let digest = hasher.finish();
        cache.record_fold_states(digest, || {
            details
                .regions
                .iter()
                .zip(&open)
                .filter(|(region, &open)| open != region.default_open)
                .map(|(region, &open)| (region.key, open))
                .collect()
        });
        // A closed region inside a closed one adds nothing.
        let closed = (0..details.regions.len())
            .filter(|&index| {
                !open[index]
                    && details
                        .with_ancestors(index)
                        .skip(1)
                        .all(|ancestor| open[ancestor])
            })
            .map(|index| details.regions[index].body.clone())
            .collect();
        (digest, closed, toggled)
    }

    /// A heading's fold toggle (devlog 195): a disclosure triangle in the
    /// margin before the heading, or after its text when the pane has no
    /// margin there. Painted and hit-tested only; it takes no layout room,
    /// so folding changes nothing above the section.
    fn heading_fold_toggle(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        index: usize,
        open: bool,
        spot: FoldSpot,
    ) {
        // Measuring passes are invisible but still hit-tested.
        if !ui.is_visible() {
            return;
        }
        let details = cache.details();
        let Some(region) = details.regions.get(index) else {
            return;
        };
        let font_size = TextStyle::Body.resolve(ui.style()).size;
        let width = (font_size * 0.6).round();
        let gap = (font_size * 0.4).round();
        let (pane_left, pane_right) = self
            .pane_x
            .unwrap_or((ui.clip_rect().left(), ui.clip_rect().right()));
        let (x, top) = if spot.rtl {
            let x = spot.lead_x + gap;
            if x + width <= pane_right {
                (x, spot.top)
            } else {
                (spot.trail.0 - gap - width, spot.trail.1)
            }
        } else {
            let x = spot.lead_x - gap - width;
            if x >= pane_left {
                (x, spot.top)
            } else {
                (spot.trail.0 + gap, spot.trail.1)
            }
        };
        let icon = egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(width, spot.height));
        let id = self.details_id(ui, options, region.key);
        let response = ui.interact(
            icon.expand2(egui::vec2(gap * 0.5, 0.0)),
            id,
            egui::Sense::click(),
        );
        let label = region.summary_text();
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, ui.is_enabled(), &label)
        });
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_expanded(open));
        egui_commonmark_backend_extended::elements::paint_focus_ring(ui, &response);
        let hovered = response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            cache.queue_details_toggle(id, !open);
            ui.ctx().request_repaint();
        }
        // An open section's toggle is muted until the pointer is on the
        // heading's row; a folded one always shows in full.
        let near = !open
            || response.has_focus()
            || ui
                .ctx()
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|pos| icon.y_range().contains(pos.y) && ui.clip_rect().contains(pos));
        if ui.is_rect_visible(icon) {
            let visuals = ui.visuals();
            let color = if hovered {
                visuals.strong_text_color()
            } else if !near {
                visuals
                    .weak_text_color()
                    .lerp_to_gamma(visuals.panel_fill, 0.25)
            } else {
                visuals.text_color()
            };
            let center = icon.center();
            let half = width * 0.4;
            let points = if open {
                [(-1.0, -0.5), (0.0, 0.5), (1.0, -0.5)]
            } else if spot.rtl {
                [(0.5, -1.0), (-0.5, 0.0), (0.5, 1.0)]
            } else {
                [(-0.5, -1.0), (0.5, 0.0), (-0.5, 1.0)]
            };
            ui.painter().line(
                points
                    .iter()
                    .map(|&(x, y)| center + egui::vec2(x, y) * half)
                    .collect(),
                egui::Stroke::new(1.5_f32, color),
            );
        }
    }

    /// The summary row of a `<details>` region: a disclosure triangle and the
    /// summary text, as one widget, because a selectable label would take
    /// the clicks. Search matches in the summary are highlighted as in prose,
    /// and the active one records its position.
    fn details_summary_row(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        region: &egui_commonmark_backend_extended::details::DetailsRegion,
        open: bool,
        options: &CommonMarkOptions,
    ) {
        let font_size = TextStyle::Body.resolve(ui.style()).size;
        let icon_width = (font_size * 0.6).round();
        let gap = (font_size * 0.4).round();
        let mut job = egui::text::LayoutJob::default();
        let mut active = false;
        {
            let ranges = cache.search_ranges();
            let active_range = cache.active_search_range();
            let text_style = &self.text_style;
            let mut push = |text: &str, highlight: HighlightKind| {
                let mut rich = text_style.to_richtext_with_options(ui, text, options);
                if let Some(background) = highlight.background_color(ui) {
                    rich = rich.background_color(background);
                }
                active |= highlight == HighlightKind::Active;
                rich.append_to(
                    &mut job,
                    ui.style(),
                    egui::FontSelection::Default,
                    ui.text_valign(),
                );
            };
            for piece in &region.summary {
                match (&piece.source, piece.verbatim) {
                    (Some(span), true) => visit_highlight_segments(
                        &piece.text,
                        span,
                        ranges,
                        active_range,
                        |text, highlight| push(text, highlight),
                    ),
                    (Some(span), false) => push(
                        &piece.text,
                        highlight_for_source_span(span, ranges, active_range),
                    ),
                    (None, _) => push(&piece.text, HighlightKind::None),
                }
            }
        }
        // Wrap at the reading column, as prose does, whatever width the pass
        // hands down.
        job.wrap.max_width =
            (options.max_width(ui).min(ui.available_width()) - icon_width - gap).max(1.0);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let size = egui::vec2(icon_width + gap + galley.size().x, galley.size().y);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let text_pos = egui::pos2(rect.left() + icon_width + gap, rect.top());

        let mut hovered = false;
        if ui.is_visible() {
            // Measuring passes are invisible but still hit-tested: only the
            // painted pass may take the click.
            let id = self.details_id(ui, options, region.key);
            let response = ui.interact(rect, id, egui::Sense::click());
            let label = region.summary_text();
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, ui.is_enabled(), &label)
            });
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_expanded(open));
            hovered = response.hovered();
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                cache.queue_details_toggle(id, !open);
                ui.ctx().request_repaint();
            }
        }
        if active && !self.place_pass {
            record_active_search_content_y(
                cache,
                rect.top(),
                self.render_origin_y,
                self.slice_start_y,
            );
        }
        if ui.is_rect_visible(rect) {
            let color = if hovered {
                ui.visuals().strong_text_color()
            } else {
                ui.visuals().text_color()
            };
            // The triangle sits on the middle of the first line's lowercase
            // letters, from its first glyph's baseline.
            let baseline = galley
                .rows
                .first()
                .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
                .unwrap_or(font_size);
            let center = egui::pos2(
                rect.left() + icon_width * 0.5,
                text_pos.y + baseline - font_size * 0.3,
            );
            let half = icon_width * 0.35;
            let points = if open {
                vec![
                    center + egui::vec2(-half, -half * 0.6),
                    center + egui::vec2(half, -half * 0.6),
                    center + egui::vec2(0.0, half * 0.8),
                ]
            } else {
                vec![
                    center + egui::vec2(-half * 0.6, -half),
                    center + egui::vec2(half * 0.8, 0.0),
                    center + egui::vec2(-half * 0.6, half),
                ]
            };
            ui.painter().add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
            ui.painter()
                .galley(text_pos, galley, ui.visuals().text_color());
        }
    }

    /// Draw an HTML block's source: a `<table>` as a table, otherwise through
    /// the `html_fn` callback, otherwise as plain text: the source as it is,
    /// or, with `as_text` (raw HTML inside a `<details>` region, devlog 152),
    /// its text without the tags.
    /// An inline tag: `<img>` is drawn, the `<a>` around one makes it
    /// clickable, and every other tag shows as written. Right-to-left blocks
    /// keep the tags, their text being one galley.
    fn inline_html(
        &mut self,
        tag: pulldown_cmark::CowStr<'_>,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) {
        let drawn = self.rtl_paragraph.is_none()
            && self.image.is_none()
            && !(self.text_style.heading.is_some() && self.current_heading_rtl);
        if drawn {
            if let Some(img) = egui_commonmark_backend_extended::html::parse_img(&tag) {
                let mut image = html_image(&img, options);
                image.link = self.link.as_ref().map(|link| link.destination.clone());
                image.end(ui, cache, options);
                let row = ui.cursor();
                if row.height() > body_line_height(ui, options) + 0.5 {
                    self.tall_image_row = Some((ui.scope_id(), row.top()));
                }
                return;
            }
            let lower = tag.to_ascii_lowercase();
            // Pairs only (`settle_inline_html`).
            match lower.as_str() {
                "<mark>" | "</mark>" => {
                    self.text_style.marked = lower == "<mark>";
                    return;
                }
                "<u>" | "</u>" => {
                    self.text_style.underlined = lower == "<u>";
                    return;
                }
                _ => {}
            }
            if let Some(destination) = egui_commonmark_backend_extended::html::hrefs(&tag).pop() {
                // The words up to `</a>` collect in it, as a Markdown link's.
                if self.link.is_none() {
                    self.link = Some(crate::Link {
                        destination,
                        text: Vec::new(),
                    });
                    self.html_link = true;
                    return;
                }
            } else if lower == "</a>" {
                self.close_html_link(ui, cache, options);
                return;
            } else if egui_commonmark_backend_extended::html::is_link_tag(&tag) {
                // `<a name>` or `<a id>`: a link target, nothing to show. Its
                // words are plain text, and its `</a>` closes no link.
                return;
            }
        }
        self.event_text(tag, ui, options);
    }

    /// Draw the link an inline `<a href>` opened. One around a picture alone
    /// holds no text and draws nothing more.
    fn close_html_link(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
    ) {
        if !std::mem::take(&mut self.html_link) {
            return;
        }
        if let Some(link) = self.link.take() {
            if !link.text.is_empty() {
                self.finish_link(link, ui, cache, options);
            }
        }
    }

    /// One line of an HTML fragment's pieces, into a wrapping row.
    fn html_pieces(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        line: &[HtmlPiece],
    ) {
        let mut after_image = false;
        for piece in line {
            let is_image = matches!(piece, HtmlPiece::Image { .. });
            if is_image && after_image {
                ui.add_space(HTML_IMAGE_GAP);
            }
            after_image = is_image;
            match piece {
                HtmlPiece::Image { image, link } => {
                    let mut image = html_image(image, options);
                    image.link = link.clone();
                    image.end(ui, cache, options);
                }
                HtmlPiece::Text { text, link, strong } => {
                    let was_strong = self.text_style.strong;
                    self.text_style.strong |= *strong;
                    let text = self.text_style.to_richtext_with_options(ui, text, options);
                    self.text_style.strong = was_strong;
                    match link {
                        Some(destination) => crate::Link {
                            destination: destination.clone(),
                            text: vec![text],
                        }
                        .end(ui, cache),
                        None => {
                            ui.label(text);
                        }
                    }
                }
                HtmlPiece::Break => {}
            }
        }
    }

    /// An HTML block with pictures: a row per line, centred when it asks to
    /// be.
    fn render_html_fragment(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        options: &CommonMarkOptions,
        fragment: &HtmlFragment,
    ) {
        let width = options.max_width(ui);
        let line_height = body_line_height(ui, options);
        for line in fragment.lines() {
            // The row's width, once every picture on it has a size.
            let used = line.iter().try_fold(0.0, |used, piece| {
                let spacing = ui.spacing().item_spacing.x;
                Some(match piece {
                    HtmlPiece::Image { image, .. } => {
                        let key = html_image(image, options).size_key();
                        used + cache.observed_image_size(&key)?.x + HTML_IMAGE_GAP + spacing
                    }
                    HtmlPiece::Text { text, .. } => {
                        used + natural_text_width(ui, text) - TABLE_WIDTH_MARGIN
                    }
                    HtmlPiece::Break => used,
                })
            });
            let indent = used
                .filter(|_| fragment.centered)
                .map_or(0.0, |used| ((width - used) / 2.0).max(0.0));
            ui.allocate_ui_with_layout(
                egui::vec2(width, line_height),
                egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                |ui| {
                    ui.set_min_width(width);
                    if indent > 0.0 {
                        ui.add_space(indent);
                    }
                    self.html_pieces(ui, cache, options, line);
                },
            );
            ui.end_row();
        }
    }

    fn render_html_text(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        html: String,
        options: &CommonMarkOptions,
        max_width: f32,
        as_text: bool,
    ) {
        if let Some(table) = egui_commonmark_backend_extended::html_table::parse_html_table(&html) {
            self.render_html_table(ui, cache, &table, options, max_width);
            return;
        }
        if let Some(html_fn) = options.html_fn {
            html_fn(ui, &html);
            return;
        }
        let fragment = egui_commonmark_backend_extended::html::parse_fragment(&html);
        if fragment.has_images() {
            self.render_html_fragment(ui, cache, options, &fragment);
            self.line.try_insert_end(ui);
        } else if as_text {
            let text = egui_commonmark_backend_extended::details::html_text(&html);
            if !text.is_empty() {
                self.event_text(text.into(), ui, options);
            }
        } else {
            self.event_text(html.into(), ui, options);
        }
    }

    fn render_html_table(
        &mut self,
        ui: &mut Ui,
        cache: &mut CommonMarkCache,
        table: &egui_commonmark_backend_extended::html_table::HtmlTable,
        options: &CommonMarkOptions,
        max_width: f32,
    ) {
        let id = ui.scope_id().with("_html_table").with(self.curr_table);
        self.curr_table += 1;

        let num_cols = table
            .header
            .first()
            .or(table.rows.first())
            .map(|r| r.len())
            .unwrap_or(0);

        let line_h = body_line_height(ui, options);
        let cell_h = line_h + ui.spacing().item_spacing.y;

        if num_cols == 0 {
            self.line.try_insert_end(ui);
            return;
        }

        // Outer ScrollArea::horizontal handles wide tables that exceed parent width;
        // ui.vertical() prevents the header/body Y-overlap quirk. Plain vertical wheel
        // stays with the outer document scroller (#22); Shift+wheel opts in to
        // horizontal table scrolling: egui turns it into a horizontal delta
        // (`horizontal_scroll_modifier`), which this ScrollArea consumes.
        // Bound at `table_max_width` over the prose cap (#64), same as markdown tables.
        let table_bound = options
            .table_max_width
            .map(|w| w as f32)
            .unwrap_or(max_width);
        // In the renderer's own scroll area the column already ends at the
        // floating scrollbar's gutter, but the caller's bound is the whole
        // pane: cap the table at the column so its frame is not laid out
        // under the bar and clipped (devlog 111). Elsewhere a table may
        // still reach past the pane as before.
        let table_bound = if self.scrollbar_gutter > 0.0 {
            table_bound.min((ui.max_rect().right() - ui.cursor().left()).max(0.0))
        } else {
            table_bound
        };
        let table_rows: Vec<(bool, &[HtmlCell])> = table
            .header
            .iter()
            .map(|row| (true, row.as_slice()))
            .chain(table.rows.iter().map(|row| (false, row.as_slice())))
            .collect();
        // Heads are measured as body text and drawn strong.
        let strong = if options.use_strong_font_family {
            STRONG_WIDTH
        } else {
            1.0
        };
        let head = |is_header: bool| if is_header { strong } else { 1.0 };
        let minimum_widths: Vec<f32> = (0..num_cols)
            .map(|column| {
                table
                    .header
                    .iter()
                    .filter_map(|row| row.get(column))
                    .map(|cell| unbreakable_text_width(ui, &cell.text) * strong)
                    .fold(40.0, f32::max)
            })
            .collect();
        let desired_widths: Vec<f32> = (0..num_cols)
            .map(|column| {
                table_rows
                    .iter()
                    .filter_map(|(header, row)| Some((header, row.get(column)?)))
                    .map(|(header, cell)| natural_text_width(ui, &cell.text) * head(*header))
                    .fold(40.0, f32::max)
            })
            .collect();
        let (table_frame, baseline_widths, visible_column_budget) = framed_table_widths(
            ui,
            &desired_widths,
            &minimum_widths,
            table_bound,
            options.table_lines_only,
        );
        let layout_key = table_layout_key(
            ui,
            &desired_widths,
            &minimum_widths,
            line_h,
            html_table_digest(&table_rows),
            0,
            1.0,
        );
        // Set by a visible pass only: whether the table has been painted.
        let last_bound = ui.data(|data| data.get_temp::<f32>(id.with("_last_table_bound")));
        let (initial_widths, height_layout_changed) = cached_height_aware_widths(
            ui,
            id,
            layout_key,
            last_bound.is_some(),
            &baseline_widths,
            &desired_widths,
            &minimum_widths,
            visible_column_budget,
            table_rows.len(),
            |column, width| {
                table_rows
                    .iter()
                    .map(|(header, row)| {
                        row.get(column).map_or(0.0, |cell| match &cell.rich {
                            Some(rich) => html_cell_height(
                                ui,
                                cache,
                                options,
                                rich,
                                width - TABLE_CELL_INSET,
                                line_h,
                            ),
                            None => {
                                wrapped_text_height(ui, &cell.text, width / head(*header), line_h)
                            }
                        })
                    })
                    .collect()
            },
        );
        // Column widths persist across stable panes, but reflow and scale
        // when the display or pane width changes.
        let bound_changed = last_bound.map_or(false, |last| (last - table_bound).abs() > 1.0);
        store_table_bound(ui, id, table_bound);

        let last_widths = ui.data(|data| data.get_temp::<Vec<f32>>(id.with("_column_widths")));
        let initial_widths = if bound_changed {
            baseline_widths.clone()
        } else {
            last_widths.clone().unwrap_or(initial_widths)
        };
        let column_caps = last_widths.filter(|_| !bound_changed).map(|widths| {
            let total: f32 = widths.iter().sum();
            (0..initial_widths.len())
                .map(|column| {
                    let others = total - widths.get(column).copied().unwrap_or(0.0);
                    let minimum = minimum_widths.get(column).copied().unwrap_or(40.0);
                    // The cap limits growth only: on a shrink the column
                    // keeps its last width (stickiness wins, the overflow
                    // scrolls), so `at_most` must not shrink it back. The
                    // space is the fitted widths' budget, as for Markdown
                    // tables (devlog 123).
                    (visible_column_budget - others)
                        .max(widths.get(column).copied().unwrap_or(0.0))
                        .max(minimum)
                })
                .collect::<Vec<f32>>()
        });
        // Same reading-column escape as markdown tables (#64): carve out a
        // scope wider than the prose allocation, anchored at the cursor — but
        // never wider than what is visible (see the markdown-table carve-out
        // for why the bound is `max_rect`, not `clip_rect`).
        let mut table_scope_rect = ui.cursor();
        table_scope_rect.max.x = (table_scope_rect.min.x + table_bound)
            .min(ui.max_rect().right())
            .max(table_scope_rect.min.x);
        table_scope_rect.max.y = ui.max_rect().bottom();
        let _ = ui
            .scope_builder(egui::UiBuilder::new().max_rect(table_scope_rect), |ui| {
                let scroll_out = egui::ScrollArea::horizontal()
                    .id_salt(id.with("_scroll"))
                    .max_width(table_bound)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            table_frame.show(ui, |ui| {
                                let lines_only = options.table_lines_only;
                                let line = table_line_style(ui, lines_only);
                                let under = ui.painter().add(egui::Shape::Noop);
                                let body_min = ui.cursor().min;
                                let mut row_heights = Vec::new();
                                let reset_column_widths = height_layout_changed || bound_changed;
                                let mut builder = egui_extras::TableBuilder::new(ui)
                                    .id_salt(id.with("_wrapped"))
                                    .striped(false)
                                    .resizable(true)
                                    .vscroll(false)
                                    // Hug columns when narrower than the panel (#47); the
                                    // outer ScrollArea still handles wide-table overflow.
                                    .auto_shrink([true, true])
                                    .min_scrolled_height(0.0)
                                    .cell_layout(egui::Layout::left_to_right(egui::Align::Min));
                                for (column, width) in initial_widths.into_iter().enumerate() {
                                    let mut column_width = egui_extras::Column::initial(width)
                                        .resizable(true)
                                        .clip(true)
                                        .at_least(minimum_widths[column]);
                                    if let Some(max) =
                                        column_caps.as_ref().and_then(|caps| caps.get(column))
                                    {
                                        column_width = column_width.at_most(*max);
                                    }
                                    builder = builder.column(column_width);
                                }

                                if reset_column_widths {
                                    builder.reset();
                                }

                                let strong_style = Style {
                                    strong: true,
                                    ..self.text_style.clone()
                                };
                                let render_cell_strong = |ui: &mut Ui, cell: &str| {
                                    egui::Frame::NONE
                                        .inner_margin(egui::Margin::symmetric(
                                            TABLE_CELL_PAD_X,
                                            TABLE_CELL_PAD_Y,
                                        ))
                                        .show(ui, |ui| {
                                            let style = strong_style.clone();
                                            ui.label(
                                                style.to_richtext_with_options(ui, cell, options),
                                            );
                                        });
                                };

                                builder.body(|mut body| {
                                    let widths = body.widths().to_vec();
                                    let heights: Vec<f32> = {
                                        let measure_ui = body.ui_mut();
                                        table_rows
                                            .iter()
                                            .map(|(header, row)| {
                                                row.iter()
                                                    .enumerate()
                                                    .map(|(column, cell)| {
                                                        let width = widths
                                                            .get(column)
                                                            .copied()
                                                            .unwrap_or(40.0);
                                                        match &cell.rich {
                                                            Some(rich) => html_cell_height(
                                                                measure_ui,
                                                                cache,
                                                                options,
                                                                rich,
                                                                width - TABLE_CELL_INSET,
                                                                line_h,
                                                            ),
                                                            None => wrapped_text_height(
                                                                measure_ui,
                                                                &cell.text,
                                                                width / head(*header),
                                                                line_h,
                                                            ),
                                                        }
                                                    })
                                                    .fold(cell_h, f32::max)
                                                    + TABLE_ROW_INSET
                                            })
                                            .collect()
                                    };
                                    store_table_column_widths(body.ui_mut(), id, &widths);
                                    row_heights = heights.to_vec();
                                    body.heterogeneous_rows(heights.into_iter(), |mut row_ui| {
                                        let (is_header, row) = table_rows[row_ui.index()];
                                        for cell in row {
                                            row_ui.col(|ui| {
                                                ui.style_mut().wrap_mode =
                                                    Some(egui::TextWrapMode::Wrap);
                                                if let Some(rich) = &cell.rich {
                                                    egui::Frame::NONE
                                                        .inner_margin(egui::Margin::symmetric(
                                                            TABLE_CELL_PAD_X,
                                                            TABLE_CELL_PAD_Y,
                                                        ))
                                                        .show(ui, |ui| {
                                                            ui.vertical(|ui| {
                                                                let was_strong =
                                                                    self.text_style.strong;
                                                                self.text_style.strong |= is_header;
                                                                for line in rich.lines() {
                                                                    ui.horizontal_wrapped(|ui| {
                                                                        self.html_pieces(
                                                                            ui, cache, options,
                                                                            line,
                                                                        );
                                                                    });
                                                                }
                                                                self.text_style.strong = was_strong;
                                                            });
                                                        });
                                                } else if is_header {
                                                    render_cell_strong(ui, &cell.text);
                                                } else {
                                                    egui::Frame::NONE
                                                        .inner_margin(egui::Margin::symmetric(
                                                            TABLE_CELL_PAD_X,
                                                            TABLE_CELL_PAD_Y,
                                                        ))
                                                        .show(ui, |ui| {
                                                            let rich_text = self
                                                                .text_style
                                                                .to_richtext_with_options(
                                                                    ui, &cell.text, options,
                                                                );
                                                            ui.label(rich_text);
                                                        });
                                                }
                                            });
                                        }
                                    });
                                });
                                let body = egui::Rect::from_min_max(body_min, ui.min_rect().max);
                                paint_table_grid(
                                    ui,
                                    under,
                                    body,
                                    &row_heights,
                                    table.header.len(),
                                    line,
                                    lines_only,
                                );
                            });
                        });
                    });
                scroll_out
            })
            .inner;
        self.line.try_insert_end(ui);
    }
}

#[cfg(test)]
pub(crate) mod tests {

    /// A generated document of about `bytes`, the shape of the app's
    /// `large_document`: headings, paragraphs with inline code and links,
    /// lists, code, a table and a quote, repeated.
    pub(crate) fn large_document(bytes: usize) -> String {
        let mut doc = String::with_capacity(bytes + 4096);
        let mut i = 0;
        while doc.len() < bytes {
            i += 1;
            doc.push_str(&format!(
                "## Section {i}\n\nParagraph {i} with **bold**, `code`, a [link](other.md) and enough words to wrap across the column more than once in a normal window.\n\n- item one of {i}\n- item two with *emphasis*\n  - nested item\n\n```rust\nfn section_{i}() -> u32 {{\n    {i}\n}}\n```\n\n| Name | Value |\n|------|-------|\n| a{i} | {i} |\n| b{i} | {i} |\n\n> A quote in section {i}.\n\n"
            ));
        }
        doc
    }

    #[test]
    #[ignore = "timing: cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture parse_cost"]
    fn parse_cost_on_a_large_document() {
        // Devlog 222: what the renderer's parse of a new text costs, step by
        // step, on a 3 MB document, without and with a `\(…\)` pair.
        use super::*;
        use egui_commonmark_backend_extended::{details, misc};
        let best = |f: &mut dyn FnMut()| {
            (0..3)
                .map(|_| {
                    let start = std::time::Instant::now();
                    f();
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .fold(f64::INFINITY, f64::min)
        };
        let doc = large_document(3_000_000);
        for (name, text) in [
            ("plain", doc.clone()),
            ("one \\(x\\)", format!("Math \\(x\\) here.\n\n{doc}")),
        ] {
            let all = parser_options()
                | pulldown_cmark::Options::ENABLE_MATH
                | pulldown_cmark::Options::ENABLE_WIKILINKS;
            let pulldown = best(&mut || {
                std::hint::black_box(
                    pulldown_cmark::Parser::new_ext(&text, all)
                        .into_offset_iter()
                        .count(),
                );
            });
            let front = best(&mut || {
                std::hint::black_box(
                    egui_commonmark_backend_extended::pulldown::front_matter_end(
                        &text,
                        all | pulldown_cmark::Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
                    ),
                );
            });
            let rewrites = best(&mut || {
                std::hint::black_box(super::super::latex_delimiters::find_rewrites(&text));
            });
            let mut stream = egui_commonmark_backend_extended::pulldown::EventStream::default();
            let parse = best(&mut || {
                stream = super::super::latex_delimiters::parse_events(&text, true, true, true);
            });
            let events = stream.events();
            let rtl = best(&mut || {
                std::hint::black_box(rtl_block_starts(events));
            });
            let alerts = best(&mut || {
                std::hint::black_box(alert_quote_starts(events));
            });
            let folding = best(&mut || {
                std::hint::black_box(details::folding_map(events, &text, true, true));
            });
            let footnotes = best(&mut || {
                std::hint::black_box(misc::footnote_index(events));
            });
            let options = CommonMarkOptions {
                render_frontmatter: true,
                wikilinks: true,
                details: true,
                heading_folding: true,
                ..Default::default()
            };
            let whole = best(&mut || {
                let mut cache = CommonMarkCache::default();
                std::hint::black_box(CommonMarkViewerInternal::parsed_events(
                    &mut cache, &options, &text,
                ));
            });
            eprintln!(
                "{name} ({} bytes, {} events): pulldown alone {pulldown:.1} ms; \
                 front_matter_end {front:.1}, find_rewrites {rewrites:.1}, \
                 parse_events {parse:.1}; rtl_block_starts {rtl:.1}, \
                 alert_quote_starts {alerts:.1}, folding_map {folding:.1}, \
                 footnote_index {footnotes:.1}; parsed_events {whole:.1} ms",
                text.len(),
                events.len(),
            );
        }
    }

    /// A text with something for each of the four index walks: right-to-left
    /// blocks (paragraph, heading, list item, table cell), alerts, `<details>`
    /// regions, heading sections and footnotes, numbered by `i`.
    fn indexed_text(i: usize) -> String {
        format!(
            "# Part {i}\n\n\
             שלום עולם {i}, a right-to-left paragraph.\n\n\
             ## مرحبا {i}\n\n\
             - פריט {i}\n- item {i}\n\n\
             | a | b |\n|---|---|\n| שלום {i} | x |\n\n\
             > [!NOTE]\n> A note {i}.\n\n\
             > A plain quote {i}.\n\n\
             <details>\n<summary>More {i}</summary>\n\nHidden {i}.\n\n</details>\n\n\
             Text with a note[^n{i}] and another[^m{i}].\n\n\
             [^n{i}]: The note {i}.\n\
             [^m{i}]: Another {i}.\n\n"
        )
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn indexes_walked_on_threads_equal_those_walked_in_a_row() {
        // Devlog 225: the threads change when the walks run, never what
        // they find.
        let mut texts = super::super::latex_delimiters::tests::equivalence_corpus();
        texts.push(include_str!("../../examples/markdown/blockquotes.md").to_owned());
        texts.push(indexed_text(1));
        texts.push((0..400).map(indexed_text).collect());
        texts.push(large_document(300_000));
        let mut found = (0, 0, 0, 0);
        for text in &texts {
            let stream = super::super::latex_delimiters::parse_events(text, true, true, true);
            let events = stream.events();
            for (details, headings) in [(false, false), (true, false), (false, true), (true, true)]
            {
                let row = walk_in_a_row(events, text, details, headings);
                assert_eq!(
                    walk_on_threads(events, text, details, headings),
                    row,
                    "details {details}, headings {headings}: {:?}",
                    text.get(..80)
                );
                found.0 += row.rtl.len();
                found.1 += row.alerts.len();
                found.2 += row.details.regions.len();
                found.3 += row.footnotes.definitions.len();
            }
        }
        // Each walk found something, and the sets differ, so a result
        // taken from the wrong walk cannot pass.
        let (rtl, alerts, regions, footnotes) = found;
        assert!(
            rtl > 1000 && alerts > 400 && regions > 400 && footnotes > 800,
            "{found:?}"
        );
        assert_ne!(rtl, alerts);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn only_a_large_stream_is_walked_on_threads() {
        let text: String = (0..400).map(indexed_text).collect();
        let stream = super::super::latex_delimiters::parse_events(&text, true, true, true);
        let events = stream.events();
        assert!(
            events.len() > THREADED_WALK_EVENTS,
            "{} events",
            events.len()
        );
        let walks = || THREADED_WALKS.with(std::cell::Cell::get);
        let before = walks();
        let below = &events[..THREADED_WALK_EVENTS - 1];
        assert_eq!(
            stream_indexes(below, &text, true, true),
            walk_in_a_row(below, &text, true, true)
        );
        assert_eq!(
            walks(),
            before,
            "a stream below the gate is walked in a row"
        );
        let at = &events[..THREADED_WALK_EVENTS];
        assert_eq!(
            stream_indexes(at, &text, true, true),
            walk_in_a_row(at, &text, true, true)
        );
        assert_eq!(
            walks(),
            before + 1,
            "a stream at the gate is walked on threads"
        );
    }

    #[test]
    #[ignore = "timing: cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture index_walks_cost"]
    fn index_walks_cost_on_a_large_document() {
        // Devlog 225, step 1: the four index walks after the parse, in a row
        // and on scoped threads, and the content hash, at 300 KB, 1 MB, 3 MB.
        use super::*;
        use egui_commonmark_backend_extended::{details, misc};
        let best = |f: &mut dyn FnMut()| {
            (0..5)
                .map(|_| {
                    let start = std::time::Instant::now();
                    f();
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .fold(f64::INFINITY, f64::min)
        };
        for bytes in [300_000, 1_000_000, 3_000_000] {
            let text = large_document(bytes);
            let stream = super::super::latex_delimiters::parse_events(&text, true, true, true);
            let events = stream.events();
            let in_a_row = best(&mut || {
                std::hint::black_box((
                    rtl_block_starts(events),
                    alert_quote_starts(events),
                    details::folding_map(events, &text, true, true),
                    misc::footnote_index(events),
                ));
            });
            let threaded = best(&mut || {
                std::hint::black_box(std::thread::scope(|scope| {
                    let rtl = scope.spawn(|| rtl_block_starts(events));
                    let alerts = scope.spawn(|| alert_quote_starts(events));
                    let footnotes = scope.spawn(|| misc::footnote_index(events));
                    let folding = details::folding_map(events, &text, true, true);
                    (
                        rtl.join().expect("rtl walk"),
                        alerts.join().expect("alert walk"),
                        folding,
                        footnotes.join().expect("footnote walk"),
                    )
                }));
            });
            let spawn_only = best(&mut || {
                std::thread::scope(|scope| {
                    let handles: Vec<_> = (0..3).map(|_| scope.spawn(|| ())).collect();
                    handles.into_iter().for_each(|h| h.join().expect("empty"));
                });
            });
            let siphash = best(&mut || {
                std::hint::black_box(CommonMarkViewerInternal::hash_content(&text));
            });
            let ahash = best(&mut || {
                std::hint::black_box(egui::util::hash(text.as_str()));
            });
            eprintln!(
                "{bytes} bytes, {} events: walks in a row {in_a_row:.2} ms, on threads \
                 {threaded:.2} ms (spawning three empty threads {spawn_only:.3} ms); \
                 hash_content (SipHash) {siphash:.2} ms, egui::util::hash (ahash) {ahash:.2} ms",
                events.len(),
            );
        }
    }

    #[test]
    #[ignore = "timing: cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture prefix_compare_cost"]
    fn prefix_compare_cost_on_a_large_document() {
        // Devlog 228: finding the first event a new text changed, the part
        // of `reusable_prefix` that grows with the document, for a paragraph
        // appended (the whole stream compared) and a line changed in the
        // middle.
        let best = |f: &mut dyn FnMut() -> usize| {
            (0..5)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(f());
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .fold(f64::INFINITY, f64::min)
        };
        let parse =
            |text: &str| super::super::latex_delimiters::parse_events(text, true, true, true);
        for bytes in [300_000, 1_000_000, 3_000_000] {
            let text = large_document(bytes);
            let old = parse(&text);
            let middle = text.len() / 2 + text[text.len() / 2..].find("**bold**").unwrap();
            for (name, edited) in [
                ("append", format!("{text}\nA paragraph appended.\n")),
                (
                    "one line",
                    format!("{}**strong**{}", &text[..middle], &text[middle + 8..]),
                ),
            ] {
                let new = parse(&edited);
                let compared = best(&mut || {
                    old.events()
                        .iter()
                        .zip(new.events())
                        .position(|(old, new)| !super::same_for_layout(old, new))
                        .unwrap_or(0)
                });
                eprintln!(
                    "{bytes} bytes, {} events, {name}: first change found in {compared:.2} ms",
                    old.events().len(),
                );
            }
        }
    }

    #[test]
    fn a_source_stop_ends_past_its_target_or_at_its_cap() {
        let mut stop = MeasureStop::to_source(500, MeasureBudget::Blocks(10));
        assert!(!stop.reached(10.0, 100));
        assert!(
            !stop.reached(20.0, 500),
            "the block holding 500 is measured only once the measured part ends past it"
        );
        assert!(stop.reached(30.0, 501));
        let mut capped = MeasureStop::to_source(5000, MeasureBudget::Blocks(2));
        assert!(!capped.reached(10.0, 100));
        assert!(
            capped.reached(20.0, 200),
            "the cap ends the run short of the target"
        );
        // Without a target the source offset plays no part.
        let mut plain = MeasureStop::new(50.0, MeasureBudget::Nothing);
        assert!(!plain.reached(10.0, 10_000));
        assert!(plain.reached(60.0, 0));
    }

    #[test]
    fn closed_details_bodies_count_no_bytes_in_the_extent_estimate() {
        use super::*;
        // 1000 pt measured over the first 2000 of 10000 bytes.
        let frontier = MeasureFrontier {
            event_index: 0,
            y: 1000.0,
            src_end: 2000,
            row_top: 0.0,
            min_rect_bottom: 0.0,
        };
        assert_eq!(estimated_extent(frontier, 10_000, &[]), 5000.0);
        // A closed body of 1500 bytes behind the frontier: the 1000 pt cover
        // 500 shown bytes, and 8500 are shown in all.
        assert_eq!(
            estimated_extent(frontier, 10_000, &[100..1600]),
            1000.0 * 8500.0 / 500.0
        );
        // One ahead of it: fewer shown bytes are still to come.
        assert_eq!(
            estimated_extent(frontier, 10_000, &[5000..9000]),
            1000.0 * 6000.0 / 2000.0
        );
        // One the frontier ends inside.
        assert_eq!(
            estimated_extent(frontier, 10_000, &[1500..3500]),
            1000.0 * 8000.0 / 1500.0
        );
    }

    #[test]
    fn a_navigation_target_raises_the_budget_only_while_it_lies_ahead() {
        assert!(target_ahead(100, Some(500)));
        assert!(!target_ahead(500, Some(500)), "reached");
        assert!(!target_ahead(900, Some(500)), "passed");
        assert!(!target_ahead(100, None), "no target");
        let options = CommonMarkOptions {
            progressive_measure_blocks: Some(2),
            ..Default::default()
        };
        assert!(matches!(
            continue_budget(&options, 100, Some(500)),
            MeasureBudget::Blocks(16)
        ));
        assert!(matches!(
            continue_budget(&options, 600, Some(500)),
            MeasureBudget::Blocks(2)
        ));
        assert!(matches!(
            continue_budget(&options, 100, None),
            MeasureBudget::Blocks(2)
        ));
    }
    /// egui 0.37 test shims: `end_pass` output must have its texture deltas
    /// cleared before drop, and `CentralPanel::show` takes a `Ui`.
    trait FrameExt {
        fn end_frame(&self) -> egui::FullOutput;
    }
    impl FrameExt for egui::Context {
        fn end_frame(&self) -> egui::FullOutput {
            let mut out = self.end_pass();
            out.textures_delta.clear();
            out
        }
    }
    trait PanelExt {
        fn show_ctx<R>(
            self,
            ctx: &egui::Context,
            add: impl FnOnce(&mut egui::Ui) -> R,
        ) -> egui::InnerResponse<R>;
    }
    impl PanelExt for egui::CentralPanel {
        fn show_ctx<R>(
            self,
            ctx: &egui::Context,
            add: impl FnOnce(&mut egui::Ui) -> R,
        ) -> egui::InnerResponse<R> {
            ctx.root_ui(|root| self.show(root, add))
        }
    }
    #[test]
    fn frontmatter_splits_top_level_key_value_pairs() {
        let pairs =
            parse_frontmatter_pairs("title: My Document\nauthor: Jane Doe\ndate: 2026-08-30\n");
        assert_eq!(
            pairs,
            vec![
                ("title".to_owned(), "My Document".to_owned()),
                ("author".to_owned(), "Jane Doe".to_owned()),
                ("date".to_owned(), "2026-08-30".to_owned()),
            ]
        );
    }

    #[test]
    fn frontmatter_keeps_a_value_containing_a_colon_intact() {
        // Only the *first* colon separates; a URL must not be truncated.
        let pairs = parse_frontmatter_pairs("url: https://example.com/path?a=1\n");
        assert_eq!(
            pairs,
            vec![("url".to_owned(), "https://example.com/path?a=1".to_owned())]
        );
    }

    #[test]
    fn frontmatter_folds_nested_lines_into_the_preceding_value() {
        // Not a YAML parser by design: nested mappings and sequence items are
        // folded into the parent value rather than dropped or mis-split into
        // their own rows.
        let pairs =
            parse_frontmatter_pairs("nested:\n  key: value\nlist:\n  - first\n  - second\n");
        assert_eq!(
            pairs,
            vec![
                ("nested".to_owned(), "key: value".to_owned()),
                ("list".to_owned(), "- first - second".to_owned()),
            ]
        );
    }

    #[test]
    fn frontmatter_ignores_blank_lines_and_survives_leading_junk() {
        let pairs = parse_frontmatter_pairs("\n\nstray\n\ntitle: X\n");
        assert_eq!(
            pairs,
            vec![
                (String::new(), "stray".to_owned()),
                ("title".to_owned(), "X".to_owned()),
            ]
        );
    }

    #[test]
    fn frontmatter_of_only_blank_lines_yields_nothing_to_paint() {
        assert!(parse_frontmatter_pairs("\n   \n").is_empty());
    }

    use super::*;
    use pulldown_cmark::{Event, Options, Parser, Tag};

    /// Paragraph and heading texts that `rtl_block_starts` marks, in order.
    fn rtl_blocks(markdown: &str) -> Vec<String> {
        // As the viewer reads it: prices are no formulas.
        let read = crate::ReadText::new(markdown, Options::all());
        let events: Vec<_> = read.events().collect();
        let starts = rtl_block_starts(&events);
        let mut found: Vec<_> = events
            .iter()
            .filter(|(event, span)| {
                matches!(event, Event::Start(Tag::Paragraph | Tag::Heading { .. }))
                    && starts.contains(&span.start)
            })
            .map(|(_, span)| markdown[span.clone()].trim().to_owned())
            .collect();
        found.dedup();
        found
    }

    #[test]
    fn rtl_blocks_follow_the_first_strong_character() {
        assert_eq!(rtl_blocks("שלום world\n\nworld שלום\n"), vec!["שלום world"]);
        assert_eq!(rtl_blocks("مرحبا\n"), vec!["مرحبا"]);
        // Digits and punctuation are not strong; the first letter decides.
        assert_eq!(rtl_blocks("123, שלום\n"), vec!["123, שלום"]);
        assert!(rtl_blocks("123 456\n").is_empty());
    }

    #[test]
    fn rtl_blocks_ignore_inline_code_for_direction() {
        assert_eq!(rtl_blocks("`code` שלום\n"), vec!["`code` שלום"]);
        // A code token long enough to be cut into rows cannot be merged.
        let long = format!("שלום `{}`\n", "x".repeat(80));
        assert!(rtl_blocks(&long).is_empty());
    }

    #[test]
    fn rtl_blocks_cover_headings_quotes_and_later_item_paragraphs_but_not_leads_or_footnotes() {
        assert_eq!(rtl_blocks("# כותרת\n"), vec!["# כותרת"]);
        assert_eq!(rtl_blocks("> שלום\n"), vec!["שלום"]);
        // An item's lead paragraph belongs to the item.
        assert!(rtl_blocks("- שלום\n\n- עולם\n").is_empty());
        // Its later paragraphs are blocks of their own (devlog 137), in a
        // left-to-right item too.
        assert_eq!(rtl_blocks("- שלום\n\n  עולם\n"), vec!["עולם"]);
        assert_eq!(rtl_blocks("- English\n\n  עולם\n"), vec!["עולם"]);
        assert!(rtl_blocks("- שלום\n\n  English\n").is_empty());
        assert!(rtl_blocks("| א |\n|---|\n| ב |\n").is_empty());
        assert!(rtl_blocks("שלום[^1]\n\n[^1]: עולם\n").is_empty());
    }

    /// Source text of the list items and table cells `rtl_block_starts` marks.
    fn rtl_items_and_cells(markdown: &str) -> Vec<String> {
        let events: Vec<_> = Parser::new_ext(markdown, Options::all())
            .into_offset_iter()
            .collect();
        let starts = rtl_block_starts(&events);
        events
            .iter()
            .filter(|(event, span)| {
                matches!(event, Event::Start(Tag::Item | Tag::TableCell))
                    && starts.contains(&span.start)
            })
            .map(|(_, span)| markdown[span.clone()].trim().to_owned())
            .collect()
    }

    #[test]
    fn rtl_items_follow_their_lead_text() {
        assert_eq!(rtl_items_and_cells("- שלום\n- English\n"), vec!["- שלום"]);
        // A loose item's lead is its first paragraph.
        assert_eq!(rtl_items_and_cells("- שלום\n\n- English\n"), vec!["- שלום"]);
        // The lead ends at the nested list: the outer item is English, the
        // nested one Hebrew.
        assert_eq!(rtl_items_and_cells("- English\n  - שלום\n"), vec!["- שלום"]);
        // A task item's checkbox is part of its lead, tight or loose; the
        // direction comes from the text after it.
        assert_eq!(rtl_items_and_cells("- [ ] שלום\n"), vec!["- [ ] שלום"]);
        assert_eq!(
            rtl_items_and_cells("- [x] שלום\n\n- [ ] English\n"),
            vec!["- [x] שלום"]
        );
        assert!(rtl_items_and_cells("- [ ] English\n").is_empty());
        // A local image is reserved in the item's galley (devlog 141), a
        // remote one is not.
        assert_eq!(
            rtl_items_and_cells("- שלום ![x](a.png)\n"),
            vec!["- שלום ![x](a.png)"]
        );
        assert!(rtl_items_and_cells("- שלום ![x](https://e.com/a.png)\n").is_empty());
    }

    #[test]
    fn rtl_cells_are_judged_one_by_one() {
        assert_eq!(
            rtl_items_and_cells("| א | b |\n|---|---|\n| c | ב |\n"),
            vec!["א", "ב"]
        );
    }

    /// A wide formula's placeholder is split into several glyphs no larger
    /// than twice the body size: epaint rasterizes the replacement glyph at
    /// every size it lays out, so one glyph scaled to 300 px would take
    /// 240×450 px of the font atlas.
    #[test]
    fn wide_formula_placeholders_stay_small_and_exactly_as_wide() {
        let ctx = egui::Context::default();
        let mut checked = false;
        let mut pass = ctx.run_pass(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                let body = egui::TextStyle::Body.resolve(ui.style()).size;
                for width in [12.0_f32, 60.0, 300.0] {
                    let mut job = egui::text::LayoutJob::default();
                    let count =
                        append_math_placeholder(ui, &mut job, 30.0, width, egui::Align::BOTTOM)
                            .expect("the placeholder has an advance");
                    assert!(
                        job.sections
                            .iter()
                            .all(|s| s.format.font_id.size <= 2.0 * body + 0.01),
                        "{width}: a placeholder glyph is larger than twice the body size"
                    );
                    assert!(width < 4.0 * body || count > 1, "{width}: one glyph");
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let row = &galley.rows[0];
                    assert_eq!(row.glyphs.len(), count);
                    assert!(
                        (galley.rect.width() - width).abs() <= 1.0,
                        "{width}: the placeholder is {} wide",
                        galley.rect.width()
                    );
                    assert!((row.size.y - 30.0).abs() < 0.01, "row {}", row.size.y);
                }
                checked = true;
            });
        });
        pass.textures_delta.clear();
        assert!(checked);
    }

    #[test]
    fn rtl_blocks_take_inline_math_only_over_the_page_background() {
        let math = cfg!(feature = "math");
        let marked = |markdown: &str| !rtl_blocks(markdown).is_empty();
        // A formula's box is reserved in the galley (`render_rtl_block`)…
        assert_eq!(marked("שלום $x^2$ עולם\n"), math);
        assert_eq!(marked("# שלום $x^2$\n"), math);
        assert_eq!(
            rtl_items_and_cells("- שלום $x^2$\n").len(),
            usize::from(math)
        );
        // …and painted over a patch of the page background. Blockquotes and
        // alerts only draw a bar; in a table cell the patch repeats the row's
        // stripe (devlog 140); in a link the placeholder lies inside the
        // link's click range (devlog 144).
        assert_eq!(marked("> שלום $x^2$ עולם\n"), math);
        assert_eq!(marked("[שלום $x^2$](a.md) עולם\n"), math);
        assert_eq!(marked("שלום [$x^2$](a.md) עולם\n"), math);
        assert_eq!(
            rtl_items_and_cells("| a |\n|---|\n| שלום $x^2$ |\n").len(),
            usize::from(math)
        );
        // Currency is text, with or without math.
        assert!(marked("שלום $5 ו-$10\n"));
    }

    #[test]
    fn rtl_blocks_skip_paragraphs_with_widgets() {
        // A local image is reserved in the galley (devlog 141), also inside a
        // link (devlog 155); a remote one may be drawn as a button.
        assert_eq!(rtl_blocks("שלום ![x](a.png)\n"), vec!["שלום ![x](a.png)"]);
        assert!(rtl_blocks("שלום ![x](https://e.com/a.png)\n").is_empty());
        assert_eq!(
            rtl_blocks("שלום [![x](a.png)](b.md)\n"),
            vec!["שלום [![x](a.png)](b.md)"]
        );
        assert!(rtl_blocks("שלום [![x](https://e.com/a.png)](b.md)\n").is_empty());
        // Alt text does not set the direction.
        assert!(rtl_blocks("![שלום](a.png) hello\n").is_empty());
        // A table cell with an image keeps the left-to-right path.
        let cell_starts = |markdown: &str| {
            let events: Vec<_> = Parser::new_ext(markdown, Options::all())
                .into_offset_iter()
                .collect();
            rtl_block_starts(&events).len()
        };
        assert_eq!(cell_starts("| a |\n|---|\n| שלום |\n"), 1);
        assert_eq!(cell_starts("| a |\n|---|\n| שלום ![x](a.png) |\n"), 0);
        assert!(rtl_blocks("שלום <b>עולם</b>\n").is_empty());
        assert_eq!(
            rtl_blocks("שלום [קישור](a.md)\n"),
            vec!["שלום [קישור](a.md)"]
        );
    }

    // Snapshot scanner output so ranges and raw/rendered identities stay explicit.
    fn segment_snapshot(text: &str, start: usize) -> Vec<(String, Range<usize>, String, bool)> {
        let mut snapshots = Vec::new();
        visit_emoji_text_segments(text, &(start..start + text.len()), |segment| {
            snapshots.push((
                segment.rendered.to_owned(),
                segment.source_range,
                segment.raw.to_owned(),
                segment.replaced,
            ));
        });
        snapshots
    }

    // Collect highlight output only in tests; production emission stays borrowed.
    fn highlight_snapshot(
        text: &str,
        span: &Range<usize>,
        ranges: &[Range<usize>],
        active: Option<&Range<usize>>,
    ) -> Vec<(String, HighlightKind)> {
        let mut snapshots = Vec::new();
        visit_highlight_segments(text, span, ranges, active, |segment, kind| {
            snapshots.push((segment.to_owned(), kind));
        });
        snapshots
    }

    // Exercise expansion at pulldown event boundaries without invoking egui painting.
    fn expanded_visible_text(markdown: &str) -> String {
        let mut visible = String::new();
        let mut image_depth = 0usize;
        let mut code_block_depth = 0usize;

        for (event, span) in Parser::new_ext(markdown, Options::all()).into_offset_iter() {
            match event {
                Event::Start(Tag::Image { .. }) => image_depth += 1,
                Event::End(pulldown_cmark::TagEnd::Image) => image_depth -= 1,
                Event::Start(Tag::CodeBlock(_)) => code_block_depth += 1,
                Event::End(pulldown_cmark::TagEnd::CodeBlock) => code_block_depth -= 1,
                Event::Text(text)
                    if emoji_expansion_is_eligible(image_depth > 0, code_block_depth > 0) =>
                {
                    visit_emoji_text_segments(&text, &span, |segment| {
                        visible.push_str(segment.rendered);
                    });
                }
                Event::Text(text) | Event::Code(text) => visible.push_str(&text),
                _ => {}
            }
        }
        visible
    }

    #[test]
    fn table_cells_measure_inline_code_with_the_monospace_font() {
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            let mut style = ui.style().as_ref().clone();
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
            style
                .text_styles
                .insert(egui::TextStyle::Monospace, egui::FontId::monospace(14.0));
            ui.set_style(style);
            let cache = CommonMarkCache::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let code = "iiiiiiiiiiiiiiiiiiiiiiii";
            let body_font = egui::TextStyle::Body.resolve(ui.style());
            let mono_font = egui::FontId::new(body_font.size, egui::FontFamily::Monospace);
            let body_width = ui
                .painter()
                .layout_no_wrap(code.to_owned(), body_font, egui::Color32::WHITE)
                .size()
                .x;
            let mono_width = ui
                .painter()
                .layout_no_wrap(code.to_owned(), mono_font, egui::Color32::WHITE)
                .size()
                .x;
            assert!(
                mono_width > body_width,
                "expected monospace code to be wider: body={body_width} mono={mono_width}"
            );

            // `wrapped_text_height` subtracts 8 px before layout. Choose a
            // width where Body still fits but the rendered monospace code
            // must wrap, exposing the old one-line row-height estimate.
            let column_width = (body_width + mono_width) * 0.5 + 8.0;
            let cell = vec![(Event::Code(code.into()), 0..code.len())];
            let options = CommonMarkOptions::default();

            let height = table_cell_height(&cell, line_height, &cache, ui, column_width, &options);
            assert!(height >= line_height * 2.0);
            assert!(
                height < line_height * 3.0,
                "two visual lines should not reserve a third: {height}"
            );
        });
        let _ = ctx.end_frame();
    }

    #[test]
    fn table_body_line_height_respects_typography_configuration() {
        use egui_commonmark_backend_extended::typography::Measurement;

        egui::__run_test_ui(|ui| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let natural = ui.text_style_height(&egui::TextStyle::Body).max(font.size);
            let mut options = CommonMarkOptions::default();
            // epaint 0.37 snaps row heights to the pixel grid; the reserved
            // table row height must match what paint uses.
            let ppp = ui.ctx().pixels_per_point();
            let snap = |height: f32| (height * ppp).round() / ppp;

            assert!((body_line_height(ui, &options) - snap(natural)).abs() < 0.01);

            options.typography.line_height = Some(Measurement::Multiplier(1.5));
            assert!((body_line_height(ui, &options) - snap(font.size * 1.5)).abs() < 0.01);

            options.typography.line_height = Some(Measurement::Pixels(27.0));
            assert!((body_line_height(ui, &options) - 27.0).abs() < 0.01);

            options.typography.line_height = Some(Measurement::Pixels(19.5));
            assert!(
                (body_line_height(ui, &options) - snap(19.5)).abs() < 0.01,
                "a fractional line box reserves the pixel-snapped height"
            );

            options.typography.line_height = Some(Measurement::Pixels(1.0));
            let clamped = body_line_height(ui, &options);
            assert!(
                (clamped - snap(natural)).abs() < 0.01,
                "configured={clamped} natural={natural}"
            );
        });
    }

    #[test]
    fn table_cells_accumulate_rows_from_multiple_chunked_code_events() {
        egui::__run_test_ui(|ui| {
            let first = "a".repeat(60);
            let second = "b".repeat(60);
            let cell = vec![
                (Event::Code(first.into()), 0..60),
                (Event::Text(" between ".into()), 60..69),
                (Event::Code(second.into()), 69..129),
            ];

            assert_eq!(
                cell_visual_lines(&cell, ui, 2_000.0, &CommonMarkOptions::default()),
                4
            );
        });
    }

    #[test]
    fn table_cells_measure_short_code_with_the_width_left_by_text() {
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            let mut style = ui.style().as_ref().clone();
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
            style
                .text_styles
                .insert(egui::TextStyle::Monospace, egui::FontId::monospace(14.0));
            ui.set_style(style);
            let plain = "iiiiiiiiiiii";
            let code = "iiiiiiiiiiii";
            let body_font = egui::TextStyle::Body.resolve(ui.style());
            let code_font = egui::FontId::new(body_font.size, egui::FontFamily::Monospace);
            let plain_width = ui
                .painter()
                .layout_no_wrap(plain.to_owned(), body_font.clone(), egui::Color32::WHITE)
                .size()
                .x;
            let code_as_body_width = ui
                .painter()
                .layout_no_wrap(code.to_owned(), body_font, egui::Color32::WHITE)
                .size()
                .x;
            let code_width = ui
                .painter()
                .layout_no_wrap(code.to_owned(), code_font, egui::Color32::WHITE)
                .size()
                .x;
            assert!(
                code_width > code_as_body_width,
                "expected code to be wider: body={code_as_body_width} code={code_width}"
            );

            // Body-only estimation fits, and either run fits alone, but the
            // real mixed-font line does not.
            let body_total = plain_width + code_as_body_width;
            let mixed_total = plain_width + code_width;
            let column_width = (body_total + mixed_total) * 0.5 + TABLE_CELL_INSET;
            let cell = vec![
                (Event::Text(plain.into()), 0..plain.len()),
                (
                    Event::Code(code.into()),
                    plain.len()..plain.len() + code.len(),
                ),
            ];

            assert_eq!(
                cell_visual_lines(&cell, ui, column_width, &CommonMarkOptions::default()),
                2
            );
        });
        let _ = ctx.end_frame();
    }

    #[test]
    fn table_cells_reserve_extra_height_for_inline_math() {
        egui::__run_test_ui(|ui| {
            let cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let cell = vec![(Event::InlineMath(r"\frac{a}{b}".into()), 0..11)];

            assert!(
                table_cell_height(&cell, line_height, &cache, ui, 120.0, &options)
                    >= line_height * 2.0
            );
        });
    }

    #[cfg(feature = "math")]
    #[test]
    fn a_cell_mixing_text_and_one_rendered_formula_is_one_row_tall() {
        // A header like `$\chi^2$ (60 pts)` used to reserve the text line plus
        // the formula plus spacing, about three lines for one row of content.
        egui::__run_test_ui(|ui| {
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let formula = egui::vec2(18.0, line_height * 1.3);
            crate::seed_inline_math_size_for_test(ui, &mut cache, r"\chi^2", &options, formula);
            let cell = vec![
                (Event::InlineMath(r"\chi^2".into()), 0..8),
                (Event::Text(" (60 pts)".into()), 8..17),
            ];

            let height = table_cell_height(&cell, line_height, &cache, ui, 200.0, &options);
            let one_row =
                (formula.y + line_height * 0.5).max(line_height + ui.spacing().item_spacing.y);
            assert!(
                (height - one_row).abs() < 0.01,
                "expected one row ({one_row}), got {height} (line height {line_height})"
            );
        });
    }

    #[cfg(feature = "math")]
    #[test]
    fn a_mixed_cell_too_wide_for_its_column_keeps_the_cumulative_reservation() {
        // The one-row shortcut must not apply when the pieces cannot share a
        // row, or the wrapped formula is clipped.
        egui::__run_test_ui(|ui| {
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let formula = egui::vec2(90.0, line_height * 1.3);
            crate::seed_inline_math_size_for_test(ui, &mut cache, r"\chi^2", &options, formula);
            let cell = vec![
                (Event::InlineMath(r"\chi^2".into()), 0..8),
                (Event::Text(" (sixty points in total)".into()), 8..32),
            ];

            let height = table_cell_height(&cell, line_height, &cache, ui, 120.0, &options);
            assert!(
                height >= line_height + formula.y + line_height * 0.5,
                "a wrapping cell must reserve text and formula rows, got {height}"
            );
        });
    }

    #[cfg(feature = "math")]
    #[test]
    fn an_unrendered_formula_keeps_the_conservative_reservation() {
        egui::__run_test_ui(|ui| {
            let cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let cell = vec![
                (Event::InlineMath(r"\chi^2".into()), 0..8),
                (Event::Text(" (60 pts)".into()), 8..17),
            ];

            let height = table_cell_height(&cell, line_height, &cache, ui, 200.0, &options);
            assert!(height >= line_height * 3.0, "got {height}");
        });
    }

    #[test]
    fn table_cell_reserves_height_for_an_image_of_known_size() {
        // The size an image was last painted at is what its row must reserve.
        egui::__run_test_ui(|ui| {
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);

            let cell = vec![(
                Event::Start(Tag::Image {
                    link_type: pulldown_cmark::LinkType::Inline,
                    dest_url: "chart.png".into(),
                    title: "".into(),
                    id: "".into(),
                }),
                0..10,
            )];

            let without = table_cell_height(&cell, line_height, &cache, ui, 120.0, &options);

            let uri = crate::Image::new("chart.png", &options).uri;
            cache.observe_image_size_for_test(&uri, egui::vec2(120.0, 400.0));
            let with = table_cell_height(&cell, line_height, &cache, ui, 120.0, &options);

            assert!(
                with >= 400.0,
                "row must reserve the painted image height, got {with}"
            );
            assert!(
                with > without,
                "a known image size must not shrink the reservation ({with} vs {without})"
            );
        });
    }

    #[test]
    fn a_cached_image_size_does_not_leak_into_text_only_cells() {
        // Guards the blast radius: seeding a known image size must change the
        // height of cells that contain that image and nothing else.
        egui::__run_test_ui(|ui| {
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            let cell = vec![(Event::Text("plain".into()), 0..5)];

            let before = table_cell_height(&cell, line_height, &cache, ui, 120.0, &options);

            let uri = crate::Image::new("chart.png", &options).uri;
            cache.observe_image_size_for_test(&uri, egui::vec2(120.0, 400.0));
            let after = table_cell_height(&cell, line_height, &cache, ui, 120.0, &options);

            assert_eq!(
                before, after,
                "a text-only cell must not change when some image's size becomes known"
            );
        });
    }

    /// One strong word made the whole cell count as strong, and its row was
    /// up to two lines too high (md-viewer devlog 253).
    #[test]
    fn a_strong_word_does_not_make_its_whole_cell_wider() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let body = fonts.families[&egui::FontFamily::Proportional].clone();
        // The body's own face: strong text is then exactly as wide.
        let family = egui_commonmark_backend_extended::misc::STRONG_FONT_FAMILY;
        fonts
            .families
            .insert(egui::FontFamily::Name(family.into()), body);
        ctx.set_fonts(fonts);
        let options = CommonMarkOptions {
            use_strong_font_family: true,
            ..Default::default()
        };
        let cell = |text: &'static str| {
            let events = pulldown_cmark::Parser::new(text).into_offset_iter();
            events.collect::<Vec<_>>()
        };
        let words = "words in a cell that wraps over quite a few rows of its column ".repeat(6);
        let words: &'static str = words.leak();
        let plain = cell(words);
        let mixed = cell(format!("**one** {words}").leak());
        let mixed_plain = cell(format!("one {words}").leak());
        let mut compared = 0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let cache = CommonMarkCache::default();
            let height = |cell: &[(pulldown_cmark::Event, Range<usize>)], width: f32| {
                table_cell_height(cell, 20.0, &cache, ui, width, &options)
            };
            for width in [120.0, 160.0, 200.0, 240.0] {
                assert!(height(&plain, width) > 60.0);
                let more = height(&mixed, width) - height(&mixed_plain, width);
                assert!(more.abs() <= 20.0, "{more} too high at {width}");
                compared += 1;
            }
        });
        output.textures_delta.clear();
        assert!(compared >= 4);
    }

    #[test]
    fn fitted_columns_leave_room_for_the_visible_table_frame() {
        egui::__run_test_ui(|ui| {
            let table_bound = 360.0;
            let desired = [400.0, 500.0, 600.0];
            let (frame, widths, column_budget) =
                framed_table_widths(ui, &desired, &[40.0; 3], table_bound, false);
            let column_space = ui.spacing().item_spacing.x * desired.len().saturating_sub(1) as f32;
            let visible_width =
                widths.iter().sum::<f32>() + column_space + frame.total_margin().sum().x;

            assert!((visible_width - table_bound).abs() < 0.01);
            assert!((widths.iter().sum::<f32>() - column_budget).abs() < 0.01);
        });
    }

    fn render_resizable_table_widths(
        ctx: &egui::Context,
        table_id: Id,
        table_bound: f32,
        initial_widths: &[f32],
    ) -> Vec<f32> {
        ctx.begin_pass(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, 240.0),
            )),
            ..Default::default()
        });
        let mut rendered_widths = Vec::new();
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_width(table_bound);
            ui.set_max_width(table_bound);
            let mut builder = egui_extras::TableBuilder::new(ui)
                .id_salt(table_id.with("_wrapped"))
                .resizable(true);
            for width in initial_widths {
                builder = builder.column(
                    egui_extras::Column::initial(*width)
                        .resizable(true)
                        .at_least(40.0),
                );
            }
            builder.body(|body| rendered_widths = body.widths().to_vec());
            store_table_column_widths(ui, table_id, &rendered_widths);
        });
        let _ = ctx.end_frame();
        rendered_widths
    }

    #[test]
    fn resizable_table_widths_stick_across_bound_changes() {
        let ctx = egui::Context::default();
        let table_id = Id::unique("responsive-table");
        let initial = render_resizable_table_widths(&ctx, table_id, 180.0, &[60.0, 80.0]);
        let same_bound = render_resizable_table_widths(&ctx, table_id, 180.0, &[90.0, 110.0]);
        assert_eq!(
            same_bound, initial,
            "stable bounds must retain cached widths"
        );

        // Pane-width changes must never disturb the columns: widening leaves
        // the layout alone (`auto_shrink` closes any gap), and shrinking lets
        // the outer horizontal scroller absorb the overflow. A sidebar drag
        // reflows the pane, not the table.
        let wider = render_resizable_table_widths(&ctx, table_id, 360.0, &[120.0, 160.0]);
        assert_eq!(wider, initial, "growing the bound must retain widths");
        let narrower = render_resizable_table_widths(&ctx, table_id, 120.0, &[40.0, 60.0]);
        assert_eq!(narrower, initial, "shrinking the bound must retain widths");
    }

    #[test]
    fn fitted_table_columns_balance_fairness_and_content_demand() {
        let widths = fit_column_widths(&[60.0, 500.0, 120.0], 360.0, &[40.0; 3]);

        assert!((widths.iter().sum::<f32>() - 360.0).abs() < 0.1);
        assert!(widths[1] > widths[2] && widths[2] > widths[0]);
        assert!(widths.iter().all(|width| *width >= 40.0));
    }

    #[test]
    fn fitted_table_columns_keep_minimum_for_horizontal_overflow() {
        assert_eq!(
            fit_column_widths(&[100.0, 200.0, 300.0], 100.0, &[40.0; 3]),
            vec![40.0; 3]
        );
    }

    #[test]
    fn fitted_table_columns_respect_individual_header_floors() {
        let minimums = [40.0, 72.0, 88.0];
        let widths = fit_column_widths(&[100.0, 300.0, 240.0], 300.0, &minimums);

        assert!((widths.iter().sum::<f32>() - 300.0).abs() < 0.1);
        assert!(widths
            .iter()
            .zip(minimums)
            .all(|(width, minimum)| *width >= minimum));
    }

    #[test]
    fn header_floors_overflow_instead_of_splitting_words() {
        let minimums = [40.0, 92.0, 96.0];

        assert_eq!(
            fit_column_widths(&[100.0, 300.0, 240.0], 180.0, &minimums),
            minimums
        );
    }

    /// Text the width bounds accept, in the scripts the test fonts have.
    const BOUNDED_TEXTS: &[&str] = &[
        "",
        " ",
        "a",
        "AVAWAYToTaWaVoyage Lt. Fy. P.J.",
        "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii",
        "WWWWWWWWWWWWWWWWWWWWMMMMMMMMMMMMMMM",
        "  leading and trailing spaces  ",
        "0123456789 +-*/=<>()[]{} !\"#$%&'?@\\^_`|~",
        "Ærøskøbing façade naïve coöperate ¿Qué? «quotes» ±§¶",
        "Ŧħę łăżÿ ƒőχ ǅ",
        "Γειά σου κόσμε ΑΒΓΔ",
        "Привет мир ЖЩЫЮ",
        "en–dash em—dash “curly” ‘single’ … †‡•",
        "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod \
         tempor incididunt ut labore et dolore magna aliqua Ut enim ad minim \
         veniam quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea \
         commodo consequat Duis aute irure dolor in reprehenderit in voluptate",
        "fn main() { let x_value = vec![1, 2, 3]; }",
    ];

    /// `__run_test_ui` with egui's default fonts (it installs none, so no
    /// character has a glyph), at `pixels_per_point`.
    fn run_ui_with_fonts(pixels_per_point: f32, add_contents: impl FnMut(&mut Ui)) {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(pixels_per_point);
        let mut add_contents = add_contents;
        ctx.run_ui(egui::RawInput::default(), |ui| add_contents(ui))
            .drop_without_applying_deltas();
    }

    #[test]
    fn width_bound_is_at_least_the_unwrapped_width() {
        for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
            run_ui_with_fonts(pixels_per_point, |ui| {
                let mut bounds = TableWidthBounds::new(ui);
                let fonts = [bounds.body.font_id.clone(), bounds.code.font_id.clone()];
                for (bound, font) in [&mut bounds.body, &mut bounds.code].into_iter().zip(fonts) {
                    for text in BOUNDED_TEXTS {
                        let width = ui
                            .painter()
                            .layout_no_wrap((*text).to_owned(), font.clone(), egui::Color32::WHITE)
                            .size()
                            .x;
                        let bounded = bound
                            .bound(ui, text)
                            .unwrap_or_else(|| panic!("no bound for {text:?}"));
                        assert!(
                            bounded >= width,
                            "{text:?} in {font:?} at {pixels_per_point}x: bound {bounded} < {width}"
                        );
                        // Close enough to settle most cells.
                        assert!(
                            bounded <= width * 1.2 + 2.0,
                            "{text:?} in {font:?}: bound {bounded} far above {width}"
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn width_bound_refuses_text_shaping_may_widen() {
        run_ui_with_fonts(1.0, |ui| {
            let mut bounds = TableWidthBounds::new(ui);
            for text in [
                "two\nlines",
                "tab\there",
                "שלום",
                "مرحبا",
                "e\u{301}",
                "नमस्ते",
                "สวัสดี",
                "a 😀 b",
                "❤\u{FE0F}",
                "→ ✔ ★",
                "zero\u{200B}width",
                "soft\u{AD}hyphen",
                // Allowed, but the test fonts have no glyph for it.
                "中文",
            ] {
                assert_eq!(bounds.body.bound(ui, text), None, "{text:?}");
            }
            bounds.body.enabled = false;
            assert_eq!(bounds.body.bound(ui, "plain"), None);
        });
        // The test fonts lack most of these scripts, so the refusal above
        // may come from a missing glyph: check the character rule itself.
        for c in [
            '\n', '\t', 'ש', 'م', '\u{301}', 'न', '\u{94D}', 'ส', '😀', '\u{FE0F}', '→', '✔',
            '\u{200B}', '\u{AD}', '\u{483}',
        ] {
            assert!(!shapes_one_glyph_per_char(c), "{c:?}");
        }
        for c in [
            'a', 'Z', ' ', '~', 'é', 'Ж', 'Ω', '—', '中', 'あ', 'ア', '한', '！',
        ] {
            assert!(shapes_one_glyph_per_char(c), "{c:?}");
        }
        run_ui_with_fonts(1.0, |_| {});
    }

    #[test]
    fn max_by_bounds_is_the_full_maximum() {
        let values = [3.0_f32, 17.0, 9.0, 17.5, 1.0, 12.0];
        let mut computed = Vec::new();
        // Bounds above each value, one unknown.
        let max = max_by_bounds(
            values.iter().copied().enumerate(),
            2.0,
            |(index, value)| (*index != 4).then_some(value + 1.0),
            |(index, value)| {
                computed.push(*index);
                *value
            },
        );
        assert_eq!(max, 17.5);
        // The unknown one, then the two whose bound beats 17.5.
        assert_eq!(computed, vec![4, 3, 1]);
        assert_eq!(
            max_by_bounds(values.iter().copied(), 40.0, |v| Some(*v), |v| *v),
            40.0
        );
        assert_eq!(
            max_by_bounds(values.iter().copied(), 0.0, |_| None, |v| *v),
            17.5
        );
    }

    /// The cells of the first table in `markdown`, header first.
    fn table_cells(markdown: &str) -> Vec<Vec<(Event<'static>, Range<usize>)>> {
        let events: Vec<_> =
            pulldown_cmark::Parser::new_ext(markdown, pulldown_cmark::Options::all())
                .into_offset_iter()
                .map(|(event, span)| (event.into_static(), span))
                .collect();
        let mut iter = events.into_iter().enumerate().peekable();
        while let Some((_, (event, _))) = iter.next() {
            if matches!(event, Event::Start(Tag::Table(_))) {
                break;
            }
        }
        let table = parse_table(&mut iter);
        table
            .header
            .into_iter()
            .chain(table.rows.into_iter().flatten())
            .collect()
    }

    #[test]
    fn bounded_cells_measure_like_shaped_cells() {
        let markdown = "| a | b | c |\n|---|---|---|\n\
            | short | | plain words that wrap in a narrow column |\n\
            | `code` | `a` `b` `c` code pieces | **bold** and *em* and [a link](x.md) |\n\
            | Ærøskøbing Привет Γειά | text then `code_at_the_end_of_a_long_cell_value_past_the_split_point_of_56` | ~~struck~~ words |\n\
            | line<br>break | [x] task-like | soft\\\nbreak |\n\
            | 😀 emoji | שלום | footnote[^1] |\n\
            | WWWWWWWWWWWWWWWWWW | iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii | x |\n\n\
            [^1]: note\n";
        let cells = table_cells(markdown);
        assert!(cells.len() >= 21, "fixture parsed {} cells", cells.len());
        run_ui_with_fonts(1.0, |ui| {
            let cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = 20.0;
            let mut bounds = TableWidthBounds::new(ui);
            let mut unbounded = TableWidthBounds::new(ui);
            unbounded.body.enabled = false;
            unbounded.code.enabled = false;
            let mut settled = 0;
            for cell in &cells {
                let mut width = 20.0;
                while width <= 820.0 {
                    let shaped_before = table_texts_shaped_for_test();
                    let bounded = bounded_table_cell_height(
                        cell,
                        line_height,
                        &cache,
                        ui,
                        width,
                        &options,
                        &mut bounds,
                    );
                    settled += usize::from(table_texts_shaped_for_test() == shaped_before);
                    let shaped = bounded_table_cell_height(
                        cell,
                        line_height,
                        &cache,
                        ui,
                        width,
                        &options,
                        &mut unbounded,
                    );
                    assert_eq!(bounded, shaped, "{cell:?} at width {width}");
                    width += 3.5;
                }
            }
            assert!(
                settled > 500,
                "only {settled} cell widths settled by bounds"
            );
        });
    }

    #[test]
    fn inline_code_floor_covers_short_code_only() {
        egui::__run_test_ui(|ui| {
            let body = egui::TextStyle::Body.resolve(ui.style());
            let mono = egui::FontId::new(body.size, egui::FontFamily::Monospace);
            let width = |text: &str| {
                ui.painter()
                    .layout_no_wrap(text.to_owned(), mono.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            };

            let prose = vec![(Event::Text("budget_mb".into()), 0..9)];
            assert_eq!(inline_code_floor(ui, &prose), 0.0);

            let short = vec![
                (Event::Text("see ".into()), 0..4),
                (Event::Code("budget_mb".into()), 4..15),
            ];
            assert!(inline_code_floor(ui, &short) >= width("budget_mb"));

            let long = "a_thirty_character_identifier_";
            let long_cell = vec![(Event::Code(long.into()), 0..32)];
            assert_eq!(long.chars().count(), 30);
            assert_eq!(inline_code_floor(ui, &long_cell), 0.0);
        });
    }

    #[test]
    fn header_floor_uses_the_widest_unicode_word() {
        egui::__run_test_ui(|ui| {
            let required = unbreakable_text_width(ui, "Required");
            let allowed_types = unbreakable_text_width(ui, "Allowed Types");

            assert_eq!(required, natural_text_width(ui, "Required").max(40.0));
            assert_eq!(
                allowed_types,
                natural_text_width(ui, "Allowed")
                    .max(natural_text_width(ui, "Types"))
                    .max(40.0)
            );
        });
    }

    #[test]
    fn fitted_table_columns_scale_proportionally_to_fill_available_width() {
        let widths = fit_column_widths(&[60.0, 80.0, 120.0], 260.0, &[40.0; 3]);
        assert_eq!(widths, vec![60.0, 80.0, 120.0]);

        let scaled = fit_column_widths(&[60.0, 80.0, 120.0], 520.0, &[40.0; 3]);
        assert_eq!(scaled, vec![120.0, 160.0, 240.0]);
        assert!((scaled.iter().sum::<f32>() - 520.0).abs() < 0.1);
    }

    #[test]
    fn fitted_table_columns_normalize_demands_below_the_minimum() {
        let widths = fit_column_widths(&[10.0, 100.0], 120.0, &[40.0; 2]);

        assert!((widths.iter().sum::<f32>() - 120.0).abs() < 0.1);
        assert!(widths[0] >= 40.0 && widths[1] >= 40.0);
        assert!(widths[1] > widths[0]);
    }

    #[test]
    fn fitted_table_columns_weight_space_by_unmet_width() {
        let widths = fit_column_widths(&[200.0, 400.0, 300.0], 600.0, &[40.0; 3]);

        assert!((widths.iter().sum::<f32>() - 600.0).abs() < 0.1);
        assert!(widths[1] > widths[2] && widths[2] > widths[0]);
    }

    #[test]
    fn fitted_table_columns_are_continuous_across_equal_share() {
        let below = fit_column_widths(&[200.0, 400.0, 300.0], 599.9, &[40.0; 3]);
        let above = fit_column_widths(&[200.0, 400.0, 300.0], 600.1, &[40.0; 3]);

        assert!(
            below
                .iter()
                .zip(above)
                .all(|(left, right)| (left - right).abs() < 0.2),
            "column widths jumped across a 0.2 px resize: {below:?}"
        );
    }

    #[test]
    fn fitted_table_columns_keep_outlier_neighbors_ordered() {
        let desired = [60.0, 70.0, 10_000.0];
        let widths = fit_column_widths(&desired, 200.0, &[40.0; 3]);

        assert!((widths.iter().sum::<f32>() - 200.0).abs() < 0.1);
        assert!(widths[2] > widths[1] && widths[1] > widths[0]);
        assert!(widths
            .iter()
            .zip(desired)
            .all(|(width, wanted)| *width >= 40.0 && *width <= wanted));
    }

    #[test]
    fn fitted_table_columns_keep_total_with_extreme_outlier() {
        let desired = [60.0, 70.0, 1.0e10];
        let widths = fit_column_widths(&desired, 200.0, &[40.0; 3]);

        assert!((widths.iter().sum::<f32>() - 200.0).abs() < 0.1);
        assert!(widths[2] > widths[1] && widths[1] > widths[0]);
    }

    #[test]
    fn fitted_table_columns_handle_a_single_column() {
        assert_eq!(fit_column_widths(&[500.0], 200.0, &[40.0]), vec![200.0]);
    }

    #[test]
    fn fitted_table_columns_keep_equal_demands_equal() {
        let widths = fit_column_widths(&[300.0, 300.0, 300.0], 600.0, &[40.0; 3]);

        assert!((widths[0] - widths[1]).abs() < 0.01);
        assert!((widths[1] - widths[2]).abs() < 0.01);
    }

    const REPLAY_TEXTS: &[&str] = &[
        "",
        "a",
        "word",
        "two words",
        "eiusmod ut render viewer markdown labore dolore magna aliqua",
        "trailing space ",
        "  two leading spaces",
        "averyveryverylongunbreakabletokenwithoutanyspaces",
        "`code` and **bold** text, with punctuation; and more!",
        "a-dashed-compound-word and www.example.com/a/path?query=1",
        "non\u{a0}breaking\u{a0}spaces\u{a0}only here",
        "中文混合 English 文本，还有更多的中文字符在这里",
        "日本語のテキスト「かぎかっこ」と、句読点。",
        "emoji 😀 in a cell 👍🏽 with ❤️ more",
        "tab\tseparated\tcells",
        "combining e\u{301} accents and Ångström",
        // A dash is preferred over later punctuation in the same row.
        "alpha-beta.gamma.delta-epsilon.zeta.eta-theta.iota",
        // An ideograph followed by a Latin letter is a break candidate of its
        // own (not only the position before the next ideograph).
        "中a中b中c中d中e中f中g中h中i中j中k中l",
    ];

    #[test]
    fn replay_wrap_matches_a_full_layout() {
        // `replay_wrap` re-implements epaint's line breaking over the
        // unwrapped glyphs (devlog 102). Its answer decides table row heights,
        // so it must equal a full layout at every width, not just near one
        // boundary: sweep every quarter point from 1 pt to past the natural
        // width, in the body font and in the monospace font inline code uses.
        egui::__run_test_ui(|ui| {
            let body = egui::TextStyle::Body.resolve(ui.style());
            let code = egui::FontId::new(body.size, egui::FontFamily::Monospace);
            let mut compared = 0;
            for font_id in [&body, &code] {
                for &text in REPLAY_TEXTS {
                    let natural = ui
                        .painter()
                        .layout_no_wrap(text.to_owned(), font_id.clone(), egui::Color32::WHITE)
                        .size()
                        .x;
                    let mut wrap_width = 1.0;
                    while wrap_width <= natural + 8.0 {
                        let galley = ui.painter().layout(
                            text.to_owned(),
                            font_id.clone(),
                            egui::Color32::WHITE,
                            wrap_width,
                        );
                        let full = WrapReplay {
                            rows: galley.rows.len(),
                            last_row_width: galley.rows.last().map_or(0.0, |r| r.rect().width()),
                        };
                        if let Some(replayed) = replay_wrap(ui, text, font_id, wrap_width) {
                            assert_eq!(
                                replayed, full,
                                "{text:?} ({font_id:?}) at wrap width {wrap_width}"
                            );
                            compared += 1;
                        }
                        if *font_id == body {
                            assert_eq!(
                                wrapped_text_height(ui, text, wrap_width + TABLE_CELL_INSET, 20.0),
                                20.0 * full.rows.max(1) as f32,
                                "{text:?} at wrap width {wrap_width}"
                            );
                        }
                        wrap_width += 0.25;
                    }
                }
            }
            assert!(
                compared > 10_000,
                "only {compared} replayed widths were compared"
            );
        });
    }

    #[test]
    fn cell_line_count_is_the_same_with_and_without_the_replay() {
        // `cell_visual_lines` replays a label that starts a row and lays out
        // the rest; the line count must match laying every label out.
        let markdown = "| a | b | c |\n|---|---|---|\n\
            | plain words that wrap in a narrow column | `inline_code_value` then text | **bold** and *em* mixed |\n\
            | short | `a` `b` `c` code pieces | 中文 and English, mixed together |\n\
            | a-dashed-compound-word.with.dots | [x] task-like text | text then `code_at_the_end_of_a_long_cell_value` |\n";
        let events: Vec<_> =
            pulldown_cmark::Parser::new_ext(markdown, pulldown_cmark::Options::ENABLE_TABLES)
                .into_offset_iter()
                .collect();
        let mut iter = events.into_iter().enumerate().peekable();
        while let Some((_, (event, _))) = iter.next() {
            if matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Table(_))
            ) {
                break;
            }
        }
        let table = parse_table(&mut iter);
        let cells: Vec<_> = table
            .header
            .iter()
            .chain(table.rows.iter().flatten())
            .collect();
        assert!(
            cells.len() >= 12,
            "the fixture table did not parse: {} cells",
            cells.len()
        );
        egui::__run_test_ui(|ui| {
            let mut compared = 0;
            for cell in &cells {
                let mut width = 20.0;
                while width <= 420.0 {
                    assert_eq!(
                        cell_visual_lines_with(
                            cell,
                            ui,
                            width,
                            &CommonMarkOptions::default(),
                            true
                        ),
                        cell_visual_lines_with(
                            cell,
                            ui,
                            width,
                            &CommonMarkOptions::default(),
                            false
                        ),
                        "cell {cell:?} at column width {width}"
                    );
                    compared += 1;
                    width += 0.5;
                }
            }
            assert!(compared > 5_000);
        });
    }

    #[test]
    fn replay_wrap_answers_for_single_left_to_right_paragraphs() {
        // The equality tests above would pass if the replay always fell back
        // to a full layout, so pin which texts it must answer itself.
        egui::__run_test_ui(|ui| {
            let font_id = egui::TextStyle::Body.resolve(ui.style());
            for &text in REPLAY_TEXTS {
                assert!(
                    replay_wrap(ui, text, &font_id, 40.0).is_some(),
                    "{text:?} fell back to a full layout"
                );
            }
            assert_eq!(replay_wrap(ui, "two\nlines", &font_id, 400.0), None);
            assert_eq!(replay_wrap(ui, "עברית עם English", &font_id, 400.0), None);
            assert_eq!(replay_wrap(ui, "عربي", &font_id, 400.0), None);
            assert!(
                replay_wrap(ui, "eiusmod ut render viewer markdown", &font_id, 40.0)
                    .is_some_and(|wrapped| wrapped.rows > 1)
            );
        });
    }

    #[test]
    fn copied_cjk_break_rules_match_epaint() {
        // `epaint_is_cjk_break_allowed` copies a private epaint table. Read the
        // table out of the epaint source this build uses and compare.
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../epaint/src/text/unicode.rs"
        ));
        let start = source
            .find("fn is_cjk_break_allowed")
            .expect("epaint function");
        let body = &source[start..];
        let open = body.find("!\"").expect("table start") + 2;
        let close = body[open..].find("\".contains(c)").expect("table end") + open;
        let table = body[open..close].replace("\\\"", "\"");
        for c in table.chars() {
            assert!(
                !epaint_is_cjk_break_allowed(c),
                "{c:?} should forbid a break"
            );
        }
        for c in ['a', '中', 'あ', ' ', '-'] {
            assert_eq!(epaint_is_cjk_break_allowed(c), !table.contains(c), "{c:?}");
        }
    }

    #[test]
    fn height_aware_columns_move_space_to_reduce_wrapping() {
        let baseline = [150.0, 150.0];
        let desired = [200.0, 500.0];
        let widths = optimize_fitted_widths(&baseline, &desired, &[40.0; 2], 2, |column, width| {
            let logical_lengths = if column == 0 {
                [40.0, 60.0]
            } else {
                [500.0, 700.0]
            };
            logical_lengths
                .map(|length| (length / width).ceil() * 20.0)
                .to_vec()
        });

        assert!(widths[0] < baseline[0]);
        assert!(widths[1] > baseline[1]);
        assert!((widths.iter().sum::<f32>() - baseline.iter().sum::<f32>()).abs() < 0.01);
        assert!(widths[0] >= 40.0 && widths[1] <= desired[1]);
    }

    #[test]
    fn height_aware_columns_check_each_eight_pixel_step() {
        let baseline = [100.0, 100.0];
        let widths = optimize_fitted_widths(
            &baseline,
            &[100.0, 200.0],
            &[40.0, 40.0],
            1,
            |column, width| {
                let height = if column == 0 {
                    if width < 76.0 {
                        100.0
                    } else {
                        20.0
                    }
                } else if width < 124.0 {
                    100.0
                } else {
                    20.0
                };
                vec![height]
            },
        );

        assert_eq!(widths, [76.0, 124.0]);
    }

    #[test]
    fn height_aware_columns_bound_expensive_cell_measurements() {
        let measured_cells = std::cell::Cell::new(0usize);
        let row_count = 1_000;
        let baseline = [100.0, 100.0];
        let widths = optimize_fitted_widths(
            &baseline,
            &[200.0, 300.0],
            &[40.0, 40.0],
            row_count,
            |_, _| {
                measured_cells.set(measured_cells.get() + row_count);
                vec![20.0; row_count]
            },
        );

        assert_eq!(widths, baseline);
        assert!(measured_cells.get() <= 4_096);
    }

    #[test]
    fn height_aware_columns_are_deterministic_when_scores_tie() {
        let baseline = [100.0, 100.0, 100.0];
        let desired = [300.0, 300.0, 300.0];
        let measure = |_: usize, _: f32| vec![20.0, 20.0];

        let first = optimize_fitted_widths(&baseline, &desired, &[40.0; 3], 2, measure);
        let second = optimize_fitted_widths(&baseline, &desired, &[40.0; 3], 2, measure);

        assert_eq!(first, baseline);
        assert_eq!(second, baseline);
    }

    #[test]
    fn height_aware_columns_skip_measurement_when_no_transfer_is_possible() {
        let compact =
            optimize_fitted_widths(&[80.0, 120.0], &[80.0, 120.0], &[40.0, 40.0], 2, |_, _| {
                panic!("compact natural widths do not need height optimization")
            });
        let all_at_minimum =
            optimize_fitted_widths(&[60.0, 80.0], &[200.0, 300.0], &[60.0, 80.0], 2, |_, _| {
                panic!("columns at their floors cannot donate width")
            });

        assert_eq!(compact, [80.0, 120.0]);
        assert_eq!(all_at_minimum, [60.0, 80.0]);
    }

    #[test]
    fn dense_table_overflow_candidates_obey_all_caps() {
        assert_eq!(
            overflow_candidates(600.0, 1_000.0),
            [0.0, 32.0, 64.0, 96.0, 128.0, 160.0]
        );
        let proportional = overflow_candidates(200.0, 1_000.0);
        assert_eq!(&proportional[..2], &[0.0, 32.0]);
        assert!((proportional[2] - 60.0).abs() < 0.01);
        assert_eq!(overflow_candidates(600.0, 645.0), [0.0, 32.0, 45.0]);
    }

    #[test]
    fn dense_table_reproduces_a_bounded_overflow_knee() {
        let minimums = [46.0; 13];
        let mut desired = minimums;
        desired[12] = 400.0;
        let baseline = minimums;
        let widths =
            optimize_table_widths(&baseline, &desired, &minimums, 500.0, 1, |column, width| {
                vec![if column == 12 && width >= 205.0 {
                    20.0
                } else if column == 12 {
                    100.0
                } else {
                    20.0
                }]
            });

        assert!((widths.iter().sum::<f32>() - (minimums.iter().sum::<f32>() + 160.0)).abs() < 0.1);
        assert!(widths[12] >= 205.0);
    }

    #[test]
    fn dense_table_selects_the_smallest_candidate_at_the_ninety_percent_knee() {
        let candidate = |added, row_max_total, cell_total| {
            (
                added,
                vec![added],
                TableHeightScore {
                    row_max_total,
                    cell_total,
                },
            )
        };
        let candidates = [
            candidate(0.0, 100.0, 200.0),
            candidate(32.0, 80.0, 180.0),
            candidate(64.0, 18.0, 160.0),
            candidate(96.0, 10.0, 140.0),
        ];

        assert_eq!(select_overflow_knee(&candidates).unwrap().0, 64.0);
    }

    #[test]
    fn dense_table_scores_every_candidate_through_a_dip_and_recovery() {
        // This intentionally adversarial scorer encodes the selector contract,
        // not a single cell's monotonic wrapping curve. Production totals can
        // likewise regress when bounded Phase 1 reallocates multiple columns.
        let minimums = [46.0; 13];
        let mut desired = minimums;
        desired[12] = 400.0;
        let mut measured_receiver_widths = Vec::new();
        let widths =
            optimize_table_widths(&minimums, &desired, &minimums, 500.0, 1, |column, width| {
                if column != 12 {
                    return vec![20.0];
                }
                measured_receiver_widths.push(width);
                let added = width - 46.0;
                let height = if added >= 159.0 {
                    20.0
                } else if added >= 127.0 {
                    60.0
                } else if added >= 95.0 {
                    40.0
                } else if added >= 63.0 {
                    90.0
                } else if added >= 31.0 {
                    80.0
                } else {
                    100.0
                };
                vec![height]
            });

        for expected in [46.0, 78.0, 110.0, 142.0, 174.0, 206.0] {
            assert!(
                measured_receiver_widths
                    .iter()
                    .any(|width| (*width - expected).abs() < 0.1),
                "candidate {expected} was not scored: {measured_receiver_widths:?}"
            );
        }
        assert!((widths.iter().sum::<f32>() - (minimums.iter().sum::<f32>() + 160.0)).abs() < 0.1);
    }

    #[test]
    fn dense_overflow_only_engages_below_the_header_floor_total() {
        let minimums = [100.0, 100.0];
        let desired = [100.0, 400.0];
        let baseline = minimums;
        let measure = |column: usize, width: f32| {
            vec![if column == 0 || (column == 1 && width >= 150.0) {
                20.0
            } else {
                100.0
            }]
        };

        let fitting = optimize_table_widths(&baseline, &desired, &minimums, 200.0, 1, measure);
        let dense = optimize_table_widths(&baseline, &desired, &minimums, 199.0, 1, measure);

        assert_eq!(fitting, baseline);
        assert!(dense.iter().sum::<f32>() > 200.0);
    }

    #[test]
    fn dense_overflow_keeps_floors_when_extra_width_does_not_reduce_rows() {
        let minimums = [80.0, 120.0];
        let desired = [300.0, 400.0];
        let widths = optimize_table_widths(&minimums, &desired, &minimums, 180.0, 2, |_, _| {
            vec![20.0; 2]
        });

        assert_eq!(widths, minimums);
    }

    #[test]
    fn dense_overflow_fails_closed_when_a_full_score_exceeds_the_budget() {
        let minimums = [100.0; 5];
        let desired = [300.0; 5];
        let measured_cells = std::cell::Cell::new(0);
        let widths = optimize_table_widths(&minimums, &desired, &minimums, 400.0, 1_000, |_, _| {
            measured_cells.set(measured_cells.get() + 1_000);
            vec![20.0; 1_000]
        });

        assert_eq!(widths, minimums);
        assert!(measured_cells.get() <= 4_096);
    }

    #[test]
    fn height_aware_columns_keep_baseline_without_a_row_height_reduction() {
        let baseline = [100.0, 100.0];
        let desired = [200.0, 200.0];
        let minimums = [40.0, 40.0];
        let widths = optimize_fitted_widths(&baseline, &desired, &minimums, 1, |column, width| {
            if column == 0 {
                vec![if width >= 108.0 { 20.0 } else { 40.0 }]
            } else {
                vec![100.0]
            }
        });

        assert_eq!(widths, baseline);
    }

    #[test]
    fn height_aware_columns_cross_one_flat_step_to_reduce_tied_row_maxima() {
        let baseline = [100.0, 100.0, 100.0];
        let desired = [200.0, 200.0, 100.0];
        let minimums = [40.0, 40.0, 40.0];
        let widths = optimize_fitted_widths(&baseline, &desired, &minimums, 1, |column, width| {
            let height = match column {
                0 | 1 if width >= 108.0 => 20.0,
                0 | 1 => 100.0,
                _ => 20.0,
            };
            vec![height]
        });

        assert!(widths[0] >= 108.0);
        assert!(widths[1] >= 108.0);
        assert!(widths[2] <= 84.0);
        assert!((widths.iter().sum::<f32>() - baseline.iter().sum::<f32>()).abs() < 0.01);
    }

    #[test]
    fn height_aware_cache_invalidates_only_when_its_layout_key_changes() {
        egui::__run_test_ui(|ui| {
            let id = egui::Id::unique("height-aware-cache");
            let baseline = [100.0, 100.0];
            let desired = [200.0, 300.0];
            let minimums = [40.0, 40.0];
            let measurements = std::cell::Cell::new(0);
            let measure = |_: usize, _: f32| {
                measurements.set(measurements.get() + 1);
                vec![20.0]
            };

            let (_, first_changed) = cached_height_aware_widths(
                ui, id, 1, false, &baseline, &desired, &minimums, 200.0, 1, measure,
            );
            let after_first = measurements.get();
            let (_, stable_changed) = cached_height_aware_widths(
                ui, id, 1, false, &baseline, &desired, &minimums, 200.0, 1, measure,
            );
            let after_stable = measurements.get();
            let (_, new_key_changed) = cached_height_aware_widths(
                ui, id, 2, false, &baseline, &desired, &minimums, 200.0, 1, measure,
            );

            assert!(!first_changed);
            assert!(!stable_changed);
            assert!(new_key_changed);
            assert!(after_first > 0);
            assert_eq!(after_stable, after_first);
            assert!(measurements.get() > after_stable);
        });
    }

    #[test]
    fn dense_overflow_cache_does_not_remeasure_a_stable_layout() {
        egui::__run_test_ui(|ui| {
            let id = egui::Id::unique("dense-overflow-cache");
            let minimums = [100.0, 100.0];
            let desired = [200.0, 400.0];
            let measurements = std::cell::Cell::new(0);
            let measure = |column: usize, width: f32| {
                measurements.set(measurements.get() + 1);
                vec![if column == 0 || (column == 1 && width >= 150.0) {
                    20.0
                } else {
                    100.0
                }]
            };
            // The pane-width-derived budget is deliberately not part of the
            // layout key (sidebar drags must not re-derive widths), so for a
            // painted table the same inputs at a different budget must hit
            // the cache and keep the first contract instead of remeasuring.
            let key = table_layout_key(ui, &desired, &minimums, 20.0, 7, 0, 1.0);

            let (dense_widths, _) = cached_height_aware_widths(
                ui, id, key, true, &minimums, &desired, &minimums, 199.6, 1, measure,
            );
            let after_first = measurements.get();
            let (again_widths, changed) = cached_height_aware_widths(
                ui, id, key, true, &minimums, &desired, &minimums, 160.0, 1, measure,
            );

            assert!(after_first > 0);
            assert_eq!(measurements.get(), after_first, "cache hit remeasured");
            assert!(!changed, "stable layout reported a layout change");
            assert_eq!(dense_widths, again_widths);
        });
    }

    #[test]
    fn an_unpainted_table_fits_its_widths_to_a_new_budget() {
        // Before its first paint a table keeps nothing a reader arranged, so
        // widths fitted while the pane was another width are fitted again
        // (devlog 161).
        egui::__run_test_ui(|ui| {
            let id = egui::Id::unique("unpainted-budget");
            let minimums = [40.0, 40.0];
            let desired = [100.0, 300.0];
            let measurements = std::cell::Cell::new(0);
            let measure = |_: usize, _: f32| {
                measurements.set(measurements.get() + 1);
                vec![20.0]
            };
            let key = table_layout_key(ui, &desired, &minimums, 20.0, 7, 0, 1.0);
            let fit = |budget: f32| fit_column_widths(&desired, budget, &minimums);

            let (narrow, _) = cached_height_aware_widths(
                ui,
                id,
                key,
                false,
                &fit(200.0),
                &desired,
                &minimums,
                200.0,
                1,
                measure,
            );
            let (wide, changed) = cached_height_aware_widths(
                ui,
                id,
                key,
                false,
                &fit(600.0),
                &desired,
                &minimums,
                600.0,
                1,
                measure,
            );
            assert!(changed, "the widths were fitted again");
            assert!(
                wide.iter().sum::<f32>() > narrow.iter().sum::<f32>() + 300.0,
                "{narrow:?} -> {wide:?}"
            );
            // The same budget again is a hit.
            let after_second = measurements.get();
            let (again, changed) = cached_height_aware_widths(
                ui,
                id,
                key,
                false,
                &fit(600.0),
                &desired,
                &minimums,
                600.6,
                1,
                measure,
            );
            assert!(!changed);
            assert_eq!(measurements.get(), after_second);
            assert_eq!(again, wide);
        });
    }

    #[test]
    fn table_layout_key_tracks_measurement_inputs() {
        egui::__run_test_ui(|ui| {
            let desired = [100.0, 200.0];
            let minimums = [40.0, 60.0];
            let key = table_layout_key(ui, &desired, &minimums, 20.0, 7, 0, 1.0);

            assert_ne!(
                key,
                table_layout_key(ui, &desired, &[40.0, 61.0], 20.0, 7, 0, 1.0,)
            );
            assert_ne!(
                key,
                table_layout_key(ui, &desired, &minimums, 20.0, 7, 1, 1.0)
            );
            assert_ne!(
                key,
                table_layout_key(ui, &desired, &minimums, 20.0, 7, 0, 1.25)
            );
        });
    }

    /// A table's cached measurements are dropped when anything they were
    /// measured with changes: the text style, zoom, async layout revision or
    /// math scale (devlog 131).
    #[test]
    fn table_style_key_tracks_the_text_style() {
        egui::__run_test_ui(|ui| {
            let key = table_style_key(ui, 20.0, 0, 1.0);
            assert_eq!(key, table_style_key(ui, 20.0, 0, 1.0));
            assert_ne!(key, table_style_key(ui, 21.0, 0, 1.0));
            assert_ne!(key, table_style_key(ui, 20.0, 1, 1.0));
            assert_ne!(key, table_style_key(ui, 20.0, 0, 1.25));

            // A body or monospace font change at the same line height.
            for style in [egui::TextStyle::Body, egui::TextStyle::Monospace] {
                let mut changed = ui.style().as_ref().clone();
                let font = style.resolve(&changed);
                changed.text_styles.insert(
                    style.clone(),
                    egui::FontId::new(font.size + 4.0, font.family),
                );
                let before = ui.style().clone();
                ui.set_style(changed);
                assert_ne!(
                    key,
                    table_style_key(ui, 20.0, 0, 1.0),
                    "a larger {style:?} font kept the style key"
                );
                ui.set_style(before);
            }
        });
    }

    /// A column width that moves by a float ulp, as egui_extras' do on a
    /// table's third frame, keeps the row heights (devlog 142); a real width
    /// change or another item spacing does not.
    #[test]
    fn row_heights_survive_a_width_change_below_the_tolerance() {
        let key = |widths: &[f32], spacing: f32| -> Vec<u32> {
            widths
                .iter()
                .chain(std::iter::once(&spacing))
                .map(|w| w.to_bits())
                .collect()
        };
        let base = key(&[113.23887, 115.17039], 3.0);
        // egui_extras' drift on a table's third frame: one ulp.
        assert!(row_keys_match(&base, &key(&[113.23886, 115.17038], 3.0)));
        assert!(row_keys_match(&base, &key(&[113.24, 115.17039], 3.0)));
        assert!(!row_keys_match(&base, &key(&[113.25, 115.17039], 3.0)));
        assert!(!row_keys_match(&base, &key(&[113.23887, 115.17039], 3.5)));
        assert!(!row_keys_match(&base, &key(&[113.23887], 3.0)));
    }

    /// Row heights are reused only for the column widths, and the item
    /// spacing, they were measured at.
    #[test]
    fn cached_row_heights_are_kept_per_column_widths() {
        egui::__run_test_ui(|ui| {
            let mut slot = None;
            let mut measured = 0;
            let mut heights = |slot: &mut Option<MeasuredRowHeights>, widths: &[f32]| {
                cached_row_heights(Some(slot), row_heights_key(ui, widths), || {
                    measured += 1;
                    vec![widths[0]]
                })
            };
            assert_eq!(*heights(&mut slot, &[100.0, 200.0]), vec![100.0]);
            assert_eq!(*heights(&mut slot, &[100.0, 200.0]), vec![100.0]);
            assert_eq!(*heights(&mut slot, &[101.0, 200.0]), vec![101.0]);
            assert_eq!(*heights(&mut slot, &[101.0, 199.0]), vec![101.0]);
            assert_eq!(
                measured, 3,
                "a width change must measure again, the same widths not"
            );

            assert_ne!(
                row_heights_key(ui, &[100.0]),
                {
                    ui.spacing_mut().item_spacing.y += 1.0;
                    row_heights_key(ui, &[100.0])
                },
                "the item spacing is part of a row's height"
            );
        });
    }

    #[test]
    fn height_aware_columns_reduce_production_wrapped_row_height() {
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            let mut style = ui.style().as_ref().clone();
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
            style
                .text_styles
                .insert(egui::TextStyle::Monospace, egui::FontId::monospace(16.0));
            ui.set_style(style);
            ui.set_width(360.0);
            let cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let line_height = body_line_height(ui, &options);
            let rows = [
                [
                    vec![(Event::Text("field".into()), 0..5)],
                    vec![(Event::Text(
                        "A long requirement whose prose should receive enough width to avoid excessive wrapped lines."
                            .into(),
                    ), 0..91)],
                ],
                [
                    vec![(Event::Code("limitations".into()), 0..11)],
                    vec![(Event::Text(
                        "Record missing data, sampling bias, execution failures, and other interpretation limits."
                            .into(),
                    ), 0..88)],
                ],
            ];
            // Natural-width collection is covered separately. Use explicit
            // demands here so this test remains about the production height
            // measurement path even under egui's minimal test font setup.
            let desired = vec![120.0, 700.0];
            let minimums = [40.0; 2];
            let baseline = fit_column_widths(&desired, 340.0, &minimums);
            let measure = |column: usize, width: f32| {
                rows.iter()
                    .map(|row| {
                        table_cell_height(
                            &row[column],
                            line_height,
                            &cache,
                            ui,
                            width,
                            &options,
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let optimized = optimize_fitted_widths(
                &baseline,
                &desired,
                &minimums,
                rows.len(),
                measure,
            );

            let mut before_cache = HashMap::new();
            let before = table_height_score(
                &baseline,
                rows.len(),
                &mut before_cache,
                usize::MAX,
                &mut |column, width| {
                    rows.iter()
                        .map(|row| {
                            table_cell_height(
                                &row[column],
                                line_height,
                                &cache,
                                ui,
                                width,
                                &options,
                            )
                        })
                        .collect()
                },
            )
            .unwrap();
            let mut after_cache = HashMap::new();
            let after = table_height_score(
                &optimized,
                rows.len(),
                &mut after_cache,
                usize::MAX,
                &mut |column, width| {
                    rows.iter()
                        .map(|row| {
                            table_cell_height(
                                &row[column],
                                line_height,
                                &cache,
                                ui,
                                width,
                                &options,
                            )
                        })
                        .collect()
                },
            )
            .unwrap();

            assert!(
                after.row_max_total < before.row_max_total,
                "desired={desired:?} baseline={baseline:?} optimized={optimized:?} before={before:?} after={after:?}"
            );
            assert!((optimized.iter().sum::<f32>() - baseline.iter().sum::<f32>()).abs() < 0.01);
        });
        let _ = ctx.end_frame();
    }

    /// An edit elsewhere in the document changes its content hash, so a
    /// table's cached measurements are redone, but its digest comes out the
    /// same: the column optimizer's key is unchanged and the column widths,
    /// including ones the user dragged, are not reset (devlog 131).
    #[test]
    fn an_edit_after_a_table_keeps_its_column_layout_key() {
        egui::__run_test_ui(|ui| {
            ui.set_width(600.0);
            ui.set_height(300.0);
            let source_id = egui::Id::unique("table-digest");
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let table = "| Key | Note |\n|---|---|\n| a | a longer note in the second column |\n";
            let before = format!("# Doc\n\nIntro.\n\n{table}\nClosing paragraph.\n");
            let after = format!("# Doc\n\nIntro.\n\n{table}\nA different closing paragraph.\n");
            let table_id = markdown_table_id(source_id, before.find("| Key").unwrap());
            // The column optimizer's key and the measurements' content id.
            let mut keys = |cache: &mut CommonMarkCache, text: &str, version: u64| {
                CommonMarkViewerInternal::new().show_scrollable(
                    source_id,
                    ui,
                    cache,
                    &options,
                    text,
                    Some(version),
                    None,
                    false,
                    None,
                    None,
                    None,
                );
                ui.data(|data| {
                    let layout = data
                        .get_temp::<HeightAwareTableLayout>(table_id.with("_height_aware_widths"))
                        .expect("the table cached its column layout");
                    let measured = data
                        .get_temp::<TableMeasurements>(table_id.with("_measurements"))
                        .expect("the table cached its measurements");
                    (layout.key, measured.content_id)
                })
            };
            let (first, first_content) = keys(&mut cache, &before, 1);
            let (second, second_content) = keys(&mut cache, &after, 2);
            assert_ne!(
                first_content, second_content,
                "an edit to the document must invalidate the measurements"
            );
            assert_eq!(
                first, second,
                "an edit after the table reset its column layout"
            );
        });
    }

    /// The scroll cache and `show()`'s cache hold one parse of the document,
    /// not two (devlog 110), and a content change replaces it in both.
    #[test]
    fn scrollable_and_bootstrap_share_one_parsed_stream() {
        egui::__run_test_ui(|ui| {
            ui.set_width(600.0);
            ui.set_height(300.0);
            let source_id = egui::Id::unique("shared-parse");
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();
            let mut show = |cache: &mut CommonMarkCache, text: &str, version: u64| {
                CommonMarkViewerInternal::new().show_scrollable(
                    source_id,
                    ui,
                    cache,
                    &options,
                    text,
                    Some(version),
                    None,
                    false,
                    None,
                    None,
                    None,
                );
            };

            let first = "# One\n\nFirst paragraph.\n";
            show(&mut cache, first, 1);
            let cached = cache
                .cached_events_shared(CommonMarkViewerInternal::hash_content(first))
                .expect("show() cached the parse");
            let scrolled = std::sync::Arc::clone(&scroll_cache(&mut cache, &source_id).events);
            assert!(
                std::sync::Arc::ptr_eq(&cached, &scrolled),
                "the scroll cache holds a second parse of the document"
            );
            assert!(!scrolled.is_empty());

            let second = "# Two\n\nA different paragraph.\n\n- item\n";
            show(&mut cache, second, 2);
            let cached_after = cache
                .cached_events_shared(CommonMarkViewerInternal::hash_content(second))
                .expect("the new content is cached");
            let scrolled_after =
                std::sync::Arc::clone(&scroll_cache(&mut cache, &source_id).events);
            assert!(std::sync::Arc::ptr_eq(&cached_after, &scrolled_after));
            assert!(
                !std::sync::Arc::ptr_eq(&scrolled, &scrolled_after),
                "a content change must replace the stream"
            );
            assert!(
                scrolled_after
                    .events()
                    .iter()
                    .any(|(event, _)| matches!(event, Event::Text(text) if text.as_ref() == "Two")),
                "the scroll cache still holds the old document"
            );
        });
    }

    #[test]
    fn scrollable_renderer_resumes_only_after_complete_blocks() {
        egui::__run_test_ui(|ui| {
            ui.set_width(600.0);
            ui.set_height(300.0);
            let markdown = concat!(
                "# Heading\n\n",
                "Paragraph before.\n\n",
                "- outer\n  - nested\n  - nested two\n- second\n\n",
                "> quoted\n> continuation\n\n",
                "| a | b |\n|---|---|\n| one | two |\n\n",
                "Final paragraph.\n",
            );
            let source_id = egui::Id::unique("virtualization-regression");
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();

            CommonMarkViewerInternal::new().show_scrollable(
                source_id,
                ui,
                &mut cache,
                &options,
                markdown,
                Some(1),
                None,
                false,
                None,
                None,
                None,
            );
            let sc = scroll_cache(&mut cache, &source_id);
            assert!(sc.page_size.is_some_and(|size| size.y > 0.0));
            assert!(!sc.split_points.is_empty());
            for (index, _, _) in &sc.split_points {
                if let Some((event, _)) = sc.events.events().get(*index) {
                    assert!(
                        !matches!(event, Event::End(_)),
                        "split resumed at an unmatched End event: {event:?}"
                    );
                }
            }
            let table_end_index = sc
                .events
                .events()
                .iter()
                .position(|(event, _)| matches!(event, Event::End(pulldown_cmark::TagEnd::Table)))
                .expect("fixture contains a table end");
            assert!(
                sc.split_points
                    .iter()
                    .any(|(index, _, _)| *index == table_end_index + 1),
                "atomic table must leave a safe resume point after its consumed End event"
            );

            CommonMarkViewerInternal::new().show_scrollable(
                source_id,
                ui,
                &mut cache,
                &options,
                markdown,
                Some(1),
                None,
                false,
                None,
                None,
                None,
            );
        });
    }

    fn urls(text: &str) -> Vec<(&str, String)> {
        bare_url_ranges(text)
            .into_iter()
            .map(|(range, dest)| (&text[range], dest))
            .collect()
    }

    #[test]
    fn bare_url_in_prose_is_detected() {
        // The sentence from #209's reporter.
        let text = "report them at\nhttps://github.com/GHTaarn/UnicodeREPL.jl/issues or submit";
        assert_eq!(
            urls(text),
            vec![(
                "https://github.com/GHTaarn/UnicodeREPL.jl/issues",
                "https://github.com/GHTaarn/UnicodeREPL.jl/issues".to_string()
            )]
        );
    }

    #[test]
    fn bare_url_trailing_punctuation_is_not_part_of_the_link() {
        assert_eq!(
            urls("see https://example.com/a."),
            vec![("https://example.com/a", "https://example.com/a".into())]
        );
        assert_eq!(
            urls("x https://example.com/a, y"),
            vec![("https://example.com/a", "https://example.com/a".into())]
        );
        assert_eq!(
            urls("(see https://example.com/a)"),
            vec![("https://example.com/a", "https://example.com/a".into())]
        );
        assert_eq!(
            urls("ok? https://example.com/?q=1!"),
            vec![(
                "https://example.com/?q=1",
                "https://example.com/?q=1".into()
            )]
        );
        assert_eq!(
            urls("https://example.com/a&amp; x"),
            vec![("https://example.com/a", "https://example.com/a".into())]
        );
    }

    #[test]
    fn bare_url_keeps_balanced_parentheses() {
        let wiki = "https://en.wikipedia.org/wiki/Foo_(bar)";
        assert_eq!(
            urls(&format!("see {wiki} now")),
            vec![(wiki, wiki.to_string())]
        );
        assert_eq!(urls(&format!("({wiki})")), vec![(wiki, wiki.to_string())]);
    }

    #[test]
    fn www_url_gets_an_http_destination() {
        assert_eq!(
            urls("visit www.example.com/x today"),
            vec![("www.example.com/x", "http://www.example.com/x".to_string())]
        );
        assert_eq!(
            urls("WWW.Example.COM"),
            vec![("WWW.Example.COM", "http://WWW.Example.COM".to_string())]
        );
    }

    #[test]
    fn bare_url_rejects_non_urls() {
        assert!(urls("xhttps://example.com").is_empty());
        assert!(urls("https:// alone").is_empty());
        assert!(urls("https://").is_empty());
        assert!(urls("www.").is_empty());
        assert!(urls("the www. prefix").is_empty());
        assert!(urls("https://exa_mple.com").is_empty());
    }

    #[test]
    fn bare_url_handles_multiple_and_utf8_neighbours() {
        assert_eq!(
            urls("ä https://a.de/ö, ü www.b.org."),
            vec![
                ("https://a.de/ö", "https://a.de/ö".to_string()),
                ("www.b.org", "http://www.b.org".to_string()),
            ]
        );
        assert_eq!(
            urls("*https://a.de*"),
            vec![("https://a.de", "https://a.de".to_string())]
        );
    }

    fn emails(text: &str) -> Vec<(&str, String)> {
        email_autolink_ranges(text)
            .into_iter()
            .map(|(range, dest)| (&text[range], dest))
            .collect()
    }

    #[test]
    fn email_in_prose_is_detected() {
        assert_eq!(
            emails("write to foo.bar+tag@example.co.uk, or not"),
            vec![(
                "foo.bar+tag@example.co.uk",
                "mailto:foo.bar+tag@example.co.uk".to_string()
            )]
        );
        assert_eq!(
            emails("(a_b-c@x.org). ä z@y.de."),
            vec![
                ("a_b-c@x.org", "mailto:a_b-c@x.org".to_string()),
                ("z@y.de", "mailto:z@y.de".to_string()),
            ]
        );
    }

    #[test]
    fn email_rejects_non_addresses() {
        assert!(emails("@example.com").is_empty());
        assert!(emails("user@localhost").is_empty());
        assert!(emails("user@example.").is_empty());
        assert!(emails("user@ex..com").is_empty());
        assert!(emails("user@example.com-").is_empty());
        assert!(emails("user@example.com_").is_empty());
        assert!(emails("a@b@c").is_empty());
        assert!(emails("https://x.org/u@y.com").is_empty());
    }

    #[test]
    fn url_containing_an_at_sign_stays_one_link() {
        let text = "see https://a.com/x@y.com now";
        let mut links = bare_url_ranges(text);
        links.extend(email_autolink_ranges(text));
        let links = dedupe_link_ranges(links);
        assert_eq!(links, vec![(4..25, "https://a.com/x@y.com".to_string())]);
    }

    #[test]
    fn registered_path_and_url_overlap_keeps_one_link() {
        let mut links = vec![
            (0..19, "https://a.de/x.md".to_string()),
            (13..17, "x.md".to_string()),
        ];
        links = dedupe_link_ranges(links);
        assert_eq!(links, vec![(0..19, "https://a.de/x.md".to_string())]);
    }

    #[test]
    fn registered_markdown_paths_are_detected_as_auto_links() {
        let hooks = std::collections::HashMap::from([
            ("docs/guide.md".to_string(), false),
            ("#section".to_string(), false),
        ]);
        assert_eq!(
            registered_auto_link_ranges("See docs/guide.md, then continue.", &hooks),
            vec![(4..17, "docs/guide.md".to_string())]
        );
    }

    #[test]
    fn auto_link_detection_respects_filename_boundaries() {
        let hooks = std::collections::HashMap::from([("guide.md".to_string(), false)]);
        assert!(registered_auto_link_ranges("not-guide.md.backup", &hooks).is_empty());
        assert_eq!(
            registered_auto_link_ranges("(guide.md)", &hooks),
            vec![(1..9, "guide.md".to_string())]
        );
    }

    #[test]
    fn inline_code_can_match_an_exact_registered_markdown_path() {
        let hooks = std::collections::HashMap::from([
            ("docs/guide.md".to_string(), false),
            ("#section".to_string(), false),
        ]);
        assert_eq!(
            registered_exact_auto_link("docs/guide.md", &hooks),
            Some("docs/guide.md".to_string())
        );
        assert_eq!(registered_exact_auto_link("#section", &hooks), None);
        assert_eq!(registered_exact_auto_link("guide.md", &hooks), None);
    }

    #[test]
    fn no_colon_fast_path_borrows_original_text() {
        let text = "plain text only";
        let mut seen = 0;

        visit_emoji_text_segments(text, &(7..7 + text.len()), |segment| {
            seen += 1;
            assert_eq!(segment.rendered.as_ptr(), text.as_ptr());
            assert_eq!(segment.raw.as_ptr(), text.as_ptr());
            assert_eq!(segment.source_range, 7..7 + text.len());
            assert!(!segment.replaced);
        });

        assert_eq!(seen, 1);
    }

    #[test]
    fn unknown_only_fast_path_borrows_original_text() {
        let text = ":unknown: and :still_unknown:";
        let mut seen = 0;

        visit_emoji_text_segments(text, &(3..3 + text.len()), |segment| {
            seen += 1;
            assert_eq!(segment.rendered.as_ptr(), text.as_ptr());
            assert_eq!(segment.raw.as_ptr(), text.as_ptr());
            assert_eq!(segment.source_range, 3..3 + text.len());
            assert!(!segment.replaced);
        });

        assert_eq!(seen, 1);
    }

    #[test]
    fn plain_query_boundary_does_not_highlight_following_emoji() {
        let text = "hello world :rocket:";
        let span = 30..30 + text.len();
        let world = 36..41;
        let mut snapshots = Vec::new();

        visit_emoji_text_segments(text, &span, |segment| {
            if segment.replaced {
                snapshots.push((
                    segment.rendered.to_owned(),
                    highlight_for_source_span(
                        &segment.source_range,
                        std::slice::from_ref(&world),
                        None,
                    ),
                ));
            } else {
                snapshots.extend(highlight_snapshot(
                    segment.rendered,
                    &segment.source_range,
                    std::slice::from_ref(&world),
                    None,
                ));
            }
        });

        assert_eq!(
            snapshots,
            vec![
                ("hello ".into(), HighlightKind::None),
                ("world".into(), HighlightKind::Match),
                (" ".into(), HighlightKind::None),
                ("🚀".into(), HighlightKind::None),
            ]
        );
    }

    #[test]
    fn emoji_segments_keep_absolute_raw_source_ranges() {
        assert_eq!(
            segment_snapshot("A :pushpin: B", 20),
            vec![
                ("A ".into(), 20..22, "A ".into(), false),
                ("📌".into(), 22..31, ":pushpin:".into(), true),
                (" B".into(), 31..33, " B".into(), false),
            ]
        );
    }

    #[test]
    fn emoji_segments_support_multiple_and_adjacent_shortcodes() {
        assert_eq!(
            segment_snapshot(":rocket::pushpin:", 0),
            vec![
                ("🚀".into(), 0..8, ":rocket:".into(), true),
                ("📌".into(), 8..17, ":pushpin:".into(), true),
            ]
        );
    }

    #[test]
    fn emoji_segments_preserve_unknown_empty_and_unterminated_candidates() {
        for text in [
            ":not_a_gemoji:",
            "::",
            "prefix :pushpin",
            "12:30",
            "https://x:y",
        ] {
            assert_eq!(
                segment_snapshot(text, 7),
                vec![(text.into(), 7..7 + text.len(), text.into(), false)]
            );
        }
    }

    #[test]
    fn emoji_segments_continue_after_unknown_candidates() {
        assert_eq!(
            segment_snapshot(":unknown: then :rocket:", 4),
            vec![
                (
                    ":unknown: then ".into(),
                    4..19,
                    ":unknown: then ".into(),
                    false
                ),
                ("🚀".into(), 19..27, ":rocket:".into(), true),
            ]
        );
    }

    #[test]
    fn emoji_segments_are_utf8_safe_before_and_after_shortcode() {
        assert_eq!(
            segment_snapshot("é:pushpin:界", 10),
            vec![
                ("é".into(), 10..12, "é".into(), false),
                ("📌".into(), 12..21, ":pushpin:".into(), true),
                ("界".into(), 21..24, "界".into(), false),
            ]
        );
    }

    #[test]
    fn emoji_segments_refuse_non_identity_source_mapping() {
        let mut snapshots = Vec::new();
        visit_emoji_text_segments("📌", &(10..19), |segment| {
            snapshots.push((
                segment.rendered.to_owned(),
                segment.source_range,
                segment.raw.to_owned(),
                segment.replaced,
            ));
        });
        assert_eq!(snapshots, vec![("📌".into(), 10..19, "📌".into(), false)]);
    }

    #[test]
    fn replacement_highlight_is_indivisible_for_any_source_overlap() {
        let source = 22..31;
        assert_eq!(
            highlight_for_source_span(&source, &[25..26], None),
            HighlightKind::Match
        );
        assert_eq!(
            highlight_for_source_span(&source, &[0..100], None),
            HighlightKind::Match
        );
    }

    #[test]
    fn active_overlap_wins_over_regular_match() {
        assert_eq!(
            highlight_for_source_span(&(22..31), &[22..31], Some(&(24..25))),
            HighlightKind::Active
        );
    }

    #[test]
    fn disjoint_source_ranges_do_not_highlight_replacement() {
        assert_eq!(
            highlight_for_source_span(&(22..31), &[0..22, 31..40], None),
            HighlightKind::None
        );
    }

    #[test]
    fn emoji_expansion_eligibility_excludes_images_and_code_blocks() {
        assert!(emoji_expansion_is_eligible(false, false));
        assert!(!emoji_expansion_is_eligible(true, false));
        assert!(!emoji_expansion_is_eligible(false, true));
        assert!(!emoji_expansion_is_eligible(true, true));
    }

    #[test]
    fn eligible_markdown_text_and_link_labels_expand() {
        let markdown = "Paragraph :pushpin: *:rocket:* [:pushpin:](https://e/:rocket:)";
        assert_eq!(expanded_visible_text(markdown), "Paragraph 📌 🚀 📌");
    }

    #[test]
    fn production_inline_code_stays_literal_and_keeps_source_highlighting() {
        // Drive the production Event::Code branch and inspect its heading accumulator output.
        egui::__run_test_ui(|ui| {
            let markdown = "`:pushpin:`";
            let mut renderer = CommonMarkViewerInternal::new();
            let mut cache = CommonMarkCache::default();
            cache.set_search_ranges(std::iter::once(1..10).collect());
            cache.set_active_search_range(Some(1..10));
            renderer.text_style.heading = Some(1);

            renderer.event(
                ui,
                Event::Code(":pushpin:".into()),
                0..markdown.len(),
                &mut cache,
                &CommonMarkOptions::default(),
                540.0,
            );

            assert_eq!(renderer.current_heading_rich_texts.len(), 1);
            assert_eq!(renderer.current_heading_rich_texts[0].text(), ":pushpin:");
            assert_eq!(renderer.current_heading_text, ":pushpin:");
            assert!(
                cache.active_search_y().is_some(),
                "inline-code active search range was not recorded"
            );
        });
    }

    #[test]
    fn production_heading_accumulates_emoji_display_and_raw_shortcode_identity() {
        // Drive production Event::Text while heading mode is active.
        egui::__run_test_ui(|ui| {
            let mut renderer = CommonMarkViewerInternal::new();
            let mut cache = CommonMarkCache::default();
            renderer.text_style.heading = Some(1);

            renderer.event(
                ui,
                Event::Text("Pin :pushpin:".into()),
                3..16,
                &mut cache,
                &CommonMarkOptions::default(),
                540.0,
            );

            let display: String = renderer
                .current_heading_rich_texts
                .iter()
                .map(|text| text.text())
                .collect();
            assert_eq!(display, "Pin 📌");
            assert_eq!(renderer.current_heading_text, "Pin :pushpin:");
        });
    }

    #[test]
    fn production_duplicate_shortcode_headings_use_source_keys() {
        // Run complete heading start/text/end production events twice against one cache.
        egui::__run_test_ui(|ui| {
            let mut renderer = CommonMarkViewerInternal::new();
            let mut cache = CommonMarkCache::default();
            let options = CommonMarkOptions::default();

            for source_start in [0, 20] {
                renderer.start_tag(
                    ui,
                    Tag::Heading {
                        level: HeadingLevel::H2,
                        id: None,
                        classes: Vec::new(),
                        attrs: Vec::new(),
                    },
                    source_start..source_start + 16,
                    &options,
                );
                renderer.event(
                    ui,
                    Event::Text("Pin :pushpin:".into()),
                    3..16,
                    &mut cache,
                    &options,
                    540.0,
                );
                renderer.end_tag(
                    ui,
                    pulldown_cmark::TagEnd::Heading(HeadingLevel::H2),
                    &mut cache,
                    &options,
                    540.0,
                );
            }

            assert!(cache.get_header_position("heading-source:0").is_some());
            assert!(cache.get_header_position("heading-source:20").is_some());
        });
    }

    #[test]
    fn sliced_heading_position_includes_the_slice_origin() {
        assert_eq!(content_relative_y(50.0, -229.0, 0.0), 279.0);
        assert_eq!(content_relative_y(120.0, 80.0, 1_976.0), 2_016.0);
    }

    #[test]
    fn sliced_search_position_includes_origin_and_excludes_chrome() {
        let mut cache = CommonMarkCache::default();

        record_active_search_content_y(&mut cache, 120.0, 80.0, 1_976.0);

        assert_eq!(cache.active_search_y(), Some(2_016.0));
    }

    #[test]
    fn nested_navigation_positions_keep_the_root_render_origin() {
        let markdown = concat!(
            "Paragraph one.\n\n",
            "Paragraph two.\n\n",
            "Paragraph three.\n\n",
            "Paragraph four.\n\n",
            "> ## Nested heading\n",
            "> quoted text\n\n",
            "| Key | Value |\n",
            "|---|---|\n",
            "| row | ACTIVE_TABLE_MATCH |\n",
        );
        let active_start = markdown.find("ACTIVE_TABLE_MATCH").unwrap();
        let active_range = active_start..active_start + "ACTIVE_TABLE_MATCH".len();
        let heading_source_start =
            crate::parsers::latex_delimiters::parse_events(markdown, false, false, false)
                .events()
                .iter()
                .find_map(|(event, range)| {
                    matches!(event, Event::Start(Tag::Heading { .. })).then_some(range.start)
                })
                .expect("fixture contains a nested heading");
        let heading_key = crate::header_position_key(heading_source_start);
        let mut cache = CommonMarkCache::default();
        cache.set_search_ranges(vec![active_range.clone()]);
        cache.set_active_search_range(Some(active_range));
        let ctx = egui::Context::default();
        let mut minimum_nested_y = 0.0;

        ctx.begin_pass(Default::default());
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            ui.set_width(400.0);
            let line_height = ui.text_style_height(&egui::TextStyle::Body);
            minimum_nested_y = line_height * 4.0;
            CommonMarkViewerInternal::new().show(
                ui,
                &mut cache,
                &CommonMarkOptions::default(),
                markdown,
                None,
            );
        });
        let _ = ctx.end_frame();

        assert!(
            cache
                .get_header_position(&heading_key)
                .is_some_and(|y| y > minimum_nested_y),
            "nested heading lost the preceding document height"
        );
        assert!(
            cache
                .active_search_y()
                .is_some_and(|y| y > minimum_nested_y),
            "table-cell search match lost the preceding document height"
        );
    }

    #[test]
    fn markdown_table_identity_uses_document_and_source_position() {
        let document = Id::unique("document-a");

        assert_eq!(
            markdown_table_id(document, 120),
            markdown_table_id(document, 120)
        );
        assert_ne!(
            markdown_table_id(document, 120),
            markdown_table_id(document, 240)
        );
        assert_ne!(
            markdown_table_id(document, 120),
            markdown_table_id(Id::unique("document-b"), 120)
        );
    }

    #[test]
    fn inline_fenced_and_indented_code_remain_literal() {
        let markdown = "`:pushpin:`\n\n```text\n:rocket:\n```\n\n    :pushpin:\n";
        assert_eq!(
            expanded_visible_text(markdown),
            ":pushpin::rocket:\n:pushpin:\n"
        );
    }

    #[test]
    fn image_alt_text_and_url_remain_literal() {
        let markdown = "![:pushpin:](https://e/:rocket:.png)";
        assert_eq!(expanded_visible_text(markdown), ":pushpin:");
    }

    #[test]
    fn ending_linked_image_keeps_wrapped_row_cursor_after_image() {
        egui::__run_test_ui(|ui| {
            let layout = egui::Layout::left_to_right(egui::Align::BOTTOM).with_main_wrap(true);
            ui.allocate_ui_with_layout(egui::vec2(400.0, 0.0), layout, |ui| {
                let mut renderer = CommonMarkViewerInternal::new();
                let mut cache = CommonMarkCache::default();
                let options = CommonMarkOptions::default();

                renderer.link = Some(crate::Link {
                    destination: "https://example.com".to_string(),
                    text: Vec::new(),
                });
                renderer.image = Some(crate::Image::new(
                    "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>",
                    &options,
                ));

                renderer.end_tag(
                    ui,
                    pulldown_cmark::TagEnd::Image,
                    &mut cache,
                    &options,
                    400.0,
                );
                let cursor_after_image = ui.next_widget_position();

                renderer.end_tag(
                    ui,
                    pulldown_cmark::TagEnd::Link,
                    &mut cache,
                    &options,
                    400.0,
                );

                assert_eq!(ui.next_widget_position(), cursor_after_image);
            });
        });
    }
}
