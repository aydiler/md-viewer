# Feature: Exported and printed code uses the chosen code theme

**Status:** ✅ Complete
**Branch:** `feature/export-code-theme`
**Date:** 2026-12-04

## Summary

View → Code Theme (devlog 197) only changed the viewer. Export as HTML, Export as PDF and Print still wrote base16-ocean's colours. Every exported page now uses the chosen themes: the light one for light screens and for paper, the dark one for screens in dark mode. A custom `.tmTheme` works too.

## Features

- [x] HTML, PDF and Print pages take the chosen light and dark code themes
- [x] Custom themes are passed as already read; bundled themes go by name and are loaded on the export's thread, not the UI thread
- [x] A name that no longer exists falls back to the default theme, as in the viewer
- [x] A printed page stays light: the dark rules are screen-only (#388), so paper gets the light theme

## Key Discoveries

### Two dark media blocks

`PAGE_CSS` has its own `@media screen and (prefers-color-scheme: dark)` block, ahead of the code stylesheet's. A test that looks for the code's light rules has to start at the first `.hl-code` rule and end at the *last* dark block.

## Architecture

- Renderer backend `misc.rs`: `highlight_css_for(light, dark)`, which `highlight_css()` now calls with the defaults, and `bundled_syntax_theme(name)`. Both are re-exported under `egui_commonmark_extended::export`.
- `export_html.rs`: `ExportInput::code_colours: Option<CodeColours>`, with `CodeColours { light, dark: ThemeSource }` and `ThemeSource::{Bundled(name), Custom(theme)}`. `CodeColours::css` resolves them, falling back to `DEFAULT_CODE_THEME_*`. `export_page` uses it instead of `highlight_css()` when given.
- `CodeThemes::export_colours()` builds it from the choice. `active_export_input` passes it for HTML, PDF and Print.

## Testing

- `the_export_writes_the_chosen_code_themes`:
  - a custom light theme's colours (`#101010`, `#e0e0e0`) appear in the page's code rules before the dark block;
  - the default choice gives exactly the stylesheet of an export without one;
  - a bundled dark choice changes it;
  - missing names fall back to the default.
- Mutants caught: `export_page` ignoring `code_colours`, and `export_colours` never passing a custom theme.
- Real browser: `real_browser_prints_a_pdf` takes `MDV_PDF_CODE_THEME`. A Rust sample printed with the default and with `InspiredGitHub`: the second shows that theme's bold purple keywords and blue strings, the first base16-ocean's.

## Future Improvements

- The code block's background in the page is the page's own grey, not the theme's background.
