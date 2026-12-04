# Feature: Exported code blocks on the code theme's background

**Status:** ✅ Complete
**Branch:** `feature/export-code-bg`
**Date:** 2026-12-04

## Summary

Since devlog 201 exported pages colour code in the chosen theme, but every block still sat on the page's own grey (`--code-bg`). With a dark theme chosen for light mode that meant light text on light grey. Exported, printed and PDF code blocks now take the theme's own text colour and background, as the viewer draws them.

## Features

- [x] Every code block (with a language or without, as in the viewer) uses the theme's background and text colour
- [x] Inline code and mermaid diagrams keep the page's colours
- [x] Paper gets the light theme's background; dark screens the dark theme's
- [x] A block whose background is the page's own (InspiredGitHub's white) keeps a thin edge

## Key Discoveries

### syntect already writes the rule

`css_for_theme_with_class_style` starts with a `.hl-code { color; background-color }` rule from the theme's settings, but no element had the class: highlighted spans are `hl-<scope>`, and the `<pre>` was `class="code"`. Giving the `<pre>` the class is the whole fix: a class selector outranks `PAGE_CSS`'s `pre` rule wherever it stands, and `pre code { background: none }` keeps the inner element transparent.

## Architecture

- `export_html.rs`: `code_block_html` writes `<pre class="code hl-code">`; `PAGE_CSS` adds `pre.hl-code { box-shadow: inset 0 0 0 1px var(--border); }`.

## Testing

- `code_blocks_take_the_code_themes_background`: both blocks carry the class; the light rule has Solarized (dark)'s `#002b36`, the screen-only dark rule InspiredGitHub's `#ffffff`; the edge rule is there.
- Mutant caught: the `<pre>` without the class.
- Real browser: a sample printed with Solarized (dark) and with InspiredGitHub (`real_browser_prints_a_pdf`, `MDV_PDF_CODE_THEME`): dark blocks in Solarized's colours, white blocks with an edge; inline code grey in both.

## Future Improvements

- None planned.
