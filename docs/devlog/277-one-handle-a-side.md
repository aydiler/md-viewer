# 277: One handle on each side, and nothing jumps while it is dragged

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

With both sidebars open there were two things to drag on each side: the sidebar's edge and, a few
points away, the text's. Devlog 271 made them look alike, which did not help. A side with a sidebar
now has the sidebar's edge only, one without has the text's.

Dragging also made the text jump up and down, and at times showed an almost empty page for a frame.

## Key Discoveries

- **A width set after the layout changes in the frame's second pass.** The drag was read where the
  handles are drawn, after the page. When rows above the view wrapped anew, the first pass asked for
  a second one that puts the text back where it was; but the drag had set the next width by then, so
  the second pass was a new layout again and showed the old scroll offset. The drag is now read
  before the layout, once per frame (`drag_page_edges`, `current_pass_index`), as egui's panels do.
- **A place laid out ahead needs a move to be entered, also one of zero points.** Far down a document
  a new width lays out a place around the reader (devlog 231). If its estimate happened to match the
  offset the view had already, no move was made, and the view showed the measured layout's start,
  which had no text there: one row instead of a page.
- **A sidebar changes the pane, not the text's width**, and only the latter held the top row in
  place. The layout is made anew for a new pane too, so the text could move for a few frames.
- **Half pixels.** A centred column moves by half a point for each point of a sidebar. Every label is
  rounded to pixels by itself, so letters shifted against each other. The column's left edge is on a
  whole pixel now.

## Architecture

- `MarkdownApp::page_edge_sides` says which sides have the text's handle; `drag_page_edges` reads it
  before the layout, `page_edges` places and paints it after. `sidebar_line` is gone.
- Renderer: `to_enter` at the end of `show_scrollable`; `column_left` in `show_measuring`.
- `Tab::keep_column` takes the pane's width as well.
- Test: `nothing_jumps_while_the_width_is_dragged` looks at every frame of a drag.

## Measured

A video of the window at 60 frames a second while the text's edge is dragged, 53 to 60 different
frames: the row at the top moved in 42 and 48 of them before, in 5 of 44 after (its own paragraph
wrapping anew).

## Limits

- With both sidebars open the text's width is set in Settings → Text or with Ctrl+Shift+W.
- Rows still wrap anew while the width changes; the row at the top stays where it is.
