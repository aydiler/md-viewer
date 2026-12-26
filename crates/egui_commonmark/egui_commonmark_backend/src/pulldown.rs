use crate::alerts::*;
use egui::{Pos2, Vec2};
use pulldown_cmark::Options;
use std::ops::Range;

/// A parsed event stream, shared between [`crate::CommonMarkCache`] and a
/// [`ScrollableCache`]: both hold the same allocation, so the document is
/// parsed once and the two can never disagree (devlogs 027, 110).
pub type ParsedEvents = std::sync::Arc<EventStream>;

/// The events of an [`EventStream`], borrowing their texts from its source.
pub type StreamEvents<'a> = Vec<(pulldown_cmark::Event<'a>, Range<usize>)>;

self_cell::self_cell!(
    /// The events of one parse, kept with the text they were parsed from, so
    /// a verbatim piece of prose borrows its bytes instead of owning a copy
    /// (devlog 226). The source is the text the parser read: the document,
    /// or its copy with LaTeX delimiters rewritten, while the ranges always
    /// refer to the document.
    pub struct EventStream {
        owner: Box<str>,

        #[covariant]
        dependent: StreamEvents,
    }

    impl {Debug}
);

impl EventStream {
    /// A stream of events that borrow nothing.
    pub fn from_owned(events: Vec<(pulldown_cmark::Event<'static>, Range<usize>)>) -> Self {
        Self::new(Box::default(), |_| events)
    }

    /// The events with their source ranges, borrowing from this stream.
    pub fn events(&self) -> &[(pulldown_cmark::Event<'_>, Range<usize>)] {
        self.borrow_dependent()
    }

    /// The text the events were parsed from (empty for [`Self::from_owned`]).
    pub fn source(&self) -> &str {
        self.borrow_owner()
    }

    pub fn len(&self) -> usize {
        self.borrow_dependent().len()
    }

    pub fn is_empty(&self) -> bool {
        self.borrow_dependent().is_empty()
    }

    /// The event at `index` with its source range.
    pub fn get(&self, index: usize) -> Option<&(pulldown_cmark::Event<'_>, Range<usize>)> {
        self.borrow_dependent().get(index)
    }

    /// The events as owned copies, for a caller that keeps them.
    pub fn to_owned_events(&self) -> Vec<(pulldown_cmark::Event<'static>, Range<usize>)> {
        self.events()
            .iter()
            .map(|(event, range)| (event.clone().into_static(), range.clone()))
            .collect()
    }
}

impl Default for EventStream {
    fn default() -> Self {
        Self::from_owned(Vec::new())
    }
}

#[derive(Default, Debug)]
#[non_exhaustive]
pub struct ScrollableCache {
    pub available_size: Vec2,
    pub page_size: Option<Vec2>,
    pub split_points: Vec<(usize, Pos2, Pos2)>,
    /// Parsed pulldown events, kept with the text they borrow from
    /// ([`EventStream`]) so they outlive the caller's borrow of it.
    /// Repopulated only when `content_version` changes, replacing the
    /// per-frame `Parser::new_ext(text).collect()` that previously ran at
    /// every paint.
    pub events: ParsedEvents,
    /// Last content version this cache was populated for. The caller
    /// (typically a `Tab`) bumps a u64 on every load/reload; when the
    /// renderer sees a mismatch it re-parses and clears split_points.
    pub content_version: u64,
    /// Hash of the layout-affecting context (width, font size, line height,
    /// theme is_dark). When this changes, split_points must be cleared —
    /// their y-positions are no longer valid for the new layout.
    pub layout_signature: u64,
    /// Renderer-owned async content revision (for example completed math or images).
    pub layout_revision: u64,
    /// Digest of the open state of the document's `<details>` regions
    /// (devlog 152). A change invalidates the layout like `layout_revision`.
    pub details_digest: u64,
    /// Source bytes of the bodies of closed `<details>` regions, outermost
    /// only, in order: they add no height, so the progressive extent
    /// estimate does not count them (devlog 152).
    pub details_closed: Vec<std::ops::Range<usize>>,
    /// Content geometry captured by the bootstrap pass that produced
    /// `page_size` and `split_points`: the content column's width, and its
    /// left edge as an offset from the scroll area's `max_rect().left()`.
    ///
    /// Viewport slices must lay out at exactly this geometry. Recomputing it
    /// from the slice's own `Ui` yields a different available width (the
    /// bootstrap and viewport passes reserve scrollbar space differently), so
    /// the slice wrapped its content at a different column than the pass that
    /// measured `page_size` — the document extent came out wrong and blocks
    /// such as tables rendered narrower and horizontally offset.
    pub content_geometry: Option<ContentGeometry>,
    /// Offset to apply on the next frame through the ScrollArea's offset
    /// builder (egui 0.37 keeps `scroll_area::State::offset` private): the
    /// scroll-overshoot clamp found after last frame's paint, or an offset
    /// requested on a bootstrap frame, which waits for the measured extent.
    pub pending_clamp: Option<f32>,
    /// Extent floor in content coordinates: the deepest painted bottom (plus
    /// trailing breathing room) observed from a bottom-reaching slice that was
    /// NOT overshooting. Async-grown content (math textures) and the slice
    /// pass's relayout both can exceed the bootstrap-measured `page_size`;
    /// this floor lets the reported extent follow the painted reality without
    /// ratcheting — overshoot frames (viewport past the reported extent) are
    /// excluded, because their paint runs past the document and would grow the
    /// extent with every over-eager scroll. Reset wherever `page_size` is.
    pub observed_extent_bottom: f32,
    /// Where measurement resumes while the document is only partly measured
    /// (progressive measurement, devlog 103). While this is `Some`,
    /// `page_size` holds an estimated extent and `split_points` end at the
    /// frontier. Reset wherever `split_points` are.
    pub measure_frontier: Option<MeasureFrontier>,
    /// Renderer state at the split points that fall between two items of a
    /// top-level list, keyed by the split point's event index (the next
    /// item's `Start(Item)`). A viewport slice or a resumed measurement that
    /// starts there restores it, so the list goes on as one pass would lay
    /// it out (devlog 132). Reset wherever `split_points` are.
    pub item_resumes: std::collections::BTreeMap<usize, ItemResume>,
    /// Split-point event indices that lie between two top-level blocks of a
    /// top-level blockquote. A pass that starts there reopens the quote's
    /// frame and bar (devlog 136). Only quotes laid out with the default
    /// newline rules are split, so nothing else needs restoring. Reset
    /// wherever `split_points` are.
    pub quote_boundaries: std::collections::BTreeSet<usize>,
    /// Renderer state at the split points that fall between two nested items
    /// of a top-level list item, keyed like `item_resumes` (devlog 151). A
    /// pass that starts there rebuilds both list levels and reopens the outer
    /// item's flow. Reset wherever `split_points` are.
    pub nested_item_resumes: std::collections::BTreeMap<usize, NestedItemResume>,
    /// Where the rows of each laid-out table, the lines of each code block
    /// and the wrapped rows of each paragraph and list item's lead text lie,
    /// keyed by the block's source start, so a scroll anchor inside one
    /// keeps the row or line being read (md-viewer devlogs 157, 162, 167,
    /// 168). Reset wherever
    /// `split_points` are.
    pub block_rows: std::collections::BTreeMap<usize, BlockRows>,
    /// The blocks wider than the text, by a source start in each; kept as
    /// `block_rows` are (md-viewer devlog 261).
    pub wide_blocks: std::collections::BTreeMap<usize, WidePlace>,
    /// The scroll anchor the caller passes and how far it got (md-viewer
    /// devlog 157). Unlike the layout above it survives a content change:
    /// a reload is what it is for.
    pub anchor: Option<AnchorState>,
    /// Where measurement would resume at each split point, keyed like
    /// `split_points` (md-viewer devlog 228): what a measuring run that
    /// stopped there would have returned. A new text that keeps the start of
    /// `events` keeps the layout up to one of them and resumes there. Reset
    /// wherever `split_points` are.
    pub split_frontiers: std::collections::BTreeMap<usize, MeasureFrontier>,
    /// The `<details>` structure of `events`, taken with them: a new text's
    /// regions are judged against it (md-viewer devlog 228).
    pub details_map: std::sync::Arc<crate::details::DetailsMap>,
    /// Destinations of link hooks registered or removed since the layout
    /// was measured (md-viewer devlog 228): text that spells one is laid out
    /// as a link or as prose depending on it, so the next new text keeps no
    /// layout from the first event that mentions one. Taken by the next new
    /// text; reset by `forget_layout`.
    pub changed_hooks: std::collections::BTreeSet<String>,
    /// A layout kept aside for a later pass under its own layout signature
    /// (md-viewer devlog 230), with the heading positions measured in it.
    /// See `CommonMarkCache::park_layout_on_resize`.
    pub parked: Option<Box<ParkedLayout>>,
    /// Whether the next pass, if it has another layout signature, keeps
    /// this layout aside in `parked` instead of forgetting it (md-viewer
    /// devlog 230). Every pass clears it.
    pub park_on_resize: bool,
    /// The layout of the reader's place, laid out ahead of the measurement
    /// from the top (md-viewer devlog 231). While it is `Some`, the view's
    /// offset is in its coordinates.
    pub place: Option<Box<PlaceLayout>>,
    /// The event index and source start of every top-level block of
    /// `events`, in order (md-viewer devlog 231): where a pass may start
    /// with the renderer's state at its defaults. Built when a place first
    /// needs it; reset with `events`.
    pub top_level_starts: Option<std::sync::Arc<Vec<(usize, usize)>>>,
    /// This layout starts at its first split point instead of the document's
    /// top (a place layout, md-viewer devlog 231): nothing before that split
    /// point is measured.
    pub starts_at_first_split: bool,
    /// How far the place's moves shifted the view's coordinates in the frame
    /// with this number (md-viewer devlog 231). egui runs a frame's passes
    /// on the same input, so an offset the caller gives again in a later
    /// pass is in the coordinates it saw before those moves.
    pub place_shift: Option<(u64, f32)>,
    /// The gap this layout was measured with (md-viewer devlog 241).
    pub block_gap: Option<BlockGap>,
}

/// Room left in a scrollable viewer where a top-level block would be drawn
/// (md-viewer devlog 241).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockGap {
    /// The source byte the block starts at, as
    /// `CommonMarkCache::top_level_block` gives it.
    pub source: usize,
    /// The gap's height, without the spacing around the block. It is as wide
    /// as the content column.
    pub height: f32,
    /// How much of the gap's foot stays empty: the bar of a change ends above.
    pub empty: f32,
}

/// Which block `CommonMarkCache::top_level_block` looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockPick {
    /// The last one that starts at or before the byte, else the first.
    At,
    /// The last one that ends at or before the byte.
    Before,
    /// The first one that starts at or after the byte.
    After,
}

