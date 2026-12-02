# Fix: text after a line break inside a paragraph no longer drops (issue #369)

**Status:** ✅ Complete
**Branch:** `fix/soft-break-baseline`
**Date:** 2026-12-02

## Summary

Issue #369 (0.3.20, snap, Kubuntu 26.04): in a hard-wrapped paragraph, the text after each source line break sat
about half a line lower than the words before it on the same row, with the Default font preset. The GitHub and
VS Code presets did not show it, which pointed at the font.

## Key Discoveries

- **The condition is a body font taller than the body line height.** The Default preset takes the system's
  sans-serif from fontconfig. When that font's own height (ascent − descent + line gap) is more than 1.5 em, the
  1.5 line height is shorter than the font. No common Latin sans here is that tall (Liberation Sans 1.15, DejaVu
  Sans 1.16, Noto Sans 1.36), so it did not show on this machine until a fontconfig file made a tall font
  (Noto Sans Symbols, 2.05 em, with Latin letters) the system sans-serif.
- **egui's `Label` gives a label's first row at least the current row's height** (`first_row_min_height =
  cursor.height()`), while its wrapped rows take the text's line height. Two things made that first row taller than
  the row it joins:
  1. a soft break was a bare `ui.label(" ")` in egui's style, without the line height, so it laid out at the font's
     own height and stretched the row; the next label started its first row at that height and, centred in it, sat
     lower;
  2. the reading column started its rows at the body font's own height (`set_row_height(text_style_height(Body))`),
     so the first row of every paragraph was taller than the rest.
- **The first theory was wrong.** I first assumed the space label alone; a probe test that prints every row's
  baseline showed the space at the line height whenever the font is shorter than it, and the drop only with a
  taller font. Measure before fixing: the probe (a throwaway integration test printing each galley row's text and
  baseline) took minutes and settled it.

## Fix

- `Event::SoftBreak` outside right-to-left blocks goes through `event_text_with_highlights` as a `" "` at the
  break's one source byte: the text's own style and line height, the valign rules of `emit_text`, link text, and
  paragraph rows like any text.
- `body_row_height`: rows of the reading column (`show` and the viewport slice) start at the body font's own height
  but never above the body line height. Fonts shorter than 1.5 em start where they did, so list markers, checkboxes
  and inline images do not move.
- The macro generator's `soft_break` stays as it was: its users do not get the app's typography.

## Testing

- `tests/soft_break_baseline.rs` (renderer): egui's bundled font with a body line height of 1.0 (below that font's
  own height) sets up the same condition. A hard-wrapped paragraph's text pieces on one row share their baseline,
  rows are one line height apart from the first, and `alpha\nbeta` reads `alpha beta` on one baseline. Mutants: the
  bare `ui.label(" ")` (two tests fail) and rows starting at the font's own height (one fails).
- Xvfb with a fontconfig file making Noto Sans Symbols the system sans-serif: main shows the drop after each break,
  the fix does not.
- Full checks including every renderer suite; `scroll-regression.sh` and `visual-regression.sh` PASS.

## Future Improvements

- With a font that tall, the gap below a paragraph's first row is still a few points larger than the others, in
  paragraphs with and without breaks, before and after this fix. Not part of #369.
