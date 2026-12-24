# Feature: Notes at their lines, one wide edge, a quieter scroll bar

> The comments described here are no longer part of this version (devlog 269). What they shared with the footnotes beside the text is.

**Status:** ✅ Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

Four things a review of the open page (devlog 261) left: comments on neighbouring lines slid away from them, wide tables and pictures ended at different places, the footnotes at the end read as more list items, and the scroll bar stood alone between the notes and the outline.

## Features

- [x] A comment beside the text starts with what it says, level with its line. "Line 15" with its buttons no longer takes a row of its own; a line above says what a comment is about only for one on the whole document or on changed text
- [x] Edit and Delete show at the note's end, or just below it where its last row is full, while it is pointed at or one of them has the keyboard; no room is kept for them
- [x] A table that needs more than the text's width takes all the room there is, so it ends where wide pictures and diagrams do
- [x] A short line above the footnotes a text ends with, unless it has a `---` there. None above footnotes in the middle: what follows them would look like part of them
- [x] The scroll bar fades 1.2 s after the pointer and the page came to rest, and is back with the next movement

## Key Discoveries

### A table fitted for one font and capped for another

After a change of look a table came out up to 17 pt short: it kept the widths of the last frame, while each column's cap came from what the new font needs. Every column too wide was then cut by the whole excess. The fit now also depends on the body font and the table style (`_last_table_look`), as it did on the pane.

### What stands before a block changes whether it is the first

A slice does not open its first block with an empty row (`should_not_start_newline_forced`), and the flag is cleared only after that block's event. The line above a footnote is drawn in the same event, so the footnote behind it lost its row in slices only. The flag is cleared after the line. `footnote_split_points.rs` caught it.

### The line depends on what comes after

Everything else in a block's layout is in its own events or those before it, and `reusable_prefix` keeps the measured layout above a change on that ground. Text appended after the last footnotes takes the line above them away, so the reused layout must end before them when only one of the two texts ends with them (`text_after_the_last_footnotes_measures_them_again`).

### Neighbouring lines need notes no taller than a line

The first version left 9 pt between notes: with a line of 24 pt each further note stood 4 to 6 pt lower than its line. With 4 pt a one-row note is as high as a line in every look. A faint line beside each note tells it from the next, and leads to the text of one that had to move more than 8 pt. An independent review found this, the empty row kept for hidden buttons, and that the bars of tables faded too.

### A nested item stands inside a block

A comment asks for its line's place with `measured_unit_top`, and a one-row item of a nested list gave that of the item around it: rows were recorded only for text of two or more. The faint line made the old fault visible. `ParagraphRows::nested` records one row there too.

### The scroll bar's width stays

A bar that is thin until pointed at would be quieter still, but one that grows makes the pointer flicker beside a panel's edge (`scripts/hover-stability.sh`). It fades instead.

## Architecture

| What | Where |
|----------|---------|
| `footnotes_apart`, `footnote_rule` | renderer backend: which footnotes get the line, and the line |
| `CommonMarkViewer::bar_opacity` | the document's own bar, not those of tables and code |
| `note_buttons` | `comments.rs`: Edit and Delete, without a room of their own; below a full last row they lie over the next note, so the note pointed at is drawn last (`Comments::buttons_below`) |
| `Comment::has_head` | whether a note has a line above it |
| `Tab::scroll_bar_shown`, `bar_offset`, `scrolled_at` | the bar's opacity |

## Testing Notes

`a_table_is_fitted_again_for_another_font` (fails without the fix) and `footnotes_at_the_end_stand_apart` in `wide_blocks.rs`; new screen "comment pointed at". "Footnote pointed at" pointed once and then resized the window, so most of its pictures showed nothing; both now point in each window.
