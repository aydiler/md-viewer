# Perf: a mode switch keeps the measured preview layout

**Status:** ✅ Complete
**Branch:** `perf/keep-layouts`
**Date:** 2026-12-08
**Lines Changed:** renderer backend `misc.rs` +75 −3, `pulldown.rs` +23; renderer `parsers/pulldown.rs` +18 −1; app `src/main.rs` +11 −5; tests +723 −13 (`prefix_reuse.rs`, `src/main.rs`); docs

## Summary

On a 3 MB document every switch between Preview, Edit and Split showed the document's top for seconds before the preview reached the reader's place. `Tab::set_view_mode` called `CommonMarkCache::clear_scrollable()` on every switch, which threw away the measured layout even when the preview's width did not change. Split's preview pane is narrower than the Preview column, so each toggle measured the whole document again, both ways.

On Xvfb (main 8a0a66e, at the end of the 3 MB document), Preview→Split took 1.1 s for the editor's first frame. After that the preview showed the top until +7 s: about 2.7 s of layout work spread over 69 ms frames, 32 ms of each spent measuring.

The renderer now keeps one layout aside per viewer: the app asks for it at a mode switch, and the renderer takes it back when a pass has its layout signature again. Every switch after the first is then instant. The first Split entry still measures the narrower pane; a later change (PR 2) is to lay out the reader's place first.

## Features

- [x] `ScrollableCache::parked` / `park_on_resize`, `CommonMarkCache::park_layout_on_resize`, `reset_scroll_anchor`, `restore_or_park_layout`
- [x] `show_scrollable` restores or parks before it takes a new text, and keeps the whole layout for a new version of the same stream
- [x] `link_hooks_changed` reaches the parked layout
- [x] `Tab::set_view_mode` and `Tab::keep_split_places` keep the layout
- [x] Renderer tests (`prefix_reuse.rs`), app tests, hand mutants
- [x] Timing before / after (whole-app test, Xvfb round trip)
- [x] Docs: ARCHITECTURE, CHANGELOGs

## Key Discoveries

- **The version bump made the same text new.** `set_view_mode` bumps `content_version` (in Edit the editor changes `content` without bumping it), so the renderer took the cached stream as a new text. Devlog 228's prefix reuse then kept the layout only up to the last split point and measured the tail again: at the end of a 3 MB document that is the reader's place. When the new version brings the very stream the layout was measured on (`Arc::ptr_eq`, which `parsed_events` returns for an unchanged text) and no link hook changed since, the viewer now takes the version and keeps the whole layout.
- **The anchor a switch gives can equal the one the viewer holds.** In Split the sync anchors the preview at the editor's top (`ScrollAnchor::Source` at `edit_top`), and Split→Preview anchors the Preview column at the same `edit_top`: the same value. The viewer re-creates its anchor state only for a different anchor, so it kept the one set under the Split pane's width, and the signature check released it at the Preview width; the column stayed at its offset. `reset_scroll_anchor` at every switch makes the anchor a fresh one under the new width. `keep_split_places` had the same need when the preview keeps its anchor across a width change: `clear_scrollable_with_id` used to drop the anchor state with the layout.
- **A layout is kept aside only when the app asks.** A window resize, a sidebar toggle, a divider drag and zoom forget the layout as before. Keeping theirs too would evict the Preview column's layout at the first divider drag in Split, and fill memory with layouts of widths that never come back. The request lasts one pass (`park_on_resize` is taken by the next pass), so a switch that keeps the width (Preview→Edit→Preview) does not make a later resize keep its layout.
- **What travels with a layout.** Heading positions are keyed by source start, not by width, so they are kept with the layout and come back with it (`ParkedLayout::header_positions`). The active find-bar match's position is forgotten at a swap. The anchor state stays with the viewer: a resize that happens to bring back a kept layout releases an anchor as any resize does. Link hooks registered while a layout is kept aside go to its `changed_hooks` too, so devlog 228 keeps no layout from a mention of one when it comes back.
- **Fixtures that wrap alike hide released anchors.** Two mutants survived the first round because their tests' widths wrapped the paragraphs into the same number of rows: Paragraph 100 sat at 4,554 pt at 640 and at 360, Paragraph 30 at the same y at 300 and at 260. An anchor released by a switch left the offset where the place happened to be anyway. The Split round trip now uses 300 against 640 and asserts that the place is more than a screen lower in the narrow layout, and the divider test drags back out to 640.

