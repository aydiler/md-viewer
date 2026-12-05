# Feature: Split mode (editor beside the live preview)

**Status:** ✅ Complete
**Branch:** `feature/split-edit`
**Date:** 2026-12-05

## Summary

A tab was either Preview or Edit: checking how an edit renders meant switching back and forth. Split mode shows the editor on the left and the live preview on the right of the document area. The preview parses each edit, and the two panes scroll together: the pane the reader last scrolled or pointed at leads, and the other keeps the same text at its top, through the same mechanisms Preview↔Edit already used to keep the place (devlog 175).

## Features

- [x] `enum ViewMode { Preview, Edit, Split }` on `Tab`, with `is_editing()` (Edit or Split) and `shows_preview()` (Preview or Split)
- [x] Entry: a "Split" button after Preview / Edit in the tab bar, View → Split Editor, Ctrl+Alt+E (free: Ctrl+E matched any Alt state before, and now requires no Alt)
- [x] Standard input refuses Split as it refuses Edit
- [x] The preview follows edits (`content_version` bump per edit); the outline, title, link hooks, `<details>` spans, word count and the find bar's matches follow the edited text, parsed again at most every 0.3 s
- [x] Scroll sync led by the pane last scrolled / pointed at, with hysteresis so the panes never feed back
- [x] Sidebar caps leave room for two reading columns in Split
- [x] With unsaved edits, a preview link to another document opens in a new tab (the tab keeps the edits)
- [x] Widgets registered for MCP: "View Mode: Preview|Edit|Split" (value active/inactive), "Menu: View → Split Editor" (on/off)

## Decisions for each former `is_editing` use

| Use | Now | Why |
|---|---|---|
| `has_unseen_changes` (tab-bar dot) | `shows_preview()` | the marks are painted by the preview |
| `zoom_anchor` | `!shows_preview()` → none | in Split the preview keeps its middle unit across a zoom |
| `reload_anchor_for` | `!shows_preview()` → none | a clean Split tab reloaded by the watcher keeps the preview's place |
| `load_file` (back to stdin) | `view_mode = Preview` | stdin is read-only |
| `jump_to_change`, `jump_to_source`, `current_change` | `!shows_preview()` → refuse | jumps move the preview |
| `fold_all`, `jump_to_adjacent_header`, `reading_place` | `!shows_preview()` | preview positions |
| Outline active-row highlight | `shows_preview()` | preview positions |
| `reload_tabs_showing` dirty skip | `is_editing()` | a dirty buffer is never overwritten, Split included |
| Ctrl+E toggle | `toggled_view_mode(mode, Edit)` | Edit ↔ Preview; from Split to Edit |
| Ctrl+S save | `is_editing()` | Split can save |
| End key anchor | `shows_preview()` | the End anchor is the preview's |
| Navigate → Next/Previous Change, Next/Previous Heading enabled | `shows_preview()` | they move the preview |
| View → Edit Mode | checked when `view_mode == Edit`, toggles Edit | with a Split Editor entry beside it |
| Change count beside LIVE | `shows_preview()` | |
| `tab_bar_visible` | `is_editing()` | the bar carries the mode buttons and the unsaved dot in Split too |
| Tab-bar segmented toggle | `view_mode == mode` per button | three buttons |
| Tests (stdin, zoom) | `is_editing()` / `view_mode = …` | |

Not changed but checked: the preview-only code after the passes (`settle_change_jump`, search and heading jumps) already keys on `scroll_output.is_some()`, which Split provides.

## Key Discoveries

- **A pane's ScrollArea state belongs to its parent ui's id.** egui's `ScrollArea::id_salt` is combined with the ui id, so the editor laid out in a Split child has another scroll state than the one in Edit mode. Edit↔Split therefore re-places the editor at its own `edit_top` (`pending_edit_target`), and every switch clears the preview's scrollable cache, as before, so the anchors start from a fresh layout. Preview and Edit modes still draw on the frame's ui as before, so they behave exactly as they did.
- **The sync needs three states, not two.** A plain "last top" per pane is not enough: a pane the sync moved reports a new top a frame or two later, and if the pointer reaches it meanwhile it would push its "change" back. `Synced::Moving` (recorded for the follower while its top is unknown: a pending editor placement, or a preview anchor `Measuring` / with a pending move) is absorbed silently; `Synced::Never` (Split entry, an edit's `resync`) always fires. The follower's top is recorded every frame, so only the reader's moves of the leader count.
- **Hover alone must not move the lead.** A pointer resting on the editor while the find bar or an outline click moves the preview would hand the lead back every frame. The lead moves to the pane under the pointer only on input (pointer motion, a scroll delta, a press); preview requests (`preview_scroll_requested`: an offset, a heading, find or change jump) give it to the preview, an edit to the editor.
- **Find-bar ranges must not outlive an edit.** The renderer slices text events at the search ranges; after an edit they belong to the older text. `split_edited` clears the tab's matches, and the next re-parse rebuilds them for the open query and clamps the active index.
- **The keyboard scroll keys** (arrows, Page Up/Down) are not gated on a focused text field; in Edit mode they only set an unused `pending_scroll_offset`, but in Split they would scroll the preview while moving the editor's cursor. They are dropped in Split while a text field has focus.

## Architecture

- `ViewMode`, `toggled_view_mode`, `SplitPane`, `Synced`, `SplitSync` (`step`, `resync`), `split_sync(leader, top_byte, last_synced) -> Option<SplitPane>`, `split_pane_rects`, `split_pane_at`, `SPLIT_PANE_GAP`, `leaves_document`, `sidebar_cap_for(window, shown, split)`.
- `Tab`: `view_mode`, `split_sync`, `split_parsed_at`; `is_editing()`, `shows_preview()`, `set_view_mode()` (`set_edit_mode(bool)` kept as a test-only wrapper; `sidebar_cap` likewise wraps `sidebar_cap_for` for its tests), `preview_top()` (the computation entering Edit already did), `sync_split_panes(editor_settled)`, `split_edited()`, `preview_scroll_requested()`, `refresh_split_parse(now)`.
- `render_tab_content`: one block per pane, each in a child ui in Split (the frame's ui otherwise), then the divider, `allocate_rect` and the sync.

## Testing

- `view_modes_say_what_they_show_and_toggle_back_to_preview`
- `split_sync_moves_the_follower_only_for_the_leaders_own_moves`
- `split_panes_halve_the_area_and_find_the_pointer`
- `split_mode_keeps_the_sidebars_from_squeezing_both_panes`
- `split_mode_opens_at_the_text_being_read_and_the_preview_follows_the_editor` (Preview→Split keeps the place like Preview→Edit; the preview follows the editor; the editor follows the preview; Edit↔Split; Split→Preview)
- `split_mode_parses_edits_for_the_outline_and_the_preview`
- `standard_input_has_no_split_mode`, `a_link_leaves_the_document_unless_it_names_a_place_in_it`
- Xvfb (1280×900, debug build): preview scrolled to Section 10 → Split opens both panes at Paragraph 10; wheel in the editor → the preview follows (Section 22); wheel in the preview → the editor follows to the end; typing a heading updates the preview, the outline and the word count at once, with the unsaved dot; an outline click moves both panes to Section 5; Ctrl+S saves, Ctrl+Alt+E returns to Preview at Section 5; View menu shows Edit Mode / Split Editor.

## Future Improvements

- A draggable divider between the panes (fixed halves for now).
- Sync within a unit (a tall image or table scrolled inside) by interpolating between unit tops.
- Re-parsing on a background thread for very large documents (the 0.3 s throttle matches the word count's).
