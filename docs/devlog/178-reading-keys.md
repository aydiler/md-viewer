# Feature: Home, End, Space and Ctrl+↑ / Ctrl+↓ for reading

**Status:** ✅ Complete
**Branch:** `feature/reading-keys`
**Date:** 2026-12-01

## Summary

Item 2 of the second 2026-12-01 gap review. Only ↑ / ↓ and Page Up / Page
Down scrolled the document (`KeyboardScrollAction`). Marked, glow and
frogmouth read with more keys. Now:

- Home / End go to the top and the bottom of the document.
- Space / Shift+Space page down and up.
- Ctrl+↓ / Ctrl+↑ go to the next and previous heading, also from Navigate →
  Next / Previous Heading. The outline highlight follows, since the jump is
  the outline click's.

## Key Discoveries

- **A text field keeps the keys.** Space, Home and End belong to the find bar
  and the editor while they have focus, so these keys need
  `!ctx.text_edit_focused()`. That is read before the `ctx.input` closure
  (`typing`), not inside it, which would lock the context twice. The older
  arrow and page keys are left as they were.
- **End is a scroll anchor, not an offset.** The first version asked for
  `last_content_height − viewport`, like the other keys. Right after a launch
  that height is progressive measurement's estimate (84,000–93,000 pt for
  LESSONS.md, whose real height is 77,000), and in about one launch in five
  the view stayed at the top. End now sets the reload anchor
  `ScrollAnchor::End` (`ReloadAnchor::end()`), the one a live reload uses
  when the reader is at the end: the renderer measures to the end over the
  next frames, puts the end at the bottom of the pane and keeps it there
  while the file grows, until the reader scrolls. 6 of 6 fresh launches
  ended at the bottom (in a debug build the measuring takes a few seconds
  for that document).
- **A chord can start and end in one frame.** `i.modifiers` is the state at
  the end of the frame's input, so a Ctrl+↓ whose key-up events arrive in the
  same frame (xdotool always; a real keyboard in a slow frame) read as a
  plain ↓ and scrolled one line. The new keys read the modifiers on their
  own `Event::Key`, and a Ctrl+arrow cancels the line step the frame's
  modifiers would add. The older shortcuts (Ctrl+F and others) still read
  `i.modifiers`; on Xvfb they need `xdotool keydown ctrl … keyup ctrl`.
- **"Previous heading" depends on where the reader is.** Inside a section,
  Ctrl+↑ goes to its own heading first, as Ctrl+↑ goes to the start of a
  paragraph in an editor; at the heading it goes to the one before. "At the
  heading" is either the pinned jump (`jumped_header` on the active heading)
  or a scroll offset within 1 pt of where a jump to it lands (its recorded
  position − 50, the offset `jump_to_header` asks for).
- **No wrap.** Past the last heading Ctrl+↓ does nothing, unlike the change
  keys (F7), which wrap: a heading list has an order a reader walks once.

## Architecture

- `KeyboardScrollAction::Top` / `Bottom`; `keyboard_scroll_target` gives them
  −∞ / +∞ before the clamp, so they land on 0 and
  `last_content_height − viewport`. The app applies `Bottom` as
  `ReloadAnchor::end()` in the preview, clearing a pending offset, heading
  jump and change jump.
- `adjacent_heading(active, at_active, len, forward) -> Option<usize>`: pure,
  tested for every case.
- `Tab::jump_to_adjacent_header(forward)` (not in Edit mode) and
  `MarkdownApp::jump_to_adjacent_header(forward, ctx)`, called by the keys and
  the two Navigate entries.

## Testing

- Unit: `home_and_end_go_to_the_top_and_the_bottom`,
  `heading_keys_go_to_the_next_and_previous_heading`.
- Mutant: "previous always goes one back" (drop the `!at_active` arm) fails
  the heading test.
- Xvfb: see the PR.

## Future Improvements

- j / k and `,` / `.` as in Marked, if readers ask for vim-style keys.
