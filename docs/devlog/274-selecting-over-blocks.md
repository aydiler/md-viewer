# 274: Selecting over blocks, whole table rows, the `/` menu in low windows

**Status:** done
**Branch:** feature/visual-redesign
**Date:** 2026-12-24

Three flaws of editing on the page (devlog 272).

## Selecting over blocks

- [x] In Edit a drag over the page selects text over any number of blocks, also out of an open block, and scrolls at the pane's edges. Shift+click and Shift+↑ / ↓ extend it, Ctrl+A takes the open block and then the document.
- [x] Delete, Backspace, Cut, typing, Enter and Paste change what is selected; Copy gives Markdown. One Ctrl+Z takes a change back, also right after it with the block still open.
- [x] Ctrl+B and its like work on a selection within one block, and do nothing over several.
- [x] Preview keeps egui's own selection (until devlog 276).

### How

The selection is a range of the document's bytes (`PageSelection`), not of what is on screen, so it holds while the page scrolls.

- Renderer: `CommonMarkViewer::text_places(true)` makes a pass note every row of text it draws and the source bytes behind its letters (`text_places.rs`, `TextRow`). `source_at(rows, pos)` is the byte under the pointer, `TextRow::marked(range)` where a range is on screen. `CommonMarkCache::with_events` gives the parsed events of the blocks a range touches.
- `page_select.rs`: `Shape` holds what a selection has to know of those blocks: running text (`Stretch`), pairs of signs (`Marked`), what is taken whole. `Shape::taken` widens a range, `removal` gives the `Change`, `copied` the Markdown for the clipboard. All three are functions of text and range.
- `Tab::page_selection_keys` runs before the app's shortcuts, or Space would scroll and Ctrl+B set a bookmark. `Tab::page_select_pass` follows the mouse and paints.

### Rules of a removal

- Signs cut in half are closed or opened again: `**bo[ld** … ]` leaves `**bo**`. With all the text between two signs go the signs.
- From the start of a block its own signs go too; a last block that is partly kept keeps its kind.
- Half a code block, table or HTML block is none: a selection that crosses the edge takes it whole. Within one table the cells are emptied and the table stays.
- The rest of a list cut into starts after a blank line, moved out as far as its item was in, or it would become part of the paragraph above.

`every_selection_can_be_taken_out_and_put_back` tries every pair of ends of a document with one block of each kind.

## Whole table rows

- [x] An open table's rows are not wrapped (`is_table`, laid out without a width). It reaches past the text as the drawn table does (`Tab::wide`), not over footnotes beside it, and scrolls sideways beyond that; the caret is followed.
- [x] Its first row stays near where it was, however tall the table was drawn. The frame ends below its rows, with a scroll bar that always shows when they are wider; what the drawn table took beyond that stays empty, so the page does not move.

## The `/` menu in low windows

- [x] Where neither side of the line has room for all entries, the menu takes the roomier side, shows as many whole entries as fit, with a scroll bar. It stays below the tabs.

## Key discoveries

- What is painted over text takes its contrast: a translucent selection over dark text made it grey. `paint_under_text` puts the marks into the paint list right before the text they are for, so they lie over the ground of code but under its letters. The colour is as strong as leaves each text readable (`selection_behind`, 4.6:1), so quotes and comments in code get a fainter one than body text. Go by the rows of a galley, not its rect: a wrapped text's rect covers the pieces beside its last row.
- The starts of the events' spans are not in order: an `End` has its block's span.
- A block opened after the page's pass has no gap in that pass. Looking for it there moved the page.
- A frame can hold several keys. Looking for Ctrl+A first and for Esc after it let an Esc pressed *before* Ctrl+A end the new selection, now and then, on a busy computer. `page_selection_key` takes one key at a time in their order.

## Decided

- A click after selecting places the caret at once; before, it only ended the selection.

## Left

- A double click selects no word on the page; in an open block it does.
- Opened code blocks still wrap long lines.
- In Preview the drag over text is still egui's own selection, which hides the first letter of some lines and leaves links unmarked. It was so before.
- An alert's title, bullets and checkboxes show no mark, though they go with their text.
