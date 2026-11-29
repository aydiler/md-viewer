# Feature: Images inside links in right-to-left text

**Status:** ✅ Complete
**Branch:** `fix/rtl-link-images`
**Date:** 2026-11-29

## Summary

A Hebrew or Arabic paragraph, heading or list item with a local image inside a
link (`[see ![x](a.png) here](b.md)`, or a linked image `[![x](a.png)](b.md)`)
fell back to the left-to-right layout. Devlog 141 left these out because the
link's click range would not cover the image; devlog 144 then gave formulas in
links a place among the link's words (`RtlMath::in_link`).

## Changes

- `block_is_rtl` accepts a local image inside a link.
- At `TagEnd::Image` in a right-to-left block, an image inside a link records
  its place among the link's text (`in_link`), so `push_link` puts its
  placeholder among the link's words.
- Clicking the image opens the image viewer, as in left-to-right text; a link
  that holds nothing but the image is dropped there too, and the image is laid
  out where the link was (`render_rtl_block` already places a formula or image
  whose link never arrives among the block's own pieces).

## Testing

- `rtl_blocks_skip_paragraphs_with_widgets`: a linked local image is now an RTL
  block; a linked remote image is not.
- `rtl_inline_image_inside_a_link_is_laid_out_in_the_paragraph`: for text plus
  image and for an image-only link, one galley at the column's right edge, the
  placeholder in its place, the image painted inside the paragraph, and (text
  plus image) every placeholder inside the link's range. Fails on `main`.
- Mutations, each caught: the old `links == 0` gate; the heading/paragraph image
  not recording its link position.
