# Feature: ← / → between images in the image view

**Status:** ✅ Complete
**Branch:** `feature/lightbox-navigation`
**Date:** 2026-12-01

## Summary

The last finding of the 2026-12-01 gap review. A click on an image opens it
enlarged (the "lightbox"), but reaching the next picture meant closing it and
finding the next one in the document. Now ← / → and buttons at the side edges
step through the document's images in order, wrapping at both ends, with
"3 / 8" at the top. Esc, the wheel zoom and double-click reset are unchanged;
a step starts the next image at 100 %.

## Key Discoveries

- **The renderer is the one place that knows every image's URI.** An image
  destination becomes a URI in `Image::new` (scheme rules, the tab's base
  URI as `default_implicit_uri_scheme`), and the viewer's own parse decides
  which `![[embeds]]` are images (`settle_wikilinks`). So the gallery is built
  in the renderer at the click, from the cached event stream
  (`CommonMarkCache::record_image_gallery`): no second parse and no copy of
  the URI rule in the app. The rule is now `resolve_image_uri`, which
  `Image::new` calls.
- **Images not laid out yet have no texture.** A step asks egui's loaders
  (`ctx.try_load_texture`, the call the click itself makes) and keeps the
  shown image while the next one is `Pending`; the counter shows `…`
  meanwhile. One that fails shows "Could not load <name>" in its place, and
  the next step goes on from it.
- **Each swap bumps `open_id`,** like a new open, so the image Area and
  ScrollArea start without the previous image's scroll state.

## Architecture

- Renderer backend (`misc.rs`): `resolve_image_uri`, `ImageGallery { uris,
  index }`, `image_gallery` (resolve, drop remote URIs the options do not
  load, each once, find the clicked one),
  `CommonMarkCache::record_image_gallery` (at both click sites: `Image::end`
  and `paint_rtl_image`) and `take_clicked_image_gallery`. `ImageGallery` is
  re-exported from `egui_commonmark_extended`.
- App: `LightboxState::new`, and the fields `gallery` (only with two or more
  images, never for a mermaid diagram), `pending_step`, `load_failed`;
  `LightboxState::step`, `counter_label`, `step_index`, `image_uri_name`.
  `render_lightbox` reads ← / → (the document's shortcut block is already
  off while the lightbox is open), swaps the texture when it is ready, and
  draws the side buttons ("Lightbox: Previous" / "Lightbox: Next" for MCP),
  the counter and the failure notice.

## Testing

- `a_gallery_lists_the_documents_images_around_the_clicked_one` (backend):
  resolution as `Image::new`, remote images left out unless loaded, each
  once, the clicked index, a URI not in the document.
- `clicking_an_image_records_the_documents_images` (renderer, `rtl_alignment`):
  real clicks on a right-to-left inline image and a left-to-right one.
- `the_image_viewer_steps_through_the_documents_images` (app).
- Mutants caught: no wrap; the right-to-left click recording nothing; remote
  images kept; the index not taken from the click.
- Xvfb: 2/4 → 3/4 (the right-to-left image) → 4/4 (not laid out yet) → 1/4
  → ← 4/4; the › and ‹ buttons step and reset a 135 % zoom; a missing image
  shows "Could not load missing.png" and ← goes on to 4/5.

## Future Improvements

- Mermaid diagrams could join the gallery once rendered; they keep a single
  view for now.
