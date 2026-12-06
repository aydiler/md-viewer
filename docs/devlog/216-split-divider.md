# Feature: Draggable divider in Split mode

**Status:** ✅ Complete
**Branch:** `feature/split-divider`
**Date:** 2026-12-06

## Summary

Split mode (devlog 213) gave the editor and the preview fixed halves of the document area. Writing prose wants a wider editor, checking a table or a diagram a wider preview. The gap between the panes is now a divider: dragging it moves the boundary between 20 % and 80 % of the width, a double-click puts it back in the middle, and the position is remembered across restarts. While it moves, each pane keeps the text at its top, although both rewrap at every step.

## Features

- [x] `MarkdownApp::split_ratio` (the editor's share of the width the gap leaves), default 0.5, clamped to `SPLIT_RATIO_MIN..=SPLIT_RATIO_MAX` (0.2..=0.8), the same for every tab
- [x] Persisted as `PersistedState::split_ratio`; `None` (older state) is the middle, NaN or infinity the middle, out of range clamped (`restored_split_ratio`)
- [x] The whole 16 pt gap is the handle: `Sense::click_and_drag()`, `CursorIcon::ResizeHorizontal` while hovered or dragged, the line drawn in egui's hovered / active stroke (as a sidebar's divider) instead of the dim separator
- [x] Drag puts the divider's middle under the pointer, stopping at 20 % / 80 %; double-click resets to 50 %
- [x] The panes follow the pointer in the same frame, without a frame's lag
- [x] Each pane keeps its text across a width change (the divider, and also a window or sidebar resize in Split mode); the scroll sync keeps its leader
- [x] Dragging the divider into a pane past a stop does not hand that pane the sync's lead
- [x] Registered for MCP as "Split: Divider" (type `splitter`, value the ratio, `0.50`)

## Key Discoveries

### Resolve the drag before the panes, interact after them

egui's own `Panel` resolves a resize from `Context::read_response(resize_id)` at the start of `show` (the response to this frame's input, hit-tested against last frame's widgets), and calls `interact` for the handle only after its contents, so it lies on top of them. The divider does the same: `split_divider_input` takes the read response before `split_pane_rects`, so the panes are laid out at the new ratio in the frame the pointer moved, and `ui.interact` on `split_divider_rect` comes after both panes. Its id is `tab.id.with("split-divider")`, not one from the content frame's ui: the frame's auto id shifts when the "remote images not loaded" bar appears above it, which would drop a drag in progress.

The ratio comes from the pointer's position (`split_ratio_at`), never from its delta: egui may run a pass again within a frame (`request_discard`, which the preview's anchor uses), and the second pass reads the same response. A position gives the same ratio twice, a delta would move the divider twice.

### The viewer releases an anchor set under another width

The preview keeps its place across a width change with a `ScrollAnchor::Source` at its top unit, as a zoom step does (devlog 191). But the renderer keeps an anchor's state (`AnchorState`, with the layout signature it was set under) as long as the caller passes the same anchor value, and releases it when the signature differs. During a drag the width changes nearly every frame, and the anchor that keeps Paragraph 30 is the same value at every step, so from the second step on it would be released and the text would drift. `keep_split_places` therefore forgets the preview's scroll state with `CommonMarkCache::clear_scrollable_with_id(tab.id)` whenever it sets or keeps an anchor: the new width forgets the layout anyway, and the anchor then starts fresh under the new signature. The cost is the parsed events taken again from the cache's stream (one hash of the text), next to the measuring a width change does anyway.

### The editor's top during a placement is not its text

`Tab::editor_frame` places a target by computing an offset that the next frame applies, and in the meantime records `edit_top` at the offset before the placement, in the new galley: another text. A drag that changes the width in two frames in a row would take that as the editor's text and drift. `Tab::edit_placing` keeps the target being placed until a frame without a target shows it, and the editor's text is `pending_edit_target`, else `edit_placing`, else `edit_top` (only when no offset waits).

### Both panes keep their own text; the sync stays out of it

Re-placing only the leader and letting the sync move the follower would leave the follower drifting until the leader settled, then jumping, at every step of a drag. Each pane is placed at its own text instead (they were in sync before the drag), and the sync goes on from there: while a pane settles its top is unknown and nothing moves; if rewrapping moves the leader's top to the start of its row, the follower follows that once.

## Architecture

### New/Modified State

