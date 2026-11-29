//! GitHub-style `<details>` blocks (devlog 152): which top-level HTML blocks
//! open and close a collapsible region, and what its summary says.
//!
//! pulldown-cmark knows nothing of `<details>`. `details` and `summary` are
//! CommonMark type-6 HTML blocks, which end at a blank line, so the usual
//! GitHub layout
//!
//! ```text
//! <details>
//! <summary>Title</summary>
//!
//! Markdown body
//!
//! </details>
//! ```
//!
//! arrives as an HTML block, ordinary top-level blocks, and another HTML
//! block. [`DetailsCollector`] pairs those blocks once per parse. Only blocks
//! at the top level are paired (the blocks of a body are top level too, so
//! regions nest); a `<details>` inside a list, quote, footnote or table, and
//! anything unbalanced, stays plain HTML.

use pulldown_cmark::{Event, Tag, TagEnd};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// What a region without a `<summary>`, or with an empty one, is called.
pub const DEFAULT_SUMMARY: &str = "Details";

/// A piece of a summary's shown text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryPiece {
    pub text: String,
    /// The source bytes the piece shows: the same bytes for a verbatim run,
    /// an entity's spelling for a decoded one, `None` for the single space
    /// that stands for a run of whitespace or for the default summary.
    pub source: Option<Range<usize>>,
    /// `text` is exactly the source bytes, so a search match can cover part
    /// of it; a decoded entity is highlighted whole.
    pub verbatim: bool,
}

/// One `<details>` region.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailsRegion {
    /// Identifies the region across reloads and edits elsewhere: its summary
    /// text and its occurrence among regions with the same summary.
    pub key: u64,
    /// The enclosing region, an index into [`DetailsMap::regions`].
    pub parent: Option<usize>,
    /// The tag has an `open` attribute.
    pub default_open: bool,
    /// The summary's shown text, [`DEFAULT_SUMMARY`] when there is none.
    pub summary: Vec<SummaryPiece>,
    /// HTML that follows the summary inside the opening block: the whole body
    /// of a region written as one block, or text before the first Markdown
    /// block of the body.
    pub raw_body: Option<String>,
    /// Events after the opening unit and before the closing block: the
    /// Markdown body. Zero for a region written as one block.
    pub body_events: usize,
    /// Source start of the block that closes the region, `None` when the
    /// opening block closes it too.
    pub closer: Option<usize>,
    /// Source bytes of the body, from the end of the opening unit to the
    /// closing block (for a one-block region, its text after the summary).
    pub body: Range<usize>,
}

impl DetailsRegion {
    /// The summary as shown.
    pub fn summary_text(&self) -> String {
        self.summary
            .iter()
            .map(|piece| piece.text.as_str())
            .collect()
    }
}

/// What one top-level HTML block that belongs to a region does. A unit that
/// opens a region also takes a `<summary>` block written right after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailsUnit {
    /// Events of the unit, from its `Start(HtmlBlock)` to the `End(HtmlBlock)`
    /// of its last block.
    pub event_count: usize,
    /// Source end of the unit's last event.
    pub source_end: usize,
    /// The region the unit opens, an index into [`DetailsMap::regions`]. It
    /// may close other regions first (`</details>` at its start).
    pub opens: Option<usize>,
    /// HTML that follows `</details>` in a block that opens nothing. It lies
    /// outside the closed regions and is shown as HTML.
    pub trailing_html: Option<String>,
}

impl DetailsUnit {
    /// The block only closes regions and shows nothing.
    pub fn is_bare_closer(&self) -> bool {
        self.opens.is_none() && self.trailing_html.is_none()
    }
}

/// The `<details>` structure of one parse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DetailsMap {
    /// Units by the source start of their first `Start(HtmlBlock)`.
    pub units: HashMap<usize, DetailsUnit>,
    pub regions: Vec<DetailsRegion>,
    /// Source spans of tag text that is never shown, in source order: the
    /// `<details>`, `<summary>` and `</details>` tags, and tags inside a raw
    /// body. A find bar should not count matches there.
    pub hidden: Vec<Range<usize>>,
}

impl DetailsMap {
    /// The unit whose first `Start(HtmlBlock)` starts at `source_start`.
    pub fn unit(&self, source_start: usize) -> Option<&DetailsUnit> {
        self.units.get(&source_start)
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    /// The region `index` and its ancestors, innermost first.
    pub fn with_ancestors(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(index), |&region| {
            self.regions.get(region).and_then(|r| r.parent)
        })
    }

