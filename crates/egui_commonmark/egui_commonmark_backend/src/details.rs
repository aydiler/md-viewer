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
//!
//! The same map holds heading sections when heading folding is on (devlog
//! 195): a top-level heading's region is its section, from the end of the
//! heading to the next heading of the same or a higher level in the same
//! container (the document or a `<details>` body), the end of that body, or
//! the end of the document. The open state, reveal, digest and split points
//! are the `<details>` ones.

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
    /// For a heading's section, from the end of the heading to the start of
    /// what ends the section.
    pub body: Range<usize>,
    /// `Some(level)` (1 to 6) for a heading's section (devlog 195), `None`
    /// for a `<details>` region. A section's `summary` is the heading's
    /// text, it is open by default, and its `body_events` follow the
    /// heading's `End(Heading)`.
    pub heading: Option<u8>,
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
    /// Heading sections (devlog 195): the region of each top-level heading
    /// whose section holds anything, by the heading's source start.
    pub headings: HashMap<usize, usize>,
}

impl DetailsMap {
    /// The section region of the top-level heading starting at
    /// `source_start` (devlog 195).
    pub fn heading_region(&self, source_start: usize) -> Option<usize> {
        self.headings.get(&source_start).copied()
    }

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
    folding_map(events, source, true, false)
}

