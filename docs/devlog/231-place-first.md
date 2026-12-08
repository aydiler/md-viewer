# Feature: Show the reader's place before the measurement reaches it

**Status:** 🚧 In Progress
**Branch:** `perf/place-first`
**Date:** 2026-12-08
**Lines Changed:** (at completion)

## Summary

The first Preview→Split on a 3 MB document showed the preview's top for 7 s before the reader's place appeared. The narrower pane needs a new layout, and the viewer showed a place only once everything above it was measured: about 84 frames of 32 ms measuring each. The same wait hit every scroll anchor into an unmeasured part of a long document: End on a fresh document, session restore, Back/Forward to another document, bookmarks, zoom, Fold All, and the Split sync when the editor jumps far.

The viewer now lays the anchor's place out first, in a layout of its own (the *place layout*) at an estimated position, and shows it within a frame. The measurement from the top goes on in the background. When it reaches the place, the view moves into the measured coordinates with the same text in the same spot on screen; only the scrollbar thumb jumps.

Second of two steps; devlog 230 kept the measured layouts across mode switches.

## Features

- [x] Recording routed to the layout being laid out (main or place)
- [x] Index of top-level block starts
- [x] Place layout made, painted and placed for a far anchor
- [x] Leaving the place when the measurement arrives
- [x] The reader scrolling in the place (down, up, explicit offsets, moving down)
- [x] Readers the app uses; outline highlight in the place
- [ ] Tests, mutants, measurements

## Key Discoveries

- **The place is kept apart from the measured layout.** Every reader of the measured layout assumes one sorted run of split points from y 0 to the frontier: `block_at`, `measured_blocks`, the slice selection, `active_heading`, and "a heading with a position is measured". A place spliced into that run would break all of them. So the place is a second `ScrollableCache` (`PlaceLayout::layout`) beside the main one, and the main layout stays exactly as before.
- **A slice and a resumed measurement start differently.** A viewport slice starts at a split point's `end.y` with the row height `body_row_height` (0 before a heading that is not the first block) and clears the first-block flag after its first event. A resumed measurement starts on the frontier's own row (`row_top`) with row height 0 and grows the row with `expand_to_include_y`. A place starts at a split point that has no frontier, so its first chunk is laid out with the slice's rules (`measure_place`), and only later chunks resume from the place's own frontier.
- **The pixel phase must match.** A layout placed at a y that is not on the physical pixel grid rounds its rows differently from the measured layout, and the text jumps by a pixel when the view leaves the place. Every origin and shift is rounded with `on_pixel_grid` (`round(y × ppp) / ppp`).
- **A move must fit the extent of the pass that asks for it.** egui springs an offset past the previous frame's `max_offset` back, so a pending move into the place, or out of it, would bounce. The pass that sets a move reports at least `viewport.max.y + by` as its extent.
- **The anchor decision has to come before the catch-up.** After a resize, the offset egui kept is in the old layout's coordinates. The synchronous catch-up measured the new layout down to it before the anchor could make a place, which is the very wait this removes. The anchor now decides first. While a place is made but not yet entered (its move pending), the catch-up is skipped.
- **Explicit offsets need a rule.** While the place shows, the app's keys scroll relative to `scroll_offset`, in the place's coordinates. Its jumps (headings, search, changes, footnotes, Home) take positions from the measured layout, which never measures past `origin_y − 3 screens` before the two align. So an offset at or past `origin_y − 2 screens` is the place's, and a lower one leaves the place. A jump of more than two screens upward from inside the place is therefore taken as a measured-layout offset, by design.
- **A shared `egui::Context` in tests leaks scroll state.** A one-shot reference render in the same Context left its offset in the ScrollArea state under the same id. The progressive viewer's catch-up then measured down to it, and no place was ever made. Each viewer under test, and each reference render, gets its own Context.
- **A frame's passes share their input.** egui runs a discarded pass again on the same input, so a caller that passes `pending_scroll_offset` from that frame's events gives it on every pass. When the first pass applied a move of the place's coordinates (a move down of 1589 pt), the second pass read the same offset in the moved coordinates, and the exit it then applied landed the text 43 pt off. `ScrollableCache::place_shift` records the shift this frame's passes made (by `cumulative_frame_nr`), and an offset is translated by it first. md-viewer takes its offsets once a frame, so only other callers and the renderer's tests hit this.
- **A parked layout keeps its place.** At first parking (devlog 230) dropped the place, on the idea that the anchor would lay it out again. But the pane's ScrollArea keeps its offset in the place's coordinates, and the anchor comes back only on the third frame (`keep_split_places`). In between, the restored layout read that offset as its own: about 3.3 M points past its frontier, which the catch-up measured to at once. The second Preview→Split took 1.65 s on its first frame (main: 0.59 s) and showed the wrong text for two frames. The place now goes with its layout. Everything that invalidates the layout (`forget_layout`, `keep_layout_before`, a full render, the past-extent rule) still drops it, so it only comes back under the signature and text it was laid out for.
- **Place passes record no heading positions or search hits.** The app treats a heading position as "measured from the top" (`resolve_header_jump`, `active_heading`) and a search hit's y the same way. Those stay main-only, so jumps wait for the measurement as before. The outline highlight goes by source while the place shows (`active_heading_by_source`).

## Architecture