    /// Regions whose body holds the source offset `offset`, innermost first.
    pub fn regions_holding(&self, offset: usize) -> Vec<usize> {
        let mut holding: Vec<usize> = self
            .regions
            .iter()
            .enumerate()
            .filter(|(_, region)| region.body.start <= offset && offset < region.body.end)
            .map(|(index, _)| index)
            .collect();
        // A region's body holds its descendants', so the deepest comes last
        // in document order: sort innermost first by depth.
        holding.sort_by_key(|&index| std::cmp::Reverse(self.with_ancestors(index).count()));
        holding
    }
}

/// [`DetailsCollector`] over a whole parsed stream.
pub fn details_map(events: &[(Event<'_>, Range<usize>)], source: &str) -> DetailsMap {
    let mut collector = DetailsCollector::new(source);
    for (event, span) in events {
        collector.event(event, span);
    }
    collector.finish()
}

/// Collects the top-level HTML blocks of a parse, event by event, and pairs
/// them into regions in [`Self::finish`].
pub struct DetailsCollector<'s> {
    source: &'s str,
    /// Index of the next event.
    index: usize,
    /// Tags open outside HTML blocks.
    depth: usize,
    /// The top-level HTML block being collected.
    pending: Option<HtmlBlock>,
    blocks: Vec<HtmlBlock>,
}

/// A top-level HTML block: its events, its text and where the text came from.
#[derive(Clone, Debug)]
struct HtmlBlock {
    /// Event index of its `Start(HtmlBlock)`.
    start_index: usize,
    /// Event index of its `End(HtmlBlock)`.
    end_index: usize,
    source: Range<usize>,
    text: String,
    /// Each `Html` event: where its text starts in `text`, its source span,
    /// and whether the text is exactly those source bytes.
    lines: Vec<(usize, Range<usize>, bool)>,
}

impl HtmlBlock {
    /// The source bytes of `local`, a range of `text`, when one exact line
    /// holds all of it.
    fn source_of(&self, local: Range<usize>) -> Option<Range<usize>> {
        let line = self
            .lines
            .iter()
            .rev()
            .find(|(start, ..)| *start <= local.start)?;
        let (start, span, exact) = line;
        let line_len = span.end - span.start;
        (*exact && local.end - start <= line_len)
            .then(|| span.start + (local.start - start)..span.start + (local.end - start))
    }

    /// The source bytes to hide for `local`: its exact span, or every line it
    /// touches when the text is not the source's.
    fn hidden_of(&self, local: Range<usize>) -> Vec<Range<usize>> {
        if let Some(span) = self.source_of(local.clone()) {
            return vec![span];
        }
        self.lines
            .iter()
            .filter(|(start, span, _)| {
                let end = start + (span.end - span.start);
                *start < local.end && local.start < end.max(start + 1)
            })
            .map(|(_, span, _)| span.clone())
            .collect()
    }
}

impl<'s> DetailsCollector<'s> {
    pub fn new(source: &'s str) -> Self {
        Self {
            source,
            index: 0,
            depth: 0,
            pending: None,
            blocks: Vec::new(),
        }
    }

    pub fn event(&mut self, event: &Event<'_>, span: &Range<usize>) {
        let index = self.index;
        self.index += 1;
        match event {
            Event::Start(Tag::HtmlBlock) if self.depth == 0 && self.pending.is_none() => {
                self.pending = Some(HtmlBlock {
                    start_index: index,
                    end_index: index,
                    source: span.clone(),
                    text: String::new(),
                    lines: Vec::new(),
                });
            }
            Event::Html(html) if self.pending.is_some() => {
                let exact = self.source.get(span.clone()) == Some(html.as_ref());
                let block = self.pending.as_mut().expect("checked above");
                block.lines.push((block.text.len(), span.clone(), exact));
                block.text.push_str(html);
            }
            Event::End(TagEnd::HtmlBlock) if self.pending.is_some() => {
                let mut block = self.pending.take().expect("checked above");
                block.end_index = index;
                block.source.end = block.source.end.max(span.end);
                self.blocks.push(block);
            }
            Event::Start(_) => self.depth += 1,
            Event::End(_) => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
    }

    pub fn finish(self) -> DetailsMap {
        pair_blocks(&self.blocks)
    }
}

/// What a block's text says, as ranges of its text.
#[derive(Debug, PartialEq)]
enum Shape {
    /// Not part of any region.
    Plain,
    /// Only `<summary>…</summary>`: the summary of the region opened just
    /// before, when nothing lies between.
    Summary {
        tags: Vec<Range<usize>>,
        content: Range<usize>,
    },
    /// `</details>` tags, then optionally an opening `<details>` with its
    /// summary, then the rest.
    Details {
        closers: usize,
        opener: Option<Opener>,
        /// What follows the tags, trimmed (empty when nothing does).
        rest: Range<usize>,
        tags: Vec<Range<usize>>,
    },
}

#[derive(Debug, PartialEq)]
struct Opener {
    open: bool,
    summary: Option<Range<usize>>,
    /// The region closes in the same block: `rest` ends with `</details>`,
    /// which `rest` no longer includes.
    one_block: bool,
}

fn skip_ws(text: &str, mut pos: usize) -> usize {
    while pos < text.len() && text.as_bytes()[pos].is_ascii_whitespace() {
        pos += 1;
    }
    pos
}

/// `lower[pos..]` starts with `<name` followed by whitespace, `>` or `/`.
fn tag_at(lower: &str, pos: usize, name: &str) -> bool {
    lower[pos..].starts_with(name)
        && matches!(
            lower.as_bytes().get(pos + name.len()),
            Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')
        )
}

/// The `>` that ends the tag starting at `pos`.
fn tag_end(lower: &str, pos: usize) -> Option<usize> {
    lower[pos..].find('>').map(|offset| pos + offset)
}

/// Whether the attributes of an opening tag include `open`.
fn has_open_attribute(attributes: &str) -> bool {
    let bytes = attributes.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        while pos < bytes.len() && (bytes[pos].is_ascii_whitespace() || bytes[pos] == b'/') {
            pos += 1;
        }
        let name_start = pos;
        while pos < bytes.len()
            && !bytes[pos].is_ascii_whitespace()
            && bytes[pos] != b'='
            && bytes[pos] != b'/'
        {
            pos += 1;
        }
        if attributes[name_start..pos].eq_ignore_ascii_case("open") {
            return true;
        }
        pos = skip_ws(attributes, pos);
        if bytes.get(pos) == Some(&b'=') {
            pos = skip_ws(attributes, pos + 1);
            match bytes.get(pos) {
                Some(quote @ (b'"' | b'\'')) => {
                    let quote = *quote;
                    pos += 1;
                    while pos < bytes.len() && bytes[pos] != quote {
                        pos += 1;
                    }
                    pos += 1;
                }
                _ => {
                    while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() {
                        pos += 1;
                    }
                }
            }
        }
    }
    false
}

/// `<summary …>content</summary>` at `pos`: its tags and content, and where
/// it ends.
fn summary_at(lower: &str, pos: usize) -> Option<(Vec<Range<usize>>, Range<usize>, usize)> {
    if !tag_at(lower, pos, "<summary") {
        return None;
    }
    let open_end = tag_end(lower, pos)?;
    let content_start = open_end + 1;
    let close = content_start + lower[content_start..].find("</summary")?;
    let close_end = tag_end(lower, close)?;
    if !lower[close + "</summary".len()..close_end]
        .trim()
        .is_empty()
    {
        return None;
    }
    Some((
        vec![pos..open_end + 1, close..close_end + 1],
        content_start..close,
        close_end + 1,
    ))
}

fn trim_range(text: &str, range: Range<usize>) -> Range<usize> {
    let slice = &text[range.clone()];
    let start = range.start + (slice.len() - slice.trim_start().len());
    let end = range.end - (slice.len() - slice.trim_end().len());
    start..end.max(start)
}

fn shape(text: &str) -> Shape {
    let lower = text.to_ascii_lowercase();
    let mut pos = skip_ws(&lower, 0);
    let mut tags = Vec::new();
    let mut closers = 0usize;
    while tag_at(&lower, pos, "</details") {
        let Some(end) = tag_end(&lower, pos) else {
            return Shape::Plain;
        };
        if !lower[pos + "</details".len()..end].trim().is_empty() {
            return Shape::Plain;
        }
        tags.push(pos..end + 1);
        closers += 1;
        pos = skip_ws(&lower, end + 1);
    }

    let mut opener = None;
    if tag_at(&lower, pos, "<details") {
        let Some(end) = tag_end(&lower, pos) else {
            return Shape::Plain;
        };
        let attributes = &text[pos + "<details".len()..end];
        if attributes.trim_end().ends_with('/') {
            return Shape::Plain;
        }
        tags.push(pos..end + 1);
        let open = has_open_attribute(attributes);
        pos = skip_ws(&lower, end + 1);
        let mut summary = None;
        if let Some((summary_tags, content, after)) = summary_at(&lower, pos) {
            tags.extend(summary_tags);
            summary = Some(content);
            pos = skip_ws(&lower, after);
        } else if tag_at(&lower, pos, "<summary") {
            // An unclosed summary.
            return Shape::Plain;
        }
        opener = Some(Opener {
            open,
            summary,
            one_block: false,
        });
    } else if closers == 0 {
        if let Some((summary_tags, content, after)) = summary_at(&lower, pos) {
            if skip_ws(&lower, after) == lower.len() {
                return Shape::Summary {
                    tags: summary_tags,
                    content,
                };
            }
        }
        return Shape::Plain;
    }

    let mut rest = trim_range(text, pos..text.len());
    if let Some(opener) = opener.as_mut() {
        // Written as one block: the rest ends with the closing tag.
        let tail = &lower[rest.clone()];
        if let Some(close) = tail.rfind("</details") {
            let close = rest.start + close;
            let after = tag_end(&lower, close).map(|end| end + 1);
            let closes_at_end = after.is_some_and(|after| {
                skip_ws(&lower, after) == lower.len()
                    && lower[close + "</details".len()..after - 1]
                        .trim()
                        .is_empty()
            });
            if !closes_at_end {
                return Shape::Plain;
            }
            tags.push(close..after.expect("checked above"));
            opener.one_block = true;
            rest = trim_range(text, rest.start..close);
        }
    }
    // Anything else that opens or closes a region is beyond these shapes.
    let rest_lower = &lower[rest.clone()];
    if rest_lower.contains("<details") || rest_lower.contains("</details") {
        return Shape::Plain;
    }
    if opener.is_none() && closers == 0 {
        return Shape::Plain;
    }
    Shape::Details {
        closers,
        opener,
        rest,
        tags,
    }
}

/// Decode the entity at the start of `text`: its text and length.
fn entity(text: &str) -> Option<(String, usize)> {
    let end = text[..text.len().min(12)].find(';')?;
    let name = &text[1..end];
    let decoded = match name {
        "amp" => "&".to_owned(),
        "lt" => "<".to_owned(),
        "gt" => ">".to_owned(),
        "quot" => "\"".to_owned(),
        "apos" => "'".to_owned(),
        "nbsp" => "\u{a0}".to_owned(),
        _ => {
            let code = if let Some(hex) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                name.strip_prefix('#')?.parse().ok()?
            };
            char::from_u32(code)?.to_string()
        }
    };
    Some((decoded, end + 1))
}

