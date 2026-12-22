# Feature: Edit a Block in Place

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-22

## Summary

Step 4 of `docs/EDITING_PLAN.md`: a click on a block in Preview opens its Markdown where it stands. Only its bytes in the file change.

## Features

- [x] Click, F2, and ↑ / ↓ from block to block
- [x] The editor's keys, `/` menu and colours in the block
- [x] The file is written when the block closes, unless it changed on disk or held other unsaved edits
- [x] Undo and redo of edits made in place
- [x] View → Click to Edit, on by default

## Key Discoveries

### The preview keeps the old text while the draft is the document's

`Tab::content` takes every key, so closing, quitting and Ctrl+S need no special case. The preview goes on showing the text from before, with a gap, so a key costs no parse and no layout: about 5 ms a frame in a 2 MB document, as when idle. Closing the block costs the parse (about 0.25 s there).

### A gap instead of a widget in the renderer

The renderer only leaves room and says where. It knows nothing of editors, and all its measuring passes see a block of a given height.

### A plain click leaves an empty text selection

egui's `LabelSelectionState::has_selection` is true after any click on a label. So the press that made the selection decides: one that was dragged or was a double click selected text, and the next click only ends that.

### Text beside a heading

A heading, rule or fence ends by itself; a paragraph does not. Closing parses the block with the next line, before and after the edit: when that line stood apart and no longer does, a blank line is added.

### Nothing below may move

A quote or table is taller than its source. `BlockEdit::slack` is what the text is short of the block as it was drawn, measured by where the next block started before and after. Headings are as large as in the preview. A code block still grows by its two fence lines.

### Undo by position needs the whole text to be the same

Undoing a deleted block replaces "" at an offset, which fits any text. The steps are kept with the hash of the text they fit, and dropped when the text was edited elsewhere.

### A reload skipped for unsaved edits has to be made up for

If the draft is taken back, the tab is clean but shows the file from before. `InPlace::missed_reload` reloads it then; Edit mode gains the same.

## Future Improvements

- [ ] Syntax colours in a code block while it is edited
- [x] Keys taken in the same slow frame as the ↑ or ↓ that leaves a block go to the block it leads to (`hand_over_keys`)
- [ ] A selection across blocks
- [ ] Editing a table by its cells

## Code blocks (added 2026-12-22)

A fenced code block opened as plain dimmed text and two rows taller. `EditorText::layout_block` now lays it out with the preview's own job (`CommonMarkCache::code_job`: colours, font, row height) at the preview's 14 px indent, and its two fence lines take 10 px each, the block's padding above and below the code, so nothing moves. Only a long line wraps, where the preview scrolls. Code over 100 KB is not coloured.