/// The foldable regions of a whole parsed stream: `<details>` regions when
/// `details` is set, heading sections when `headings` is (devlog 195).
pub fn folding_map(
    events: &[(Event<'_>, Range<usize>)],
    source: &str,
    details: bool,
    headings: bool,
) -> DetailsMap {
    let mut collector = DetailsCollector::new(source)
        .pair_details(details)
        .fold_headings(headings);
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
    /// The list items and blockquotes whose blocks pair into regions, the
    /// innermost last: an id and the depth their child blocks sit at. The
    /// document itself is container 0 at depth 0 and is not on the stack.
    containers: Vec<(usize, usize)>,
    /// Containers seen so far, the document included.
    container_count: usize,
    /// The HTML block being collected.
    pending: Option<HtmlBlock>,
    blocks: Vec<HtmlBlock>,
    /// Pair HTML blocks into `<details>` regions (on by default).
    details: bool,
    /// Collect heading sections (devlog 195; off by default).
    headings: bool,
    /// Event index and source start of every top-level block, in order, when
    /// collecting headings: a section ends at one of them.
    top_starts: Vec<(usize, usize)>,
    /// The top-level heading being collected.
    heading: Option<HeadingBlock>,
    /// The top-level headings, in order.
    heading_blocks: Vec<HeadingBlock>,
}

/// A top-level heading: where its events are and what it says.
#[derive(Clone, Debug)]
struct HeadingBlock {
    level: u8,
    /// Event index of its `Start(Heading)`.
    start_index: usize,
    /// Event index of its `End(Heading)`.
    end_index: usize,
    source: Range<usize>,
    text: String,
}

/// An HTML block that is a child block of the document, a list item or a
/// blockquote: its events, its text and where the text came from.
#[derive(Clone, Debug)]
struct HtmlBlock {
    /// The container it is a child block of. Only blocks of one container
    /// pair, so a region's body lies inside that container.
    container: usize,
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
            containers: Vec::new(),
            container_count: 1,
            pending: None,
            blocks: Vec::new(),
            details: true,
            headings: false,
            top_starts: Vec::new(),
            heading: None,
            heading_blocks: Vec::new(),
        }
    }

    /// Pair HTML blocks into `<details>` regions (the default).
    pub fn pair_details(mut self, enabled: bool) -> Self {
        self.details = enabled;
        self
    }

    /// Also give every top-level heading whose section holds anything a
    /// region (devlog 195).
    pub fn fold_headings(mut self, enabled: bool) -> Self {
        self.headings = enabled;
        self
    }

    /// Heading bookkeeping for one event, before the depth changes.
    fn heading_event(&mut self, index: usize, event: &Event<'_>, span: &Range<usize>) {
        if self.depth == 0
            && self.pending.is_none()
            && matches!(event, Event::Start(_) | Event::Rule)
        {
            self.top_starts.push((index, span.start));
        }
        match event {
            Event::Start(Tag::Heading { level, .. }) if self.depth == 0 => {
                self.heading = Some(HeadingBlock {
                    level: *level as u8,
                    start_index: index,
                    end_index: index,
                    source: span.clone(),
                    text: String::new(),
                });
            }
            Event::Text(text)
            | Event::Code(text)
            | Event::InlineMath(text)
            | Event::DisplayMath(text) => {
                if let Some(heading) = self.heading.as_mut() {
                    heading.text.push_str(text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(heading) = self.heading.as_mut() {
                    heading.text.push(' ');
                }
            }
            Event::End(TagEnd::Heading(_)) if self.depth == 1 => {
                if let Some(mut heading) = self.heading.take() {
                    heading.end_index = index;
                    heading.source.end = heading.source.end.max(span.end);
                    self.heading_blocks.push(heading);
                }
            }
            _ => {}
        }
    }

    /// The innermost container and the depth its child blocks sit at.
    fn container(&self) -> (usize, usize) {
        self.containers.last().copied().unwrap_or((0, 0))
    }

    /// A tag opens: a list item of a list that is a child block of the
    /// innermost container, or a blockquote that is one, becomes the
    /// innermost container. Blocks inside footnote and definition list
    /// bodies and tables belong to none, and stay plain HTML.
    fn open_tag(&mut self, tag: &Tag<'_>) {
        let (_, child_depth) = self.container();
        let container = match tag {
            Tag::Item => self.depth == child_depth + 1,
            Tag::BlockQuote(_) => self.depth == child_depth,
            _ => false,
        };
        self.depth += 1;
        if container {
            self.containers.push((self.container_count, self.depth));
            self.container_count += 1;
        }
    }

    fn close_tag(&mut self) {
        if self
            .containers
            .last()
            .is_some_and(|&(_, child_depth)| child_depth == self.depth)
        {
            self.containers.pop();
        }
        self.depth = self.depth.saturating_sub(1);
    }

    pub fn event(&mut self, event: &Event<'_>, span: &Range<usize>) {
        let index = self.index;
        self.index += 1;
        if self.headings {
            self.heading_event(index, event, span);
        }
        match event {
            Event::Start(Tag::HtmlBlock)
                if self.details && self.depth == self.container().1 && self.pending.is_none() =>
            {
                self.pending = Some(HtmlBlock {
                    container: self.container().0,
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
            Event::Start(tag) => self.open_tag(tag),
            Event::End(_) => self.close_tag(),
            _ => {}
        }
    }

    pub fn finish(self) -> DetailsMap {
        let mut by_container: Vec<Vec<HtmlBlock>> = vec![Vec::new(); self.container_count];
        for block in self.blocks {
            by_container[block.container].push(block);
        }
        let mut pairing = Pairing::default();
        for blocks in by_container.iter().filter(|blocks| !blocks.is_empty()) {
            pair_blocks(blocks, &mut pairing);
        }
        let mut map = pairing.finish();
        if self.headings {
            add_heading_sections(
                &mut map,
                &self.heading_blocks,
                &self.top_starts,
                self.index,
                self.source.len(),
            );
        }
        map
    }
}

fn heading_key(text: &str, occurrence: usize) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "heading section".hash(&mut hasher);
    text.hash(&mut hasher);
    occurrence.hash(&mut hasher);
    hasher.finish()
}

/// Give each top-level heading whose section holds an event a region
/// (devlog 195), and the regions their parents.
///
/// A heading's container is the innermost `<details>` region whose Markdown
/// body holds it, or the document. Its section ends at the next heading of
/// the same or a higher level in the same container, at the end of that
/// container's body, or at the end of the document, so sections and
/// `<details>` regions nest: a closed one is skipped as whole top-level
/// blocks.
fn add_heading_sections(
    map: &mut DetailsMap,
    headings: &[HeadingBlock],
    top_starts: &[(usize, usize)],
    event_count: usize,
    source_len: usize,
) {
    if headings.is_empty() {
        return;
    }
    let details_count = map.regions.len();
    let container_of = |offset: usize| -> Option<usize> {
        map.regions
            .iter()
            .enumerate()
            .filter(|(_, region)| {
                region.closer.is_some() && region.body.start <= offset && offset < region.body.end
            })
            .min_by_key(|(_, region)| region.body.end - region.body.start)
            .map(|(index, _)| index)
    };
    // Where each container's body ends: its closer's event index and start.
    let container_end = |container: Option<usize>| -> (usize, usize) {
        container
            .and_then(|index| map.regions[index].closer)
            .and_then(|closer| {
                top_starts
                    .binary_search_by_key(&closer, |&(_, start)| start)
                    .ok()
                    .map(|found| top_starts[found])
            })
            .unwrap_or((event_count, source_len))
    };
    let containers: Vec<Option<usize>> = headings
        .iter()
        .map(|heading| container_of(heading.source.start))
        .collect();
    // The end of each section: (event index, source start) of what ends it.
    let mut ends: Vec<Option<(usize, usize)>> = vec![None; headings.len()];
    let mut open: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for (index, heading) in headings.iter().enumerate() {
        let stack = open.entry(containers[index]).or_default();
        while let Some(&top) = stack.last() {
            if headings[top].level < heading.level {
                break;
            }
            ends[top] = Some((heading.start_index, heading.source.start));
            stack.pop();
        }
        stack.push(index);
    }
    let ends: Vec<(usize, usize)> = ends
        .into_iter()
        .zip(&containers)
        .map(|(end, &container)| end.unwrap_or_else(|| container_end(container)))
        .collect();
    let mut occurrences: HashMap<&str, usize> = HashMap::new();
    for (index, heading) in headings.iter().enumerate() {
        let occurrence = occurrences.entry(heading.text.as_str()).or_default();
        let key = heading_key(&heading.text, *occurrence);
        *occurrence += 1;
        let (end_index, end_source) = ends[index];
        let body_events = end_index.saturating_sub(heading.end_index + 1);
        if body_events == 0 {
            continue;
        }
        map.headings.insert(heading.source.start, map.regions.len());
        map.regions.push(DetailsRegion {
            key,
            parent: None,
            default_open: true,
            summary: vec![SummaryPiece {
                text: heading.text.trim().to_owned(),
                source: None,
                verbatim: false,
            }],
            raw_body: None,
            body_events,
            closer: None,
            body: heading.source.end.min(end_source)..end_source,
            heading: Some(heading.level),
        });
    }
    if map.regions.len() == details_count {
        return;
    }
    // Parents: the innermost region whose body holds the region's head. A
    // `<details>` region keeps the parent pairing gave it unless a section
    // inside that parent holds it.
    let mut heads: Vec<Option<usize>> = vec![None; map.regions.len()];
    for (&start, unit) in &map.units {
        if let Some(index) = unit.opens {
            heads[index] = Some(start);
        }
    }
    for (&start, &index) in &map.headings {
        heads[index] = Some(start);
    }
    // One sweep in source order: sections and regions nest, so the open
    // bodies form a stack and its top holds a head innermost.
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Item {
        /// A body starts; longer first, so an outer body is below an inner.
        Open(std::cmp::Reverse<usize>, usize),
        Head(usize),
    }
    let mut items: Vec<(usize, Item)> = Vec::new();
    for (index, region) in map.regions.iter().enumerate() {
        if !region.body.is_empty() {
            items.push((
                region.body.start,
                Item::Open(std::cmp::Reverse(region.body.len()), index),
            ));
        }
        if let Some(head) = heads[index] {
            items.push((head, Item::Head(index)));
        }
    }
    items.sort();
    let mut open: Vec<usize> = Vec::new();
    for (pos, item) in items {
        while open
            .last()
            .is_some_and(|&top| map.regions[top].body.end <= pos)
        {
            open.pop();
        }
        match item {
            Item::Open(_, index) => open.push(index),
            Item::Head(index) => {
                let innermost = open.last().copied();
                if index >= details_count {
                    map.regions[index].parent = innermost;
                } else if let Some(section) =
                    innermost.filter(|&holder| map.regions[holder].heading.is_some())
                {
                    // A region pairing gave an unclosed parent keeps it.
                    let keep = map.regions[index]
                        .parent
                        .is_some_and(|parent| map.regions[parent].body.is_empty());
                    if !keep {
                        map.regions[index].parent = Some(section);
                    }
                }
            }
        }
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

/// The regions of every container, as [`pair_blocks`] finds them.
#[derive(Default)]
struct Pairing {
    map: DetailsMap,
    /// The unit that opens each region, by region index.
    head_unit: Vec<usize>,
    /// The hidden spans of each unit.
    hidden_by_unit: HashMap<usize, Vec<Range<usize>>>,
    /// Regions that never closed: plain HTML.
    unclosed: Vec<usize>,
}

impl Pairing {
    fn finish(mut self) -> DetailsMap {
        let map = &mut self.map;
        // A region in a list item or quote inside another region's body:
        // pairing saw only its own container, so give it the innermost
        // region whose body holds it as its parent.
        for index in 0..map.regions.len() {
            if map.regions[index].parent.is_some() || self.unclosed.contains(&index) {
                continue;
            }
            let start = self.head_unit[index];
            map.regions[index].parent = map
                .regions
                .iter()
                .enumerate()
                .filter(|&(other, region)| {
                    other != index
                        && !self.unclosed.contains(&other)
                        && region.body.start <= start
                        && start < region.body.end
                })
                .min_by_key(|(_, region)| region.body.end - region.body.start)
                .map(|(other, _)| other);
        }
        // Keys: the summary and its occurrence, in document order.
        let mut order: Vec<usize> = (0..map.regions.len())
            .filter(|index| !self.unclosed.contains(index))
            .collect();
        order.sort_by_key(|&index| self.head_unit[index]);
        let mut occurrences: HashMap<String, usize> = HashMap::new();
        for index in order {
            let summary = map.regions[index].summary_text();
            let occurrence = occurrences.entry(summary.clone()).or_default();
            map.regions[index].key = region_key(&summary, *occurrence);
            *occurrence += 1;
        }
        let mut hidden: Vec<Range<usize>> = self.hidden_by_unit.into_values().flatten().collect();
        hidden.sort_by_key(|span| (span.start, span.end));
        hidden.dedup();
        self.map.hidden = hidden;
        self.map
    }
}

/// Pair the HTML blocks of one container into regions.
fn pair_blocks(blocks: &[HtmlBlock], pairing: &mut Pairing) {
    struct Open {
        region: usize,
        /// Event index of the last event of the opening unit.
        head_end_index: usize,
        head_end_source: usize,
    }
    let Pairing {
        map,
        head_unit,
        hidden_by_unit,
        unclosed: all_unclosed,
    } = pairing;
    let mut stack: Vec<Open> = Vec::new();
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
                        heading: None,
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
    for open in &stack {
        let unit_start = head_unit[open.region];
        map.units.remove(&unit_start);
        hidden_by_unit.remove(&unit_start);
        all_unclosed.push(open.region);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::{Options, Parser};

    fn map_of(source: &str) -> (DetailsMap, Vec<(Event<'_>, Range<usize>)>) {
        map(source)
    }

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
        // In a code fence.
        let (found, _) = map("```\n<details>\n<summary>S</summary>\n\nBody\n\n</details>\n```\n");
        assert!(found.is_empty());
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

    /// The regions of `source`, each as its summary and its body's events
    /// in order, with all of md-viewer's parse options.
    fn regions_of(source: &str) -> Vec<(String, Vec<String>)> {
        let events: Vec<_> = Parser::new_ext(source, Options::all())
            .into_offset_iter()
            .collect();
        let map = details_map(&events, source);
        let mut opened: Vec<usize> = map.units.values().filter_map(|unit| unit.opens).collect();
        opened.sort_by_key(|&region| map.regions[region].body.start);
        opened
            .into_iter()
            .map(|region| {
                let body = skipped(&map, &events, region)
                    .iter()
                    .filter_map(|(event, _)| match event {
                        Event::Text(text) => Some(text.to_string()),
                        _ => None,
                    })
                    .collect();
                (summary(&map, region), body)
            })
            .collect()
    }

    #[test]
    fn regions_pair_inside_list_items_and_quotes() {
        let tight =
            "- Step\n  <details>\n  <summary>Log</summary>\n\n  line one\n\n  </details>\n- Next\n";
        assert_eq!(
            regions_of(tight),
            [("Log".to_owned(), vec!["line one".to_owned()])]
        );
        let first_block = "- <details>\n  <summary>S</summary>\n\n  Body\n\n  </details>\n";
        assert_eq!(
            regions_of(first_block),
            [("S".to_owned(), vec!["Body".to_owned()])]
        );
        let nested_item = "- Outer\n  - Inner\n    <details>\n    <summary>Deep</summary>\n\n    x\n\n    </details>\n";
        assert_eq!(
            regions_of(nested_item),
            [("Deep".to_owned(), vec!["x".to_owned()])]
        );
        let quote = "> <details>\n> <summary>Q</summary>\n>\n> Body\n>\n> </details>\n";
        assert_eq!(
            regions_of(quote),
            [("Q".to_owned(), vec!["Body".to_owned()])]
        );
        let quote_in_item =
            "- Item\n\n  > <details>\n  > <summary>QI</summary>\n  >\n  > y\n  >\n  > </details>\n";
        assert_eq!(
            regions_of(quote_in_item),
            [("QI".to_owned(), vec!["y".to_owned()])]
        );
    }

    #[test]
    fn blocks_of_different_containers_never_pair() {
        // An opener in one item and a closer in the next.
        let across_items = "- <details>\n  <summary>S</summary>\n\n  Body\n- </details>\n";
        assert!(regions_of(across_items).is_empty());
        // An opener at the top level and a closer in a quote.
        let into_quote = "<details>\n<summary>S</summary>\n\nBody\n\n> </details>\n";
        assert!(regions_of(into_quote).is_empty());
        // Two items, each with its own region, and the summaries' occurrences
        // counted across them.
        let two = "- <details>\n  <summary>S</summary>\n\n  a\n\n  </details>\n- <details>\n  <summary>S</summary>\n\n  b\n\n  </details>\n";
        assert_eq!(
            regions_of(two),
            [
                ("S".to_owned(), vec!["a".to_owned()]),
                ("S".to_owned(), vec!["b".to_owned()])
            ]
        );
        let events: Vec<_> = Parser::new_ext(two, Options::all())
            .into_offset_iter()
            .collect();
        let map = details_map(&events, two);
        assert_ne!(map.regions[0].key, map.regions[1].key);
    }

    #[test]
    fn footnote_and_definition_bodies_stay_plain() {
        let footnote = "Text[^1]\n\n[^1]: <details><summary>S</summary>Body</details>\n";
        assert!(regions_of(footnote).is_empty());
        let definition = "Term\n: <details>\n  <summary>S</summary>\n\n  Body\n\n  </details>\n";
        assert!(regions_of(definition).is_empty());
        // Both hold HTML blocks that would pair at the top level.
        for (source, blocks) in [(footnote, 1), (definition, 2)] {
            let html_blocks = Parser::new_ext(source, Options::all())
                .filter(|event| matches!(event, Event::Start(Tag::HtmlBlock)))
                .count();
            assert_eq!(html_blocks, blocks, "{source:?}");
        }
        assert_eq!(
            regions_of("<details><summary>S</summary>Body</details>\n").len(),
            1
        );
    }

    #[test]
    fn a_region_in_an_item_inside_another_region_has_it_as_parent() {
        let source = "<details>\n<summary>Outer</summary>\n\n- Item\n  <details>\n  <summary>Inner</summary>\n\n  deep\n\n  </details>\n\n</details>\n";
        let events: Vec<_> = Parser::new_ext(source, Options::all())
            .into_offset_iter()
            .collect();
        let map = details_map(&events, source);
        let outer = map
            .regions
            .iter()
            .position(|r| r.summary_text() == "Outer")
            .unwrap();
        let inner = map
            .regions
            .iter()
            .position(|r| r.summary_text() == "Inner")
            .unwrap();
        assert_eq!(map.regions[inner].parent, Some(outer));
        assert_eq!(map.regions[outer].parent, None);
        // A find match in the inner body opens both, innermost first.
        let deep = source.find("deep").unwrap();
        assert_eq!(map.regions_holding(deep), [inner, outer]);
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

    // Heading sections (devlog 195).

    fn sections(source: &str, details: bool) -> (DetailsMap, Vec<(Event<'_>, Range<usize>)>) {
        let events: Vec<_> = Parser::new_ext(source, Options::empty())
            .into_offset_iter()
            .collect();
        (folding_map(&events, source, details, true), events)
    }

    /// The region of the heading whose line starts with `prefix`.
    fn section(map: &DetailsMap, source: &str, prefix: &str) -> usize {
        let start = source.find(prefix).unwrap();
        map.heading_region(start)
            .unwrap_or_else(|| panic!("{prefix:?} has no section"))
    }

    /// The events a folded section skips: those after its `End(Heading)`.
    fn section_events<'a>(
        map: &DetailsMap,
        events: &'a [(Event<'a>, Range<usize>)],
        source: &str,
        prefix: &str,
    ) -> &'a [(Event<'a>, Range<usize>)] {
        let start = source.find(prefix).unwrap();
        let region = section(map, source, prefix);
        let end = events
            .iter()
            .position(|(event, span)| {
                matches!(event, Event::End(TagEnd::Heading(_))) && span.start == start
            })
            .unwrap();
        &events[end + 1..end + 1 + map.regions[region].body_events]
    }

    const NESTED: &str = "# A\n\nIntro.\n\n## B\n\nB text.\n\n### C\n\nC text.\n\n## D\n\nD text.\n\n# E\n\nE text.\n";

    #[test]
    fn sections_run_to_the_next_heading_of_the_same_or_a_higher_level() {
        let (map, events) = sections(NESTED, false);
        assert_eq!(map.regions.len(), 5);
        let body = |prefix: &str| &NESTED[map.regions[section(&map, NESTED, prefix)].body.clone()];
        assert_eq!(
            body("# A"),
            "\nIntro.\n\n## B\n\nB text.\n\n### C\n\nC text.\n\n## D\n\nD text.\n\n"
        );
        assert_eq!(body("## B"), "\nB text.\n\n### C\n\nC text.\n\n");
        assert_eq!(body("### C"), "\nC text.\n\n");
        assert_eq!(body("## D"), "\nD text.\n\n");
        // The last section runs to the end of the document.
        assert_eq!(body("# E"), "\nE text.\n");
        let e = section_events(&map, &events, NESTED, "# E");
        assert!(matches!(e.first(), Some((Event::Start(Tag::Paragraph), _))));
        assert!(matches!(e.last(), Some((Event::End(TagEnd::Paragraph), _))));
        assert_eq!(e.len(), 3);
        // B's events stop right before D's heading.
        let b = section_events(&map, &events, NESTED, "## B");
        assert!(
            matches!(b.last(), Some((Event::End(TagEnd::Paragraph), span)) if &NESTED[span.clone()] == "C text.\n")
        );

        let parent = |prefix: &str| map.regions[section(&map, NESTED, prefix)].parent;
        let a = section(&map, NESTED, "# A");
        let b = section(&map, NESTED, "## B");
        assert_eq!(parent("# A"), None);
        assert_eq!(parent("## B"), Some(a));
        assert_eq!(parent("### C"), Some(b));
        assert_eq!(parent("## D"), Some(a));
        assert_eq!(parent("# E"), None);
        for index in &map.regions {
            assert_eq!(index.heading.is_some(), true);
            assert!(index.default_open);
        }
        // A target in C's text is in C, B and A, innermost first.
        let target = NESTED.find("C text").unwrap();
        assert_eq!(
            map.regions_holding(target),
            vec![section(&map, NESTED, "### C"), b, a]
        );
        // The heading itself is in its parents' bodies, not its own.
        assert_eq!(
            map.regions_holding(NESTED.find("### C").unwrap()),
            vec![b, a]
        );
    }

    #[test]
    fn headings_in_lists_quotes_and_empty_sections_get_no_region() {
        let source = "- # Listed\n\n  Listed text.\n\n> ## Quoted\n>\n> Quoted text.\n\n## Empty\n## Top\n\nTop text.\n";
        let (map, _) = sections(source, false);
        assert_eq!(map.headings.len(), 1, "{:?}", map.headings);
        let top = section(&map, source, "## Top");
        assert_eq!(&source[map.regions[top].body.clone()], "\nTop text.\n");
        assert!(map
            .heading_region(source.find("## Empty").unwrap())
            .is_none());
    }

    #[test]
    fn a_section_in_a_details_body_ends_with_the_body() {
        let source = "## Outer\n\nOuter text.\n\n<details>\n<summary>More</summary>\n\n## Inside\n\nInside text.\n\n</details>\n\nAfter the region.\n\n## Next\n\nNext text.\n";
        let (map, events) = sections(source, true);
        let outer = section(&map, source, "## Outer");
        let inside = section(&map, source, "## Inside");
        let details = map
            .regions
            .iter()
            .position(|r| r.heading.is_none())
            .unwrap();
        // Inside's section ends at `</details>`, not at `## Next`.
        assert_eq!(
            &source[map.regions[inside].body.clone()],
            "\nInside text.\n\n"
        );
        // The level-2 heading inside the region does not end Outer's.
        assert_eq!(
            &source[map.regions[outer].body.clone()],
            "\nOuter text.\n\n<details>\n<summary>More</summary>\n\n## Inside\n\nInside text.\n\n</details>\n\nAfter the region.\n\n"
        );
        let skipped = section_events(&map, &events, source, "## Outer");
        assert!(
            matches!(skipped.last(), Some((Event::End(TagEnd::Paragraph), span)) if &source[span.clone()] == "After the region.\n")
        );
        // They nest: Outer holds the region, which holds Inside.
        assert_eq!(map.regions[details].parent, Some(outer));
        assert_eq!(map.regions[inside].parent, Some(details));
        let target = source.find("Inside text").unwrap();
        assert_eq!(map.regions_holding(target), vec![inside, details, outer]);
    }

    #[test]
    fn without_details_only_sections_are_collected() {
        let source = "## Outer\n\n<details>\n<summary>More</summary>\n\nBody.\n\n</details>\n";
        let (map, _) = sections(source, false);
        assert!(map.units.is_empty());
        assert_eq!(map.regions.len(), 1);
        assert!(map.regions[0].heading.is_some());
        // And the default map has no sections.
        let (plain, _) = map_of(source);
        assert!(plain.headings.is_empty());
        assert!(plain.regions.iter().all(|r| r.heading.is_none()));
    }

    #[test]
    fn section_keys_follow_the_heading_text_and_occurrence() {
        let source = "## Notes\n\nOne.\n\n## Notes\n\nTwo.\n";
        let (map, _) = sections(source, false);
        let edited = format!("Added above.\n\n{source}");
        let (edited_map, _) = sections(&edited, false);
        let keys = |map: &DetailsMap| map.regions.iter().map(|r| r.key).collect::<Vec<_>>();
        assert_eq!(keys(&map), keys(&edited_map));
        assert_ne!(map.regions[0].key, map.regions[1].key);
    }
}