/// The shown pieces of a summary's content (`local` in `block.text`): tags
/// dropped, entities decoded, runs of whitespace one space. Tags go to
/// `hidden`.
fn summary_pieces(
    block: &HtmlBlock,
    local: Range<usize>,
    hidden: &mut Vec<Range<usize>>,
) -> Vec<SummaryPiece> {
    let text = &block.text;
    let mut pieces: Vec<SummaryPiece> = Vec::new();
    let mut pos = local.start;
    while pos < local.end {
        let rest = &text[pos..local.end];
        let byte = rest.as_bytes()[0];
        if byte == b'<' {
            let end = rest.find('>').map_or(local.end, |offset| pos + offset + 1);
            hidden.extend(block.hidden_of(pos..end));
            pos = end;
        } else if byte == b'&' {
            if let Some((decoded, len)) = entity(rest) {
                pieces.push(SummaryPiece {
                    text: decoded,
                    source: block.source_of(pos..pos + len),
                    verbatim: false,
                });
                pos += len;
            } else {
                pieces.push(SummaryPiece {
                    text: "&".to_owned(),
                    source: block.source_of(pos..pos + 1),
                    verbatim: true,
                });
                pos += 1;
            }
        } else if byte.is_ascii_whitespace() {
            let len = rest
                .bytes()
                .take_while(|byte| byte.is_ascii_whitespace())
                .count();
            pieces.push(SummaryPiece {
                text: " ".to_owned(),
                source: None,
                verbatim: false,
            });
            pos += len;
        } else {
            let len = rest
                .find(|c: char| c == '<' || c == '&' || c.is_ascii_whitespace())
                .unwrap_or(rest.len());
            let source = block.source_of(pos..pos + len);
            pieces.push(SummaryPiece {
                text: rest[..len].to_owned(),
                verbatim: source.is_some(),
                source,
            });
            pos += len;
        }
    }
    // Spaces at either end and next to each other are not shown.
    let is_space = |piece: &SummaryPiece| piece.text == " " && piece.source.is_none();
    while pieces.first().is_some_and(is_space) {
        pieces.remove(0);
    }
    while pieces.last().is_some_and(is_space) {
        pieces.pop();
    }
    pieces.dedup_by(|b, a| is_space(a) && is_space(b));
    if pieces.is_empty() {
        pieces.push(SummaryPiece {
            text: DEFAULT_SUMMARY.to_owned(),
            source: None,
            verbatim: false,
        });
    }
    pieces
}