/// The reader's place, laid out from a top-level block start at an estimated
/// content y before the measurement from the top reaches it (md-viewer
/// devlog 231). Its split points, frontiers and rows are kept apart from the
/// measured layout, whose readers assume one run from the top.
#[derive(Debug)]
pub struct PlaceLayout {
    /// Split points, frontiers, rows and resumes of the place, in the view's
    /// content coordinates; `events` is the stream's `Arc`.
    pub layout: ScrollableCache,
    /// Event index of the block the place starts with: a top-level block
    /// start.
    pub start_index: usize,
    /// Source start of that block.
    pub start_src: usize,
    /// Estimated content y of that block's start: the top of the place.
    pub origin_y: f32,
    /// A move of the view's coordinates that the next pass makes, before
    /// anything reads them: the place and the offset move together, so the
    /// text on screen stays put.
    pub pending: Option<PlaceMove>,
    /// Whether the view's offset is in the place's coordinates yet: the
    /// pass that lays a place out still started in the measured layout's,
    /// and the next one enters it with the anchor's move.
    pub entered: bool,
    /// Whether the measurement from the top has reached the place's start
    /// and the place was moved to where the measurement put it: its
    /// coordinates are then the measured layout's, up to the rounding of a
    /// block or two laid out at another pixel phase.
    pub aligned: bool,
}

/// A move of a place's view (md-viewer devlog 231), made at the start of the
/// next pass: every content y, the view's offset with it, moves by `by`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceMove {
    pub by: f32,
    /// The view leaves the place for the measured layout: `by` takes the
    /// place's coordinates to the measured layout's, and the place goes.
    pub exit: bool,
    /// The place was moved to where the measurement put its start.
    pub aligns: bool,
}

impl PlaceLayout {
    /// A place starting at top-level block `start_index` (source start
    /// `start_src`) at content y `origin_y`, in a column `width` wide, for
    /// the measured layout `main`.
    pub fn new(
        main: &ScrollableCache,
        start_index: usize,
        start_src: usize,
        origin_y: f32,
        width: f32,
    ) -> Self {
        let origin = Pos2::new(0.0, origin_y);
        let layout = ScrollableCache {
            available_size: main.available_size,
            page_size: Some(Vec2::new(width, origin_y)),
            split_points: vec![(start_index, origin, origin)],
            events: std::sync::Arc::clone(&main.events),
            content_version: main.content_version,
            layout_signature: main.layout_signature,
            layout_revision: main.layout_revision,
            details_digest: main.details_digest,
            details_closed: main.details_closed.clone(),
            content_geometry: main.content_geometry,
            details_map: std::sync::Arc::clone(&main.details_map),
            starts_at_first_split: true,
            ..Default::default()
        };
        Self {
            layout,
            start_index,
            start_src,
            origin_y,
            pending: None,
            entered: false,
            aligned: false,
        }
    }

    /// Move every content y of the place by `by`.
    pub fn shift(&mut self, by: f32) {
        self.origin_y += by;
        self.layout.shift(by);
    }
}

/// A scrollable viewer's layout kept aside for a later pass under its layout
/// signature (md-viewer devlog 230): its whole state but the scroll anchor,
/// which stays with the viewer, the reader's place included (devlog 231),
/// and the heading positions measured in it, which `CommonMarkCache` keeps
/// for the layout in use.
#[derive(Debug)]
pub struct ParkedLayout {
    pub layout: ScrollableCache,
    pub header_positions: std::collections::HashMap<String, f32>,
}

/// Where a block wider than the text is: its content y, and how far it reaches
/// past the text at the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidePlace {
    pub top: f32,
    pub bottom: f32,
    pub right: f32,
}

/// The rows of a table, the lines of a code block, or the wrapped rows of a
/// paragraph or a list item's lead text, in a viewer's layout (md-viewer
/// devlogs 157, 162, 167, 168).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockRows {
    /// Source bytes of each row, on the row's own line: from a table row's
    /// first cell to the end of its last cell's text, a code line, or a
    /// paragraph's or item's text from its row's first character to the
    /// next row's.
    pub sources: Vec<Range<usize>>,
    /// Content y of each row's top.
    pub tops: Vec<f32>,
    /// Source end of the table, code block or paragraph (md-viewer devlog
    /// 165): what follows it in a list item or quote is a unit of its own.
    pub end: usize,
    /// Content y of the table's, code block's or paragraph's bottom.
    pub bottom: f32,
}

