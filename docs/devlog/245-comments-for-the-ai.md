# 245: Comments for the AI

**Status:** Done
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The text md-viewer shows is often written by an AI agent. The reader can now
answer it: select text, Ctrl+M, write what should be different. Copy for AI
puts all comments on the clipboard as one message with the file, the lines and
the quoted text. The agent changes the file, and the review (devlog 244) shows
what it did.

## Features

- [x] Comment on a selection (button beside it, or Ctrl+M) or on the document
- [x] List under the document: go to, edit, delete, clear, undo the removal
- [x] A bar right of the text beside each comment
- [x] Comments follow the text and survive a restart
- [x] A copied comment is marked when its line changes, and not sent again

## Key discoveries

- egui says that a selection is finished with
  `OutputCommand::TextSelectionSettled(text)`, sent at the end of a pass: only
  a plugin's `output_hook` sees it. It has the text, not where it is.
- What is selected is rendered text. `find_quote` looks for its words in the
  source rows between press and release and passes over signs and link
  addresses; if that fails the comment is on the blocks.
- A comment that was not sent must not be ticked off when the reader fixes a
  typo in its paragraph: it moves on to the line that shares most of its
  words. Mapping by position alone put the comment of a deleted paragraph on
  its neighbour.
- An agent's answer often stands beside the quoted words, so a copied comment
  watches its whole lines.
- The selection stops before a link when it is dragged onto one; the comment
  takes the words at its ends whole.

- The first version had only the bar, 600 px from a short line. The reviewer
  could not tell which words were meant. `tint_notes` now paints over the
  letters after the label is drawn, so nothing moves.
- A link's tooltip covered the box. An infinite `tooltip_delay` does not close
  one that is open; `CommonMarkCache::set_quiet_links` leaves it out.

## Limits

- Link text and right-to-left text get the bar but no tint: the renderer does
  not know the source of their letters.
- A comment on the whole document is marked after any change once it was
  copied.
- Text from standard input or the web keeps its comments until the program
  closes.

## Future improvements

- Hand the comments to an agent directly instead of through the clipboard.
