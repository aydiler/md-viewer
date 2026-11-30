# Feature: A live reload keeps the reading position

**Status:** ✅ Complete
**Branch:** `feature/reload-anchor` (PR #335)
**Date:** 2026-11-29

## Summary

md-viewer is used to watch documents that agents write, so a live reload
happens while someone is reading. The pixel scroll offset survived a reload
only by accident: egui keeps the ScrollArea's state under the tab's id,
while `apply_loaded_content` throws the whole `CommonMarkCache` away. Text
inserted or removed above the reader moved what they were reading, and
nothing showed what had changed.

Now the text at the top of the pane stays where it was. At the very end of a
document the view follows appended text, and at the very top it stays at
the top. A thin green bar left of the column marks every block the reload
changed, and a small red wedge marks where text was removed. The marks stay
until the next change the reader has seen.

## Features

- [x] A reload of the same bytes does nothing (`Tab::reload`)
- [x] Renderer: `CommonMarkCache::measured_blocks` (content y to source),
      `MeasureStop::to_source`
- [x] Renderer: `CommonMarkViewer::scroll_anchor`: measure through the
      anchor, move the view on the next pass, discard the stale pass,
      follow the anchor while the layout settles, release on the reader's
      moves
- [x] App: line diff of the old and new text (`src/reload_diff.rs`,
      `similar` with patience), anchor capture and mapping
- [x] App: pending jumps kept or dropped, the find bar keeps its match
- [x] Renderer + app: change bars and removal wedges, composed across
      reloads the reader has not seen
- [x] Review fixes: table rows as anchor units, a held anchor mapped from
      the text it was taken from, the diff run on the changed stretch only
      and blind to line endings, wedges at the very start and end, the find
      bar's tab by index, the outline's pinned heading kept

## Behaviour

- **Where the reader is kept:** the first unit on screen that the reload
  left unchanged keeps its distance from the top of the pane. A unit is a
  table row inside a table, else a measured block. If every unit on screen
  changed, the top one keeps the reader as far into it as before, as the
  pixel offset alone would; if its text was removed, what came after it goes
  to the top.
- **A file rewritten in stages** (emptied first, or written in parts, each
  stage a reload of its own): the anchor is mapped from the text it was
  taken from, not from the stage in between, so the reader is back where
  they were once the text is.
- **Line endings:** converting them changes nothing, so nothing is marked
  and the anchor is exact.
- **At the top** (offset 0): nothing is anchored, so text inserted at the
  top shows.
- **At the end** (a fully measured document taller than the pane, within
  three body lines of its end): the view follows the end, like a terminal.
- **The anchor is released** when the reader scrolls, when the app scrolls
  for another reason (keys, outline, find bar, links), when the column
  changes width, and in Edit mode or on navigation. Until then it follows its
  block while formulas, diagrams and images settle after the reload.
- **Jumps:** a heading or find-bar jump in progress keeps going when its line
  survived the reload, and then decides where the view goes; otherwise it is
  dropped (its byte offset was for the old text). The outline keeps
  highlighting a heading the reader jumped to while its line is unchanged.
- **Find bar:** a reload of the active tab keeps the active match (the first
  match at or after where it is now) instead of jumping to the first one.
  Another tab on the same file keeps its own matches.
- **Marks:**
  - a bar beside each block the reload changed (inserted or replaced
    lines; blank lines alone do not count);
  - a red wedge at the top of the block after text removed between two
    blocks, above the first block or below the last for text removed at the
    very start or end (text removed inside a block gives that block a bar);
  - a reload replaces the marks once the reader has seen the tab; while it
    is not shown, reloads add their marks to the earlier ones, mapped
    through each diff;
  - Edit mode and navigation clear them.

## Key Discoveries

### The reload frame was painted at the old offset; discard it

The first frame after a reload is a bootstrap of the new text at the stored
offset. The anchor's position is only known once the new text is measured,
inside the scroll area, after egui has fixed this pass's offset. So the
renderer computes the target at the end of the pass, hands it to the next
pass and calls `ctx.request_discard("scroll anchor")`. egui runs a second
pass at once (`max_passes` is 2 by default) and never shows the first. The
second pass gets no input events, so a click is not handled twice.

### The second pass can itself be a bootstrap

`pending_clamp`, the renderer's existing next-pass offset, is taken only on
non-bootstrap passes. But images first seen in the first pass (in the
measuring children too) bump `layout_revision`, so the second pass often
re-bootstraps, and a move stored in `pending_clamp` waited a frame:
the visible pass showed the new text at the old offset. The anchor keeps its
own `pending_move`, taken on every pass, and clears a left-over
`pending_clamp` when it applies on a bootstrap pass
(`a_move_carried_into_a_bootstrap_pass_still_applies`). The move is clamped
to the pass's own `real_max_scroll`, the bound egui will apply, so it is not
pulled short.

### Absolute targets, and release on the reader's moves

Each pass the anchor's target is absolute: its block's top plus the delta.
That would fight a reader who scrolls, so the renderer releases the anchor:
- at the start of a pass, when the stored offset is no longer where the
  last pass left the view (someone else stored one);
- at the end, when the pass ended away from where it started (wheel, drag,
  scrollbar input);
- on an explicit offset;
- on a layout-signature change (width, zoom, theme).

There is no timeout. Mermaid diagrams render one at a time and can move the
layout seconds after the reload. After a few moves in a row the renderer
stops discarding passes and lets moves wait for the next frame, so a layout
that never settles cannot double every frame's work.

### `MeasureStop`'s budget is a minimum

The progressive measuring stop means "reach `min_y`, then spend at least the
budget". Measuring toward the anchor needs the opposite: stop once the
block holding the offset is measured, or once a cap is spent.
`MeasureStop::to_source` makes the budget a cap. A bootstrap pass measures
toward the anchor at once (100 ms cap), later passes at the 32 ms target
budget, and then a screen or two past the target so the estimated extent
lets the next pass scroll there.

### Myers paired a deleted paragraph with the next one

The first version used Myers. It breaks ties between equally short edit
scripts as they come, and across the blank lines between paragraphs it
paired a deleted paragraph with the one after it, which marked an unchanged
block. Patience pairs the lines that occur once on each side first, and
gets it right (`marks_cover_what_changed_and_where_text_went`).

### A replaced stretch maps proportionally

A reformat makes the whole document one replaced stretch. Mapping a changed
line to the start of its stretch sent the reader to the top. A line inside a
replaced stretch now maps to the line at the same fraction of the new
stretch.

### Anchor on an unchanged block

When the agent rewrites the paragraph at the top of the pane, its new height
is unknown, so anchoring it keeps only its start. The first block on screen
that the reload left unchanged keeps its exact place instead. Its delta is
negative when it starts below the top of the pane.

### Identical reloads

An agent rewriting a file unchanged, or our own save echoing back through
the watcher, reloaded the tab. That measured the document again from the
top and cleared the outline's folds. `Tab::reload` compares the text first.

### Review: a held anchor maps from the text it was taken from

A file emptied and then written, or written in parts, reloads once per
stage when the stages land more than the 200 ms debounce apart. On the
empty or partial text the reader's block was gone, so the anchor went to
the text after the deletion: the end. The next reload mapped that guess as
if it were the reader's place, and `map` counted the old end as unchanged:
the reader was thrown to the last line (found in review, two repro tests).
A `ReloadAnchor` that sits on such a guess now keeps the text it was taken
from (`AnchorBase`), and the next reload maps it from there; once it lands
on an unchanged line the base goes. `map` counts the end as unchanged only
when nothing was added after it.

### Review: rows, not tables

The anchor was one measured block, and a table is one block. Rows inserted
above the row being read moved that row; an edited header row made the
whole table count as changed, and the delta became 0: the view jumped to
the table's top, where the old pixel offset had kept the reader in place.
The renderer now records each table's row tops when it lays the table out
(`ScrollableCache::table_rows`, once per layout, from the row heights that
`table_row_top` sums for search) and treats the rows as units:
`measured_units` for the app's capture, `measured_unit_span` for the
target. A unit that changed keeps the reader's distance into it instead of
0, so a block rewritten under the reader (a code block's fence given a
language) keeps them where the pixel offset would.

### Review: diff only what changed, and not line endings

On a 3.2 MB document of 50,000 lines the release build spent 21 ms on a
one-line append: `similar` split, hashed and diffed every line. The lines
both texts start and end with are now paired first, and only the stretch
between them goes to the patience diff. Lines are compared without their
line ending, so a conversion between LF and CRLF is no change (it marked
the whole document). Same build, old → new: one line appended 20.9 → 3.5
ms; one edited in the middle 21.6 → 3.6 ms; LF to CRLF 15.0 → 4.6 ms, with
no marks; every line changed 12.0 → 8.0 ms. A rewrite with no common start
or end is still bounded by the 50 ms timeout.

### Review: the find bar's tab, the outline's pin, marks at the ends

- `reload_changed_tabs` chose the find bar's tab by path, so a second tab on
  the same file set the bar's active match from its own stale matches. The
  loop is now `reload_tabs_showing`, which chooses it by index.
- `apply_loaded_content` drops `jumped_header` (devlog 145), so a heading
  jump that survived a reload lost its highlight. A reload now keeps the
  pin while the heading's line is unchanged, with its landing offset reset;
  it settles once the reload anchor is placed.
- The wedge rule needed a block before the mark, and marks were cut at the
  last block's last event: text removed before the first block or after the
  last left no mark. Both get a wedge now.

### Second review

- **The pin settled in a discarded pass.** The anchor's move is found inside
  the scroll area and applies on the next pass, and the pass that found it
  is discarded. The app's code still runs in that pass, so the outline
  settled the pin at the old offset, and the rerun's offset unpinned it: a
  reader who clicked a heading lost its highlight when an agent added text
  above it. The pin now settles only when the anchor has no move pending
  (`CommonMarkCache::scroll_anchor_moving`). My first test updated the
  outline once per frame, after both passes, and passed without the fix;
  the test now updates it inside each pass, as `render_tab_content` does.
- **Marks after a staged rewrite.** They came from the stage in between, so
  a file emptied and written back had every block marked. While the anchor
  has a base, the marks are the base's diff to the new text: what changed
  for the reader. The same diff maps the anchor, so it runs once.
- **`ScrollableCache` is `#[non_exhaustive]`.** It is built with `Default`
  only, and new fields no longer break code outside the crate.
- **Still one unit:** a long paragraph, until devlog 167 made its wrapped
  rows units (a code block's lines are units since devlog 162, and a table
  or code block inside a list item or quote is split since devlog 165). Lines inserted inside one above the reader move what
  they read, as the pixel offset did. The status says `Placed`: the view is
  at the anchor, which there is the block.

## Architecture

```rust
// backend pulldown.rs
pub struct MeasuredBlock { pub source: Range<usize>, pub top: f32, pub bottom: f32 }
pub struct TableRows { pub sources: Vec<Range<usize>>, pub tops: Vec<f32> }
#[non_exhaustive] pub enum ScrollAnchor { Source { source: usize, delta: f32 }, End }
#[non_exhaustive] pub enum ScrollAnchorStatus { Measuring, Placed, Released }
pub struct AnchorState { anchor, status, pending_move, rest, layout_signature, moves_in_a_row }
impl ScrollableCache {
    pub fn measured_block_span(&self, source_offset) -> Option<(f32, f32)>;
    pub fn measured_unit_span(&self, source_offset) -> Option<(f32, f32)>;
    pub fn measured_blocks(&self, ys: Range<f32>) -> Vec<MeasuredBlock>;
    pub fn measured_units(&self, ys: Range<f32>) -> Vec<MeasuredBlock>;
}
// ScrollableCache::anchor: Option<AnchorState> (survives a content change)
// ScrollableCache::table_rows: BTreeMap<usize, TableRows> (reset with split points)

// backend misc.rs (CommonMarkCache)
pub fn measured_blocks / measured_units(&self, id, ys) -> Vec<MeasuredBlock>;
pub fn scroll_anchor_status(&self, id) -> Option<ScrollAnchorStatus>;
pub fn set_change_marks / clear_change_marks / change_marks;

// app
struct TextChange; // src/reload_diff.rs: map (offset, line, unchanged, removed),
                   // changed, marks, map_range; merge_marks
struct ReloadAnchor { anchor: ScrollAnchor, base: Option<AnchorBase> }
struct AnchorBase { text: String, source: usize, delta: f32 }
Tab { reload_anchor: Option<ReloadAnchor>, last_body_line_height: f32,
      change_marks: Vec<Range<usize>>, shown_since_reload: bool }
fn reload_tabs_showing(tabs, active_tab, search, path) -> Option<String>;
```

| Function | Purpose |
|----------|---------|
| `Tab::reload` | `None` for stdin or the same text; otherwise diff, anchor, jumps, marks; returns the `TextChange` |
| `Tab::reload_anchor_for` | The capture rules above, or the armed anchor mapped on (from its base, if it has one) |
| `ReloadAnchor::mapped` | Exact on an unchanged line; otherwise where the text went, keeping the base |
| `reload_tabs_showing` | Every tab on a changed file; the find bar's matches in the active one only |
| `Tab::take_scroll_requests` | This frame's offset and jump target; either drops the anchor |
| `Tab::record_preview_pass` | Scroll state after the pass; drops a released anchor; marks the tab shown |
| `Tab::rebuild_search_after_reload` | Matches after a reload, keeping the active one |
| `show_scrollable` (renderer) | Anchor bookkeeping at the start of a pass, measuring and target in the closure, release and next-pass move at the end |
| `paint_change_marks` (renderer) | Bars and wedges from the measured blocks on screen |
| Table body (renderer) | Records the rows' tops and sources once per layout (`table_row_tops`, `table_row_sources`) |

## Testing Notes

- **Renderer `tests/reload_anchor.rs` (13).** Each test simulates a reload:
  the old text is settled and scrolled, then a new cache gets the new text
  and the next version, under the same id. Cases:
  - insertion and deletion above: the first shown frame has the anchor text
    at its old screen y, in 2 passes, then one pass at rest;
  - an anchor beyond the first measurement: `Measuring`, painting every
    frame, then `Placed` at the right y;
  - a bootstrap pass measuring on to a block two screens below the view;
  - a move carried into a bootstrap pass (`max_passes` 1,
    `mark_layout_changed`);
  - release on a stored offset (no jump back after a later layout change)
    and on an explicit offset;
  - release on a width change;
  - `End` with appended text: the last block's bottom at the bottom of the
    pane, within half a point;
  - `measured_blocks` tiling the layout, nothing past the frontier;
  - bars and wedges beside the right blocks, wedges for text removed at the
    very start (also after leading blank lines) and at the end;
  - review: a 150-row table, 20 rows inserted above row 69: row 69 stays;
    its rows tile the table, the header first, each on its own line;
  - review: a list with items added above, nested items, a long quote and
    right-to-left paragraphs: the text at the top of the pane stays.
- **Renderer unit test:** `a_source_stop_ends_past_its_target_or_at_its_cap`.
- **App `reload_diff` (10, and one ignored):**
  - unchanged lines with column (multi-byte);
  - deletion maps to the next text;
  - proportional replace (every line rewritten);
  - LF and lone-CR conversions change nothing;
  - the common start and end paired (an append, an edit in the middle, a
    repeated line), the end unchanged only when nothing follows it;
  - `diff_cost` (ignored): the review's timings;
  - lone CR, no trailing newline, empty texts;
  - marks with removals and blank-only stretches;
  - `changed` for blocks;
  - `map_range`;
  - `merge_marks`.
- **App tab level (12), on a headless pass that uses `take_scroll_requests`
  and `record_preview_pass` like `render_tab_content`:**
  - the text at the top stays, also through two reloads before a frame;
  - a changed top block anchors the first unchanged one;
  - top and end;
  - Edit mode, explicit offsets and surviving heading jumps take over;
  - the find bar keeps its match;
  - marks compose until seen;
  - an identical reload is a no-op;
  - review: a file emptied or cut to a quarter, then written back: the
    reader is back on their text;
  - review: a header row edited and 20 rows inserted while reading deep in
    a table: the row stays;
  - review: a code block's fence given a language while the reader is deep
    inside it: as far in as before;
  - review: the find bar through `reload_tabs_showing`, also with a second
    tab on the same file, before or after the active one;
  - review: a surviving heading jump keeps its outline pin;
  - second review: the pin survives the move the anchor makes (the outline
    updated inside each pass); after a staged rewrite back to the same text
    nothing is marked.
- **Mutants, each caught:**
  - renderer, by one test each: no discard, no move on a bootstrap pass,
    no release on a moved offset, no measure-through on a bootstrap pass,
    no release on width, no `End` target, no wedge, no bar;
  - app: no anchor, always the top block, no end rule, armed anchor not
    mapped, requests keeping the anchor, marks not composed, never shown.
  - review fixes: rows resolved per block, no wedge before the first block,
    none after the last (renderer); no base kept, the delta zeroed for a
    rewritten unit, blocks instead of rows, the find bar's tab by path, the
    pin not kept (app);
  - second review: settling while a move is pending; the marks from the
    stage in between.
- The two find-bar tests first failed on windows-latest: they handed
  `reload_tabs_showing` the path they wrote to, while `Tab::new` keeps the
  canonical one (`\\?\C:\…` there). They use the tab's path now; with
  `TMPDIR` on a symlink the old version fails the same way on Linux.

- On Xvfb (:101, no session bus), with a generated log of 12 sections (150
  lines with code blocks, tables, inline and display math and images),
  four pages down:
  - Ten paragraphs inserted at the top: the document column after the
    reload equals the one before, except two paragraphs drawn 1 px higher.
    The inserted text is not a whole number of pixels tall, so the layout
    below it snaps to pixels at another phase; shifted by 1 px the band
    matches to 12 pixels.
  - A section removed above, then a formula, an inline image and a display
    formula added above: the column is pixel-identical to before.
  - The build from main without the anchor changed 12–15 % of the column at
    each of these steps.
  - A paragraph on screen rewritten longer and one below removed: the text
    at the top stayed; a bar beside the rewritten paragraph, a red wedge
    where the other one was.
  - At the end, five paragraphs appended: the view followed them, each with
    its own bar.
  - The find bar on the third match of "Paragraph 8", ten paragraphs
    inserted above (one of them a new match): "4/4", still on Paragraph 83,
    and the view in place.
- `scripts/scroll-regression.sh` (150 steps, bottom reached at frame 68)
  and `scripts/visual-regression.sh` on the release-dev build (Xvfb :103,
  no session bus): both PASS, with no blank frames and no horizontal drift.
- On Xvfb after the review fixes (the same log and display):
  - the three edits above: the insertion again leaves two paragraphs 1 px
    higher, and after the section is removed the column is the one from
    before the insertion, pixel for pixel;
  - the log emptied and then written back, and cut to a quarter and then
    written back (each stage its own reload): the column is pixel-identical
    to before; with the build from `main` 12 % of it changed;
  - a 300-row table read at row 118: its header renamed, pixel-identical;
    20 rows inserted near its top, rows 118 and on stay where they were (a
    few drawn 1 px off, since a row is a fraction of a pixel tall), where
    the build from `main` showed row 98.
  - `scripts/scroll-regression.sh` and `scripts/visual-regression.sh`
    pass again.
- Found on Xvfb: a bar ran a line past its paragraph into the gap below it
  (a block ends where the next one starts), and two changed paragraphs in a
  row shared one bar. Bars now end half a body line before the next block.

## Future Improvements

- Keep the math, diagram and image caches across a reload of the same file
  (with pruning by generation): the layout would not have to settle again
  after every reload, and formulas would not flicker.
- ~~Lines as units inside long paragraphs~~: done in devlog 167 (wrapped
  rows, and a line diff that keeps what a replaced line starts and ends
  with). (Code blocks: devlog 162; tables and code blocks inside list items
  and quotes: devlog 165.)
- ~~Mark changed sections in the outline, and a key to jump to the next mark.~~ Done in devlog 169 (F7 / Shift+F7, a count beside LIVE, dots in the outline).
- Tint the changed words inside a block, where blocks are large.