/// How a measured block splits into anchor units around the tables and code
/// blocks recorded in it (md-viewer devlog 165), in order.
enum Segment<'a> {
    /// Text before, between or after the records: one unit.
    Text(MeasuredBlock),
    /// A record's rows. The first starts at `first_top`, which takes in
    /// the space before the record when that space holds no unit of its
    /// own; the last ends at `bottom`.
    Rows {
        rows: &'a BlockRows,
        first_top: f32,
        bottom: f32,
        top: f32,
        limit: f32,
    },
}

/// Where a scrollable viewer keeps the reader once its layout changed: after
/// a reload, while formulas, diagrams and images settle (md-viewer devlog
/// 157). Pass it with `CommonMarkViewer::scroll_anchor` every frame until
/// [`ScrollAnchorStatus::Released`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ScrollAnchor {
    /// Keep the measured unit that holds source byte `source` with its top
    /// `delta` points above the top of the pane (negative: below it). A
    /// unit is a table row in a table, else a measured block.
    Source { source: usize, delta: f32 },
    /// Keep the end of the document at the bottom of the pane.
    End,
}

/// What a viewer has done with its [`ScrollAnchor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrollAnchorStatus {
    /// The anchor's block (or the end) is not measured yet; the view stays
    /// where it is meanwhile.
    Measuring,
    /// The view is at the anchor, and follows it while the layout changes.
    Placed,
    /// The reader moved the view, an explicit offset was requested, or the
    /// column changed width: the anchor no longer applies.
    Released,
}

/// A viewer's scroll anchor and its progress.
#[derive(Clone, Copy, Debug)]
pub struct AnchorState {
    pub anchor: ScrollAnchor,
    pub status: ScrollAnchorStatus,
    /// Offset the next pass starts from, bootstrap passes included.
    pub pending_move: Option<f32>,
    /// Offset the last pass ended at. A pass that starts anywhere else was
    /// moved by someone else, which releases the anchor.
    pub rest: Option<f32>,
    /// Layout signature (width, zoom, theme) the anchor was set under.
    pub layout_signature: u64,
    /// Passes in a row that moved the view; past a few, moves wait for the
    /// next frame instead of discarding passes.
    pub moves_in_a_row: u32,
}

impl AnchorState {
    pub fn new(anchor: ScrollAnchor, layout_signature: u64) -> Self {
        Self {
            anchor,
            status: ScrollAnchorStatus::Measuring,
            pending_move: None,
            rest: None,
            layout_signature,
            moves_in_a_row: 0,
        }
    }

    /// Still steering the view.
    pub fn active(&self) -> bool {
        self.status != ScrollAnchorStatus::Released
    }
}

impl ScrollableCache {
    /// Whether anything is measured: an extent or a split point.
    pub fn has_measured_layout(&self) -> bool {
        self.page_size.is_some() || !self.split_points.is_empty()
    }

    /// The layout a pass records into: the place's when `place` is set and
    /// there is one (md-viewer devlog 231), else this one.
    // `if let Some(..) = self.place.as_mut()` returning its borrow while the
    // other branch returns `self` is the conditional borrow NLL rejects.
    #[allow(clippy::unnecessary_unwrap)]
    pub fn layout_mut(&mut self, place: bool) -> &mut ScrollableCache {
        if place && self.place.is_some() {
            &mut self.place.as_mut().expect("checked above").layout
        } else {
            self
        }
    }

    /// The layout the view is in: the place's while there is one (md-viewer
    /// devlog 231), else this one.
    pub fn view_layout(&self) -> &ScrollableCache {
        self.place.as_ref().map_or(self, |place| &place.layout)
    }

    /// Move every recorded content y of this layout by `by` (a place's,
    /// md-viewer devlog 231).
    pub fn shift(&mut self, by: f32) {
        let by64 = f64::from(by);
        let move_frontier = |frontier: &mut MeasureFrontier| {
            frontier.y += by;
            frontier.row_top += by64;
            frontier.min_rect_bottom += by64;
        };
        for (_, start, end) in &mut self.split_points {
            start.y += by;
            end.y += by;
        }
        self.split_frontiers.values_mut().for_each(move_frontier);
        if let Some(frontier) = self.measure_frontier.as_mut() {
            move_frontier(frontier);
        }
        for rows in self.block_rows.values_mut() {
            rows.tops.iter_mut().for_each(|top| *top += by);
            rows.bottom += by;
        }
        for place in self.wide_blocks.values_mut() {
            place.top += by;
            place.bottom += by;
        }
        if let Some(page_size) = self.page_size.as_mut() {
            page_size.y += by;
        }
        if self.observed_extent_bottom > 0.0 {
            self.observed_extent_bottom += by;
        }
    }

    /// The event index and source start of every top-level block of
    /// `events`, in order (md-viewer devlog 231): blocks at depth 0, where
    /// no list, quote, table or footnote is open.
    pub fn top_level_starts(&mut self) -> std::sync::Arc<Vec<(usize, usize)>> {
        if let Some(starts) = &self.top_level_starts {
            return std::sync::Arc::clone(starts);
        }
        let mut depth = 0usize;
        let mut starts = Vec::new();
        for (index, (event, span)) in self.events.events().iter().enumerate() {
            match event {
                pulldown_cmark::Event::Start(_) => {
                    if depth == 0 {
                        starts.push((index, span.start));
                    }
                    depth += 1;
                }
                pulldown_cmark::Event::End(_) => depth = depth.saturating_sub(1),
                _ if depth == 0 => starts.push((index, span.start)),
                _ => {}
            }
        }
        let starts = std::sync::Arc::new(starts);
        self.top_level_starts = Some(std::sync::Arc::clone(&starts));
        starts
    }

