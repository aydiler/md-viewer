# Feature: Writing Markdown

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-22

## Summary

Step 2 of `docs/EDITING_PLAN.md`: the editor helps with Markdown, and the preview's checkboxes work.

## Features

- [x] Ctrl+B, Ctrl+I, Ctrl+` and Ctrl+K on the selection or the word at the caret
- [x] Enter continues lists, checklists and quotes; Tab / Shift+Tab indent list items
- [x] A `/` menu of blocks at the start of a line
- [x] A click in the empty space below a short text focuses the editor (`min_size`)
- [x] A click ticks a checkbox in the preview

## Key Discoveries

### One frame can hold typing, a command and more typing

A slow frame on a long document takes several keys at once (devlog 221). A command run before the `TextEdit` would act on the text without the letters typed just before it. So Enter in a list becomes typed text (`"\n- "`) at its own place in the event list, and other commands run before the `TextEdit` when nothing precedes them in the frame, else after it. egui's `TextEdit` ignores a `Text` event of exactly `"\n"` only, so `"\n- "` goes in.

### Tab belongs to focus unless the filter claims it

egui moves the focus on Tab at the start of the frame, before any widget runs. `set_focus_lock_filter` after the `TextEdit` was shown claims it for the next frame, and only in a list item: elsewhere Tab still leaves the editor, for keyboard users. Esc is claimed the same way while the menu is open.

### An undo point on both sides of an edit

egui's undoer makes a point only after the text rested for a while, so Ctrl+Z right after Ctrl+B would also have taken the words typed before it. `change` adds a point before and after.

### `---` under a paragraph is a heading

A divider or a table right below a line of text would join it, so `insert_block` puts a blank line between.

### A marker keeps its length

`[ ]` and `[x]` are both three bytes, so a tick moves no offset the tab keeps into the text (outline, links, matches).

## Architecture

- `src/md_edit.rs`: `Edit`, the commands, `EditorAssist`
- `Tab::edit_assist`, `Tab::toggle_task`
- Renderer: `CommonMarkOptions::clickable_tasks`, `task_box_clicked`, `CommonMarkCache::take_clicked_task`

## Testing Notes

- `md_edit::tests` for the text; in `main.rs` whole app frames with key events, bursts in one frame included
- `tests/clickable_tasks.rs`: nested, numbered, quoted, loose and right-to-left tasks

## Future Improvements

- [ ] Numbers below a new item in a numbered list are not counted on in the text (the preview numbers them itself)
- [ ] A selection toolbar, for readers who do not know the shortcuts
