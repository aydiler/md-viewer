# Feature: Visual Redesign

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-22

## Summary

md-viewer drew egui's default grey widgets around the document: three stacked bars, emoji and text symbols as icons, a full-width page, striped tables. This gives it one calm look, modelled on Claude Docs: a centred reading column, serif headings, three neutral layers, one icon set and one top bar. No feature was removed.

## What changed

- **Colours** (`src/theme.rs`): page, side panels and menus are three neutral layers; blue is only for links and selection. A test keeps text contrast.
- **Icons** (`src/icons.rs`): strokes on a 16 pt grid drawn with the painter, so no font has to have the glyph. Also the explorer's and outline's row (`SideRow`) and the collapsing headers' chevron.
- **One top bar**: menus, Back/Forward, tabs, the document's folder, status and Preview / Edit / Split in one row. Below `ONE_ROW_MIN_WIDTH` (1000 pt) the tabs and the mode switch take a second row.
- **Reading column**: 672 pt, the default for a new install. An existing one keeps Full Width (Ctrl+Shift+W switches). The editor uses the same column.
- **Headings** in Source Serif 4 (a bundled subset, OFL), unless the reader picked a font family or another preset.
- **Tables**: a rounded frame, thin lines, a tinted header, no stripes. **Task items**: the checkbox takes the bullet's place. **Inline code**: a rounded chip. **Code blocks**: more padding, no border.
- **Find bar**: a card over the document's corner instead of a row across the window. Where it reaches over the text column the document starts `FIND_BAR_ROOM` lower, since its first lines cannot be scrolled clear (`find_bar_covers_text`).
- **Alerts**: drawn icons, and accents lightened on a dark page.
- **Default light code theme**: InspiredGitHub instead of base16-ocean.light, whose colours are too pale on a light block.

## Key Discoveries

### Inline code must keep the body's font size

Drawing it at 0.92 em looked better, but put its baseline 1 pt above the words beside it, which `inline_alignment.rs` guards since #46. It was taken back.

### A find match's position in a table includes the cell's padding

`table_row_top` gives the row's top; the text starts `TABLE_CELL_PAD_Y` below it. Without that, a match in a skipped row was 5 pt off the position the laid-out row records.

### `with_layout` with a centred cross axis takes the whole height

In a vertical ui, `ui.with_layout(right_to_left(Align::Center), ..)` centres its row in all the height left, so in a narrow explorer the buttons sat in the middle of the panel and hid the tree. Give the row a height with `allocate_ui_with_layout`.

### Space above the first block

It must be part of the scrolled content, in the measuring pass and in the slice that starts at the top alike: `top_padding()` ends an empty row of that height in both. A margin around the scroll area would stay while scrolling.

## Architecture

| Where | What |
|-------|------|
| `theme::visuals(dark)` | egui's visuals in the palette, set by the theme block before the user's own colours |
| `icons::{paint, button, SideRow, disclosure}` | the icons and the widgets that show them |
| `editor_column`, `path_label`, `shorten_path_start`, `palette_row` | the editor's column, the top bar's path (its end always stays), a palette row |
| `CommonMarkViewer::top_padding`, `use_heading_font_family` | off by default for other users of the renderer |
| `ListMarkerKind::Task`, `paint_task_box` | the checkbox as a list marker, right to left too |
| `paint_table_grid`, `code_chip_rects` | table lines and header fill, code chips |

## Testing Notes

- App and renderer suites, the renderer on the vendored epaint too; `hover-stability.sh`.
- Pictures in light and dark at 1440, 1100 and 760 pt, judged by a reviewer that had not seen the code. Its findings on fold arrows, the missing path, the find bar, the editor, alert contrast and icons were fixed.

## Future Improvements

- [ ] Overlay the side panels in a narrow window; at 760 pt they leave the document about 450 pt
- [x] Offer variants of the look to choose from (devlog 238: this one is now Paper, and Slate is the default)
- [ ] The fold arrow stands left of a heading in a wide pane and after it in a narrow one; one place would be easier to find
- [ ] Submenu arrows and the arrow keys shown in menus are still font glyphs
- [ ] More room between a checkbox and its text; paler-than-ideal comments in code blocks
- [ ] Take the README's screenshots again once the look is settled; they show the old one
- [ ] Editing: see `docs/EDITING_PLAN.md`