    /// The events of the top-level blocks that `range` touches.
    pub fn events_of(
        &self,
        range: &Range<usize>,
    ) -> &[(pulldown_cmark::Event<'_>, Range<usize>)] {
        let events = self.events.events();
        // Made by `top_level_starts`, which every caller of a block had.
        let Some(starts) = &self.top_level_starts else {
            return events;
        };
        let first = starts.partition_point(|(_, start)| *start <= range.start);
        let first = starts
            .get(first.saturating_sub(1))
            .map_or(0, |(index, _)| *index);
        let last = starts.partition_point(|(_, start)| *start < range.end);
        let last = starts.get(last).map_or(events.len(), |(index, _)| *index);
        &events[first..last.max(first)]
    }

    /// See `CommonMarkCache::top_level_block`.
    pub fn top_level_block(&mut self, source: usize, pick: BlockPick) -> Option<Range<usize>> {
        let starts = self.top_level_starts();
        let events = self.events.events();
        let block = |&(index, _): &(usize, usize)| {
            let (event, span) = events.get(index)?;
            let html = matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::HtmlBlock)
            );
            let details = html && self.details_map.unit(span.start).is_some();
            let hidden = self
                .details_closed
                .iter()
                .any(|body| body.contains(&span.start));
            (!details && !hidden).then(|| span.clone())
        };
        let after = starts.partition_point(|(_, start)| *start <= source);
        match pick {
            BlockPick::At => starts[..after]
                .iter()
                .rev()
                .find_map(block)
                .or_else(|| starts[after..].iter().find_map(block)),
            BlockPick::Before => starts[..after]
                .iter()
                .rev()
                .filter_map(block)
                .find(|span| span.end <= source),
            BlockPick::After => {
                let from = starts.partition_point(|(_, start)| *start < source);
                starts[from..].iter().find_map(block)
            }
        }
    }

    /// Take the gap a pass wants (md-viewer devlog 241). When it differs
    /// from the one laid out, the layout from the first block it touches is
    /// forgotten; returns whether any was, with the frontier the rest is
    /// measured on from (`None`: from the top).
    pub fn take_block_gap(&mut self, gap: Option<BlockGap>) -> Option<Option<MeasureFrontier>> {
        if self.block_gap == gap {
            return None;
        }
        let from = [self.block_gap, gap]
            .into_iter()
            .flatten()
            .map(|gap| gap.source)
            .min();
        self.block_gap = gap;
        self.page_size?;
        let starts = self.top_level_starts();
        let block = starts.partition_point(|(_, start)| Some(*start) < from);
        let first = starts.get(block).map_or(usize::MAX, |(index, _)| *index);
        let cut = self
            .split_points
            .iter()
            .rev()
            .map(|(index, _, _)| *index)
            .find(|index| (1..=first).contains(index));
        let kept = cut.and_then(|cut| self.keep_layout_before(cut));
        if kept.is_none() {
            self.forget_layout();
        }
        Some(kept)
    }

    /// Forget every measured position, so the next frame measures the
    /// document again from the top: the extent, its floor, the split points
    /// with everything keyed by them, the frontier and the reader's place. For when y positions
    /// stop matching the layout: new content, a new width or zoom, async
    /// content that changed size.
    pub fn forget_layout(&mut self) {
        self.page_size = None;
        self.observed_extent_bottom = 0.0;
        self.split_points.clear();
        self.item_resumes.clear();
        self.nested_item_resumes.clear();
        self.quote_boundaries.clear();
        self.block_rows.clear();
        self.wide_blocks.clear();
        self.split_frontiers.clear();
        self.changed_hooks.clear();
        self.measure_frontier = None;
        self.place = None;
    }

    /// Keep the measured layout up to the split point at event index `cut`,
    /// and measure from there on (md-viewer devlog 228): what `forget_layout`
    /// does, to everything after the cut. The caller sets the extent, an
    /// estimate from the kept part as while a document is measured
    /// progressively. Returns the frontier at the cut, or `None` (nothing
    /// changed) without a frontier recorded there.
    pub fn keep_layout_before(&mut self, cut: usize) -> Option<MeasureFrontier> {
        let frontier = *self.split_frontiers.get(&cut)?;
        self.split_points.retain(|(index, _, _)| *index <= cut);
        self.split_frontiers.retain(|index, _| *index <= cut);
        self.item_resumes.retain(|index, _| *index <= cut);
        self.nested_item_resumes.retain(|index, _| *index <= cut);
        self.quote_boundaries.retain(|index| *index <= cut);
        self.block_rows.retain(|start, _| *start < frontier.src_end);
        self.wide_blocks
            .retain(|start, _| *start < frontier.src_end);
        self.measure_frontier = Some(frontier);
        self.observed_extent_bottom = 0.0;
        self.place = None;
        Some(frontier)
    }
}

/// What a pass needs to start between two nested items of a top-level list
/// item (devlog 151).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NestedItemResume {
    /// The outer list's next number, `None` for a bullet list.
    pub outer_number: Option<u64>,
    /// The nested list's next number, `None` for a bullet list.
    pub nested_number: Option<u64>,
    /// The outer item's flow's left edge, from the left of the ui the pass
    /// lays out in.
    pub flow_left: f32,
    /// The renderer's `should_start_newline` at the boundary.
    pub should_start_newline: bool,
    /// The renderer's `should_end_newline` at the boundary.
    pub should_end_newline: bool,
}

/// What a pass needs to start between two items of a top-level list: the
/// list's next number and the newline rules the list set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemResume {
    /// The next item's number for an ordered list, `None` for a bullet list.
    pub current_number: Option<u64>,
    /// The renderer's `should_start_newline` at the boundary.
    pub should_start_newline: bool,
    /// The renderer's `should_end_newline` at the boundary.
    pub should_end_newline: bool,
}

/// The point up to which a progressively measured document is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasureFrontier {
    /// Index of the next event to measure.
    pub event_index: usize,
    /// Content y of the cursor after the last measured block.
    pub y: f32,
    /// Source byte offset where the last measured block ends.
    pub src_end: usize,
    /// Content y of the top of egui's cursor row at the frontier. A resumed
    /// run starts on this row: the next block's leading newline lands on it,
    /// as it does in a full bootstrap.
    ///
    /// `f64`, like `min_rect_bottom`: every resumed run adds its own extent
    /// to this anchor, and an `f32` holds only quarter points two million
    /// points down, so the rounding added up chunk after chunk (devlog 122).
    pub row_top: f64,
    /// Content y of the bottom of the laid-out content (`Ui::min_rect`) at
    /// the frontier. egui starts a wrapped row below it, so the resumed run's
    /// child must reach as far down as the bootstrap's ui did.
    pub min_rect_bottom: f64,
}

/// One measured block of a scrollable viewer's layout: the stretch between
/// two of its split points. A table is one block, and so is each item of a
/// top-level list with everything nested in it and each top-level block of a
/// top-level blockquote.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredBlock {
    /// Source bytes from the block's first event to the end of its last.
    pub source: Range<usize>,
    /// Content y of the block's top.
    pub top: f32,
    /// Content y of the next block's top.
    pub bottom: f32,
}

impl ScrollableCache {
    /// Content y of the top and bottom of the measured block that holds
    /// `source_offset`, or `None` without a measured layout or when the
    /// measured part ends at or before the offset.
    pub fn measured_block_span(&self, source_offset: usize) -> Option<(f32, f32)> {
        self.block_at(source_offset)
            .map(|block| (block.top, block.bottom))
    }

    /// Like [`measured_block_span`](Self::measured_block_span), but in a
    /// table or code block whose rows are recorded, the span of the row that holds
    /// `source_offset` (md-viewer devlog 157). The rows tile the table: the
    /// first starts at the block's top and the last ends at its bottom.
    pub fn measured_unit_span(&self, source_offset: usize) -> Option<(f32, f32)> {
        let block = self.block_at(source_offset)?;
        // The last segment that starts at or before the offset; text before
        // the first one belongs to the first.
        let segments = self.segments(&block);
        let index = segments
            .iter()
            .rposition(|segment| segment_start(segment) <= source_offset)
            .unwrap_or(0);
        Some(match &segments[index] {
            Segment::Text(unit) => (unit.top, unit.bottom),
            Segment::Rows {
                rows,
                first_top,
                bottom,
                top,
                limit,
            } => {
                let row = rows
                    .sources
                    .partition_point(|source| source.start <= source_offset)
                    .saturating_sub(1);
                row_span(rows, row, *first_top, *bottom, *top, *limit)
            }
        })
    }

    /// The measured units that overlap content y `ys`, in document order: a
    /// table's rows when they are recorded, else measured blocks
    /// ([`measured_blocks`](Self::measured_blocks)).
    pub fn measured_units(&self, ys: Range<f32>) -> Vec<MeasuredBlock> {
        let mut units = Vec::new();
        for block in self.measured_blocks(ys.clone()) {
            for segment in self.segments(&block) {
                match segment {
                    Segment::Text(unit) => {
                        if unit.top < ys.end && unit.bottom > ys.start {
                            units.push(unit);
                        }
                    }
                    Segment::Rows {
                        rows,
                        first_top,
                        bottom,
                        top,
                        limit,
                    } => {
                        let first = rows
                            .tops
                            .partition_point(|top| *top <= ys.start)
                            .saturating_sub(1);
                        for row in first..rows.tops.len() {
                            let (row_top, row_bottom) =
                                row_span(rows, row, first_top, bottom, top, limit);
                            if row_top >= ys.end {
                                break;
                            }
                            if row_bottom > ys.start {
                                units.push(MeasuredBlock {
                                    source: rows.sources[row].clone(),
                                    top: row_top,
                                    bottom: row_bottom,
                                });
                            }
                        }
                    }
                }
            }
        }
        units
    }

