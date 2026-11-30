# Fix: Body text no longer comes out in a condensed face

**Status:** ✅ Complete
**Branch:** `fix/font-width` (PR #345)
**Date:** 2026-11-30

## Summary

Issue #339: on Fedora 45 body text came out narrow, while bold text had its
normal width. Fedora's `google-noto-sans-fonts` puts Normal, SemiCondensed,
Condensed and ExtraCondensed faces under the one family "Noto Sans", and the
log showed `NotoSans-Condensed.ttf` loaded as the body font. Picking a font
in View → Fonts did not help when the family was Noto Sans, because every
body font goes through the same selection.

## Cause

`select_from_families_where` (`src/system_fonts.rs`) filters a family's
faces by style (and true bold when needed) and sorts them by weight distance
only. All four widths of a weight tie, so the first in collection order won:
on Fedora that is the Condensed face. The bold face came out at normal width
only because of its place in the order.

Reproduced on Arch with Open Sans, whose family holds `OpenSans-Condensed*`
faces next to the normal ones: with Open Sans picked, `main` loads
`OpenSans-CondensedRegular.ttf` for the body and `OpenSans-Bold.ttf` for
bold, the mix in the issue's screenshot.

## Fix

`face_order` ranks a face by its distance from normal width first and by
weight distance second, as CSS font matching orders width before weight.
A condensed face of the exact weight loses to a normal-width face of another
weight; a family of condensed faces only still gives the closest weight.
fontique 0.13 reads the width (`FontInfo::width`) from fontconfig or the
font's OS/2 table.

## Testing

- Unit tests `a_family_with_condensed_faces_gives_the_normal_width_face`
  (the Fedora family, Condensed first, at 400 and 700) and
  `width_comes_before_weight_and_weight_decides_within_a_width`. Ranking by
  weight alone, as before, fails both.
- Xvfb, Open Sans picked: `main` logs `OpenSans-CondensedRegular.ttf` and the
  text is narrow beside wide bold; the fix logs `OpenSans-Regular.ttf` and
  both are normal width.