```rust
struct MarkdownApp { split_ratio: f32, .. }          // the editor's share, 0.2..=0.8
struct PersistedState { split_ratio: Option<f32>, .. }
struct Tab {
    split_widths: Option<(f32, f32)>,  // the panes' widths last frame; None until Split draws
    edit_placing: Option<(usize, f32)>, // the editor's target until a frame shows it
    ..
}
```

### New Functions

| Function | Purpose |
|----------|---------|
| `clamped_split_ratio(ratio)` | 0.2..=0.8, the default for NaN / infinity |
| `restored_split_ratio(Option<f32>)` | the saved ratio, sanitized; `None` is 0.5 |
| `split_pane_rects(area, ratio)` | the panes at the ratio of the width the gap leaves (was: halves) |
| `split_ratio_at(area, x)` | the ratio that puts the divider's middle at pointer x |
| `split_divider_rect(editor, preview)` | the gap, the divider's handle |
| `split_divider_input(response, area, &mut ratio)` | drag / double-click on the divider; whether it is dragged |
| `Tab::keep_split_places(editor_width, preview_width)` | on a width change: the editor placed again at its text, the preview anchored at its top unit with a fresh scroll state |

### Frame order in `render_tab_content` (Split mode)

1. `split_divider_input` with `read_response(divider_id)` updates `split_ratio`.
2. `split_pane_rects(content_rect, split_ratio)`; `keep_split_places` with the panes' widths.
3. The lead moves to the pane under the pointer's input, unless the divider is dragged.
4. Editor pass, preview pass (as before).
5. `allocate_rect`, then `ui.interact` on the gap (on top), the cursor, the MCP registration and the line in the divider's stroke; `sync_split_panes`.

`set_view_mode` resets `split_widths` on entering Split, so the first widths are no resize; `sidebar_cap_for(.., split)` is unchanged (it keeps two reading columns for the document whatever the ratio).

## Testing

- `split_panes_halve_the_area_and_find_the_pointer` (now with a ratio, and the divider's rect)
- `split_panes_share_the_area_at_the_dividers_ratio`: 0.2 / 0.5 / 0.8 of 800 pt, the gap kept; 0.05, -3, 0.95, 7, NaN, infinity drawn at the stops or the middle
- `the_divider_follows_the_pointer_between_its_stops`: the divider's middle maps back to its ratio; pointers past the stops, off the area and NaN; an area too narrow to share
- `split_ratio_survives_a_persistence_roundtrip`: round trip, state from before the field (`()`), NaN / infinity / out of range
- `split_preview_keeps_its_text_while_the_divider_moves`: a twin tab shows the narrower pane drifts with nothing kept; with `keep_split_places` the preview shows Paragraph 30 at 640, 300 and 260 pt, across two changes in a row; same widths leave the anchor alone; at the top no anchor
  - The tab first scrolls past the end, which measures the whole document at once. Its first version scrolled to 0 and counted on seven timed passes reaching Paragraph 30: green here, red on both CI runners after the merge with main (reproduced with a 25 % CPU quota on a 2 ms period; see LESSONS).
- `split_editor_keeps_its_text_while_the_divider_moves`: only the editor's width re-places it; a change during a placement re-places the target, not the top read meanwhile; an offset waiting without a target places nothing
- Xvfb (1280×900, debug build, Explorer hidden, outline shown): the preview at Paragraph 11.3 → Split opens both panes there; the hovered divider takes the lighter hovered stroke, the dragged one the white active stroke; dragged left to about 30 % and right past the 80 % stop (the pointer at 1060, the divider stays at the stop), both panes keep Paragraph 11.3 at their top while they rewrap, held and released; the wheel over the preview still moves the editor along (Paragraph 13.1); a double-click puts the divider back in the middle with both panes still at 13.1; Ctrl+Q writes `split_ratio: Some(0.3699422)` to `app.ron`, and after a restart Split opens at that ratio; narrowing the window from 1280 to 1000 in Split keeps both panes at the end of Paragraph 15.2.

A width change keeps the *unit* holding the old top byte at the top: when a paragraph rewraps, the row holding that byte can start a few words earlier, so the reader sees up to one row more of the text above. The editor behaves the same way (`edit_top` is the start of the row at its top).

## Future Improvements

- Keyboard / AccessKit control of the divider (egui's panels take Increment / Decrement on their handle).
- A per-tab ratio, if a document type calls for its own split.
- Sync within a unit and a background re-parse, as in devlog 213.
