# 252: Settings in one window

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

The View menu had more than 20 entries, most of them set once. They are in a
Settings dialog now, and the menu keeps theme, panels, reading mode, page
width, modes and zoom.

## Key discoveries

- Moving code out of a menu can lose what hangs on its end: the folder for
  custom code themes and the note about unreadable ones. The compiler's
  "never used" warning for `CodeThemes::skipped` showed it.
- The dialog is not modal and stands at the right edge: in the middle it covered the
  text a change is judged by. It does not move, so its page buttons stay put.

## Left as it is

- Theme and page width are in the menu and in the dialog: they are both, a
  setting and something to switch while reading.
