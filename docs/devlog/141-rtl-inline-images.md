# Feature: Inline images in right-to-left text

**Status:** ✅ Complete
**Branch:** `fix/rtl-inline-images`
**Date:** 2026-11-29

## Summary

A right-to-left paragraph, heading or list item that held an inline image was
not drawn as a right-to-left block: `block_is_rtl` refused any image, so the
paragraph took the left-to-right path, one label per text piece, starting at
the left edge (#108 left this open; item 4 of the open-items plan). Now a local
image is reserved in the block's galley like an inline formula (devlog 129):
placeholder glyphs (U+FFFC) as wide and as tall as the image, and the image is
painted over them.

## Features

- [x] `block_is_rtl(events, allow_math, allow_images)`: a local image outside a
  link is allowed in paragraphs, headings, items and item paragraphs; its alt
  text sets no direction.
- [x] `TagEnd::Image` inside an RTL block pushes an `RtlMath` with `image` set
  instead of drawing it.
- [x] `render_rtl_block` reserves the image's box (`rtl_image_size`) and
  `paint_rtl_math` paints it (`paint_rtl_image`): the pointing hand, the click
  that opens the image viewer, the alt text on hover, and the size recorded
  with `observe_image_size`.
- [x] Remote images, images in links and images in table cells keep the
  left-to-right path.

## Key Discoveries

### What stays on the left-to-right path, and why

- **Remote images:** with remote loading off, `Image::end` draws a button
  instead. Whether loading is on is an option, and `rtl_block_starts` runs at
  parse time without options, so they are left out.
- **Images in links:** the link's click range is a character range of the
  galley; the image would need its own hit test inside it. Rare.
- **Table cells:** a row reserves the size its image last painted at
  (`observed_image_size`), measured through the left-to-right path.

### The size before the image has loaded

`rtl_image_size` asks `egui::Image::load_and_calc_size` with the left-to-right
path's settings (`fit_to_original_size(1.0)`, `max_width`). While the image
loads, it uses the size it last painted at, and before any paint a spinner's
square. When the texture is ready, `paint_rtl_image` records its size with
`observe_image_size`, which raises the layout revision the first time, so
measurements taken with the stand-in square are redone, as for the
left-to-right path (#124). That method and a `set_clicked_image` setter became
`#[doc(hidden)] pub` on the cache: the renderer crate is a different crate from
the backend.

### Test images need their loader added after the first frame

`prepare_show` installs egui_extras' loaders on the renderer's first frame, and
egui asks the last loader added first. A test loader added before that frame is
shadowed: egui_extras' image loader answers `NoMatchingBytesLoader` for
`test://` and the image paints as ⚠. `image_context` in `rtl_alignment.rs` runs
one frame first.

## Architecture

- `RtlMath::image: Option<crate::Image>`, `RtlMathSlot::image`.
- `rtl_image_size`, `paint_rtl_image` in `parsers/pulldown.rs`.
- Backend: `CommonMarkCache::observe_image_size` is now public (hidden), plus
  `set_clicked_image`.

## Testing

- `rtl_blocks_skip_paragraphs_with_widgets`: a local image is accepted; remote,
  linked and table-cell images, and alt text deciding the direction, are not.
- `rtl_paragraph_and_heading_with_inline_image_reserve_the_image_box`: one
  galley ending at the column's right edge, the 40 × 24 image inside it on the
  row's bottom. Fails on `main`.
- `rtl_list_item_with_inline_image_reserves_the_image_box`.
- `rtl_items_follow_their_lead_text`: an item with a local image is RTL, one
  with a remote image is not.
- Nine mutations (image gate, link and remote checks, alt-text direction, table
  cells, click, lift, size, the heading branch), each caught.
- `clicking_an_rtl_inline_image_opens_it`.
- `rtl_paragraph_with_remote_image_keeps_the_old_path`.

## Xvfb comparison with `main`

On `main` every right-to-left block with an image was drawn on the
left-to-right path and its pieces overlapped at the left edge. On the branch
the paragraph, heading, list item and a wrapped Arabic paragraph sit at the
right edge with the image among the words; the English paragraph above is
pixel-identical. The table cell with an image keeps the left-to-right path.

The table below is 14 px wider on the branch. That comes from the heading: on
`main`, any right-to-left heading (plain, or with a formula) makes a later
table 14 px wider, ending past the column's right edge; the heading with an
image now takes that path too. A separate fix.

## Future Improvements

- Images inside links in right-to-left text.
- A right-to-left heading widens a later table past the column (see above).
