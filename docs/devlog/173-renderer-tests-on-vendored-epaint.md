# Feature: The renderer's tests run on the vendored epaint too

**Status:** ✅ Complete
**Branch:** `feature/renderer-vendored-epaint-tests`
**Date:** 2026-11-30

## Summary

The renderer workspace (`crates/egui_commonmark`) has no `[patch]`, so its
tests build against crates.io epaint 0.37. That epaint has no bidi layout:
it hit-tests right-to-left text wrongly and lays it out with about two glyphs
per character. Tests of right-to-left behaviour therefore had to live in the
app crate (`mixed_direction_line_is_in_visual_order`, `tests/rtl_links.rs`,
and in devlog 172 the right-to-left row tests), away from the renderer code
they test, and devlog 172 lost a detour to it.

CI's `renderer` job now runs `egui_commonmark_extended`'s tests once more
with epaint patched to `crates/epaint`, the one the app ships. The stock run
stays: it is what crates.io users of the fork get.

## Key Discoveries

### A test that needs the bidi layout must not pass by skipping

`common::bidi_layout` lays out `שלום, עולם!` and compares glyphs to
characters (21 to 11 on crates.io epaint, 11 to 11 on the vendored one).
`common::require_bidi` skips a test without the layout, but with
`MDV_BIDI_EPAINT=1`, which the vendored step sets, it fails instead: a step
whose patch silently did not apply would otherwise pass with every such test
skipped. `common::stock_epaint` is its inverse, for the test of how the
renderer copes with crates.io epaint.

### `--config` patches a path dependency without touching the manifest

`cargo test --config "patch.crates-io.epaint.path='<abs>/crates/epaint'"`
works for the renderer workspace (the vendored epaint is 0.37.0, as on
crates.io). It rewrites the renderer's lockfile, so in CI it is the job's
last step, and the local check restores the lockfile after it.

### Nothing else differs on the vendored epaint

The whole `egui_commonmark_extended` suite passes on it: no test was relying
on crates.io epaint's behaviour without saying so.

## Architecture

- `tests/common/mod.rs`: `bidi_layout`, `require_bidi`, `stock_epaint`,
  `BIDI_EPAINT_VAR`.
- `tests/reload_anchor.rs`: devlog 172's right-to-left row tests are back in
  the renderer (`a_long_rtl_paragraph_keeps_the_row_being_read` at three
  places, `a_long_rtl_list_item_keeps_the_row_being_read` at three), behind
  `require_bidi`; `a_long_rtl_paragraph_without_bidi_layout_stays_one_unit`
  behind `stock_epaint`. The app's tests from devlog 172 stay: they cover the
  app's path.
- `.github/workflows/ci.yml`: "Test renderer crates on the vendored epaint".
- `.claude/rules/release-workflow.md`: the third test command.

## Testing

- Stock run: the right-to-left row tests print "skipped", the stock test runs.
- Vendored run: they run and pass, the stock test skips; the whole suite passes.
- `MDV_BIDI_EPAINT=1` without the patch fails the gated test ("is the patch
  applied?").
- Devlog 172's first mutant (rows closed for right to left) now fails two
  renderer tests on the vendored epaint; before, only the app's tests caught it.

## Future Improvements

- ~~`tests/rtl_links.rs` could move into the renderer behind
  `require_bidi`.~~ It did, with `tests/rtl_math.rs` (devlog 174).
  `mixed_direction_line_is_in_visual_order`, named here too, was wrongly
  counted: it tests the app's system fonts (`src/system_fonts.rs`) and
  belongs in the app.
