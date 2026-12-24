# 272: One page, read or edited

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-24

## Summary

There were three modes and two ways to edit: a click in Preview opened a block
in place (devlog 241), Edit showed the whole file as text, Split both side by
side. A page called Preview that changes under a click is a surprise, and the
raw text was the lesser editor of the two.

Now there is one page. Preview only shows it. Edit is the same page, laid out
the same, where a click opens the block under the pointer.

## What changed

- Preview: no block opens and no checkbox ticks. F2 switches Edit on.
- Edit: click a block, type, Esc or a click elsewhere saves. A faint frame
  shows the block a click would open, else the two modes look alike.
- An empty document opens a block at once.
- Gone: the editor for the whole file, Split mode with its divider, scroll sync
  and `Ctrl+Alt+E`, and the setting "Click to edit". File → Open in Editor
  (`Ctrl+Shift+Enter`) shows the raw text in the system's editor.

## Key discoveries

### A block could close by itself in a long document

After End in a long document the page shows a place ahead of the measurement
(devlog 231), at an estimated position. When the measurement reached it, the
open block was out of view for one pass. `draw_block` read that as "scrolled
away" and closed it, and the keys typed next went nowhere. The typing guard
found it only now that it types into blocks: 1 run in 2 on a busy machine.

A block out of view now closes only when the wheel turned a moment ago, a
button is down or something else has the keyboard. Otherwise it is sought again
at the height it was last seen at. A widget that is not drawn loses egui's
focus, so the block asks for it again, and the keys of that frame are held
(`take_typing`): the pass `request_discard` asks for gets no events.

### A document without text gets no clicks

The renderer reports clicks on text only. With none, `block_edit_pass` takes a
click anywhere in the pane.

## Architecture

- `ViewMode` has `Preview` and `Edit`; `Tab::toggle_editing` is Ctrl+E.
- `BlockEdit::seen_at`, `SCROLL_REST`; `Tab::open_blank`, `Tab::outline_hovered`.
- `EditParse` (was `SplitParse`) brings outline, links and word count after an
  edit; `shown_text` (was `split_preview`) is what the page shows meanwhile.
- `scripts/typing-regression.sh` types into the first block and one near the end.

## After the review

Edit at rest looked just like Preview: the switch's chosen half had 1.5:1
against the other, and the frame around the block pointed at 1.4:1. Edit is in
the accent now, like the main button of a dialog, and the frame has at least
3:1 in every look (`theme::pointed_edge`, with a test). Pointing at "Edit" says
how an edit is saved and taken back.
