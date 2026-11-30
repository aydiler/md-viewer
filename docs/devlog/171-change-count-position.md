# Feature: The change count says which change you are on

**Status:** ✅ Complete
**Branch:** `feature/change-count-position`
**Date:** 2026-11-30

## Summary

Devlog 169's last open point. The count beside LIVE read "3 changes" all the
time, so after F7 the reader could not tell which change they were on or how
many were left. While a change F7 (or the count, or Navigate) went to is on
screen, it now reads "2 of 3"; once the reader scrolls it out of view it reads
"3 changes" again.

## Key Discoveries

### "Current" was already defined

F7 already needed to know which change the reader is on: `change_cursor`, the
last change jumped to, counts as current while its unit is on screen, so a
change near the end that cannot reach the reading line is not picked again
(devlog 169). The label uses the same rule, pulled out of `jump_to_change`
as `Tab::change_cursor_on_screen`, so the label and the next jump never
disagree about where the reader is.

### Per frame, but cheap

`current_change` runs each frame the count is drawn: one `measured_unit_top`
lookup and one pass over the marks (`change_target` skips leading
whitespace). The marks are the reload's diff hunks, a handful, so nothing is
cached.

## Architecture

- `Tab::change_cursor_on_screen()`: the cursor while its unit's top is in the
  pane; `jump_to_change` uses it (behaviour unchanged).
- `Tab::current_change()`: the cursor's index among the marks, `None` in Edit
  mode or off screen.
- `change_count_label(count, current)`: "1 change", "N changes" or "i of N".
  The MCP value of "Changes: Next" is the label.

## Testing

- `the_change_count_reads_the_change_on_screen` (the label).
- `the_change_jump_walks_the_marked_changes` now also checks
  `current_change`: `None` before a jump, `Some(0)`, `Some(1)`, `Some(0)` after
  Shift+F7, `None` once scrolled back to the top.
- Mutants: `current_change` without the on-screen check, and the label
  without `+ 1`, each fail a test.
- Xvfb, the three-edit report from devlog 169: "3 changes", F7 "1 of 3",
  "2 of 3", "3 of 3" (at the end), Shift+F7 "2 of 3", Page Up away
  "3 changes", F7 from the top "1 of 3" (light theme).
