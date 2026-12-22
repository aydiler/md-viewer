# Feature: Ctrl+N / Ctrl+P in the palettes

**Status:** ✅ Complete
**Branch:** `feature/quick-open-keys`
**Date:** 2026-12-22
**Lines Changed:** `src/main.rs` (one helper, one constant, two key blocks, one test)

## Summary

#427 asked for Ctrl+N / Ctrl+P in Quick Open's list; #426 said a result could
not be opened in a new tab. Ctrl+Enter has done that since devlog 158, but
nothing on screen said so.

## Changes

- `palette_move` turns a frame's key presses into a selection move: ↓ or Ctrl+N
  down, ↑ or Ctrl+P up. Quick Open and Search in Folder both use it. It reads
  each press's own modifiers (devlog 182) and counts every press of the frame,
  where `key_pressed` counted one.
- Ctrl+P no longer closes an open Quick Open: it cannot both close and move.
  Esc and a click outside still close it.
- `PALETTE_HINT` under both lists, when they have rows, names Enter and
  Ctrl+Enter.

## Decisions

- Enter still opens in the current tab, as a click in the Explorer does.

## Key Discoveries

- On macOS, egui's `TextEdit` has Ctrl+N / Ctrl+P bindings of its own (cursor
  down / up a row). The palettes' fields are single-line, so they do not get in the way of
  the selection.
