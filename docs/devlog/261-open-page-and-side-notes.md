# Feature: A page without a box, footnotes beside the text

> The comments described here are no longer part of this version (devlog 269). What they shared with the footnotes beside the text is.

**Status:** ✅ Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The page was a rectangle between two panels. Now the whole window is one ground, only the text has a shape, and what needs more room than the text takes it. Footnotes stand beside the line that refers to them, since a source is read when it is next to the sentence and rarely when it is at the end of the document.

## Features

- [x] Settings → Appearance → Page: Open (the default) or Framed, as before; in the command search too
- [x] Side lists without panels of their own, their text quieter, the current row bold and not filled
- [x] First-level headings up to a quarter larger where the text has its normal width, never so large that the title needs a second row
- [x] Pictures, diagrams and tables wider than the text reach up to 128 points past it on both sides
- [x] With notes beside the text, tables and diagrams reach over the notes' column and the notes make way; pictures keep to the text there
- [x] Footnotes beside the text, with their links; Settings → Text turns it off
- [x] Pointing at a note marks its reference and draws a line from it, and the other way round; a click on its number goes to the footnote at the end
- [x] Words in table cells are not cut in two while there is room

## Key Discoveries

### Footnotes are known only after the first pass

The renderer's parse finds them, but the room beside the text is made before the pass. `Comments::footnotes_changed` sees that a text's first pass found some where there were none (or the reverse) and discards that pass, so the text is never shown jumping.

### `cursor_from_pos` gives a gap, not a character

On the right half of a character it gives the gap after it. A one-digit label missed half of its clicks. Step back when the cursor's place is right of the pointer.

### Bars beside the text ran through wide blocks

Change and comment bars stand left of the column, which is inside a wide block. The renderer notes where those are (`note_wide_block`), and `bar_right` puts the bar beside them.

### A table may cut a word although there is room

Only the header's words and short code set a column's least width, so the height optimizer cut "Saddle" to save a row elsewhere. `with_whole_words` raises the least widths to the longest word (up to 20 characters) where all fit, else in as many columns as have room, and never makes a table scroll for it. The word widths come from the characters' advances, so nothing is shaped. Not in HTML tables.

### Wide blocks and notes want the same room

The first version kept tables to the text while notes stood beside it. A reviewer who had not built it found tables and diagrams worse than before. They now take the room and the notes move, except for pictures: one below a paragraph pushed the note of its last line 250 points down, and a picture is legible at the text's width and opens larger on a click.

## Architecture

| What | Where |
|----------|---------|
| `Palette::open`, `palette(look, dark, framed)`, `row_fill` | `theme.rs`: the same palette with the panels in the page's colour |
| `has_sheet`, `has_panel_lines`, `framed_page` | `main.rs` |
| `CommonMarkViewer::wide`, `title_scale` | both in the layout signature; `wide_here` allows only what starts a row of the page, not of a list or quote |
| `wide_room`, `Tab::wide`, `Beside::past_text` | how far they may reach left and right; 0 for a framed page, Edit and Split; with notes beside the text only to the right, over their column |
| `ScrollableCache::wide_blocks`, `wide_block_places` | where the measured wide blocks are, kept and dropped like `block_rows` |
| `clear_of` | moves the stacked notes off those: above one where that is nearer and free, else below |
| `Tab::title_scale` | the title's size that still fits on one row |
| `SideNotes`, `SideNote` | `side_notes.rs`: the list from `FootnoteIndex`, drawing and clicks |
| `Note` | `comments.rs`: comment, footnote or box in the one stack of `show_notes` |
| `set_footnotes_beside`, `take_hovered_footnote` | renderer: no tooltip for those references, and the marked one |

Comments and footnotes share the column; if both do not fit in the document's height, the footnotes stay at the end only. A repeated footnote stands at its first reference. The notes are not a stop for Tab: the footnote at the end is.

## Testing Notes

`tests/wide_blocks.rs`, `footnotes_beside_the_text`, `side_notes::tests`; four new screens in the UI check. `visual-regression.sh` took the fold arrow of the larger title for shifted content; it now ignores an edge only one sampled row has.

## Future Improvements

- [ ] A rule or heading above the footnotes at the end: after a list they read as one more
- [ ] The same for `<img>` with a width and for HTML tables
