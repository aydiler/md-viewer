# Fix: emoji in bold text

**Status:** ✅ Complete
**Branch:** `fix/bold-emoji`
**Date:** 2026-12-21
**Lines Changed:** `src/system_fonts.rs` (one helper, three loops, one test)

## Summary

`**Bold 💻**` drew a missing-glyph box where the emoji belongs, in prose
and table cells; `*italic 💻*` and plain text were fine. Found
while reviewing #430, whose HTML table cells with `<b>` showed it, but the bug
is on `main` and in v0.3.22.

## Cause

`FontLoader::definitions` builds the strong family (`MarkdownStrong`) in
`install_strong_font_family` from the regular chain as it is at that point,
then appends the bundled fallbacks (`install_bundled_fallbacks`: the system
color-emoji face, the bundled monochrome Noto Emoji, the UI symbol subset) to
`Proportional` and `Monospace` only. The strong family never got them, so a
bold run had no face for 💻 ✅ ☾ ✓.

## Fix

`fallback_families()` lists `Proportional`, `Monospace` and the strong family;
`install_emoji_fonts` and `install_bundled_fallbacks` install into each that
exists. A `FontDefinitions` without the strong family (egui's defaults, the
tests) is unchanged.

## Testing

- `strong_family_gets_the_bundled_fallbacks`: without system fonts, the strong
  family holds every face of the regular chain after the fallbacks and draws
  💻 🐛 ✅ ✓ ☾. It failed before the fix (the strong chain was
  `["Ubuntu-Light", "egui-icons"]`).
- The ignored system-font tests pass on this machine, and
  `full_scope_matches_the_set_installed_before_the_split` still compares the
  full set with the reference build, strong family included.
- Xvfb: bold, bold italic and bold table-cell emoji draw in colour, and ✓ ☾ in
  bold draw from the text face, as in regular text.
