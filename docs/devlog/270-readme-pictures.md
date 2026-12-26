# README pictures, Arabic letters that stood alone, and a hint that stayed

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-24

## Summary

The README has eight pictures and the store listing six, two of them the same files. All come from one invented project in `screenshots/demo`, a tour between two mountain huts, taken by `scripts/readme-screenshots.sh` at twice the size in points. Taking them showed that Arabic text was drawn with letters that do not join.

## Key Discoveries

### A maths font covers Arabic letters, but cannot write Arabic

Since devlog 248 "Noto Sans Math" was installed before the scripts' own faces, so that arrows do not come from a CJK font. It has the Arabic letters used in formulas, without joining rules. The coverage check found them, skipped the Arabic face, and every word fell apart into single letters.

`system_fonts.rs` now installs the scripts' faces without the CJK ones, then the signs' face, then the CJK faces. `arabic_is_drawn_by_a_face_that_joins_its_letters` asks the first face with the letter for `arab` rules in its GSUB table; it fails with the former order.

### The pointer's place decides a picture

In a window smaller than the display, `xdotool mousemove` to the display's corner left the pointer outside, and the app kept the last place it had seen: the divider of Split mode stayed dark as if pointed at. `away` goes to the window's own corner.

### A repaint asked for once can be forgotten

The hint of reading mode ("F9 or Esc to leave") goes after three seconds, but stayed until the next event: `toggle_reading` asked for one frame in 3.1 seconds, and the frames that came before it dropped that request. `render_reading_note` now asks in every frame it draws.

## Left as they are

- A formula in a right-aligned table header stands at the left, and its column is measured from the LaTeX source.
- In a narrow pane a table can break a word while other columns have room, and still scroll sideways.
- "Linked from" can start in the middle of a word ("…wo huts"), and the find bar counts matches inside a diagram's source, which nothing marks.
- The bar of a change marks the whole table instead of the changed row.
- `frontmatter.png` and `view-menu.png` are no longer shown, but the README of the published version links to them on `main`. They can go after the next release.
