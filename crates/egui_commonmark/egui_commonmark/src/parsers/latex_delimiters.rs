//! LaTeX-style math delimiter support (#60): `\(...\)` renders as inline
//! math and `\[...\]` as display math, matching LaTeX/Pandoc conventions.
//!
//! pulldown-cmark applies CommonMark backslash escapes while parsing, so the
//! backslash of `\(` never survives into a [`Event::Text`] and such
//! delimiters cannot be recognized after parsing. The conversion therefore
//! rewrites the raw source before it reaches the parser.
//!
//! A blind rewrite would shift byte offsets and silently break search
//! highlighting, which is defined against the original text. Instead this
//! module
//!
//! 1. parses the original text once without math to find contexts that must
//!    never be converted (inline code, fenced/indented code blocks, raw
//!    HTML) and the blocks within which delimiters may pair (paragraphs,
//!    headings, table cells),
//! 2. scans only prose bytes for paired, unescaped delimiters,
//! 3. splices `$` / `$$` replacements into a copy of the source while
//!    recording every length change, and
//! 4. remaps every event range parsed from the rewritten copy back to
//!    original coordinates before caching.

use egui_commonmark_backend_extended::pulldown::{
    parse_with_front_matter, parser_options, EventStream,
};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

/// One delimiter replacement: the two bytes starting at `at` in the original
/// source are replaced by `replacement` (`"$"` or `"$$"`). Without a length it
/// is put in: a backslash before a dollar sign that is money.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rewrite {
    at: usize,
    original_len: usize,
    replacement: &'static str,
}

/// Maps normalized-text coordinates back to original-source coordinates so
/// parsed event ranges stay valid against the original text.
#[derive(Debug, Default)]
struct OffsetMap {
    /// Sorted by `norm_pos`, recorded after every replacement. For a
    /// normalized position `p`, the original position is `p + delta` using
    /// the last entry with `norm_pos <= p` (`delta = 0` before the first).
    shifts: Vec<(usize, i64)>,
}

impl OffsetMap {
    fn map_pos(&self, pos: usize) -> usize {
        match self.shifts.partition_point(|&(n, _)| n <= pos) {
            0 => pos,
            i => {
                let &(n, delta) = &self.shifts[i - 1];
                debug_assert!(n <= pos);
                (pos as i64 + delta) as usize
            }
        }
    }

    fn map_range(&self, range: &mut Range<usize>) {
        range.start = self.map_pos(range.start);
        range.end = self.map_pos(range.end);
    }
}

/// Parse markdown with optional math support, converting LaTeX-style
/// `\(...\)` / `\[...\]` delimiters to `$...$` / `$$...$$` on an in-memory
/// copy when paired occurrences exist in prose. Returned event ranges always
/// refer to `text`, the original source.
///
/// The stream keeps the text it parsed (a copy of `text`, or the rewritten
/// copy), and the events borrow their texts from it instead of owning each
/// one (devlog 226).
pub fn parse_events(
    text: &str,
    math_enabled: bool,
    frontmatter_enabled: bool,
    wikilinks_enabled: bool,
) -> EventStream {
    let options = viewer_options(math_enabled, frontmatter_enabled, wikilinks_enabled);
    let Some((normalized, map)) = normalized(text, options) else {
        return parse_stream(
            text.into(),
            math_enabled,
            frontmatter_enabled,
            wikilinks_enabled,
        );
    };
    let mut stream = parse_stream(
        normalized.into_boxed_str(),
        true,
        frontmatter_enabled,
        wikilinks_enabled,
    );
    // After coalescing, which compares ranges with the parsed copy.
    stream.with_dependent_mut(|_, events| {
        for (_, range) in events.iter_mut() {
            map.map_range(range);
        }
    });
    stream
}

/// Call `visit` with every event `parse_events` would read from `text`, in
/// order, as pulldown-cmark gives them (wikilinks settled, inline HTML not,
/// adjacent text not joined, ranges not mapped back, without the cells a row
/// has past its table's columns): for a reader that looks at events and keeps
/// none, without making each one owned (devlog 224).
pub(crate) fn visit_events(
    text: &str,
    math_enabled: bool,
    frontmatter_enabled: bool,
    wikilinks_enabled: bool,
    mut visit: impl FnMut(Event<'_>),
) {
    let options = viewer_options(math_enabled, frontmatter_enabled, wikilinks_enabled);
    let normalized = normalized(text, options);
    let source = normalized.as_ref().map_or(text, |(copy, _)| copy.as_str());
    let events = parse_with_front_matter(source, options);
    if wikilinks_enabled {
        super::wikilinks::settle_wikilinks(events).for_each(|(event, _)| visit(event));
    } else {
        events.for_each(|(event, _)| visit(event));
    }
}

/// With math on, the copy of `text` the viewer parses instead if its prose has
/// a LaTeX-style delimiter pair or dollar signs that are money, with the map
/// back to `text`'s offsets; `None` when `text` is parsed as it is.
fn normalized(text: &str, options: Options) -> Option<(String, OffsetMap)> {
    if !options.contains(Options::ENABLE_MATH) {
        return None;
    }
    let mut rewrites = find_rewrites(text);
    let money = super::dollars::plain_dollars(text, options);
    if !money.is_empty() {
        rewrites.extend(money.into_iter().map(|at| Rewrite {
            at,
            original_len: 0,
            replacement: "\\",
        }));
        rewrites.sort_by_key(|rewrite| rewrite.at);
    }
    (!rewrites.is_empty()).then(|| build_normalized(text, &rewrites))
}

/// A document's text as the viewer reads it, for others that parse it: with
/// the same formulas, and events whose ranges are the document's own.
pub struct ReadText<'a> {
    text: std::borrow::Cow<'a, str>,
    map: OffsetMap,
    options: Options,
}

impl<'a> ReadText<'a> {
    pub fn new(text: &'a str, options: Options) -> Self {
        let (text, map) = match normalized(text, options) {
            Some((copy, map)) => (copy.into(), map),
            None => (text.into(), OffsetMap::default()),
        };
        Self { text, map, options }
    }

