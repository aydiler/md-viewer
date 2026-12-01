# Feature: Ctrl+E keeps the text being read; same-named tabs show their folder

**Status:** ✅ Complete
**Branch:** `feature/edit-mode-position`
**Date:** 2026-12-01

## Summary

Two findings of the 2026-12-01 gap review.

1. **Preview↔Edit kept a ratio of the scroll range.** `set_edit_mode`
   carried `scroll_offset / last_content_height` across, so anything short in
   the source and tall on screen moved the target: reading Paragraph 11 below
   eight images opened the editor at Paragraph 32. Now the text at the top of
   the pane stays at the top, both ways.
2. **Same-named tabs were identical.** `Tab::title` is the file name, so
   `api/README.md` and `web/README.md` gave two "README.md" tabs. They now
   read `README.md — api` and `README.md — web` (Zed made the same fix in
   October 2026).

## Key Discoveries

### Preview → Edit

The preview's top unit (`measured_units` at the pane top, the reload anchor's
notion) gives a source byte and how far the pane top is below it. The editor
is drawn with `TextEdit::show` instead of `.ui`, whose `TextEditOutput` has
the galley and where it was placed; `Tab::editor_frame` finds the byte's row
(`pos_from_cursor`) and scrolls there on the next frame through the existing
`pending_edit_offset`. The ratio stays only as the fallback when nothing is
measured.

### Edit → Preview reuses the reload anchor

Each editor frame records the byte at the pane top (`cursor_from_pos`).
Leaving Edit sets a `ReloadAnchor` with `ScrollAnchor::Source` at it: the
renderer measures toward it and places it as after a live reload, which is
already tested for exactly this.

### A blank line at the editor's top belongs to the paragraph above

On the first Xvfb run the preview came back one paragraph high: the editor's
top row was the blank line before Paragraph 39, and that byte lies in
Paragraph 38's unit. The byte is now moved to the text after the blank, with
a negative delta (the text starts below the pane top), which the anchor
supports. The test checks it; without the skip it fails.

### Labels

`tab_labels` adds the fewest trailing folders that tell same-named files
apart (`PLAN.md — x/a` beside `PLAN.md — y/a`). One file in two tabs, and
standard input, keep the bare title. The MCP name stays `Tab: <title>`.

## Testing

- `edit_mode_opens_at_the_text_being_read_and_returns_to_it`: the target is
  the top unit, not a ratio; the editor's top row opens Paragraph 11 at the
  same distance; a blank line at the top anchors the next paragraph; back in
  Preview Paragraph 11 is at the top within 1 pt.
- `bytes_and_characters_map_both_ways` (Hebrew, a byte inside a character).
- `same_named_tabs_show_their_folder`.
- Mutants, each fails a test: ratio only; delta sign flipped; no folder;
  no blank-line skip.
- Xvfb: images document (11 → 11 → 11), table + mermaid document
  (39 → 39 → 39), two README tabs with the hover path.

## Future Improvements

- The image lightbox has no ←/→ between a document's images (gap review
  item 3).