    /// How `block` tiles into units around the tables and code blocks
    /// recorded in it (md-viewer devlog 165). A block with none is one unit.
    /// Text before, between or after records is a unit when it has source
    /// bytes and height; otherwise its space goes to the next record's
    /// first row, or after the last record to its last row, so a table or
    /// code block that is a block of its own spans it from top to bottom.
    fn segments(&self, block: &MeasuredBlock) -> Vec<Segment<'_>> {
        let clamp = |y: f32| y.clamp(block.top, block.bottom);
        let mut segments = Vec::new();
        let (mut source, mut y) = (block.source.start, block.top);
        let records = self
            .block_rows
            .range(block.source.start..block.source.end.max(block.source.start + 1))
            .filter(|(_, rows)| !rows.tops.is_empty() && rows.tops.len() == rows.sources.len());
        for (&key, rows) in records {
            if key < source {
                // Inside a record already taken: not a separate block.
                continue;
            }
            let first = clamp(rows.tops[0]);
            let first_top = if key > source && first - y > 0.5 {
                segments.push(Segment::Text(MeasuredBlock {
                    source: source..key,
                    top: y,
                    bottom: first,
                }));
                first
            } else {
                y
            };
            let bottom = clamp(rows.bottom).max(clamp(*rows.tops.last().expect("not empty")));
            segments.push(Segment::Rows {
                rows,
                first_top,
                bottom,
                top: block.top,
                limit: block.bottom,
            });
            source = rows.end.max(key);
            y = bottom;
        }
        if segments.is_empty() {
            return vec![Segment::Text(block.clone())];
        }
        if source < block.source.end && block.bottom - y > 0.5 {
            segments.push(Segment::Text(MeasuredBlock {
                source: source..block.source.end,
                top: y,
                bottom: block.bottom,
            }));
        } else if let Some(Segment::Rows { bottom, .. }) = segments.last_mut() {
            *bottom = block.bottom;
        }
        segments
    }

    /// The measured block that holds `source_offset`: what
    /// `measured_block_span` answers, with its source range.
    fn block_at(&self, source_offset: usize) -> Option<MeasuredBlock> {
        let page_size = self.page_size?;
        if self
            .measure_frontier
            .is_some_and(|frontier| source_offset >= frontier.src_end)
        {
            return None;
        }
        // A split point records the event that starts the next block and the
        // position after the block it closes, which is where the next one
        // starts.
        let before = self.split_points.partition_point(|(event_index, _, _)| {
            self.events
                .get(*event_index)
                .is_some_and(|(_, span)| span.start <= source_offset)
        });
        let (start_event, top) = match before.checked_sub(1) {
            Some(i) => (self.split_points[i].0, self.split_points[i].2.y),
            // A place layout has nothing before its start.
            None if self.starts_at_first_split => return None,
            None => (0, 0.0),
        };
        let (end_event, bottom) = self
            .split_points
            .get(before)
            .map_or((self.events.len(), page_size.y), |(event, _, end)| {
                (*event, end.y)
            });
        let start = self
            .events
            .get(start_event)
            .map_or(0, |(_, span)| span.start);
        let end = end_event
            .checked_sub(1)
            .and_then(|last| self.events.get(last))
            .map_or(start, |(_, span)| span.end);
        Some(MeasuredBlock {
            source: start..end.max(start),
            top,
            bottom: bottom.max(top),
        })
    }

    /// The measured blocks that overlap content y `ys`, in document order:
    /// none past the measured part, and none without a measured layout.
    pub fn measured_blocks(&self, ys: Range<f32>) -> Vec<MeasuredBlock> {
        if self.page_size.is_none() {
            return Vec::new();
        }
        let first = self
            .split_points
            .partition_point(|(_, _, end)| end.y <= ys.start);
        // A place layout has nothing before its start (md-viewer devlog 231).
        let first = first.max(usize::from(self.starts_at_first_split));
        let mut blocks = Vec::new();
        for k in first..self.split_points.len() {
            let (start_event, top) = match k.checked_sub(1) {
                Some(previous) => (
                    self.split_points[previous].0,
                    self.split_points[previous].2.y,
                ),
                None => (0, 0.0),
            };
            if top >= ys.end {
                break;
            }
            let (end_event, _, end) = self.split_points[k];
            let start = self.events.get(start_event).map(|(_, span)| span.start);
            let source_end = end_event
                .checked_sub(1)
                .and_then(|last| self.events.get(last))
                .map(|(_, span)| span.end);
            if let (Some(start), Some(source_end)) = (start, source_end) {
                blocks.push(MeasuredBlock {
                    source: start..source_end.max(start),
                    top,
                    bottom: end.y.max(top),
                });
            }
        }
        blocks
    }
}

/// Where a segment's source starts.
fn segment_start(segment: &Segment<'_>) -> usize {
    match segment {
        Segment::Text(unit) => unit.source.start,
        Segment::Rows { rows, .. } => rows.sources[0].start,
    }
}

/// Content y of the top and bottom of row `row` of a record, as units that
/// tile its segment: the first row from `first_top`, the last to `bottom`,
/// every y within the block's `top..limit`.
fn row_span(
    rows: &BlockRows,
    row: usize,
    first_top: f32,
    bottom: f32,
    top: f32,
    limit: f32,
) -> (f32, f32) {
    let row_top = if row == 0 {
        first_top
    } else {
        rows.tops[row].clamp(top, limit)
    };
    let row_bottom = rows
        .tops
        .get(row + 1)
        .map_or(bottom, |next| next.clamp(top, limit));
    (row_top, row_bottom.max(row_top))
}

/// Layout geometry of the content column, captured at bootstrap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentGeometry {
    /// Width the content was laid out (and wrapped) at.
    pub width: f32,
    /// Left edge, relative to the scroll area's `max_rect().left()`.
    pub left_offset: f32,
}

pub type EventIteratorItem<'e> = (usize, (pulldown_cmark::Event<'e>, Range<usize>));

/// Iterates `events[start..end]` of a shared stream, yielding each event with
/// its absolute index and cloning one event at a time. A text borrowed from
/// the stream's source clones without allocating (devlog 226).
///
/// `nth` jumps without cloning what it skips. The std adapters (`Cloned`,
/// `Map`, `Enumerate` over them) skip by calling `next`, which clones every
/// skipped event; a table whose parse is cached skips all of its events
/// this way on every frame (devlog 134).
pub struct SharedEvents<'a> {
    events: &'a [(pulldown_cmark::Event<'a>, Range<usize>)],
    next: usize,
    end: usize,
}

impl<'a> SharedEvents<'a> {
    pub fn new(
        events: &'a [(pulldown_cmark::Event<'a>, Range<usize>)],
        start: usize,
        end: usize,
    ) -> Self {
        let end = end.min(events.len());
        Self {
            events,
            next: start.min(end),
            end,
        }
    }
}

impl<'a> Iterator for SharedEvents<'a> {
    type Item = EventIteratorItem<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next >= self.end {
            return None;
        }
        let index = self.next;
        self.next += 1;
        Some((index, self.events[index].clone()))
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        self.next = self.next.saturating_add(n).min(self.end);
        self.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.end - self.next;
        (left, Some(left))
    }
}

