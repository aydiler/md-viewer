# Feature: The right-to-left renderer tests live in the renderer

**Status:** ✅ Complete
**Branch:** `feature/rtl-tests-in-renderer`
**Date:** 2026-12-01

## Summary

Devlog 173's open point. `tests/rtl_links.rs` (a click on a link inside a
right-to-left paragraph follows it, a click on its plain text does not) and
`tests/rtl_math.rs` (an inline formula sits between its words on the
left-to-right baseline, and overlaps no text in a wrapped paragraph) test
only `egui_commonmark_extended`. They lived in the app crate because the
renderer's tests ran on crates.io epaint, which has no bidi layout. With
devlog 173's gate and CI step they move next to the code they test:
`crates/egui_commonmark/egui_commonmark/tests/`, by `git mv`.

## Key Discoveries

### One gate per test

Both files build their own `Context` inside helpers (`click_glyph`,
`rendered`), so each test starts with
`if !common::require_bidi(&Context::default()) { return; }` rather than
threading a context through. On crates.io epaint they print "skipped"; with
`MDV_BIDI_EPAINT=1` they must run.

### `rtl_math.rs` needs the `math` feature

It is compiled only with `math` (`#![cfg(feature = "math")]`). The renderer
runs that matter both have it: `RENDERER_FEATURES` on crates.io epaint and
again on the vendored one.

### Not everything named in devlog 173 belonged here

`mixed_direction_line_is_in_visual_order` tests the app's system fonts
(`src/system_fonts.rs`) with epaint, not the renderer. It stays in the app.

## Testing

- Inventory: the root's `cargo test -- --list` lost exactly these 4 tests;
  the renderer's (with `RENDERER_FEATURES`) gained exactly these 4.
- Crates.io epaint: the 4 skip. Vendored epaint: the 4 run and pass.
- Mutant: link hit-testing in `render_rtl_block` that never matches fails
  `clicking_a_link_inside_an_rtl_paragraph_follows_it` on the vendored run.
