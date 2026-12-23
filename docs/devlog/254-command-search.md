# 254: Find a command by typing

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

F1, or `>` in Quick Open, lists what the menus and the settings do and runs it
with Enter, with each command's keys beside it.

## Key discoveries

- Ctrl+Shift+P, the usual key for this, is Print here. F1 is the second usual
  one and was free.
- It is a mode of Quick Open and not a second palette, so keys, look and focus
  are the same, and `#` and `>` work alike.
- Loose letters match too much in short names: "dark" found "Add Bookmark".
  They count only when no word begins with what was typed.
- Enter acted on the ranking of the frame before: letters typed right before it
  were not ranked yet, in Quick Open too. The ranking is brought up to date
  first.

## Limits

- The other words a command is found by are English and some German; its name is
  English like the rest of the app.
- The command used last is not kept over a restart.
