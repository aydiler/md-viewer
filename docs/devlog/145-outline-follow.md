# Feature: The outline highlights the section being read

**Status:** ✅ Complete
**Branch:** `feature/outline-follow` (PR #315)
**Date:** 2026-11-28
**Lines Changed:** +434 / -3 in `src/main.rs` (207 of them tests), docs

## Summary

The outline drew every heading with `Button::selectable(false, …)`, so it
never showed where the reader was. Skim and markdownpreview.app mark the
heading of the section in view and move that mark as you scroll. md-viewer now
does the same: after each preview pass it works out the heading whose section
is at the top of the pane, draws that outline row as selected, and scrolls the
outline to the row when it changes.

## Features

- [x] Active heading after each document pass (`Tab::update_active_header`, `active_heading`)
- [x] Reading line 75 pt below the pane top, below the 50 pt a heading jump leaves, so a click marks the clicked heading
- [x] At the bottom, the last heading whose top is in view, so a short last section can be marked
- [x] Nothing marked above the first heading; unmeasured headings ignored; the previous heading kept while no position is known (after a reload)
- [x] A heading hidden by collapsed ancestors marks the outermost collapsed one (`outline_row_of`)
- [x] The outline scrolls to the marked row when it changes, never otherwise (`outline_reveal_offset`)
- [x] A fold toggle (− / +) never moves the outline: no reveal after it (`outline_toggled`), and blank rows after a collapse at the end (`OutlineHold`, `outline_hold_padding`)
- [x] Edit mode marks nothing; the heading comes back with the preview
- [x] MCP value `h2 active` on the marked row
- [x] Unit tests; Xvfb run in dark and light mode, on 352-line, 16,654-heading and empty-section documents

## Behaviour

- **Active heading**: the last heading whose recorded position is at or above
  `scroll_offset + OUTLINE_READING_LINE` (75 pt).
- **Bottom**: once the view has left the top and less than
  `OUTLINE_BOTTOM_BODY_LINES` (3) body lines of scroll range are left, the line
  moves to the bottom of the pane: the last heading whose top is in view. A
  document that does not scroll, or scrolls less than that at its top, keeps
  the reading line, so a short README starts with its first heading marked,
  not its last.
- **Jumps**: a heading the reader jumps to (an outline click or a `#fragment`
  link) stays marked until the scroll offset leaves where the jump landed
  (`Tab::jumped_header`). Near the end of the document the jump's scroll is
  clamped at the end of the range, where the bottom rule would mark a later
  heading than the one just picked (found in the 0.3.16 release review: a
  5000 pt document in a 600 pt view, headings at 100, 4450, 4650 and 4850; the
  jump to the second lands at 4400 and the last heading was marked).
- **Before the first heading**: nothing is marked.
- **No position known** (the layout was reset by a reload, or the outline's
  headings do not match the rendered ones): the previous heading stays, unless
  the reloaded document no longer has that many headings.
- **Another document** in the same tab (`load_file`) starts with nothing
  marked until its first pass.
- **Collapsed**: the row of the last shown heading at or before the active one,
  which is the outermost collapsed ancestor; Collapse All therefore marks the
  title, Expand All marks the heading again and scrolls the outline to it.
- **Outline scrolling**: when the marked row changes (another heading, another
  tab), the outline scrolls just far enough to show it with one more row beyond
  it, above the horizontal scroll bar that long titles bring. Otherwise the
  outline keeps whatever offset the user scrolled it to.
- **Fold toggles**: a click on − or + never moves the list. The mark still
  moves with it (to the collapsed heading, or back to the heading inside it),
  but the frame after a toggle records the new row without scrolling to it.
  After a collapse that leaves the rows ending above the bottom of the view,
  blank rows below the last one keep the content as long as before; scrolling
  back up uses them up, and they go when the tab or its text changes.

## Results

Cost per frame on a generated 100k-line document with 16,654 headings
(`big.md`: random text, `random.seed(1133)`), from a `rustc -O` benchmark of
the same functions with the renderer's `String`-keyed position map:

| work | per frame |
|---|---|
| `active_heading` (binary search, 15 lookups) | 0.74 µs |
| `outline_row_of` (`partition_point` over the shown rows) | 0.016 µs |
| a lookup for every heading (rejected) | 0.89 ms |
| `visible_indices` in `render_outline` (unchanged, see below) | 95 ms |

In the debug build the active-heading step measured 5–17 µs per frame in the
running app.

## Key Discoveries

### The first h1 is an outline row

`ParsedHeaders::finish` keeps every heading in `outline_headers`; the first h1
is also copied to `document_title`, which only `#fragment` matching uses. So
the title row is the one marked at the top of most documents. ARCHITECTURE.md
said "remaining headers" and "left sidebar"; both are corrected.

### Heading positions depend on where the viewport slice starts

The renderer records a heading's position wherever it lays the heading out.
When a viewport slice starts at a heading block, headings it lays out can come
out lower than the top-down measurement put them. On `empty.md` (a title, a
paragraph, then eleven empty sections) at 16 px text, offsets 0 and 100
record the measured positions. At 181.4, where the slice starts at the first
h2, the h2 keeps its position, the next heading is recorded 21.8 pt lower and
every later one 10.9 pt lower; at 300 the same happens one block later. In
`medium.md` (sections of prose) offsets 0, 5 000, 13 000 and 30 000 recorded
identical positions, but while scrolling at 28 000, with the slice starting at
the "Chapter 10" heading, that heading was recorded 21.8 pt lower. The drop
shows in `main` as well: on `empty.md`, scrolling from offset 120 (the slice
starts at the intro paragraph) to 130 (it starts at the first h2) leaves the
headings where they were on screen.

Consequence: a jump to a heading right after an empty section is computed
from the measured position and lands the heading 61 pt below the top instead
of 50. A reading line at 60 pt therefore marked the section above the clicked
one. At 75 pt it absorbs 25 pt of drift (the 10.9 pt measured at 16 px text
would be about 16 pt at 24 px if it scales with the body line), and the next
heading after an empty section still sits at least 95 pt down (empty sections
are 45.5 pt apart at 16 px).

### The first paint at the bottom adds the trailing padding again

The renderer pads the document end with two body lines
(`TRAILING_PADDING_BODY_LINES`) when it measures, and the first slice that
reaches the end raises the extent floor to its painted bottom plus the same
padding. On `medium.md` the content height went from 38 078.9 to 38 122.5
(2 × 21.8). A heading jump clamps to the deepest offset known before that
paint, so a click on the last heading stopped 43.6 pt short of the new end of
the scroll range, and a strict "at the bottom" test failed for exactly the
case the bottom rule exists for. Hence the slack of three body lines.

### `scroll_to_rect` while a scroll animation runs overshoots

The first version revealed the row with `ui.scroll_to_rect` inside
`show_rows`. On `big.md`, where the active heading changed on consecutive
frames while measurement caught up, the outline ended 3,900 rows past the
marked one. egui 0.37's `ScrollArea::begin` lays the content out at the stored
offset and only then advances a running animation; `Prepared::end` computes
the delta from that layout and adds it to the advanced offset, so each new
target counted the previous step twice (offsets 0 → 21 677 → 43 584 →
155 364). The reveal now sets the offset through `vertical_scroll_offset`,
which `begin` applies before layout, computed from `State::load` and the row
geometry. LESSONS.md has the entry.

### A fold toggle moved the outline twice over

Testing the branch, a click on − sometimes shifted the outline. Two things did
it. The reveal keyed on the marked *row*, and a toggle changes that row without
any reading: collapsing the heading that holds the active one moves the mark to
it, expanding moves it back to the child, which can lie below the view, so the
outline scrolled. Fixed by skipping the reveal on the frame after a toggle
(`outline_toggled`). The second predates this branch: with the outline scrolled
to its end, a collapse makes the content shorter than offset + view height, and
egui clamps the offset, so every row slides down. Nothing keeps the rows still
there except content that still reaches the view's bottom, so after a collapse
`OutlineHold` adds blank rows to `show_rows`: as many as the offset needs
(`outline_hold_padding`), never more than the last frame had, so scrolling
down cannot grow them and scrolling up uses them up.

### `visible_indices` is quadratic

`render_outline` builds `visible_indices` by calling `header_is_hidden` for
every heading, and `header_is_hidden` walks back to index 0 even with nothing
collapsed: 95 ms per frame optimized and about 0.9 s in a debug build for
16,654 headings. The outline is slow on such documents regardless of this
feature; this change leaves the computation alone (another branch is editing
the same rows) and maps rows with a binary search instead of calling
`header_is_hidden`.

### Keys on Xvfb

`xdotool key ctrl+d` did not reach the window on a bare Xvfb. Focusing the
window (`xdotool windowfocus --sync`) and sending `keydown ctrl`, `key d`,
`keyup ctrl` did.

## Architecture

### New/Modified Structs

```rust
struct Tab {
    // The outline heading whose section is being read (index into
    // `outline_headers`), recomputed after each document pass.
    active_header: Option<usize>,
}

struct MarkdownApp {
    // (tab id, heading index) of the marked row last scrolled into view;
    // the outline scrolls only when this changes.
    outline_revealed: Option<(egui::Id, usize)>,
    // A fold toggle was applied last frame: record the new row, don't scroll.
    outline_toggled: bool,
    // Blank rows kept below the outline after a collapse.
    outline_hold: Option<OutlineHold>,
}

// (tab id, content_version) it belongs to, and its blank rows, which only shrink.
struct OutlineHold { tab: egui::Id, content_version: u64, rows: usize }

enum ActiveHeading { Unknown, BeforeFirst, At(usize) }
```

Constants: `OUTLINE_READING_LINE` (75 pt), `OUTLINE_BOTTOM_BODY_LINES` (3),
`ACTIVE_HEADING_LOOKUPS` (64, the per-frame lookup budget: a binary search
over 15k headings needs 15, the rest absorbs headings without a position).

### New Functions

| Function | Purpose |
|----------|---------|
| `active_heading()` | Pure: binary search over the measured headings for the last one at or above the reading line (or the pane bottom at the end); skips headings without a position; `Unknown` when nothing is recorded or the lookup budget runs out |
| `Tab::update_active_header()` | Logic step after the preview pass: bounds the search by `measured_source_end`, applies the result, returns whether it changed (the caller then requests a repaint, because the outline was drawn first) |
| `outline_row_of()` | Pure: the shown row for a heading, its own or its collapsed ancestor's |
| `outline_reveal_offset()` | Pure: the outline offset that shows a row with one row of context, clamped to the scroll range, or `None` when it is in view |
| `outline_hold_padding()` | Pure: the blank rows the outline needs so its content still reaches the bottom of the view at the current offset |

### Data flow

```
frame N:   render_outline   reads tab.active_header (from frame N-1)
                            → outline_row_of → Button::selectable(true)
                            → row changed? → outline_reveal_offset → vertical_scroll_offset
           render_tab_content → show_scrollable (records positions)
                            → tab.update_active_header() → changed? request_repaint
frame N+1: the outline shows the new heading
```

## Testing Notes

Unit tests (`src/main.rs`):
- `the_active_heading_is_the_last_one_past_the_reading_line`: before the first heading, the exact boundary at the line and just below it
- `a_heading_jump_makes_its_heading_active`: every heading of a title-then-empty-sections layout, through `resolve_header_jump`'s offset, also with the 10.9 pt slice drift (fails with a 60 pt line)
- `at_the_bottom_the_last_heading_in_view_is_active`: the bottom rule, the slack, a document that scrolls less than the slack, one that does not scroll
- `unmeasured_headings_are_ignored_and_unknown_positions_keep_the_highlight`: the measured bound, `Unknown`, headings without a position
- `the_active_heading_costs_a_logarithmic_number_of_lookups`: at most 16 lookups over 20,000 headings; a long run without positions gives up within the budget
- `a_hidden_active_heading_lights_its_collapsed_ancestor`: nested collapses and Collapse All, with the real `header_is_hidden`
- `the_outline_scrolls_only_to_bring_the_active_row_into_view`: in view, below, above, clamped at both ends
- `a_reload_keeps_the_active_heading_until_positions_return`: change detection, reload, a reload with fewer headings, another document
- `a_heading_jumped_to_near_the_end_stays_active_until_the_reader_scrolls`: the review's case (without the pin the bottom rule marks the last heading), scrolling away, a jump still waiting for its heading's position, a `#fragment` jump, a reload

Xvfb (`:101`, debug build, isolated XDG dirs), with generated documents
(352-line `medium.md`, 12 chapters × 3 sections and a one-line final section;
`empty.md`; `big.md`): the title marked at the top; the mark following wheel
scrolling and staying on the previous section while the next heading is still
below the line; outline clicks on a chapter, on empty sections and on the
short final section; the outline following a far scroll with one row of
context, and staying where it was scrolled by hand while the document moves
within a section; collapse of the active heading's parent, Collapse All and
Expand All; light mode; Edit mode and back; navigation to another document in
the tab; a live reload; a scrollbar drag deep into `big.md`.

## Future Improvements

- [ ] Build `visible_indices` in one pass (a "hidden below level" marker instead of `header_is_hidden` per heading): 95 ms per frame at 16,654 headings today
- [ ] Renderer: a slice that starts at a heading block should lay out and record its headings where the measurement put them; then the reading line could move back toward 50 pt
- [ ] Renderer: count the trailing padding once when the first slice reaches the end, so jumps to the last heading reach the true bottom
- [ ] Follow the editor in Edit mode (heading line numbers against the top visible line)
- [ ] Mark the whole row width instead of the title's button
