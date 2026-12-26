# 278: Typing at the end of a long document is not lost

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

In a document of 3 MB, on a busy computer, End, an edit and Ctrl+Z soon after opening could empty the
page for a moment. The open block then closed by itself, and what was typed next went nowhere.

## Key Discoveries

- **Two passes are not enough far down a document still being measured.** An edit that changes the
  block's height drops the place laid out ahead of the measurement (devlog 231). One pass has the new
  height, the next lays the place out again, a third moves the view there. egui runs two unless told
  otherwise, so the page without text was painted, for as long as the next frame took: over a second
  on a busy computer.
- **In that frame the block has no keyboard, so Ctrl+Z was the page's.** The page's undo closes the
  open block first. The document was right again, but no block was open any more, and typing changed
  nothing.
- **Typing was held only if it came in the frame the block went out of view**, or after such typing,
  not when it started in a later frame of the search.

## Architecture

- `Options::max_passes` is 4 (`MarkdownApp::new`). Passes run only when one is asked for.
- `Tab::block_seeks`: the open block was drawn before and is out of view for a moment. The app counts
  that as typing, so its own shortcuts for the page (undo, scrolling, a bookmark) leave the keys alone.
- `draw_block` holds the keys of every pass of the search, shortcuts included (`take_keys`), and
  `hand_over_keys` gives them to the block once it has the keyboard.
- Tests: `editing_at_the_end_of_a_long_document_never_blanks_the_page` and
  `a_block_out_of_view_for_a_moment_keeps_its_keys`, the latter with one pass a frame. Each fails
  without its half of the fix.

## Measured

Eight windows at once, each with a 3 MB document: End, F2, a letter, Ctrl+Z, then a sentence. Before,
the sentence was lost in 18 of 24 runs; with both halves of the fix in none of 16.

## Limits

- A block that is not found again within `SEEK_FRAMES` (20) frames still closes, and keys held for it
  are dropped. This was not seen in any run.
