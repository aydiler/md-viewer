# 281: The outline shows the place, a sidebar's line moves only its sidebar

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

What a drag beside the text did depended on which sidebars were open and on the page width chosen: it
changed the text's width, a sidebar's, or both. And the document's scroll bar stood right beside the
outline's line. Two ways of resizing and two places for the scroll bar were tried in a test version;
this is the pair chosen:

- **A sidebar's line changes that sidebar and nothing else.** The text keeps its width and holds still
  until the line comes near it, then goes along and gets narrower. Let go, it glides back to the middle.
  The text has no line of its own any more; its width is Normal, Wide or Full, in the settings and with
  Ctrl+Shift+W. A double-click on a line makes the sidebar as wide as its longest entry.
- **The outline is the scroll bar.** A band lies behind the headings on screen, with a small line at its
  right edge; it can be dragged, like the thumb of a scroll bar. Without an outline a slim bar stands at
  the window's right edge while the page moves or the pointer is near.
- **The outline is calmer and answers a click.** The document's title is set apart from its chapters,
  headings on screen have the text's own colour, fold arrows show while the pointer is in the list. A
  click takes the page there in sight and lights the heading up; a double-click folds.

This replaces devlogs 263 and 277 (the text's own lines), the parts of 259 about a width the reader drags,
and the parts of 280 about the text that goes with a line.

## Key Discoveries

- **Moving the column is no layout.** `column_shift` draws the column beside where its width puts it, so
  the text can glide without a single row being measured again. Its width stays part of the layout.
- **Rows to heights and back.** `Places` pairs each shown row of the outline with its heading's y; between
  two headings the band moves in proportion. Headings not measured yet are guessed from their place in
  the source, so the band's end can still move while a long document is measured.
- **What is dragged has to stay in sight.** Held at the list's edge, the band slid out of it under the
  pointer. `outline_band` keeps it whole in the list and gives how far past the edge it is held, and the
  list goes along by that.
- **A row under the band and its fill.** The rows' fills are see-through (`soft_fill`), or the current
  row would cover the band's line.
- **What fades is a picture to the UI check.** A mesh with several colours was compared by its place
  only, so a line that turned blue with the keyboard's focus counted as unseen. It found this because the
  line is always drawn now, and before that its appearing was the change.

## Architecture

- `src/page_scroll.rs`: `PageScroll` (`MarkdownApp::scroll`): `Places` and what they were made from
  (`PlacesOf`), `outline_band`, the slim bar (`page_place`), the way to a clicked heading (`Trip`,
  `go_to`, `go_on`) and its light (`light_up`).
- `src/text_place.rs`: `TextPlace` (`MarkdownApp::text_place`), set by `place_text` before the page is laid
  out: `page`, the width in effect (`PageWidth::Room` where the chosen one does not fit), `left`, where
  the text starts while it is not in the middle, and the glide back.
- `src/page_line.rs`: `paint`, a sidebar's line, faint in the middle of the edge at rest.
- `MarkdownApp::sidebar_dividers`: the lines and their double-click (`fit_sidebar`, read by the panels,
  which know their entries). `before_resize` holds the two sidebars' widths for a drag that closes one.
- `current_sidebar_cap` lets a sidebar have what the other one and the text's least room leave.
- Renderer: `CommonMarkViewer::column_shift`, and `scroll_bar(false)` instead of `bar_opacity`.
- `PersistedState::page_column` is gone; an older width of the reader's own becomes the nearest named one,
  which was always saved beside it.
- Tests: `a_sidebars_line_moves_only_its_sidebar`, `the_text_glides_back_to_the_middle`,
  `each_sidebar_has_one_line`, `the_band_goes_with_the_document`,
  `a_click_in_the_outline_takes_the_page_there`,
  `a_band_held_at_the_edge_stays_in_sight`, `the_slim_bar_scrolls`.

## Limits

- With footnotes beside the text, it stays in the middle of its room and moves while a line is dragged.
- egui counts a movement as a drag after 6 points; the line catches up with the pointer then.
- A document with one heading or none in a window with the outline open has the slim bar.