## Architecture

Renderer (`crates/egui_commonmark`):

- `ScrollableCache` (backend `pulldown.rs`): `parked: Option<Box<ParkedLayout>>`, `park_on_resize: bool`, `has_measured_layout()`. `ParkedLayout { layout: ScrollableCache, header_positions }`.
- `CommonMarkCache` (backend `misc.rs`):
  - `park_layout_on_resize(source_id)`: the app's request, for the viewer's next pass.
  - `reset_scroll_anchor(source_id)`: drops the anchor state and keeps the layouts.
  - `restore_or_park_layout(source_id, layout_signature) -> bool`: run when the pass's signature differs from the layout's. A kept layout of that signature is swapped back, and the one in use is kept aside in its place; with the request set and a measured layout in use, that layout is kept aside and the viewer starts empty. The anchor state stays with the viewer. Returns whether it swapped or kept.
  - `link_hooks_changed`: the kept layout's `changed_hooks` get the destinations too.
- `show_scrollable` (`parsers/pulldown.rs`): calls `restore_or_park_layout` right after the layout signature, before the text is judged, and `forget_active_search_y` when it returns true. A layout of an older text then goes through the new-text path and keeps what is before the first change (devlog 228). The same-stream shortcut sits at the start of the new-text block. The signature, revision and `<details>` digest checks below are unchanged: a kept layout whose revision or folds changed meanwhile is forgotten there.
- `clear_scrollable` and `clear_scrollable_with_id` drop the kept layout with the rest of the entry.

App (`src/main.rs`):

- `Tab::set_view_mode`: `reset_scroll_anchor` and `park_layout_on_resize` instead of `clear_scrollable`.
- `Tab::keep_split_places`: `reset_scroll_anchor` instead of `clear_scrollable_with_id`; the viewer forgets a layout of another rounded width itself, so a sub-pixel width change keeps the layout, and a divider drag keeps the Preview column's.

| Switch | What the viewer does |
|---|---|
| Preview→Split, the first time | keeps the Preview layout aside, measures the Split pane's width |
| Split→Preview | swaps the Preview layout back; the Split one is kept aside |
| Preview→Split again | swaps the Split layout back |
| an edit in Split, then →Preview | the Preview layout comes back with the older text and keeps what is above the first edit (devlog 228) |
| Preview→Edit→Preview | the same width: nothing is kept aside; the same stream keeps the whole layout |
| a divider drag or window resize in Split | forgets the Split layout as before; the Preview one stays kept aside |

## Testing Notes

Renderer, `tests/prefix_reuse.rs` (`View` gained `version` and `anchor`; `switch_to` asks to keep the layout and renders at a width):

- `a_layout_kept_for_a_view_switch_comes_back_whole`: no frontier on the first pass back, the same geometry.
- `a_resize_without_a_view_switch_forgets_as_before`: a third width is measured anew, the kept layout outlives it, the forgotten one is not kept.
- `a_kept_layout_of_an_older_text_keeps_what_is_above_the_change`.
- `a_kept_layout_is_forgotten_after_a_layout_revision_or_fold_change`.
- `a_hook_registered_while_a_layout_is_kept_limits_its_reuse`.
- `a_new_version_of_the_same_text_keeps_the_whole_layout`.
- `a_switch_that_keeps_the_width_parks_nothing_on_a_later_resize`.
- `a_kept_layout_lets_a_scroll_anchor_go_at_a_resize_as_before`: kept or measured anew, the anchor is released.
- `a_kept_layout_forgets_the_active_match_position_of_the_other`.

App, `src/main.rs` (`measured_tab_reading`, `scroll_preview_to`, `preview_measured_whole`, `editor_galley`, `place_editor`):

- `leaving_edit_mode_keeps_the_measured_preview`.
- `each_preview_width_keeps_its_layout_across_split_mode`: Preview, Split, Preview, Split, Preview, each measured on its first pass and at Paragraph 400; then the editor scrolled to Paragraph 100 in Split, and Preview shows Paragraph 100.
- `a_divider_drag_keeps_the_preview_layout_kept_for_preview`: a sub-pixel width keeps the Split layout, a drag measures anew, Preview comes back measured.
- `split_preview_keeps_its_text_while_the_divider_moves` (devlog 216) drags back out to 640 while the anchor holds.
- `mode_switch_cost_on_a_large_document` (ignored): the timing below.

