# Fix: shortcuts read their own key's modifiers

**Status:** ✅ Complete
**Branch:** `fix/small-cleanups`
**Date:** 2026-12-01

## Summary

Two cleanups found while building #363–#366.

- **Fast chords were lost.** Every shortcut read the frame's modifiers
  (`InputState::modifiers`) next to `key_pressed`. A chord pressed and released
  within one frame (quick typing, an automation tool such as xdotool, a remote
  desktop) ends the frame with no modifier held. Ctrl+E then read as a bare
  E and did nothing, and a fast Ctrl+↓ was a line step too. Every Xvfb test
  of #365 and #366 had to click the Edit button for this reason. Now each
  shortcut asks `chord(key, |m| …)` about the modifiers of the key event itself
  (`key_presses`), as the reading keys of #363 already did. On the current
  release fast Ctrl+D and Ctrl+E do nothing; with this change they switch the
  theme and open Edit mode.
- **`cargo clippy --all-targets` is clean.** Tests built a one-element range
  slice (`single_range_in_vec_init`), now `slice::from_ref`, and one divided by
  a part that can be 0 after testing for it (`manual_checked_ops`), now
  `checked_div`.

## Architecture

- `key_presses(events) -> Vec<(Key, Modifiers)>`: each key-down event of the
  frame (repeats included, like `key_pressed`) with its own modifiers.
- The zoom and the main shortcut closures build it once and test shortcuts
  with a `chord` closure. Enter in quick open and in the find bar, and F7,
  take the modifiers of the matching press. Keys that ignore modifiers
  (Escape, F5, plain ↑/↓ in quick open and the find bar) keep `key_pressed`.
- The reading keys loop iterates the same list. The workaround that cancelled
  a line step taken from a Ctrl+↓ is gone: the plain arrows now ask for no Ctrl
  on their own event.

## Testing

- `a_key_press_keeps_the_modifiers_it_went_down_with`: a press and release
  of Ctrl+E in one frame, text and a Shift+F7 in between.
- Xvfb with xdotool chords: base release vs branch, Ctrl+D then Ctrl+E.
- Checks, `scroll-regression.sh`, `visual-regression.sh`: PASS.
