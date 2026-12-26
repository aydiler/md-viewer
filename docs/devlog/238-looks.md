# Feature: Three looks

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-22

## Summary

The redesign (devlog 237) had one look. Taste differs, so View → Theme now offers three, each in light and dark.

## Features

- [x] **Slate** (default): cool greys, teal links, bold headings, a marker at the selected explorer and outline row
- [x] **Paper**: devlog 237's warm greys, blue links and serif headings
- [x] **Forest**: green panels and links, headings in the body face
- [x] The choice is remembered; Light, Dark, System and Ctrl+D work with each look

## Key Discoveries

- **The painting code finds its palette from `Visuals`.** `side_fill`, `selected_fill` and the others get only the `Visuals` at hand. `palette_of` looks the palette up by its border colour, which each palette has to itself (tested) and no user colour replaces, so there is no global state.
- **The look is part of `FontConfig`.** The heading face changes with it, and a fallback set still being built in the background for the old look must be dropped.

## Architecture

- `theme::Look`, `theme::visuals(look, dark)`, `Palette::raised` and `Palette::marker`
- `MarkdownApp::look`, `last_applied_look`; `PersistedState::look` (`None` is Slate)
- `install_heading_font_family(definitions, look, serif)`

## Testing Notes

- `text_reads_on_every_layer` checks the text contrast of all six palettes, so a new look is checked as soon as it is in `Look::ALL`.
- `visuals_lead_back_to_their_palette`, `each_look_has_its_heading_face`.

## Limits

- Exported and printed pages keep their own style.
- Changing the look loads the fonts again, as changing the font does.