Hand mutants (renderer `prefix_reuse` and the app's Split and Edit tests):

| Mutant | Result |
|---|---|
| no swap | killed (6 tests) |
| no keeping aside | killed (6 tests) |
| the request not taken by the next pass | killed by `a_switch_that_keeps_the_width_parks_nothing_on_a_later_resize` (added for it) |
| heading positions not swapped back | killed (3 tests) |
| heading positions cloned, not taken | survives: equivalent, the new-text path clears the viewer's positions in the same pass |
| hooks not passed to the kept layout | killed (1 test) |
| anchor state not kept with the viewer | killed by `a_kept_layout_lets_a_scroll_anchor_go_at_a_resize_as_before` (added for it) |
| active match position kept | killed by `a_kept_layout_forgets_the_active_match_position_of_the_other` (added for it) |
| no same-stream shortcut | killed (4 tests) |
| same stream despite a changed hook | killed (1 test) |
| app: no request at a switch | killed (2 tests) |
| app: no anchor reset at a switch | killed by `each_preview_width_keeps_its_layout_across_split_mode` once its widths wrap differently |
| app: divider drag clears the layout | killed (1 test) |
| app: divider drag keeps the anchor state | killed by `split_preview_keeps_its_text_while_the_divider_moves` once it drags back to 640 |

Timing (`mode_switch_cost_on_a_large_document`, `--profile release-dev`, the whole app in a 1200 × 800 window, a 3 MB `large_document` read at 80 % of its height, median of 5; main 8a0a66e with the test copied in, run back to back at load 6):

| Switch | main | branch |
|---|---|---|
| Preview→Split, the first time | 2.58 s, 49 frames (first 705 ms) | 2.63 s, 50 frames (first 721 ms) |
| Split→Preview | 1,715 ms, one frame | 36 ms, one frame |
| Preview→Split again | 2,485 ms, one frame | 755 ms, one frame |
| Split→Edit | 754 ms, 2 frames | 761 ms, 2 frames |
| Edit→Preview | 1,700 ms, one frame | 38 ms, one frame |

A switch is done when the pane it opens has the reader's place at its top. On main a return to Preview and the second Split entry are one frame of 1.7–2.5 s, the window frozen meanwhile. The 0.7 s left on the branch for Split and Edit is the editor laying its 3 MB text out (see Future Improvements).

Real app on Xvfb (release builds: main 8a0a66e and the branch; a 1600 × 900 window, a copy of the settings, `MDV_DIAG_SPLIT` timestamps per preview pass, screenshots 1, 2 and 4 s after each key). End, then Ctrl+Alt+E, Ctrl+Alt+E, Ctrl+Alt+E, Ctrl+E, Ctrl+E. Time from the key to the first preview pass that shows the end of the document:

| Step | main (load 5.5) | branch (load 3) |
|---|---|---|
| Preview→Split, the first time | 8.49 s; the top shown from 1.30 s | 7.03 s; the top shown from 1.22 s |
| Split→Preview | 3.10 s, the window frozen on Split | 0.06 s |
| Preview→Split again | 4.39 s, frozen on Preview | 1.26 s, the editor's first frame |
| Split→Edit | no preview | no preview |
| Edit→Preview | 3.09 s, frozen on Edit | 0.07 s |

Every branch screenshot after a switch shows Section 8273, where the reader was. The first Split entry shows the top on both builds until the narrow pane is measured (PR 2).

Checks:
- the renderer's tests in default features, with the app's features and on the vendored epaint;
- the app's tests (408 + 3; the test inventory compared with main: nothing lost, 4 added);
- clippy `--all-targets -D warnings` for the app, and CI's renderer clippy (no warning in a changed line);
- fmt for both manifests.

Guards on Xvfb, one at a time, all PASS:
- scroll-regression: bottom reached at frame 56 of 150;
- visual-regression;
- typing-regression on a release build: every key saved 0.13–0.26 s after the last one.

## Future Improvements

- Lay out the reader's place first (PR 2), so the first Split entry is fast too.
- The editor lays the whole 3 MB text out (1.1 s) on every entry into Edit or Split: egui's galley cache drops a galley one frame after it is last used.