    /// Only a first block counts as front matter.
    pub fn events(&self) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
        parse_with_front_matter(&self.text, self.options).map(|(event, mut range)| {
            self.map.map_range(&mut range);
            (event, range)
        })
    }

    /// [`Self::events`], with the cells rows have past their table's columns,
    /// as the viewer shows them.
    pub fn events_with_all_cells(&self) -> Vec<(Event<'_>, Range<usize>)> {
        let mut events: Vec<_> = parse_with_front_matter(&self.text, self.options).collect();
        super::table_rest::keep_extra_cells(&self.text, &mut events, self.options);
        for (_, range) in &mut events {
            self.map.map_range(range);
        }
        events
    }
}

/// The pulldown-cmark options of the viewer's parse.
fn viewer_options(
    math_enabled: bool,
    frontmatter_enabled: bool,
    wikilinks_enabled: bool,
) -> Options {
    let mut options = parser_options();
    if math_enabled {
        options |= Options::ENABLE_MATH;
    }
    if frontmatter_enabled {
        options |= Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    }
    if wikilinks_enabled {
        options |= Options::ENABLE_WIKILINKS;
    }
    options
}

/// The events of `source`, parsed as it is, with ranges into it.
fn parse_stream(
    source: Box<str>,
    math_enabled: bool,
    frontmatter_enabled: bool,
    wikilinks_enabled: bool,
) -> EventStream {
    let options = viewer_options(math_enabled, frontmatter_enabled, wikilinks_enabled);
    EventStream::new(source, |source| {
        // A metadata block counts only as the first block (#390).
        let events = parse_with_front_matter(source, options);
        let mut events = if wikilinks_enabled {
            // Before coalescing, so a `[[…]]` that stays text joins its prose.
            coalesce_adjacent_text(source, super::wikilinks::settle_wikilinks(events))
        } else {
            coalesce_adjacent_text(source, events)
        };
        super::table_rest::keep_extra_cells(source, &mut events, options);
        super::inline_html::settle_inline_html(&mut events);
        events
    })
}

