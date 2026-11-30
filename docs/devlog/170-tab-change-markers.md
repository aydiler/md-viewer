# Feature: Mark tabs that changed in the background

**Status:** ✅ Complete
**Branch:** `feature/tab-change-markers`
**Date:** 2026-11-30

## Summary

Devlog 169's second open point. A live reload marks what changed, but only in
the tab shown: when an agent edits several open files, a tab reloaded in the
background looked like the others until the reader switched to it. Now such a
tab shows a dot after its name, in the change bar's green, with the hover text
"Changed since you last looked". Showing the tab clears it; the change bars,
the count beside LIVE and the outline dots are then there as usual.

## Key Discoveries

### The state was already there

`Tab::shown_since_reload` (devlog 157) is false from a reload with changes
until a preview pass shows the tab, and only the active tab gets preview
passes. It decides whether the next reload replaces the marks or composes
them, which is exactly "the reader has not seen these yet". So
`Tab::has_unseen_changes` is `!change_marks.is_empty() && !shown_since_reload
&& !is_editing`, with no new field and nothing to clear.

### A tab never shown is no changed tab

A tab opened in the background (session restore, Ctrl+Click on a link) has had
no preview pass either. The mutant without the `change_marks` term survived the
first version of the test; the test now also checks a fresh tab.

### Edit mode

A clean tab in Edit mode is still reloaded, and gets marks, but its text is
not shown as a preview: no dot, as the count beside LIVE shows none.

## Architecture

- `Tab::has_unseen_changes()`.
- `render_tab_bar`: `tab_info` carries it; a 6 pt slot after the label with a
  3 pt dot, hover text on the label. The MCP tab value is `active`, `changed`
  or empty.
- `change_dot_color(visuals)`: the dot green, shared with the outline dot.

## Testing

- `a_background_reload_marks_the_tab_until_it_is_shown`: a never-shown tab, an
  identical reload, a changed reload (marked), a preview pass (cleared, change
  bars kept), Edit mode. Each of the three terms removed fails it.
- Xvfb: alpha.md Ctrl+Clicks beta.md into a tab, back to alpha, beta rewritten
  on disk: beta's tab shows the dot (dark and light), the hover text shows,
  and switching to beta clears it and shows the bar, "1 change" and the
  outline dot.

## Future Improvements

- ~~The count could read "2 of 3" while the reader is on a change.~~ Done (devlog 171).