/// Tags inside `local` (a raw body or trailing HTML), which are not shown.
fn hide_tags(block: &HtmlBlock, local: Range<usize>, hidden: &mut Vec<Range<usize>>) {
    let text = &block.text[local.clone()];
    let mut pos = 0;
    while let Some(open) = text[pos..].find('<') {
        let start = pos + open;
        let end = text[start..]
            .find('>')
            .map_or(text.len(), |close| start + close + 1);
        hidden.extend(block.hidden_of(local.start + start..local.start + end));
        pos = end;
    }
}

/// The text of raw HTML inside a region (a one-block body, or HTML after the
/// summary or after `</details>`): tags dropped, entities decoded, runs of
/// spaces one space, blank lines dropped.
pub fn html_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut pos = 0;
    while pos < html.len() {
        let rest = &html[pos..];
        match rest.as_bytes()[0] {
            b'<' => {
                let end = rest.find('>').map_or(rest.len(), |close| close + 1);
                let tag = rest[..end].to_ascii_lowercase();
                // Tags that end a line in HTML end one here.
                if ["<br", "</p", "</div", "</li", "</tr", "<hr"]
                    .iter()
                    .any(|name| tag.starts_with(name))
                {
                    text.push('\n');
                }
                pos += end;
            }
            b'&' => {
                if let Some((decoded, len)) = entity(rest) {
                    text.push_str(&decoded);
                    pos += len;
                } else {
                    text.push('&');
                    pos += 1;
                }
            }
            _ => {
                let len = rest.find(['<', '&']).unwrap_or(rest.len());
                text.push_str(&rest[..len]);
                pos += len;
            }
        }
    }
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn region_key(summary: &str, occurrence: usize) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    summary.hash(&mut hasher);
    occurrence.hash(&mut hasher);
    hasher.finish()
}