/// Parse events until a desired end tag is reached or no more events are found.
/// This is needed for multiple events that must be rendered inside a single widget
pub fn delayed_events<'e>(
    events: &mut impl Iterator<Item = EventIteratorItem<'e>>,
    end_at: impl Fn(pulldown_cmark::TagEnd) -> bool,
) -> Vec<(pulldown_cmark::Event<'e>, Range<usize>)> {
    let mut curr_event = events.next();
    let mut total_events = Vec::new();
    loop {
        if let Some(event) = curr_event.take() {
            total_events.push(event.1.clone());
            if let (_, (pulldown_cmark::Event::End(tag), _range)) = event {
                if end_at(tag) {
                    return total_events;
                }
            }
        } else {
            return total_events;
        }

        curr_event = events.next();
    }
}

pub fn delayed_events_list_item<'e>(
    events: &mut impl Iterator<Item = EventIteratorItem<'e>>,
) -> Vec<(pulldown_cmark::Event<'e>, Range<usize>)> {
    // The caller has just consumed the outer `Tag::Item` before invoking this
    // helper, so we start one level deep. Nested `Tag::Item` events
    // increment, `TagEnd::Item` events decrement. When depth would drop to
    // zero we return — the matching outer `TagEnd::Item` (and everything
    // inside the item, including nested lists) is captured.
    //
    // The previous implementation returned at the FIRST `TagEnd::Item`. When
    // an item contained a nested sub-list, that was the inner item's close
    // and the remainder of the outer item (further inner items, the inner
    // `TagEnd::List`, and the outer `TagEnd::Item`) leaked back to the outer
    // render loop. Two consequences followed:
    //   1. The outer loop processed those leaked events without the matching
    //      parent state, eventually calling `List::start_item` with an empty
    //      stack and panicking via `unreachable!()`.
    //   2. The leaked events were registered as `show_scrollable` split
    //      points; on later paints the viewport-skip path landed iteration
    //      mid-list, reproducing the same panic.
    let mut depth: i32 = 1;
    let mut total_events = Vec::new();
    for (_, (event, range)) in events {
        let is_item_start = matches!(
            &event,
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Item)
        );
        let is_item_end = matches!(
            &event,
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Item)
        );
        total_events.push((event, range));
        if is_item_start {
            depth += 1;
        } else if is_item_end {
            depth -= 1;
            if depth <= 0 {
                return total_events;
            }
        }
    }
    // Iterator drained before the matching close — return what we collected.
    total_events
}

type Column<'e> = Vec<(pulldown_cmark::Event<'e>, Range<usize>)>;

/// One cell of a [`ParsedTable`]: its events.
pub type TableCell = Vec<(pulldown_cmark::Event<'static>, Range<usize>)>;
/// One row of a [`ParsedTable`]: its cells.
pub type TableRow = Vec<TableCell>;

/// A table as the renderer lays it out, kept across frames for the cached
/// event stream (`CommonMarkCache::parsed_table`, devlog 134): a settled table
/// skips its events instead of copying every one of them into rows on every
/// frame.
#[derive(Debug)]
pub struct ParsedTable {
    /// Header first when there is one, then the body rows; empty rows are
    /// dropped.
    pub rows: Vec<TableRow>,
    pub has_header: bool,
    pub num_cols: usize,
    /// Each row's first source offset, in `rows` order: where the first event
    /// of any of its cells starts. A row without events repeats the previous
    /// row's start. Finds the row holding a source offset (devlog 135).
    pub row_starts: Vec<usize>,
    /// The source the table spans, from its first event after
    /// `Start(Table)` to the end of its `End(Table)`.
    pub source_range: Range<usize>,
    /// Events after the table's `Start(Table)` up to and including its
    /// `End(Table)`: what a pass skips instead of parsing them.
    pub event_count: usize,
}
type Row<'e> = Vec<Column<'e>>;

pub struct Table<'e> {
    pub header: Row<'e>,
    pub rows: Vec<Row<'e>>,
}

fn parse_row<'e>(
    events: &mut impl Iterator<Item = (pulldown_cmark::Event<'e>, Range<usize>)>,
) -> Vec<Column<'e>> {
    let mut row = Vec::new();
    let mut column = Vec::new();

    for (e, src_span) in events.by_ref() {
        if let pulldown_cmark::Event::End(pulldown_cmark::TagEnd::TableCell) = e {
            row.push(column);
            column = Vec::new();
            // The boundary belongs between cells, not at the start of the
            // following cell. Keeping it in `column` makes the renderer's
            // TableCell-end handler paint a two-space label before every
            // column after the first, changing its wrap point and row height.
            continue;
        }

        if let pulldown_cmark::Event::End(pulldown_cmark::TagEnd::TableHead) = e {
            break;
        }

        if let pulldown_cmark::Event::End(pulldown_cmark::TagEnd::TableRow) = e {
            break;
        }

        column.push((e, src_span));
    }

    row
}

pub fn parse_table<'e>(events: &mut impl Iterator<Item = EventIteratorItem<'e>>) -> Table<'e> {
    let mut all_events = delayed_events(events, |end| matches!(end, pulldown_cmark::TagEnd::Table))
        .into_iter()
        .peekable();

    let header = parse_row(&mut all_events);

    let mut rows = Vec::new();
    while all_events.peek().is_some() {
        let row = parse_row(&mut all_events);
        rows.push(row);
    }

    Table { header, rows }
}

/// try to parse events as an alert quote block. This ill modify the events
/// to remove the parsed text that should not be rendered.
/// Assumes that the first element is a Paragraph
pub fn parse_alerts<'a>(
    alerts: &'a AlertBundle,
    events: &mut Vec<(pulldown_cmark::Event<'_>, Range<usize>)>,
) -> Option<&'a Alert> {
    // no point in parsing if there are no alerts to render
    if !alerts.is_empty() {
        let mut alert_ident = "".to_owned();
        let mut alert_ident_ends_at = 0;
        let mut has_extra_line = false;

        for (i, (e, _src_span)) in events.iter().enumerate() {
            if let pulldown_cmark::Event::End(_) = e {
                // > [!TIP]
                // >
                // > Detect the first paragraph
                // In this case the next text will be within a paragraph so it is better to remove
                // the entire paragraph
                alert_ident_ends_at = i;
                has_extra_line = true;
                break;
            }

            if let pulldown_cmark::Event::SoftBreak = e {
                // > [!NOTE]
                // > this is valid and will produce a soft break
                alert_ident_ends_at = i;
                break;
            }

            if let pulldown_cmark::Event::HardBreak = e {
                // > [!NOTE]<whitespace>
                // > this is valid and will produce a hard break
                alert_ident_ends_at = i;
                break;
            }

            if let pulldown_cmark::Event::Text(text) = e {
                alert_ident += text;
            }
        }

        let alert = try_get_alert(alerts, &alert_ident);

        if alert.is_some() {
            // remove the text that identifies it as an alert so that it won't end up in the
            // render
            //
            // FIMXE: performance improvement potential
            if has_extra_line {
                for _ in 0..=alert_ident_ends_at {
                    events.remove(0);
                }
            } else {
                for _ in 0..alert_ident_ends_at {
                    // the first element must be kept as it _should_ be Paragraph
                    events.remove(1);
                }
            }
        }

        alert
    } else {
        None
    }
}

/// Supported pulldown_cmark options
#[inline]
pub fn parser_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST
}

/// The metadata-block flags: `---` (YAML) and `+++` front matter.
const METADATA_FLAGS: Options = Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
    .union(Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS);