**Renderer state** (`egui_commonmark_backend/src/pulldown.rs`):
- `ScrollableCache::place: Option<Box<PlaceLayout>>`: while it is `Some`, the view's offset is in the place's coordinates.
- `PlaceLayout` holds:
  - `layout: ScrollableCache`: split points, frontiers, block rows, resumes and the events `Arc`;
  - `start_index` / `start_src`: a top-level block start;
  - `origin_y`: its estimated content y;
  - `pending: Option<PlaceMove>`: the next pass's move;
  - `entered` / `aligned`.
- `PlaceMove { by, exit, aligns }`: the shift for the next pass to apply; `exit` leaves the place.
- `ScrollableCache::shift(by)` moves a layout.
- `view_layout()` gives the place's layout while one shows. `measured_blocks` / `measured_units` read it, so `preview_top`, `reading_place`, `middle_unit` and the reload anchor go by the place's text.
- `top_level_starts()` is a lazy index of depth-0 block starts, kept with the events. A valid start is not inside `details_closed`, not a bare closer, and not the first event.
- `starts_at_first_split`: a place has nothing before its first split point (`block_at`, `measured_blocks`).
- `forget_layout`, `keep_layout_before`, a full render and the past-extent rule drop the place. A parked layout keeps it (`ParkedLayout`), with the offset its pane's ScrollArea keeps.

**Recording** (`egui_commonmark/src/parsers/pulldown.rs`, step a): `layout_cache(cache, id, place)` routes everything a pass records (split points, frontiers, block rows, resumes) to the layout being laid out. The renderer's `place_pass` flag also blocks heading and active-search recording.

**Making a place** (`make_place` → `PlaceDecision`):
- Only for an anchor (`Source`, or `End` = the text's end) that the measured layout has not reached after this pass's budget.
- `own` is the last valid start at or before the anchor. If it leads the anchor by more than `PLACE_MAX_LEAD_SCREENS` (8) screens of bytes, there is no place: the anchor waits, as before.
- The start is picked about `above` (one screen plus `−delta`, or two screens for End) before the anchor, by the measured part's points per shown byte, no further back than four screens before `own`.
- If the measured part is within `PLACE_MIN_GAP_SCREENS` (4) screens, it measures on instead (`MeasureMain`).
- Otherwise `origin_y = frontier.y + gap`, on the pixel grid. `measure_place` lays the place out to two screens past the anchor's unit, and the anchor takes its target from the place (`anchor_target_in`) like any other.

**Each pass in a place:**
- **Painting.** The slice comes from the place's split points, in the same `viewport_slice` scope, so widget ids survive the exit.
- **Measuring.** The place catches up below its frontier. `extend_place_up` lays out an earlier start's blocks in a scratch place (at most 4 steps of 3 screens a pass) while the place's top is less than two screens above the view, shifts them to end at `origin_y` and prepends them. Near the measured part it measures that part on to the view instead (`measure_main_to_view`).
- **The measured layout behind it** measures toward the view's top unit, stopping `PLACE_CLEARANCE_SCREENS` (3) screens above the place (`MeasureStop::below`).
- **Steering.** `steer_place` decides the next pass's move:
  1. **exit:** when the measured layout covers the view's top unit and three screens past it, the offset moves by `main_top − place_top` and the place goes;
  2. **align:** at the first split point the two layouts share, the place shifts onto the measured coordinates;
  3. **down:** when the measurement reaches the clearance short of the place's start, the place shifts down to a new estimate.

  The pass that applies a move translates the stored or pending offset by `by`.
- **Extent.** The extent comes from the layout the view is in, at least `viewport.max.y + by` while a move is pending.

**App** (`src/main.rs`):
- `update_active_header` calls `active_heading_by_source` while `shows_place_ahead`: the last outline heading at or before the source of the unit on the reading line, skipping headings that `closed_range_at` reports hidden.
- `reading_line` is shared with `active_heading`.

## Testing Notes

- Renderer: `tests/place_first.rs` (13 tests; `View::pane` gives a viewer its own ScrollArea state, as Preview's column and Split's pane have); `reload_anchor.rs`'s far-anchor test renamed to "placed at once". App: `entering_split_shows_the_place_at_once`, `the_outline_follows_a_place_shown_ahead_of_the_measurement`, `a_back_step_taken_in_the_place_returns_there`, `in_the_place_the_active_heading_goes_by_source`.
- All green: app suite (412), renderer in default features, with the app's features, and on the vendored epaint; clippy and fmt for both manifests.
- Hand mutants: all 13 are killed. The list: no place; place headings recorded; no y limit on main; exit without keeping the text; view extent from main; offset classification inverted; no upward extension; hidden ranges allowed as starts; past-extent rule skipped in a place; an offset repeated in a later pass not shifted; app outline by position in the place; app closed bodies ignored; parking drops the place (the code before the fix, on which `a_place_comes_back_with_its_layout` failed). Two of them first survived, and the tests that now catch them found a real bug (see Key Discoveries, "a frame's passes share their input"):
  - "no y limit on main": `assert_clear_of_the_place` now checks every frame of the move-down and scroll-up tests;
  - "exit without keeping the text": in the normal flow the place aligns before it exits, so the exit moves by 0. `scrolling_up_into_the_measurement_keeps_the_text_in_place` leaves through `measure_main_to_view`, where it does not.

## Future Improvements

- [ ] Outline, find-bar, F7 and footnote jumps as anchors, so they use the place too.
- [ ] A scrollbar drag far past the measured part making a place instead of the synchronous catch-up.
- [ ] The editor's own first layout of 3 MB (1.1 s) on every Edit/Split entry.