fn pair_blocks(blocks: &[HtmlBlock]) -> DetailsMap {
    struct Open {
        region: usize,
        /// Event index of the last event of the opening unit.
        head_end_index: usize,
        head_end_source: usize,
    }
    let mut map = DetailsMap::default();
    let mut stack: Vec<Open> = Vec::new();
    // The unit that opens each region, and the hidden spans of each unit.
    let mut head_unit: Vec<usize> = Vec::new();
    let mut hidden_by_unit: HashMap<usize, Vec<Range<usize>>> = HashMap::new();
    let mut occurrences: HashMap<String, usize> = HashMap::new();
    // The region opened by the previous block, still waiting for a summary.
    let mut awaiting_summary: Option<(usize, usize)> = None;

    for (block_index, block) in blocks.iter().enumerate() {
        let shape = shape(&block.text);
        let waiting = awaiting_summary.take();
        match shape {
            Shape::Plain => {}
            Shape::Summary { tags, content } => {
                let Some((region, unit_start)) = waiting.filter(|(_, unit_start)| {
                    // Nothing between the opening block and this one.
                    let previous = &blocks[block_index - 1];
                    previous.source.start == *unit_start
                        && previous.end_index + 1 == block.start_index
                }) else {
                    continue;
                };
                let mut hidden = Vec::new();
                for tag in &tags {
                    hidden.extend(block.hidden_of(tag.clone()));
                }
                let pieces = summary_pieces(block, content, &mut hidden);
                map.regions[region].summary = pieces;
                if let Some(unit) = map.units.get_mut(&unit_start) {
                    unit.event_count = block.end_index + 1 - (block.start_index - unit.event_count);
                    unit.source_end = block.source.end;
                }
                if let Some(open) = stack.last_mut().filter(|open| open.region == region) {
                    open.head_end_index = block.end_index;
                    open.head_end_source = block.source.end;
                }
                hidden_by_unit.entry(unit_start).or_default().extend(hidden);
            }
            Shape::Details {
                closers,
                opener,
                rest,
                tags,
            } => {
                if closers > stack.len() {
                    continue;
                }
                for _ in 0..closers {
                    let open = stack.pop().expect("checked above");
                    let region = &mut map.regions[open.region];
                    region.closer = Some(block.source.start);
                    region.body = open.head_end_source..block.source.start;
                    region.body_events = block.start_index - open.head_end_index - 1;
                }
                let mut hidden = Vec::new();
                for tag in &tags {
                    hidden.extend(block.hidden_of(tag.clone()));
                }
                let mut unit = DetailsUnit {
                    event_count: block.end_index + 1 - block.start_index,
                    source_end: block.source.end,
                    opens: None,
                    trailing_html: None,
                };
                if let Some(opener) = opener {
                    let summary = match &opener.summary {
                        Some(content) => summary_pieces(block, content.clone(), &mut hidden),
                        None => summary_pieces(block, 0..0, &mut hidden),
                    };
                    let index = map.regions.len();
                    let raw_body = (!rest.is_empty()).then(|| {
                        hide_tags(block, rest.clone(), &mut hidden);
                        block.text[rest.clone()].to_owned()
                    });
                    let body = if opener.one_block {
                        let start = block
                            .source_of(rest.clone())
                            .map_or(block.source.start, |s| s.start);
                        start..block.source.end
                    } else {
                        block.source.end..block.source.end
                    };
                    map.regions.push(DetailsRegion {
                        key: 0,
                        parent: stack.last().map(|open| open.region),
                        default_open: opener.open,
                        summary,
                        raw_body,
                        body_events: 0,
                        closer: None,
                        body,
                    });
                    head_unit.push(block.source.start);
                    unit.opens = Some(index);
                    if !opener.one_block {
                        stack.push(Open {
                            region: index,
                            head_end_index: block.end_index,
                            head_end_source: block.source.end,
                        });
                        if opener.summary.is_none() {
                            awaiting_summary = Some((index, block.source.start));
                        }
                    }
                } else if !rest.is_empty() {
                    hide_tags(block, rest.clone(), &mut hidden);
                    unit.trailing_html = Some(block.text[rest].to_owned());
                }
                hidden_by_unit
                    .entry(block.source.start)
                    .or_default()
                    .extend(hidden);
                map.units.insert(block.source.start, unit);
            }
        }
    }

    // A region that never closed is plain HTML: drop the unit that opens it.
    // Regions nested inside it that did close keep working.
    let unclosed: Vec<usize> = stack.iter().map(|open| open.region).collect();
    for region in &unclosed {
        let unit_start = head_unit[*region];
        map.units.remove(&unit_start);
        hidden_by_unit.remove(&unit_start);
    }
    // Keys: the summary and its occurrence, in document order.
    for index in 0..map.regions.len() {
        if unclosed.contains(&index) {
            continue;
        }
        let summary = map.regions[index].summary_text();
        let occurrence = occurrences.entry(summary.clone()).or_default();
        map.regions[index].key = region_key(&summary, *occurrence);
        *occurrence += 1;
    }
    let mut hidden: Vec<Range<usize>> = hidden_by_unit.into_values().flatten().collect();
    hidden.sort_by_key(|span| (span.start, span.end));
    hidden.dedup();
    map.hidden = hidden;
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::{Options, Parser};

    fn map(source: &str) -> (DetailsMap, Vec<(Event<'_>, Range<usize>)>) {
        let events: Vec<_> = Parser::new_ext(source, Options::empty())
            .into_offset_iter()
            .collect();
        (details_map(&events, source), events)
    }

    fn summary(map: &DetailsMap, region: usize) -> String {
        map.regions[region].summary_text()
    }

    /// The events a closed region skips: its body, then a bare closing block.
    fn skipped<'a>(
        map: &DetailsMap,
        events: &'a [(Event<'a>, Range<usize>)],
        region: usize,
    ) -> &'a [(Event<'a>, Range<usize>)] {
        let unit_start = map
            .units
            .iter()
            .find(|(_, unit)| unit.opens == Some(region))
            .map(|(start, _)| *start)
            .unwrap();
        let first = events
            .iter()
            .position(|(event, span)| {
                matches!(event, Event::Start(Tag::HtmlBlock)) && span.start == unit_start
            })
            .unwrap();
        let unit = &map.units[&unit_start];
        let body_start = first + unit.event_count;
        &events[body_start..body_start + map.regions[region].body_events]
    }

    #[test]
    fn the_github_form_is_one_region_with_a_markdown_body() {
        let source = "Intro\n\n<details>\n<summary>Title</summary>\n\nBody **bold**\n\n- item\n\n</details>\n\nAfter\n";
        let (map, events) = map(source);
        assert_eq!(map.regions.len(), 1);
        let region = &map.regions[0];
        assert_eq!(summary(&map, 0), "Title");
        assert!(!region.default_open);
        assert_eq!(region.parent, None);
        assert_eq!(region.raw_body, None);
        // The body is the paragraph and the list, nothing else.
        let body = skipped(&map, &events, 0);
        assert!(matches!(
            body.first(),
            Some((Event::Start(Tag::Paragraph), _))
        ));
        assert!(matches!(
            body.last(),
            Some((Event::End(TagEnd::List(false)), _))
        ));
        assert_eq!(
            &source[region.body.clone()],
            "\nBody **bold**\n\n- item\n\n"
        );
        // The closing block only closes.
        let closer = region.closer.unwrap();
        assert!(map.unit(closer).unwrap().is_bare_closer());
        assert_eq!(&source[closer..closer + 10], "</details>");
        // The tags are hidden, the summary and body are not.
        let hidden: Vec<&str> = map
            .hidden
            .iter()
            .map(|span| &source[span.clone()])
            .collect();
        assert_eq!(
            hidden,
            ["<details>", "<summary>", "</summary>", "</details>"]
        );
    }

    #[test]
    fn the_open_attribute_opens_a_region_in_any_spelling() {
        for (tag, open) in [
            ("<details open>", true),
            ("<DETAILS OPEN>", true),
            ("<details open=\"\">", true),
            ("<details class=\"x y\" open>", true),
            ("<details\topen\n>", true),
            ("<details data-open>", false),
            ("<details opened>", false),
            ("<details title=\"open\">", false),
            ("<details>", false),
        ] {
            let source = format!("{tag}\n<summary>S</summary>\n\nBody\n\n</details>\n");
            let (map, _) = map(&source);
            assert_eq!(map.regions.len(), 1, "{tag}");
            assert_eq!(map.regions[0].default_open, open, "{tag}");
        }
    }

    #[test]
    fn a_summary_may_follow_in_its_own_block_or_be_missing() {
        let source = "<details>\n\n<summary>Own block</summary>\n\nBody\n\n</details>\n";
        let (found, events) = map(source);
        assert_eq!(summary(&found, 0), "Own block");
        // The opening unit takes the summary block, so the body starts after it.
        let body = skipped(&found, &events, 0);
        assert!(matches!(
            body.first(),
            Some((Event::Start(Tag::Paragraph), _))
        ));
        assert_eq!(body.len(), 3);

        let (found, _) = map("<details>\n\nBody\n\n</details>\n");
        assert_eq!(summary(&found, 0), DEFAULT_SUMMARY);
        let (found, _) = map("<details>\n<summary>  </summary>\n\nBody\n\n</details>\n");
        assert_eq!(summary(&found, 0), DEFAULT_SUMMARY);
    }

    #[test]
    fn a_region_written_as_one_block_keeps_its_body_as_html() {
        let source = "<details><summary>One</summary>Plain <b>text</b> here</details>\n\nAfter\n";
        let (map, _) = map(source);
        assert_eq!(map.regions.len(), 1);
        let region = &map.regions[0];
        assert_eq!(summary(&map, 0), "One");
        assert_eq!(region.raw_body.as_deref(), Some("Plain <b>text</b> here"));
        assert_eq!(region.closer, None);
        assert_eq!(region.body_events, 0);
        let hidden: Vec<&str> = map
            .hidden
            .iter()
            .map(|span| &source[span.clone()])
            .collect();
        assert_eq!(
            hidden,
            [
                "<details>",
                "<summary>",
                "</summary>",
                "<b>",
                "</b>",
                "</details>"
            ]
        );
    }

    #[test]
    fn regions_nest_inside_an_open_body() {
        let source = "<details>\n<summary>Outer</summary>\n\nA\n\n<details>\n<summary>Inner</summary>\n\nB\n\n</details>\n\nC\n\n</details>\n";
        let (map, events) = map(source);
        assert_eq!(map.regions.len(), 2);
        assert_eq!(summary(&map, 0), "Outer");
        assert_eq!(summary(&map, 1), "Inner");
        assert_eq!(map.regions[1].parent, Some(0));
        // The outer body holds the whole inner region.
        let outer = skipped(&map, &events, 0);
        assert!(outer
            .iter()
            .any(|(event, _)| matches!(event, Event::Text(t) if t.as_ref() == "B")));
        assert!(outer
            .iter()
            .any(|(event, _)| matches!(event, Event::Text(t) if t.as_ref() == "C")));
        let inner = skipped(&map, &events, 1);
        assert_eq!(inner.len(), 3);
        let b = source.find("B\n").unwrap();
        assert_eq!(map.regions_holding(b), vec![1, 0]);
        assert_eq!(map.regions_holding(source.find("C\n").unwrap()), vec![0]);
    }

    #[test]
    fn a_closing_and_an_opening_tag_in_one_block_chain_two_regions() {
        let source = "<details><summary>Q1</summary>\n\nA1\n\n</details>\n<details><summary>Q2</summary>\n\nA2\n\n</details>\n";
        let (map, _) = map(source);
        assert_eq!(map.regions.len(), 2);
        assert_eq!(map.regions[1].parent, None);
        let chain = map.regions[0].closer.unwrap();
        let unit = map.unit(chain).unwrap();
        assert_eq!(unit.opens, Some(1));
        assert!(!unit.is_bare_closer());
        assert!(map
            .unit(map.regions[1].closer.unwrap())
            .unwrap()
            .is_bare_closer());
    }

    #[test]
    fn unbalanced_or_nested_html_stays_plain() {
        // Never closed.
        let (found, _) = map("<details>\n<summary>S</summary>\n\nBody\n");
        assert!(found.is_empty());
        // Closed twice.
        let (found, _) =
            map("<details>\n<summary>S</summary>\n\nBody\n\n</details>\n\n</details>\n");
        assert_eq!(found.regions.len(), 1);
        assert_eq!(found.units.len(), 2);
        // In a code fence, a list or a quote.
        for source in [
            "```\n<details>\n<summary>S</summary>\n\nBody\n\n</details>\n```\n",
            "- <details>\n  <summary>S</summary>\n\n  Body\n\n  </details>\n",
            "> <details>\n> <summary>S</summary>\n>\n> Body\n>\n> </details>\n",
        ] {
            let (found, _) = map(source);
            assert!(found.is_empty(), "{source:?}");
        }
        // Other HTML first, an unclosed summary, a self-closing tag.
        for source in [
            "<p>x</p>\n<details>\n\nBody\n\n</details>\n",
            "<details>\n<summary>S\n\nBody\n\n</details>\n",
            "<details/>\n\nBody\n\n</details>\n",
        ] {
            let (found, _) = map(source);
            assert!(found.is_empty(), "{source:?}");
        }
    }

    #[test]
    fn a_summary_drops_tags_decodes_entities_and_maps_its_text() {
        let source = "<details>\n<summary>Use <code>cargo</code> &amp; enjoy\n  it</summary>\n\nBody\n\n</details>\n";
        let (map, _) = map(source);
        assert_eq!(summary(&map, 0), "Use cargo & enjoy it");
        for piece in &map.regions[0].summary {
            if piece.verbatim {
                let span = piece.source.clone().unwrap();
                assert_eq!(&source[span], piece.text);
            }
        }
        let amp = map.regions[0]
            .summary
            .iter()
            .find(|piece| piece.text == "&")
            .unwrap();
        assert_eq!(&source[amp.source.clone().unwrap()], "&amp;");
        assert!(map
            .hidden
            .iter()
            .any(|span| &source[span.clone()] == "<code>"));
    }

    #[test]
    fn keys_follow_the_summary_not_the_offset() {
        let source = "<details><summary>Same</summary>\n\nA\n\n</details>\n\n<details><summary>Same</summary>\n\nB\n\n</details>\n";
        let (first, _) = map(source);
        assert_ne!(first.regions[0].key, first.regions[1].key);
        let edited = format!("A new paragraph above.\n\n{source}");
        let (second, _) = map(&edited);
        assert_eq!(first.regions[0].key, second.regions[0].key);
        assert_eq!(first.regions[1].key, second.regions[1].key);
    }

    #[test]
    fn raw_html_shows_as_its_text() {
        assert_eq!(
            html_text("Plain <b>text</b> &amp; more<br>next   line\n\n<p>para</p>"),
            "Plain text & more\nnext line\npara"
        );
        assert_eq!(html_text("<ol><li>One</li><li>Two</li></ol>"), "One\nTwo");
        assert_eq!(html_text("a &unknown; b"), "a &unknown; b");
    }

    #[test]
    fn closing_tags_with_trailing_html_show_that_html() {
        let source = "<details><summary>S</summary>\n\nBody\n\n</details>\n<p>after</p>\n";
        let (map, _) = map(source);
        let unit = map.unit(map.regions[0].closer.unwrap()).unwrap();
        assert_eq!(unit.trailing_html.as_deref(), Some("<p>after</p>"));
        assert!(!unit.is_bare_closer());
    }
}
