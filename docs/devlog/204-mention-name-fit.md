# Fix: Long note names stop before the mention buttons

**Status:** ✅ Complete
**Branch:** `feature/mention-name-fit`
**Date:** 2026-12-04

## Summary

Under "Unlinked mentions" the "Link" and "All N" buttons are put over the right end of a row's first line (devlogs 199, 203). A long note name ran under them. The name is now cut to the room the buttons leave, ending in "…"; the full path is on the row's hover as before.

## Features

- [x] A mention row's name stops before its buttons, cut between characters with "…"
- [x] Rows without buttons (Linked from) keep the whole name, wrapped as before
- [x] The excerpt line still takes the full width

## Key Discoveries

### At the sidebar's minimum width the row cannot fit

`SIDEBAR_MIN_WIDTH` is 70 pt; "Link" and "All 3" with their gaps are wider. At that width the name is "…" and the buttons still overflow the panel, as everything else in the outline does there (the same on main before this change). Not addressed here.

## Architecture

- `backlinks.rs`: `rows_list` measures "All N" before the row and passes the buttons' room (`LINK_BUTTON_INSET`, `BUTTON_GAP`) to `row_job(ui, link, reserved)`, which cuts the name with `fit_name(name, max_width, width_of)` (binary search over char boundaries on the measured width of "prefix…").

## Testing

- `a_long_name_is_cut_to_fit`: unchanged when it fits (borrowed), cut to the width with "…", multibyte names cut between characters, "…" alone when nothing fits.
- Mutants caught: never cutting; `<` for `<=` in the search.
- Xvfb: `a-very-long-meeting-notes-name-from-the-planning-week.md` showed as "a-very-… 3" before "All 3" and "Link"; "All 3" still linked all three mentions.

## Future Improvements

- Let a row at the sidebar's minimum width drop "All N" first.
