# 250: A calmer page

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The page did not stand out from the panels, gaps around blocks were uneven,
diagrams had colours of their own, lines ran across a whole large screen, and
nothing hid the panels at once.

## Key discoveries

- In dark mode the page was the darkest layer. Raised above the bars, with code
  blocks sunk below it, it reads as a sheet without any border.
- egui gives a row at the start of a frame its minimum height, so an empty row
  there cannot be made shorter; a top margin can.
- A negative outer margin shifts a frame's bar but not its text, and breaks a
  page drawn in slices. `details.rs`, `slice_headings.rs` caught it.
- Mermaid's colours are literal in merman's SVG. Replacing them there is enough,
  and a source that names one of them keeps it.

## Limits

- Diagram kinds with computed colours (pie, git graph) keep mermaid's.
- Reading mode ends with the program.
