# Feature: inline code colours (#389)

**Status:** ✅ Complete
**Branch:** `feature/inline-code-colors`
**Date:** 2026-12-05

## Summary

Issue #389 asked to tone down inline code, which always sat on the theme's grey swatch. View → Colors… gains Code Background and Code Text pickers with Reset, persisted next to the highlight and link colours. The background can be made fully transparent with the picker's alpha. Defaults are unchanged (both `None`).

## Features

- [x] Code Background picker (alpha allowed, so transparent works), Reset
- [x] Code Text picker, Reset; shows the text colour while unset
- [x] Persisted; older state files keep the theme's colours
- [x] Code blocks unaffected (they keep the code theme); links keep the link colour

## Key Discoveries

- egui's `RichText::code()` takes its background from `Visuals::code_bg_color`; nothing else in egui or the renderer uses that field, so setting it with the theme changes inline code only.
- egui has no visuals field for code *text*; the colour has to be set on the `RichText`, so it is a renderer option. The search-highlight path builds inline code's `RichText` by hand (to keep the highlight background) and needs it too.
- `Link::end` recolours every section with `hyperlink_color`, so inline code inside a link stays link-coloured.
- `ui.color_edit_button_srgba` already offers alpha (`Alpha::BlendOrAdditive`).

## Architecture

- Renderer: `CommonMarkOptions::inline_code_color`, `CommonMarkViewer::inline_code_color`, `Style::with_code_color` (applied in `to_richtext_with_options` and the highlight branch of `event_text_with_highlight`).
- App: `PersistedState::code_bg_color` / `code_text_color`; `MarkdownApp::code_bg_color` (+ `last_applied_code_bg_color` in the theme rebuild) and `code_text_color` (passed to the viewer); `color_row` draws one row of the Colors dialog.

## Testing

- `inline_code_takes_the_chosen_text_colour` (renderer: code takes it, prose does not, unset changes nothing).
- `inline_code_colours_survive_a_persistence_roundtrip` (round trip, legacy state gives `None`).
- Xvfb: transparent background and red text set from the state file; screenshot shows red monospace code without a swatch; the dialog shows four rows.
