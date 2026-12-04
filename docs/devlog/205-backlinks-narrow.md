# Fix: "Linked from" stays inside a narrow outline

**Status:** ✅ Complete
**Branch:** `feature/backlinks-narrow`
**Date:** 2026-12-04

## Summary

With the outline dragged narrow (down to `SIDEBAR_MIN_WIDTH`, 70 pt), the "Linked from" / "Unlinked mentions" section grew wider than the panel: its rows were cut off at the window edge and the "Link" / "All N" buttons were placed out of sight. The section now keeps to the panel's width: its headers end in "…", and a row shows only the buttons it has room for, "All N" given up first, then "Link". A row without buttons still opens its note.

## Features

- [x] Section headers cut with "…" to the panel's width
- [x] "All N" only with room for it, "Link" and some of the name; "Link" only with room for it and some of the name
- [x] At normal widths nothing changes

## Key Discoveries

### One header widened the whole section

`CollapsingHeader` always lays its text out with `TextWrapMode::Extend`. "Unlinked mentions (2)" (107 pt) made the bottom panel's content wider than the outline, the bottom panel took that width on the next frame, and the rows were laid out, and their buttons placed (`ui.max_rect().right()`), against it. A `WidgetText::Galley` is drawn as given, so `header_text` lays the title out itself, truncated.

### Found headless

`a_narrow_outline_keeps_the_list_inside` builds the app's nesting (a right panel with the outline's frame, the bottom panel, the collapsing header, `rows_list`) with `Context::run_ui` and checks the right edge of every shape drawn, clipped or not. That located the overflow; three other suspects (`ScrollArea`'s 64 pt `min_scrolled_width`, long words, placing against the clip rect) changed nothing there and were left out: egui already breaks a word longer than the row.

## Architecture

- `backlinks.rs`: `header_text(ui, text)` for both section headers; `row_buttons(room, link_width, all_width)` (`MIN_NAME_ROOM` = 32 pt), called with the row's width less its button padding and line number.

## Testing

- `a_narrow_outline_keeps_the_list_inside` (70, 120, 200 and 300 pt; both buttons drawn at 300), `the_buttons_that_fit_a_row`.
- Mutants caught: plain header text; both buttons always shown.
- Xvfb: at the minimum width the section stays in the panel (headers "Link…", "Unlin…", no buttons); at about 140 pt "Link" with "a-v…" / "ide…", and "Link" wrote `[[roadmap]]`; the default width is unchanged ("All 3" and "Link").

## Future Improvements

- The outline's own heading rows are cut at the panel's edge at the minimum width (separate from this section).