/// pulldown-cmark splits one run of prose into several `Text` events at
/// characters that *could* have started inline syntax (`_`, `~`, `[`, ...).
/// A bare URL such as `https://en.wikipedia.org/wiki/Foo_(bar)` then arrives
/// in pieces and no per-event scanner can recognize it (#209).
///
/// Merge consecutive `Text` events whose source ranges touch and whose text is
/// as long as its range (`text.len() == range.len()`), so the merged event is
/// still an exact source mapping. A backslash escape leaves a gap between the
/// pieces and is never merged; entity-decoded text mostly differs in length
/// and is not merged either.
///
/// Two pieces that are both `source` itself at their range join as one slice
/// of `source`; any other join is a new `String`. The length alone does not
/// tell: `&acE;` and 14 other entities decode to as many bytes as they take,
/// as a static string pulldown-cmark borrows (devlog 226).
fn coalesce_adjacent_text<'a>(
    source: &'a str,
    events: impl Iterator<Item = (Event<'a>, Range<usize>)>,
) -> Vec<(Event<'a>, Range<usize>)> {
    let mut out: Vec<(Event<'a>, Range<usize>)> = Vec::new();
    for (event, range) in events {
        if let (Event::Text(next), Some((Event::Text(prev), prev_range))) = (&event, out.last_mut())
        {
            if next.len() == range.len()
                && prev.len() == prev_range.len()
                && prev_range.end == range.start
            {
                *prev = if is_source_at(source, prev, prev_range)
                    && is_source_at(source, next, &range)
                {
                    CowStr::Borrowed(&source[prev_range.start..range.end])
                } else {
                    let mut joined = String::with_capacity(prev.len() + next.len());
                    joined.push_str(prev);
                    joined.push_str(next);
                    joined.into()
                };
                prev_range.end = range.end;
                continue;
            }
        }
        out.push((event, range));
    }
    out
}

/// Whether `text` borrows `source[range]` itself: the same bytes at the same
/// address, not a copy or a static string of the same length.
fn is_source_at(source: &str, text: &CowStr<'_>, range: &Range<usize>) -> bool {
    matches!(text, CowStr::Borrowed(piece)
        if std::ptr::eq(piece.as_ptr(), source.as_ptr().wrapping_add(range.start))
            && piece.len() == range.len())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DelimKind {
    Inline,
    Display,
}

impl DelimKind {
    fn replacement(self) -> &'static str {
        match self {
            DelimKind::Inline => "$",
            DelimKind::Display => "$$",
        }
    }
}

/// Contexts extracted from a plain parse of the original text.
struct Contexts {
    /// Ranges that must never be converted or scanned through: inline code,
    /// fenced/indented code blocks, raw HTML (block and inline).
    protected_ranges: Vec<Range<usize>>,
    /// Container ranges within which delimiters may pair (paragraphs,
    /// headings, table cells). Restricting pairing to one block keeps a
    /// stray opener in one paragraph from swallowing prose up to a closer
    /// paragraphs later.
    block_ranges: Vec<Range<usize>>,
}

fn context_ranges(text: &str) -> Contexts {
    let mut protected: Vec<Range<usize>> = Vec::new();
    let mut blocks: Vec<Range<usize>> = Vec::new();
    // The text of a tight list's item has no paragraph around it: from its
    // first piece to its last (md-viewer devlog 265).
    let mut in_block = 0usize;
    let mut loose: Option<Range<usize>> = None;
    for (event, range) in Parser::new_ext(text, parser_options()).into_offset_iter() {
        let has_text = matches!(
            event,
            Event::Start(
                Tag::Paragraph
                    | Tag::Heading { .. }
                    | Tag::Table(_)
                    | Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::MetadataBlock(_)
            )
        );
        match &event {
            _ if in_block > 0 => match event {
                Event::Start(_) => in_block += 1,
                Event::End(_) => in_block -= 1,
                _ => {}
            },
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript
                | Tag::Link { .. }
                | Tag::Image { .. },
            )
            | Event::Text(_)
            | Event::Code(_)
            | Event::InlineHtml(_)
            | Event::SoftBreak
            | Event::HardBreak => match &mut loose {
                Some(loose) => loose.end = loose.end.max(range.end),
                // From the line's start: an escaped sign's text begins after
                // its backslash.
                None => {
                    let line = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
                    let after = blocks.last().map_or(0, |last: &Range<usize>| last.end);
                    loose = Some(line.max(after)..range.end);
                }
            },
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image,
            ) => {}
            _ => {
                blocks.extend(loose.take());
                in_block = usize::from(has_text);
            }
        }
        match event {
            Event::Code(_) | Event::Html(_) | Event::InlineHtml(_) => protected.push(range),
            Event::Start(Tag::CodeBlock(_)) => protected.push(range),
            Event::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::Table(_)) => {
                blocks.push(range)
            }
            _ => {}
        }
    }
    blocks.extend(loose);
    protected.sort_by_key(|r| r.start);
    // Merge overlapping ranges (e.g. an inline code span inside a paragraph
    // is fine, but nested containers can overlap) for cheap skip-ahead.
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(protected.len());
    for range in protected {
        match merged.last_mut() {
            Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    Contexts {
        protected_ranges: merged,
        block_ranges: blocks,
    }
}

/// Find paired, unescaped `\(...\)` / `\[...\]` delimiters in prose.
///
/// Returns rewrites ordered by position. An opener supersedes a pending one
/// (mirroring how `$...$` scanning behaves); a closer only completes a
/// pending opener of the same kind, so mismatched leftovers stay literal.
pub(super) fn find_rewrites(text: &str) -> Vec<Rewrite> {
    // `scan_run` rewrites only a pair it opened with `\(` or `\[`, so a text
    // with neither needs no second parse for its contexts (devlog 222).
    if !has_opener(text) {
        return Vec::new();
    }
    let contexts = context_ranges(text);
    if contexts.block_ranges.is_empty() {
        return Vec::new();
    }
    let mut rewrites = Vec::new();
    for block in &contexts.block_ranges {
        for run in unprotected_runs(block.clone(), &contexts.protected_ranges) {
            scan_run(text, run, &mut rewrites);
        }
    }
    rewrites
}

/// Whether `text` holds a `\(` or a `\[`, escaped or not: the openers
/// `scan_run` starts a pair at.
fn has_opener(text: &str) -> bool {
    text.contains("\\(") || text.contains("\\[")
}

/// Split `range` into the sub-ranges not covered by the sorted, merged
/// `protected` ranges.
///
/// Merged ranges neither overlap nor touch, so their starts and their ends
/// both increase: the ranges that end before `range` are a prefix, skipped
/// by a binary search, and the first one starting at or past its end ends
/// the walk. Walking the whole list for every block made a document with
/// one `\(` cost blocks × protected ranges (devlog 222).
fn unprotected_runs(range: Range<usize>, protected: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut cursor = range.start;
    let first = protected.partition_point(|p| p.end <= range.start);
    for p in &protected[first..] {
        if p.start >= range.end {
            break;
        }
        if p.start > cursor {
            runs.push(cursor..p.start);
        }
        cursor = cursor.max(p.end);
    }
    if cursor < range.end {
        runs.push(cursor..range.end);
    }
    runs
}

fn scan_run(text: &str, run: Range<usize>, out: &mut Vec<Rewrite>) {
    #[derive(Clone, Copy)]
    enum Pending {
        Inline(usize),
        Display(usize),
    }

    let bytes = text.as_bytes();
    let mut pending: Option<Pending> = None;
    let mut i = run.start;
    while i + 2 <= run.end {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let kind = match bytes[i + 1] {
            b'(' | b')' => DelimKind::Inline,
            b'[' | b']' => DelimKind::Display,
            _ => {
                i += 2;
                continue;
            }
        };
        // An active delimiter needs its backslash free, i.e. an even number
        // of backslashes before it. `\\(` is an escaped backslash followed by
        // an escaped parenthesis and must stay literal.
        let mut slashes = 0usize;
        while slashes < i && bytes[i - 1 - slashes] == b'\\' {
            slashes += 1;
        }
        if slashes % 2 == 1 {
            i += 2;
            continue;
        }
        let opening = matches!(bytes[i + 1], b'(' | b'[');
        if opening {
            pending = Some(match kind {
                DelimKind::Inline => Pending::Inline(i),
                DelimKind::Display => Pending::Display(i),
            });
        } else if let Some(open_at) = pending.and_then(|p| match (p, kind) {
            (Pending::Inline(at), DelimKind::Inline) => Some(at),
            (Pending::Display(at), DelimKind::Display) => Some(at),
            _ => None,
        }) {
            out.push(Rewrite {
                at: open_at,
                original_len: 2,
                replacement: kind.replacement(),
            });
            // CommonMark recognizes table separators before it recognizes math.
            // Hide bare absolute-value bars inside a completed LaTeX-style pair
            // from the table parser; the math backend decodes the entity again.
            for bar in open_at + 2..i {
                let preceding_slashes = bytes[..bar]
                    .iter()
                    .rev()
                    .take_while(|&&byte| byte == b'\\')
                    .count();
                if bytes[bar] == b'|' && preceding_slashes % 2 == 0 {
                    out.push(Rewrite {
                        at: bar,
                        original_len: 1,
                        replacement: "&#124;",
                    });
                }
            }
            out.push(Rewrite {
                at: i,
                original_len: 2,
                replacement: kind.replacement(),
            });
            pending = None;
        }
        i += 2;
    }
}

/// Splice `rewrites` (sorted by position) into a copy of `text` and build the
/// offset map from rewritten coordinates back to original ones.
fn build_normalized<'a>(text: &'a str, rewrites: &[Rewrite]) -> (String, OffsetMap) {
    let mut out = String::with_capacity(text.len());
    let mut shifts: Vec<(usize, i64)> = Vec::with_capacity(rewrites.len());
    let mut delta: i64 = 0;
    let mut prev = 0usize;
    for rw in rewrites {
        out.push_str(&text[prev..rw.at]);
        out.push_str(rw.replacement);
        delta += rw.original_len as i64 - rw.replacement.len() as i64;
        shifts.push((out.len(), delta));
        prev = rw.at + rw.original_len;
    }
    out.push_str(&text[prev..]);
    (out, OffsetMap { shifts })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The events of [`super::parse_events`] as owned copies, so the tests
    /// below keep and compare them as they did before the stream borrowed
    /// its texts (devlog 226).
    fn parse_events(
        text: &str,
        math_enabled: bool,
        frontmatter_enabled: bool,
        wikilinks_enabled: bool,
    ) -> Vec<(Event<'static>, Range<usize>)> {
        super::parse_events(text, math_enabled, frontmatter_enabled, wikilinks_enabled)
            .to_owned_events()
    }

    /// `parse_events` as it was before devlog 226: every event made owned
    /// with `into_static`, every join a new `String`.
    pub(crate) fn owned_parse_events(
        text: &str,
        math_enabled: bool,
        frontmatter_enabled: bool,
        wikilinks_enabled: bool,
    ) -> Vec<(Event<'static>, Range<usize>)> {
        fn parse_owned(
            text: &str,
            math_enabled: bool,
            frontmatter_enabled: bool,
            wikilinks_enabled: bool,
        ) -> Vec<(Event<'static>, Range<usize>)> {
            let options = viewer_options(math_enabled, frontmatter_enabled, wikilinks_enabled);
            let events = parse_with_front_matter(text, options)
                .map(|(event, range)| (event.into_static(), range));
            let mut events = if wikilinks_enabled {
                owned_coalesce(super::super::wikilinks::settle_wikilinks(events))
            } else {
                owned_coalesce(events)
            };
            super::super::table_rest::keep_extra_cells(text, &mut events, options);
            super::super::inline_html::settle_inline_html(&mut events);
            let owned = events.into_iter();
            owned.map(|(event, range)| (event.into_static(), range)).collect()
        }
        let options = viewer_options(math_enabled, frontmatter_enabled, wikilinks_enabled);
        let Some((normalized, map)) = normalized(text, options) else {
            return parse_owned(text, math_enabled, frontmatter_enabled, wikilinks_enabled);
        };
        let mut events = parse_owned(&normalized, true, frontmatter_enabled, wikilinks_enabled);
        for (_, range) in events.iter_mut() {
            map.map_range(range);
        }
        events
    }

    /// `coalesce_adjacent_text` as it was before devlog 226.
    fn owned_coalesce(
        events: impl Iterator<Item = (Event<'static>, Range<usize>)>,
    ) -> Vec<(Event<'static>, Range<usize>)> {
        let mut out: Vec<(Event<'static>, Range<usize>)> = Vec::new();
        for (event, range) in events {
            if let (Event::Text(next), Some((Event::Text(prev), prev_range))) =
                (&event, out.last_mut())
            {
                if next.len() == range.len()
                    && prev.len() == prev_range.len()
                    && prev_range.end == range.start
                {
                    *prev = format!("{prev}{next}").into();
                    prev_range.end = range.end;
                    continue;
                }
            }
            out.push((event, range));
        }
        out
    }

    /// Collect (event-debug, original-slice) pairs.
    fn outline(text: &str) -> Vec<(String, String)> {
        parse_events(text, true, false, false)
            .into_iter()
            .map(|(event, range)| (format!("{event:?}"), text[range].to_string()))
            .collect()
    }

    fn find_math(text: &str, needle: &str) -> Option<(String, String)> {
        outline(text).into_iter().find(|(event, slice)| {
            (event.contains("InlineMath") || event.contains("DisplayMath"))
                && slice.contains(needle)
        })
    }

    fn plain_texts(text: &str) -> Vec<String> {
        parse_events(text, true, false, false)
            .into_iter()
            .filter(|(event, _)| matches!(event, Event::Text(_)))
            .map(|(event, _)| match event {
                Event::Text(t) => t.to_string(),
                _ => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn inline_pair_converts_with_original_range() {
        let text = "before \\(P_B,P_A\\) after";
        let (event, slice) = find_math(text, "P_B,P_A").expect("inline math expected");
        assert!(event.contains("InlineMath"));
        assert_eq!(slice, "\\(P_B,P_A\\)");
        // Prose around the formula still lands in Text events unchanged.
        assert!(plain_texts(text).iter().any(|t| t.contains("after")));
    }

    #[test]
    fn table_formula_keeps_command_before_closing_delimiter() {
        let text = concat!(
            "| formula |\n|---|\n",
            r"| \(D_t+\epsilon\) |",
            "\n",
            r"| \(a_t/(D_t^{opp}+\epsilon)\) |",
            "\n",
        );
        let formulas: Vec<_> = parse_events(text, true, false, false)
            .into_iter()
            .filter_map(|(event, range)| match event {
                Event::InlineMath(tex) => Some((tex.into_string(), text[range].to_string())),
                _ => None,
            })
            .collect();

        assert_eq!(
            formulas,
            [
                (r"D_t+\epsilon".into(), r"\(D_t+\epsilon\)".into()),
                (
                    r"a_t/(D_t^{opp}+\epsilon)".into(),
                    r"\(a_t/(D_t^{opp}+\epsilon)\)".into(),
                ),
            ]
        );
    }

    #[test]
    fn display_pair_across_lines_converts() {
        let text = "\\[\nr_a=1\n\\]";
        let (event, slice) = find_math(text, "r_a=1").expect("display math expected");
        assert!(event.contains("DisplayMath"));
        assert_eq!(slice, "\\[\nr_a=1\n\\]");
    }

    #[test]
    fn mixed_inline_and_display_and_plain_dollar_still_work() {
        let text = "$a$ then \\(b\\) and\n\n\\[\nc\n\\]";
        let events = outline(text);
        let inline: Vec<&(String, String)> = events
            .iter()
            .filter(|(e, _)| e.contains("InlineMath"))
            .collect();
        assert_eq!(inline.len(), 2, "both $a$ and \\(b\\) become inline math");
        let display: Vec<&(String, String)> = events
            .iter()
            .filter(|(e, _)| e.contains("DisplayMath"))
            .collect();
        assert_eq!(display.len(), 1);
        assert!(inline.iter().any(|(_, s)| s == "$a$"));
        assert!(inline.iter().any(|(_, s)| s == "\\(b\\)"));
    }

    #[test]
    fn absolute_value_bars_do_not_split_markdown_table_cells() {
        let text = concat!(
            "| name | formula | kind |\n",
            "|---|---|---|\n",
            r"| first | \(\operatorname{EW}[|\Delta OI|]\) | native |",
            "\n",
        );
        let events = parse_events(text, true, false, false);

        assert_eq!(
            events
                .iter()
                .filter(|(event, _)| matches!(event, Event::Start(Tag::TableCell)))
                .count(),
            6
        );
        let formula = events.iter().find_map(|(event, range)| match event {
            Event::InlineMath(tex) => Some((tex.as_ref(), range.clone())),
            _ => None,
        });
        let (formula, range) = formula.expect("inline formula");
        assert_eq!(formula, r"\operatorname{EW}[&#124;\Delta OI&#124;]");
        assert_eq!(&text[range], r"\(\operatorname{EW}[|\Delta OI|]\)");
    }

    #[test]
    fn dollar_math_unchanged_without_latex_pairs() {
        let (event, _) = find_math("$a^2$", "a^2").expect("dollar math expected");
        assert!(event.contains("InlineMath"));
    }

    #[test]
    fn escaped_delimiters_stay_literal() {
        let text = "\\\\(x\\\\) stays text";
        assert!(find_math(text, "x").is_none());
    }

    #[test]
    fn unmatched_open_stays_literal() {
        let text = "an \\( open pair";
        assert!(find_math(text, "open pair").is_none());
        // Unmatched delimiters keep their CommonMark meaning: literal paren.
        assert!(plain_texts(text).iter().any(|t| t.contains('(')));
    }

    #[test]
    fn unmatched_close_stays_literal() {
        let text = "a lone \\) close";
        assert!(find_math(text, "lone").is_none());
        assert!(plain_texts(text).iter().any(|t| t.contains(')')));
    }

    #[test]
    fn a_tight_lists_text_converts() {
        let text =
            "- one \\(a+b\\)\n- \\(c\\) **and \\(d\\)**\n  - in \\(e\\)\n- `\\(f\\)` \\(\n- \\)\n";
        let formulas: Vec<_> = owned_parse_events(text, true, false, false)
            .into_iter()
            .filter_map(|(event, range)| match event {
                Event::InlineMath(tex) => Some((tex.to_string(), text[range].to_owned())),
                _ => None,
            })
            .collect();
        let formula = |tex: &str| (tex.to_owned(), format!("\\({tex}\\)"));
        assert_eq!(formulas, ["a+b", "c", "d", "e"].map(formula));
    }

    #[test]
    fn mismatched_kinds_do_not_pair() {
        let text = "\\(a \\] b\\)";
        // Mismatched closers are ignored like stray brackets; the inline
        // pair still completes around them.
        let (event, _) = find_math(text, "b").expect("inline pair completes");
        assert!(event.contains("InlineMath"));
    }

    #[test]
    fn inline_code_is_protected() {
        let text = "`\\(x\\)` stays code";
        assert!(find_math(text, "x").is_none());
    }

    #[test]
    fn fenced_code_block_is_protected() {
        let text = "```\n\\(x\\)\n```";
        assert!(find_math(text, "x").is_none());
    }

    #[test]
    fn indented_code_block_is_protected() {
        let text = "text\n\n    \\(x\\)\n";
        assert!(find_math(text, "x").is_none());
    }

    #[test]
    fn html_block_is_protected() {
        let text = "<div>\n\\(x\\)\n</div>\n";
        assert!(find_math(text, "x").is_none());
    }

    #[test]
    fn no_pairing_across_paragraphs() {
        let text = "open \\( here\n\nand \\) there";
        assert!(find_math(text, "").is_none());
    }

    #[test]
    fn crlf_line_endings_survive() {
        let text = "\\[\r\nr_a=1\r\n\\]\r\n";
        let (event, slice) = find_math(text, "r_a=1").expect("display math expected");
        assert!(event.contains("DisplayMath"));
        assert_eq!(slice, "\\[\r\nr_a=1\r\n\\]");
    }

    #[test]
    fn ranges_after_conversion_point_into_the_original() {
        let text = "a \\(x\\) b";
        let events = parse_events(text, true, false, false);
        let after = events
            .iter()
            .find(|(e, _)| matches!(e, Event::Text(t) if t.contains('b')))
            .expect("trailing text");
        assert_eq!(&text[after.1.clone()], " b");
        let end_tag = events
            .iter()
            .find(|(e, _)| matches!(e, Event::End(TagEnd::Paragraph)))
            .unwrap();
        assert_eq!(end_tag.1, 0..text.len());
    }

    #[test]
    fn fast_path_when_nothing_converts() {
        // No LaTeX pairs: identical output to a direct parse.
        assert_eq!(
            parse_events("plain $x$ text", true, false, false),
            parse_stream("plain $x$ text".into(), true, false, false).to_owned_events()
        );
    }

    #[test]
    fn math_disabled_leaves_everything_alone() {
        let events = parse_events("\\(x\\)", false, false, false);
        assert!(events
            .iter()
            .all(|(e, _)| !matches!(e, Event::InlineMath(_) | Event::DisplayMath(_))));
    }

    /// `events` with each run of adjacent `Text` events joined into one and
    /// the ranges dropped: what two parses agree on when they split text
    /// differently or map ranges differently.
    fn joined_texts<'a>(events: impl IntoIterator<Item = Event<'a>>) -> Vec<Event<'static>> {
        let mut out: Vec<Event<'static>> = Vec::new();
        for event in events {
            if let (Event::Text(next), Some(Event::Text(prev))) = (&event, out.last_mut()) {
                *prev = format!("{prev}{next}").into();
                continue;
            }
            out.push(event.into_static());
        }
        out
    }

    #[test]
    fn visit_events_reads_what_parse_events_keeps() {
        // Devlog 224: the visitor skips `into_static` and the joining of
        // adjacent text, never an event.
        let mut corpus = equivalence_corpus();
        corpus.extend(
            [
                "---\ntitle: '[[x]]'\n---\n\n[[a]] and [[b|label]] ![[pic.png]] ![[note]]\n",
                "The matrix [[1, 2], [3, 4]] and [[a]b]] \\([[in math]]\\) `[[code]]`\n",
                "read_config_file at https://en.wikipedia.org/wiki/Foo_(bar) & 3 < 4\n",
            ]
            .map(str::to_owned),
        );
        for text in &corpus {
            // Only the kept events have the cells past a table's columns.
            let text = &text.replace("\\(|t|\\)", "\\(t\\)");
            for flags in 0..8 {
                let (math, frontmatter, wikilinks) =
                    (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
                let mut visited = Vec::new();
                visit_events(text, math, frontmatter, wikilinks, |event| {
                    visited.push((event.into_static(), 0..0));
                });
                // The visitor gives inline HTML as it was written.
                super::super::inline_html::settle_inline_html(&mut visited);
                let visited = visited.into_iter().map(|(event, _)| event);
                let kept = parse_events(text, math, frontmatter, wikilinks)
                    .into_iter()
                    .map(|(event, _)| event);
                assert_eq!(
                    joined_texts(visited),
                    joined_texts(kept),
                    "math {math}, frontmatter {frontmatter}, wikilinks {wikilinks}: {text:?}"
                );
            }
        }
    }

    /// Texts whose prose pulldown-cmark hands over in pieces, for the
    /// coalescer to join by slicing the source or into a new `String`.
    fn joining_texts() -> Vec<String> {
        [
            // Pieces that are all the source: one slice.
            "Call read_config_file at https://en.wikipedia.org/wiki/Foo_(bar) [no link] 3 < 4 & 5\n",
            // Entities that decode to as many bytes as they take, beside
            // ones that do not.
            "a&acE;b and x&nGg;y, then &amp; and &#124; and &nang;_z\n",
            // Backslash escapes leave gaps.
            "snake\\_case and a\\*b_c\n",
            // Code block lines: CRLF, tabs in a list item's indented code.
            "- item\n\n  \t\tcode\tline_a\r\n  \t\tmore_code\r\n\n```\nfence_d\r\nx_y\n```\n",
            // Wikilinks that stay text, beside prose and a link.
            "The matrix [[1, 2], [3, 4]] and [[a]b]] or [[ok]] x_y and [[n|l_b]]_c\n",
            // LaTeX delimiters: parsed from the rewritten copy.
            "Before \\(a_b\\) mid_dle &acE;_q \\[x\\] after_word end\n\n| a_b | \\(c\\) d_e |\n|---|---|\n",
            "---\ntitle: x_y\n---\n\nfront_matter then_text\n",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    #[test]
    fn stream_matches_the_owned_parse() {
        // Devlog 226: the same events and ranges as the owned parse, every
        // text compared as a string.
        let mut texts = equivalence_corpus();
        texts.extend(joining_texts());
        texts.push(joining_texts().concat().repeat(40));
        for text in &texts {
            for flags in 0..8 {
                let (math, frontmatter, wikilinks) =
                    (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
                let stream = super::parse_events(text, math, frontmatter, wikilinks);
                let owned = owned_parse_events(text, math, frontmatter, wikilinks);
                assert_eq!(
                    stream.events(),
                    owned.as_slice(),
                    "math {math}, frontmatter {frontmatter}, wikilinks {wikilinks}: {text:?}"
                );
            }
        }
    }

    /// The texts of `stream`, with whether each borrows its parsed source.
    fn stream_texts(stream: &EventStream) -> Vec<(String, Range<usize>, bool)> {
        let source = stream.source().as_bytes().as_ptr_range();
        stream
            .events()
            .iter()
            .filter_map(|(event, range)| match event {
                Event::Text(text) => Some((
                    text.to_string(),
                    range.clone(),
                    matches!(text, CowStr::Borrowed(piece)
                        if source.contains(&piece.as_ptr()) && !piece.is_empty()),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn joined_prose_borrows_from_the_parsed_source() {
        // Pieces of one run of prose become one slice of the source, which
        // holds the text as parsed, while the ranges point into `text`.
        let text = "Call read_config_file at https://en.wikipedia.org/wiki/Foo_(bar) now\n";
        for math in [false, true] {
            let texts = stream_texts(&super::parse_events(text, math, true, true));
            assert_eq!(
                texts,
                [(text.trim_end().to_owned(), 0..text.len() - 1, true)],
                "math {math}"
            );
        }
        // Rewritten LaTeX delimiters: the slices come from the rewritten
        // copy, the ranges are the original's.
        let text = "Call read_config_file \\(x_y\\) then snake_case_name\n";
        let stream = super::parse_events(text, true, false, false);
        assert_ne!(stream.source(), text, "the rewritten copy");
        let texts = stream_texts(&stream);
        assert_eq!(texts.len(), 2, "{texts:?}");
        for (piece, range, borrowed) in &texts {
            assert!(borrowed, "{piece:?}");
            assert_eq!(piece, &text[range.clone()]);
        }
        // An entity as long as its source joins its neighbours as a new
        // String holding what it decodes to.
        let texts = stream_texts(&super::parse_events("a&acE;b c_d\n", false, false, false));
        assert_eq!(texts, [("a\u{223E}\u{0333}b c_d".to_owned(), 0..11, false)]);
    }

    /// `unprotected_runs` as it was before devlog 222: every protected range
    /// looked at for every block.
    fn unprotected_runs_reference(
        range: Range<usize>,
        protected: &[Range<usize>],
    ) -> Vec<Range<usize>> {
        let mut runs = Vec::new();
        let mut cursor = range.start;
        for p in protected {
            if p.end <= cursor || p.start >= range.end {
                continue;
            }
            if p.start > cursor {
                runs.push(cursor..p.start);
            }
            cursor = cursor.max(p.end);
        }
        if cursor < range.end {
            runs.push(cursor..range.end);
        }
        runs
    }

    /// `find_rewrites` as it was before devlog 222: no opener test, and the
    /// full walk for every block.
    fn find_rewrites_reference(text: &str) -> Vec<Rewrite> {
        let contexts = context_ranges(text);
        let mut rewrites = Vec::new();
        for block in &contexts.block_ranges {
            for run in unprotected_runs_reference(block.clone(), &contexts.protected_ranges) {
                scan_run(text, run, &mut rewrites);
            }
        }
        rewrites
    }

    #[test]
    fn unprotected_runs_match_the_full_walk() {
        // Merged ranges, as `context_ranges` leaves them: sorted, apart.
        let protected = [2..4, 6..9, 12..13, 20..25];
        for start in 0..=27 {
            for end in start..=27 {
                assert_eq!(
                    unprotected_runs(start..end, &protected),
                    unprotected_runs_reference(start..end, &protected),
                    "block {start}..{end}"
                );
            }
        }
        assert_eq!(unprotected_runs(3..30, &[]), vec![3..30]);
    }

    /// The renderer's Markdown examples and crafted texts around LaTeX
    /// delimiters, code, HTML and line endings, for tests that compare a
    /// faster function with the one it replaced (devlogs 222, 224).
    pub(crate) fn equivalence_corpus() -> Vec<String> {
        let mut corpus: Vec<String> = [
            include_str!("../../examples/markdown/blockquotes.md"),
            include_str!("../../examples/markdown/code-blocks.md"),
            include_str!("../../examples/markdown/definition_list.md"),
            include_str!("../../examples/markdown/embedded_image.md"),
            include_str!("../../examples/markdown/headers.md"),
            include_str!("../../examples/markdown/hello_world.md"),
            include_str!("../../examples/markdown/html.md"),
            include_str!("../../examples/markdown/lists.md"),
            include_str!("../../examples/markdown/tables.md"),
            "Inline `\\(code\\)` and \\(x\\) math, `\\[y\\]` then \\[z\\].\n",
            "| a | b |\n|---|---|\n| \\[x\\] | `\\(y\\)` |\n| \\(|t|\\) | c |\n",
            "A closer alone \\) and \\] and an escaped \\\\(not\\\\) pair.\n",
            "```\n\\(in a fence\\)\n```\n\nafter \\(a\\) and <span>\\(b\\)</span> \\(c\\)\n",
            "    \\(indented code\\)\n\npara \\(c\\)\n",
            "<div>\n\\(html block\\)\n</div>\n\n\\[\nd\n\\]\n",
            "# Heading \\(h\\)\n\n> quote \\(q\\) `\\(no\\)`\n\n- item \\(i\\)\n",
            "Ünïcode \\(α\\) — `ß` \\(β\\) and \\[γ\\]\n",
            "```\r\n\\(fence\\)\r\n```\r\n\r\ncrlf \\(x\\)\r\n",
            "no delimiters at all, `code` and <b>html</b>\n",
        ]
        .map(str::to_owned)
        .to_vec();
        // Many blocks around protected ranges, the shape that was quadratic.
        let mut many = String::new();
        for i in 0..200 {
            many.push_str(&format!(
                "Para {i} `c{i}` \\(x_{i}\\) <i>h</i> `\\(not\\)` end.\n\n```\n\\(f{i}\\)\n```\n\n"
            ));
        }
        corpus.push(many);
        corpus
    }

    #[test]
    fn rewrites_match_the_full_walk_on_every_document() {
        // Devlog 222: the opener test and the binary search change what a
        // parse costs, never what it finds.
        let corpus = equivalence_corpus();
        for text in &corpus {
            assert_eq!(
                find_rewrites(text),
                find_rewrites_reference(text),
                "rewrites of {text:?}"
            );
        }
        // The corpus does reach the scanner.
        assert!(
            corpus
                .iter()
                .filter(|t| !find_rewrites(t).is_empty())
                .count()
                >= 8
        );
    }

    #[test]
    #[ignore = "timing: cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture parse_events_breakdown"]
    fn parse_events_breakdown_on_a_large_document() {
        // Devlog 224: where `parse_events` spends the time pulldown-cmark
        // itself does not, on a 3 MB document.
        use std::time::Instant;
        type Owned = Vec<(Event<'static>, Range<usize>)>;
        // The fastest of three builds; the values are dropped untimed.
        fn best<T>(mut build: impl FnMut() -> T) -> (f64, T) {
            let mut fastest = f64::INFINITY;
            let mut kept = None;
            for _ in 0..3 {
                drop(kept.take());
                let start = Instant::now();
                let value = build();
                fastest = fastest.min(start.elapsed().as_secs_f64() * 1000.0);
                kept = Some(value);
            }
            (fastest, kept.expect("three builds"))
        }
        let doc = crate::parsers::pulldown::tests::large_document(3_000_000);
        let options = parser_options()
            | Options::ENABLE_MATH
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
            | Options::ENABLE_WIKILINKS;
        let owned = || parse_with_front_matter(&doc, options).map(|(e, r)| (e.into_static(), r));
        let (borrowed, count) = best(|| parse_with_front_matter(&doc, options).count());
        let (statics, _) = best(|| owned().count());
        let (grown, _) = best(|| owned().collect::<Owned>());
        let (reserved, _) = best(|| {
            let mut events = Owned::with_capacity(count);
            events.extend(owned());
            events
        });
        let (settled, _) = best(|| super::super::wikilinks::settle_wikilinks(owned()).count());
        let (coalesced, _) = best(|| owned_coalesce(owned()));
        let (whole, events) = best(|| super::parse_events(&doc, true, true, true));
        let dropped = (0..3)
            .map(|_| {
                let events = super::parse_events(&doc, true, true, true);
                let start = Instant::now();
                drop(events);
                start.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::INFINITY, f64::min);
        // Prose pulldown-cmark splits into many pieces: snake_case names,
        // bare URLs with `_(…)`, brackets that open no link, `&` and `<`.
        let mut joiny = String::with_capacity(3_004_096);
        let mut i = 0;
        while joiny.len() < 3_000_000 {
            i += 1;
            joiny.push_str(&format!(
                "Call read_config_file_{i} then write_out_buf_{i}, see \
                 https://en.wikipedia.org/wiki/Foo_(bar)_{i} [not a link] and 3 < 4 & 5 > 2 \
                 for case_{i}_a and case_{i}_b.\n\n"
            ));
        }
        let joiny_owned =
            || parse_with_front_matter(&joiny, options).map(|(e, r)| (e.into_static(), r));
        let (joiny_grown, joiny_raw) = best(|| joiny_owned().collect::<Owned>());
        let (joiny_coalesced, joiny_events) = best(|| owned_coalesce(joiny_owned()));
        eprintln!(
            "join-heavy {} bytes: {} events from pulldown, {} after coalescing; collected \
             {joiny_grown:.1} ms, coalesced {joiny_coalesced:.1} ms",
            joiny.len(),
            joiny_raw.len(),
            joiny_events.len(),
        );
        let with_link = format!("[[x]]\n\n{doc}");
        let (wikilinks, _) =
            best(|| super::super::wikilinks::wikilink_destinations(&with_link, true, true));
        let texts = events
            .events()
            .iter()
            .filter(|(e, _)| matches!(e, Event::Text(_)))
            .count();
        let boxed = events
            .events()
            .iter()
            .filter(|(e, _)| matches!(e, Event::Text(CowStr::Boxed(_))))
            .count();
        eprintln!(
            "{} bytes: {count} events from pulldown, {} after coalescing ({texts} texts, \
             {boxed} boxed), {} bytes each",
            doc.len(),
            events.len(),
            std::mem::size_of::<(Event<'static>, Range<usize>)>(),
        );
        eprintln!(
            "pulldown borrowed {borrowed:.1} ms; + into_static {statics:.1}; collected into \
             an empty Vec {grown:.1}, a reserved one {reserved:.1}; + settle_wikilinks \
             (counted) {settled:.1}; coalesce_adjacent_text {coalesced:.1}; parse_events \
             {whole:.1}; dropping its stream {dropped:.1}; wikilink_destinations \
             {wikilinks:.1} ms"
        );
    }

    #[test]
    #[ignore = "timing: cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture borrowed_stream_cost"]
    fn borrowed_stream_cost_on_a_large_document() {
        // Devlog 226: `parse_events` building a stream that borrows its texts,
        // against the owned parse it replaced, each with the drop of its
        // result.
        use std::time::Instant;
        fn ms(start: Instant) -> f64 {
            start.elapsed().as_secs_f64() * 1000.0
        }
        let mut joiny = String::with_capacity(3_004_096);
        let mut i = 0;
        while joiny.len() < 3_000_000 {
            i += 1;
            joiny.push_str(&format!(
                "Call read_config_file_{i} then write_out_buf_{i}, see \
                 https://en.wikipedia.org/wiki/Foo_(bar)_{i} [not a link] and 3 < 4 & 5 > 2 \
                 for case_{i}_a and case_{i}_b.\n\n"
            ));
        }
        let documents = [
            (
                "1 MB",
                crate::parsers::pulldown::tests::large_document(1_000_000),
            ),
            (
                "3 MB",
                crate::parsers::pulldown::tests::large_document(3_000_000),
            ),
            ("3 MB join-heavy", joiny),
        ];
        for (name, doc) in &documents {
            // Best of five each, build and drop timed apart; the two
            // alternate so neither always runs after the other.
            let (mut owned_build, mut owned_drop) = (f64::INFINITY, f64::INFINITY);
            let (mut stream_build, mut stream_drop) = (f64::INFINITY, f64::INFINITY);
            let mut counts = (0, 0, 0);
            for _ in 0..5 {
                let start = Instant::now();
                let events = owned_parse_events(doc, true, true, true);
                owned_build = owned_build.min(ms(start));
                let start = Instant::now();
                drop(events);
                owned_drop = owned_drop.min(ms(start));

                let start = Instant::now();
                let stream = super::parse_events(doc, true, true, true);
                stream_build = stream_build.min(ms(start));
                let texts = stream
                    .events()
                    .iter()
                    .filter(|(e, _)| matches!(e, Event::Text(_)));
                counts = (
                    stream.len(),
                    texts.clone().count(),
                    texts
                        .filter(|(e, _)| matches!(e, Event::Text(CowStr::Boxed(_))))
                        .count(),
                );
                let start = Instant::now();
                drop(stream);
                stream_drop = stream_drop.min(ms(start));
            }
            let (events, texts, boxed) = counts;
            eprintln!(
                "{name} ({} bytes, {events} events, {texts} texts, {boxed} boxed): owned \
                 {owned_build:.1} + drop {owned_drop:.1} = {:.1} ms; stream {stream_build:.1} \
                 + drop {stream_drop:.1} = {:.1} ms; saved {:.1} ms",
                doc.len(),
                owned_build + owned_drop,
                stream_build + stream_drop,
                owned_build + owned_drop - stream_build - stream_drop,
            );
        }
    }
}
