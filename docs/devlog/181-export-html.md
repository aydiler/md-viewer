# Feature: Export as HTML

**Status:** ✅ Complete
**Branch:** `feature/export-html`
**Date:** 2026-12-01

## Summary

From the second gap review of 2026-12-01: md-viewer could show a document
but not hand it on. To send a rendered plan or report to someone without
md-viewer, the reader had to copy the Markdown and render it elsewhere, which
lost the diagrams and formulas. File → Export as HTML… now writes one
self-contained `.html` file next to the document (the save dialog suggests
`<name>.html`):

- code highlighted with the viewer's own syntaxes and themes (light, and dark
  under `prefers-color-scheme`);
- mermaid diagrams and `$…$` / `$$…$$` formulas as SVG, drawn by the same
  merman and MiTeX → Typst code the viewer uses;
- local images embedded as `data:` URIs, so the file can be mailed alone;
- GitHub alerts with their titles, footnotes, task lists, tables, `<details>`;
- heading ids as GitHub makes them, so `#fragment` links work;
- `[[wikilinks]]` pointing at the note they resolved to, relative to where
  the file is saved.

The page holds no script of its own. A document's raw HTML passes through as
written, as every Markdown-to-HTML converter does.

## Key Discoveries

- **zbus finds the real session bus without `DBUS_SESSION_BUS_ADDRESS`.**
  The first Xvfb run of the save dialog hung: with the variable unset, the
  file-picker probe `portal_file_chooser_version` (zbus) falls back to
  `$XDG_RUNTIME_DIR/bus`, so the portal's dialog went to the user's real
  desktop, not the test display. Test instances now get a bus address that
  does not exist (`DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus`), and
  the probe fails over to the Tkinter dialog on the test display. LESSONS.
- **merman's "readable" SVG is for rasterizers.** The viewer renders
  `render_svg_readable_sync`, which overlays a `<text>` copy on every HTML
  label (`<foreignObject>`), because resvg cannot draw HTML. A browser draws
  both, so every label appeared twice. The export takes merman's plain
  `render_svg_sync`.
- **A diagram goes in an `<img>`, a formula inline.** Diagrams carry their
  own `<style>` and ids; inline, two diagrams would style each other. As a
  `data:image/svg+xml` image each is sealed off. A formula is inline SVG so its
  ink can be `currentColor` (typst writes `#000000`), which follows the page
  between light and dark. In dark mode the diagram sits on a white card, as
  merman's colours are for a light page.
- **Inline formula alignment.** `math_page` pads an inline formula's page
  6 pt above and 9 pt below its layout box so accents and descenders survive
  rasterizing. In HTML that padding made every line with a formula taller.
  The stylesheet takes it back with negative margins on the `<svg>`, and since
  a replaced element sits on its bottom margin edge, the `vertical-align` is
  the depth below the baseline less the 9 pt.
- **pulldown-cmark's HTML writer drops alert titles.** It writes
  `<blockquote class="markdown-alert-note">` and nothing else, so the export
  writes the blockquote and a `markdown-alert-title` paragraph itself.

## Architecture

- `src/export_html.rs`: `ExportInput` (text, path, title, `wikilink_paths`),
  `export_html(input, out_dir) -> String`, a pulldown-cmark pass with
  `Options::all()` like the viewer's, events rewritten (`rewrite_events`) and
  written with `pulldown_cmark::html::push_html` (crate feature `html`), plus
  `PAGE_CSS`. `heading_ids` is a first pass over the events.
- Renderer backend (`misc.rs`), re-exported as `egui_commonmark_extended::export`:
  - `math_page`, split out of `render_math_formula`, compiles a formula to a
    padded typst page; `math_svg` turns it into SVG (`typst-svg`, now part of
    the `math` feature) with its height and baseline.
  - `mermaid_renderer()` is the renderer the cache and the export share;
    `mermaid_svg` renders plain SVG.
  - `highlight_code_html` (syntect `ClassedHTMLGenerator`, `hl-` classes) and
    `highlight_css` (the viewer's light and dark themes).
- App: File → Export as HTML… (`can_export_html`, `export_active_tab_html`):
  `pick_save_file` (the portal, or the Tkinter `asksaveasfilename` fallback
  like the open dialogs), then an `export-html` thread. `export_rx` is polled
  in `update`; the top bar shows "Exporting…", then "Exported to <name>" for
  `EXPORT_NOTICE`, and an error goes to the error bar.

## Testing

- Unit tests (`export_html::tests`): heading ids and repeats, no `<script>`,
  highlighted and escaped code, formulas as SVG and a broken one kept as
  source, a mermaid block as an SVG image with each label once, local image
  embedded / remote and missing kept, wikilinks relative to the output, alert
  titles, the stylesheet's padding matching the code, percent decoding, and
  every file in `docs/` exported without a panic.
- Xvfb: a fixture with every construct exported through File → Export as
  HTML… and the Tkinter dialog on the test display; the page rendered in
  headless Chrome in light and dark.

## Future Improvements

- PDF through the same page (a print stylesheet, or a headless browser).
- Footnote back links (↩), which pulldown-cmark's writer does not make.
