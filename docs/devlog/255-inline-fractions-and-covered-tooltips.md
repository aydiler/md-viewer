# 255: Larger inline fractions, no tooltips under a palette

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The parts of a fraction in running text are set at 84 % of the text's size
instead of 70 %, and at 60 % instead of 50 % inside another one or an exponent.
Tooltips of the page close when a palette or the unsaved-edits question opens.

## Key discoveries

- Typst takes the script sizes from the math font, so they cannot be set. MiTeX
  calls `frac` by name, though, and the preamble can define it anew. Scaling only
  the two parts keeps the bar on the formula's axis; scaling the whole fraction
  would lift it.
- A relative size (`1.2em`) grows with every level: the third fraction inside
  another came out larger than the second. An absolute one does not.
- egui keeps an open tooltip while the pointer is inside its widget's rectangle,
  whether or not something covers it (`Tooltip::should_show_tooltip`). It closes
  them only for a popup open in the same layer. `close_page_tooltips` registers
  one that has no position and so draws nothing.

## Limits

- Text after a formula taller than the line sits lower than the text before it:
  egui grows a row downward as it is laid out. This was so before; after a
  fraction inside a fraction it is now about 4 px instead of 2. The line
  after it is 35 px down instead of 32 (28 without one). Lines with simple
  fractions keep their distance. Cutting the empty room `math_page` leaves above
  and below a formula was tried and moved nothing: the fraction itself is that
  tall.
- Digits in an exponent or an inner fraction are about 6 px tall at 100 %, still
  small.