/// Where the document's front matter ends: the end of a metadata block that
/// is the text's very first block, or `None`. `options` must hold a metadata
/// flag for there to be any.
pub fn front_matter_end(text: &str, options: Options) -> Option<usize> {
    if !options.intersects(METADATA_FLAGS) {
        return None;
    }
    // pulldown-cmark opens a metadata block only at an unindented line of
    // exactly three `-` or `+` (`scan_metadata_block`), and one that starts
    // at byte 0 has its line at the very start. Any other text would build a
    // whole parser, whose block pass reads the entire text, to find nothing
    // (devlog 222).
    if !(text.starts_with("---") || text.starts_with("+++")) {
        return None;
    }
    match pulldown_cmark::Parser::new_ext(text, options)
        .into_offset_iter()
        .next()
    {
        Some((pulldown_cmark::Event::Start(pulldown_cmark::Tag::MetadataBlock(_)), range))
            if range.start == 0 =>
        {
            Some(range.end)
        }
        _ => None,
    }
}

/// Parse `text` with `options`, but take a metadata block only as the
/// document's first block (#390). pulldown-cmark accepts one at any block
/// start, so a `---` rule followed by text and a later `---` became a raw
/// metadata box in the middle of a document. The front matter, if any, is
/// parsed on its own with the metadata flags; the rest without them, its
/// ranges shifted so every range still refers to `text`. A later `---` block
/// then reads as GitHub shows it: a rule and ordinary Markdown.
pub fn parse_with_front_matter(
    text: &str,
    options: Options,
) -> impl Iterator<Item = (pulldown_cmark::Event<'_>, Range<usize>)> {
    let end = front_matter_end(text, options).unwrap_or(0);
    let head = (end > 0)
        .then(|| pulldown_cmark::Parser::new_ext(&text[..end], options).into_offset_iter());
    let body = pulldown_cmark::Parser::new_ext(&text[end..], options - METADATA_FLAGS)
        .into_offset_iter()
        .map(move |(event, range)| (event, range.start + end..range.end + end));
    head.into_iter().flatten().chain(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};

    fn owned_events(md: &str) -> Vec<(Event<'static>, std::ops::Range<usize>)> {
        Parser::new_ext(md, parser_options())
            .into_offset_iter()
            .map(|(e, r)| (e.into_static(), r))
            .collect()
    }

    #[test]
    fn event_stream_texts_borrow_its_source_wherever_it_moves() {
        let md = "# A heading\n\nsome prose with `code` and a [link](dest.md)\n";
        let stream = EventStream::new(md.into(), |source| {
            Parser::new_ext(source, parser_options())
                .into_offset_iter()
                .collect()
        });
        let want = owned_events(md);
        // Moved into the shared handle the cache keeps, then read there.
        let shared: ParsedEvents = std::sync::Arc::new(stream);
        assert_eq!(shared.source(), md);
        assert_eq!(shared.events(), want.as_slice());
        assert_eq!(shared.len(), want.len());
        let source = shared.source().as_bytes().as_ptr_range();
        let borrowed = shared
            .events()
            .iter()
            .filter(|(event, _)| {
                matches!(event, Event::Text(pulldown_cmark::CowStr::Borrowed(text))
                    if source.contains(&text.as_ptr()))
            })
            .count();
        assert_eq!(borrowed, 4, "the texts borrow the stream's own copy");
        // Iterated as the renderer does, and copied out as owned events.
        let iterated: Vec<_> = SharedEvents::new(shared.events(), 0, usize::MAX)
            .map(|(_, event)| event)
            .collect();
        assert_eq!(iterated, want);
        assert_eq!(shared.to_owned_events(), want);
        // Events that borrow nothing, and the empty stream.
        let owned = EventStream::from_owned(want.clone());
        assert_eq!(owned.source(), "");
        assert_eq!(owned.events(), want.as_slice());
        assert!(EventStream::default().is_empty());
    }

    #[test]
    fn shared_events_yields_absolute_indices_of_its_range() {
        let events = owned_events("# A\n\nb *c* d\n\n- e\n- f\n");
        let got: Vec<_> = SharedEvents::new(&events, 2, 7).collect();
        let want: Vec<_> = events[2..7]
            .iter()
            .cloned()
            .enumerate()
            .map(|(offset, event)| (offset + 2, event))
            .collect();
        assert_eq!(got, want);
        assert_eq!(SharedEvents::new(&events, 2, 7).size_hint(), (5, Some(5)));
        // Bounds past the stream are clamped.
        assert_eq!(
            SharedEvents::new(&events, 0, usize::MAX).count(),
            events.len()
        );
        assert_eq!(SharedEvents::new(&events, 9, 3).count(), 0);
    }

    #[test]
    fn shared_events_nth_matches_stepping_with_next() {
        let events = owned_events("| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\ntail\n");
        let len = events.len();
        for start in 0..len {
            for n in 0..=len {
                let mut jumped = SharedEvents::new(&events, start, len);
                let mut stepped = SharedEvents::new(&events, start, len);
                for _ in 0..n {
                    stepped.next();
                }
                assert_eq!(jumped.nth(n), stepped.next(), "start {start}, nth({n})");
                // Both continue from the same place.
                assert_eq!(
                    jumped.next(),
                    stepped.next(),
                    "start {start}, after nth({n})"
                );
            }
        }
        // Through `Peekable`, as the renderer drives it: a peeked event counts.
        let mut peekable = SharedEvents::new(&events, 0, len).peekable();
        assert_eq!(peekable.peek().map(|(index, _)| *index), Some(0));
        assert_eq!(peekable.nth(3).map(|(index, _)| index), Some(3));
        assert_eq!(peekable.next().map(|(index, _)| index), Some(4));
    }

    /// Helper: parse markdown, advance the iterator past the first `Tag::Item`
    /// (mirroring what `event()` does for `Tag::Item` before `item_list_wrapping`
    /// is called), then return the iterator positioned to feed
    /// `delayed_events_list_item`.
    fn parse_advance_past_first_item(
        md: &str,
    ) -> (Vec<(Event<'static>, std::ops::Range<usize>)>, usize) {
        let events: Vec<_> = Parser::new_ext(md, parser_options())
            .into_offset_iter()
            .map(|(e, r)| (e.into_static(), r))
            .collect();
        // Find the first Tag::Item, advance past it.
        let pos = events
            .iter()
            .position(|(e, _)| matches!(e, Event::Start(Tag::Item)))
            .expect("test markdown must contain at least one list item");
        (events, pos + 1)
    }

    #[test]
    fn delayed_events_list_item_simple_item() {
        let md = "- alpha\n- beta\n";
        let (events, start) = parse_advance_past_first_item(md);
        let mut iter = events.clone().into_iter().enumerate().skip(start);
        let collected = delayed_events_list_item(&mut iter);
        // Should contain the contents of the FIRST item and stop AT the
        // matching `TagEnd::Item` for it (inclusive).
        assert!(
            matches!(collected.last(), Some((Event::End(TagEnd::Item), _))),
            "expected last event to be TagEnd::Item, got {:?}",
            collected.last()
        );
        // The next item start should still be in the iterator (not consumed).
        let next = iter.next();
        assert!(
            matches!(next, Some((_, (Event::Start(Tag::Item), _)))),
            "expected next iterator event to be Tag::Item for the second item, got {next:?}"
        );
    }

    #[test]
    fn delayed_events_list_item_nested_sublist() {
        // Outer item 1 contains a nested sub-list with two items, then there
        // is a second outer item. The pre-fix implementation stopped at the
        // FIRST `TagEnd::Item` (the inner item's close), leaking the rest of
        // outer-item-1 (the inner list close and the outer-item-1 close) back
        // to the caller's iterator.
        let md = "\
- outer-1
  - inner-1a
  - inner-1b
- outer-2
";
        let (events, start) = parse_advance_past_first_item(md);
        let mut iter = events.clone().into_iter().enumerate().skip(start);
        let collected = delayed_events_list_item(&mut iter);

        // The captured slice must include the inner list's close (otherwise
        // the renderer's state stays inconsistent across iterations).
        let saw_inner_end_list = collected
            .iter()
            .any(|(e, _)| matches!(e, Event::End(TagEnd::List(_))));
        assert!(
            saw_inner_end_list,
            "collected events must include the inner list close: {collected:?}"
        );

        // It must stop AT the outer item's `TagEnd::Item`, so the last entry
        // is `TagEnd::Item` and after it the outer iterator yields the next
        // outer item's start.
        assert!(
            matches!(collected.last(), Some((Event::End(TagEnd::Item), _))),
            "last event must be the outer item's close, got {:?}",
            collected.last()
        );
        let next = iter.next();
        assert!(
            matches!(next, Some((_, (Event::Start(Tag::Item), _)))),
            "after returning, the outer iterator must be positioned at the second outer item; got {next:?}"
        );
    }

    #[test]
    fn delayed_events_list_item_drained_iterator() {
        // Iterator that drains before reaching a `TagEnd::Item` must return
        // the partial collection without panicking.
        let events: Vec<(Event<'static>, std::ops::Range<usize>)> = vec![
            (Event::Text("orphaned".into()), 0..8),
            (Event::SoftBreak, 8..9),
        ];
        let mut iter = events.into_iter().enumerate();
        let collected = delayed_events_list_item(&mut iter);
        assert_eq!(collected.len(), 2);
    }

    #[test]
    fn parsed_table_cells_do_not_keep_neighbor_boundaries() {
        let md = "| first | second |\n|---|---|\n| alpha | beta |";
        let events: Vec<_> = Parser::new_ext(md, parser_options())
            .into_offset_iter()
            .map(|(event, range)| (event.into_static(), range))
            .collect();
        let table_start = events
            .iter()
            .position(|(event, _)| matches!(event, Event::Start(Tag::Table(_))))
            .expect("table start");
        let mut iter = events.into_iter().enumerate().skip(table_start + 1);
        let table = parse_table(&mut iter);

        for cell in table.header.iter().chain(table.rows.iter().flatten()) {
            assert!(
                !cell
                    .iter()
                    .any(|(event, _)| matches!(event, Event::End(TagEnd::TableCell))),
                "cell boundary leaked into visible cell events: {cell:?}"
            );
        }
    }

    /// The block kinds `parse_with_front_matter` gives, with each range's
    /// source text, for the #390 tests.
    fn front_matter_blocks(md: &str) -> Vec<(String, String)> {
        parse_with_front_matter(md, Options::all())
            .filter_map(|(event, range)| match event {
                Event::Start(tag) => Some((format!("{tag:?}"), md[range].to_string())),
                Event::Rule => Some(("Rule".into(), md[range].to_string())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_the_first_block_is_front_matter() {
        // The reporter's first case (#390): front matter, then a body
        // section between two `---` lines.
        let md = "---\ntitle: repro\n---\n\n---\n## B heading\nBody B\n---\n\nAfter.\n";
        let blocks = front_matter_blocks(md);
        let metadata: Vec<_> = blocks
            .iter()
            .filter(|(kind, _)| kind.starts_with("MetadataBlock"))
            .collect();
        assert_eq!(metadata.len(), 1, "{blocks:?}");
        // The block ends before the closing line's newline.
        assert_eq!(metadata[0].1, "---\ntitle: repro\n---");
        // The body section is a rule, an h2 and (setext, as GitHub shows
        // it) a second h2, with ranges into the original text.
        assert!(
            blocks.contains(&("Rule".into(), "---\n".into())),
            "{blocks:?}"
        );
        assert!(
            blocks
                .iter()
                .any(|(kind, text)| kind.contains("H2") && text == "## B heading\n"),
            "{blocks:?}"
        );
        assert!(
            blocks
                .iter()
                .any(|(kind, text)| kind.contains("H2") && text == "Body B\n---\n"),
            "{blocks:?}"
        );
        assert!(
            blocks.iter().any(|(_, text)| text == "After.\n"),
            "{blocks:?}"
        );
    }

    #[test]
    fn a_dash_block_without_front_matter_is_markdown() {
        let md = "Intro.\n\n---\n## Section\ntext\n---\n";
        let blocks = front_matter_blocks(md);
        assert!(
            !blocks
                .iter()
                .any(|(kind, _)| kind.starts_with("MetadataBlock")),
            "{blocks:?}"
        );
        assert!(blocks
            .iter()
            .any(|(kind, text)| kind.contains("H2") && text == "## Section\n"));
        // Also when the document itself starts with such a block that has
        // a blank line first: not front matter either.
        let md = "\n---\na: b\n---\n";
        assert_eq!(front_matter_end(md, Options::all()), None);
    }

    #[test]
    fn front_matter_end_needs_the_flag_and_the_first_block() {
        let md = "---\ntitle: x\n---\nBody\n";
        assert_eq!(front_matter_end(md, Options::all()), md.find("\nBody"));
        assert_eq!(front_matter_end(md, parser_options()), None);
        assert_eq!(
            front_matter_end("+++\na = 1\n+++\n", Options::all()),
            Some(13)
        );
        // Without the flags nothing changes: the whole text parses as before.
        let plain: Vec<_> = parse_with_front_matter(md, parser_options()).collect();
        let before: Vec<_> = Parser::new_ext(md, parser_options())
            .into_offset_iter()
            .collect();
        assert_eq!(plain, before);
    }

    #[test]
    fn front_matter_end_matches_the_parser_without_building_it() {
        // Devlog 222: the prefix test only skips texts the parser would not
        // open a metadata block at byte 0 for.
        let parsed = |text: &str, options: Options| match Parser::new_ext(text, options)
            .into_offset_iter()
            .next()
        {
            Some((Event::Start(Tag::MetadataBlock(_)), range)) if range.start == 0 => {
                Some(range.end)
            }
            _ => None,
        };
        let texts = [
            "---\ntitle: x\n---\nBody\n",
            "+++\na = 1\n+++\n",
            "---   \ntitle: x\n---\n",
            "--- \t\ntitle: x\n...\nBody\n",
            "\u{feff}---\ntitle: x\n---\n",
            " ---\ntitle: x\n---\n",
            "\t---\ntitle: x\n---\n",
            "\n---\ntitle: x\n---\n",
            "----\ntitle: x\n----\n",
            "--\ntitle: x\n--\n",
            "---title\nx\n---\n",
            "---\n\ntitle: x\n---\n",
            "---\n---\n",
            "---",
            "+++",
            "> ---\n> a: 1\n> ---\n",
            "- ---\n",
            "Text\n\n---\ntitle: x\n---\n",
            "-+-\n",
            "",
        ];
        let flag_sets = [
            Options::all(),
            parser_options(),
            parser_options() | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
            parser_options() | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS,
        ];
        for text in texts {
            for options in flag_sets {
                let want = if options.intersects(METADATA_FLAGS) {
                    parsed(text, options)
                } else {
                    None
                };
                assert_eq!(front_matter_end(text, options), want, "{text:?}");
            }
        }
        // Not every case is a miss.
        assert!(
            texts
                .iter()
                .filter(|text| front_matter_end(text, Options::all()).is_some())
                .count()
                >= 4
        );
    }
}
