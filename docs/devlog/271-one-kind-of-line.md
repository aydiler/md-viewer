# 271: One kind of line to drag by

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-24

## Summary

A sidebar's edge showed a hard line over the window's full height, the text's
edge the short faint one of devlog 263. Side by side they read as two lines for
one thing. Both have the short one now, and only one shows at a time.

They stay two handles (until devlog 277): one sets how wide the sidebar is, the other how wide the
text is.

## Architecture

- `page_line::paint_sidebar` draws a sidebar's line: level with the pointer
  while hovered or dragged, in the link colour with the keyboard, nothing
  otherwise.
- `MarkdownApp::sidebar_line` is set by the sidebars, which are drawn first, and
  taken by `page_edges`, which then leaves the text's line out.
