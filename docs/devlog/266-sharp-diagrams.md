# 266: Sharp diagrams and even heading steps

**Status:** Complete
**Branch:** `fix/diagram-sharpness`
**Date:** 2026-12-24

## Summary

Two points of the calmer page (devlog 250) that were planned and not done.

- [x] A diagram is drawn at the pixels it takes on the page and enlarged
- [x] A thin line no longer goes missing in a diagram that is made to fit
- [x] Each heading level is clearly smaller than the one above it

## Key discoveries

- A diagram was drawn once at twice its size, and the graphics card shrank it to
  the column. Between two mipmap levels the letters go soft, and a horizontal line
  of one pixel can fall between the samples: an arrow had its head and no line.
- Drawing is cheap once the SVG is parsed, so `Diagram` keeps the parsed picture
  (`usvg::Tree`) and draws the wanted width on a thread. The large drawing shows
  until then, so nothing waits and nothing is empty.
- resvg draws `shape-rendering: crispEdges` without smoothing, and a line thinner
  than a pixel is then drawn or not depending on where it falls: a schedule lost
  grid lines. `diagram::parse` takes the mark out.
- An exact drawing helps only on whole pixels: `on_pixels`.
- H3 to H4 was a step of 1.11, the others 1.125 to 1.28. Now 1.14 to 1.21, with
  the title, H5 and H6 as they were.

## Architecture

- Backend: `diagram.rs` (`Diagram::texture_at`, `draw`, `base_width`), re-exported
  by the renderer. `MermaidState::Ready` holds a `Diagram`. A clone shares the
  picture and has its own exact drawing.
- App: `LightboxTexture::Diagram`, so each zoom step is drawn sharp too.
- `heading_font_size` (renderer) and `heading_scale` (`src/edit_text.rs`) hold the
  same steps.

## Limits

- No drawing has more than 16 million pixels; zoomed in further it goes soft.
- A wrapped link in a heading stands above its line, by about 2 pt in Folio and by
  3 to 7 pt without a configured line height: `body_row` takes the body's size there.
- A wide diagram's text stays small on the page: it is sharp, not larger.
