# Feature: Jump to the next change, and changed sections in the outline

**Status:** ✅ Complete
**Branch:** `feature/change-navigation` (PR #354)
**Date:** 2026-11-30

## Summary

Devlog 157's last open point. A live reload marks the changed blocks with
a green bar and removed text with a red wedge, but only where the reader
looks: in a long document an agent rewrote, nothing said where the changes
were. Now:

- F7 goes to the next change and Shift+F7 to the previous one (also
  Navigate → Next / Previous Change), each landing on the reading line, a
  third of the way down the pane, as a find-bar match does;
- the count beside LIVE ("3 changes") goes to the next one on a click;
- the outline draws a dot beside each heading whose own text changed, or
  beside the collapsed heading that hides it.

## Key Discoveries

### Where the reader is, and what "next" means

The jump goes by the unit on the reading line (`measured_units` at
`search_target_inset`): next is the first change at or after that unit's
source end, previous the last before its start, wrapping around. After a
jump, the change's unit sits exactly on the reading line, so the next press
moves on. At offset 0 everything counts as ahead, so the first press goes
to the first change, also one already on screen.

### A change near the end cannot reach the reading line

The view stops at the document's end, so a change in the last screen stays
below the reading line, and "the unit on the reading line" is an earlier
one: the next F7 picked the same change again. `change_cursor` keeps the
last target jumped to; while its unit is on screen it widens the current
range, so the press after it wraps to the first change and Shift+F7 goes
back to the one before.

### Measuring toward a change

A change below the measured part has no position yet. `pending_change_jump`
joins the measure target `take_scroll_requests` hands the renderer (as
heading and find-bar jumps do, devlogs 115, 130), and `settle_change_jump`
scrolls once `measured_unit_top` (new, the top of the row, line or table row
holding a byte) answers. In the test, background measurement alone reached
the far change within 200 passes, so a mutant without the measure target
survived; the test now checks the measure target itself.

### A mark's target

A mark starts at its line's start, but a code line's or a list item's unit
starts at its text: `change_target` skips leading whitespace, or the jump
would land one line early.

### The outline dot goes by a heading's own text

A heading's section runs to the next heading of the same or a higher level,
so a change in an h3 would mark its h2 too. The dot uses the text up to the
next heading of any level; a collapsed parent shows its hidden children's
dots through `outline_row_of`.

## Architecture

- Backend: `CommonMarkCache::measured_unit_top(source_id, source)` (wraps
  `ScrollableCache::measured_unit_span`). Additive: patch bump at the next
  release.
- App: `change_target`, `next_change`, `changed_headers`,
  `resolve_change_jump` / `ChangeJumpStep`; `Tab::{changed_headers,
  pending_change_jump, change_cursor}`, `Tab::jump_to_change`,
  `Tab::settle_change_jump`, `MarkdownApp::jump_to_change`. Marks set by a
  reload refresh `changed_headers` and drop a pending jump and the cursor;
  Edit mode and navigation clear them.
- UI: F7 / Shift+F7 in the shortcut block, two Navigate items, the count
  button beside LIVE, the outline dot (dark 70,160,90; light 60,170,90, the
  change bar's green).

## Testing

- `the_next_change_is_after_the_unit_on_the_reading_line_and_wraps`,
  `a_change_lands_on_its_first_text`,
  `a_change_marks_the_heading_whose_own_text_it_touches`,
  `a_change_jump_reveals_waits_or_stops`.
- `the_change_jump_walks_the_marked_changes`: two edits in a 440-paragraph
  report, one past the measured part; F7 lands each on the reading line
  (within 1 pt), the far one through the measure target, and Shift+F7 goes
  back.
- Renderer `the_top_of_the_unit_holding_a_byte_is_its_row`.
- Mutants, each failing a test: next-change against the unit's start; no
  wrap; the whole section for the dot; no measure target.
- Xvfb (`scratchpad/chg/scenario.sh`): three edits in a five-part report:
  "3 changes" beside LIVE and dots on Build, Tests and Cleanup; F7 lands
  Build step 3 and Tests step 9 on the reading line, then Cleanup step 11b
  at the end; Shift+F7 goes back to Tests step 9; a click on "1 change"
  lands on Deploy step 6; the light theme's dot and count.

## Future Improvements

- ~~The count could read "2 of 3" while the reader is on a change.~~ Done (devlog 171).
- ~~Changes in a tab not shown keep their marks; a tab could show its count.~~ The tab shows a dot (devlog 170).
