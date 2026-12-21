# Feature: pictures (HTML, GIF, WebP) and Linux packages

**Status:** Complete
**Branch:** `linux-packages-and-images`
**Date:** 2026-12-12

## Summary

READMEs write banners, badges and icon tables as HTML. `<img>` showed as raw
text, and HTML table parsing stripped it.

HTML was not the only reason: GIF files failed with "No such file or directory"
and WebP had no decoder. Releases had no Linux packages.

## Key discoveries

- egui asks for a GIF or WebP frame as `file.gif#0`. An image loader must return
  `NotSupported` for what it does not handle before it calls `try_load_bytes`.
- winit, the font loader and the file dialog dlopen their libraries, so the
  package dependencies are listed by hand in `scripts/package-linux.sh`.

- Images go through `Image::end`, so `observe_image_size` re-measures the layout.
- A Markdown table cell has to leave the tag's text out of its width, or the
  column is sized to the markup.
- An inline `<a href>` reuses the Markdown link (`self.link`); hiding the tags
  alone would have lost the link.

## Not covered

- HTML blocks without a picture still show as text.
- Right-to-left blocks keep inline tags.
- Export as HTML leaves raw `<img src>` paths as written.
- HTML pictures are not in the image viewer's previous/next gallery.
