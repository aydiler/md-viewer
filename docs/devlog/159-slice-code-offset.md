# Feature: The code-block offset in slices is egui's pixel snapping

**Status:** ✅ Complete
**Branch:** `fix/slice-code`
**Date:** 2026-11-29

## Summary

Devlog 153 left a known issue: in `tests/slice_headings.rs`, two code blocks in
viewport slices were painted 1.5 pt above one pass's position, so the test
skipped code blocks. Investigated here; no renderer change.

## Finding

- The offset follows the scroll offset's fraction only: with the slice scrolled
  to a whole point or a quarter past it every code block matches; at .5 and .75
  past it the code text sits 1.2–1.5 pt high.
- The off-screen code-block shortcut (devlog 101) is not involved: switched off,
  the offsets are the same.
- egui 0.37's `ScrollArea` rounds its content rect to whole pixels
  (`scroll_area.rs` ≈ line 880: "Round to pixels to avoid widgets appearing to
  'float' when scrolling fractional amounts"). A code block's text sits in its
  own horizontal scroll area, nested in the document's, so at a fractional
  document offset it snaps by up to a pixel within its frame. Text outside a
  nested scroll area does not snap there.

This is egui's intended behaviour and a sub-pixel effect; nothing to fix.

## Change

`slices_starting_at_a_heading_lay_it_out_where_one_pass_does` scrolls to a
whole point past each split point (`end.floor() + 1.0`, was `end + 0.5`) and
compares code blocks too. It still fails with #329's fix reverted (312 texts
differ).
