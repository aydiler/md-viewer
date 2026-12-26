# Feature: A check of the whole window

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-22

## Summary

Web pages can be checked for contrast, cut-off text and keyboard use by reading the page. A native window has no such page, so md-viewer checks itself: a test opens 31 screens of the real app in up to nine windows, reads what egui painted, and lists what is wrong. `scripts/ui-check.sh` runs it, saves a picture per window and compares with an earlier run.

    scripts/ui-check.sh --out before      # before a change
    scripts/ui-check.sh --compare before  # after it: what changed, what is wrong

## What it finds

- text under 4.5:1 (large text 3:1), icons and edges under 3:1
- text cut off, running out of the window, lying over other text, or against the edge of its button
- menus and dialogs that run out of the window
- controls that are too small or have no name for a screen reader
- with Tab: controls that do not show the focus, are behind something, or are never reached

One fault of each kind is planted in `every_planted_fault_is_found`, so a check that stops working fails too.

## What it does not find

An independent review of the pictures, after the check found nothing, still listed 21 points. The check cannot tell a crowded layout, a dialog left in a corner, a weak order of sizes or two rows that both look selected. Look at the pictures.

## Key discoveries

- **What a menu holds outside the window is not painted**, so no shape shows the fault. The layer's own rectangle does.
- **A menu's own room ends at 400 points**, egui's default for an area. A `ScrollArea` in it stops there however high the window is; `ui.set_max_height` first.
- **`default_pos` of a window applies once.** A dialog stayed where a smaller window had put it; `dialog` moves it back to the middle when the window size changes.
- **A clip rect as high as a row cuts descenders.** Clip only sideways to keep long names out of the next control.
- **The order of the windows matters**: a small window scrolls an edited block out of view, which closes it, so the later pictures showed no edited block. The screens now assert that it is open.
- **Pictures of two runs only compare if nothing in them differs**, the folder's path included, so the script gives it a fixed name and allows one run at a time.

## Known limits

- In a 420 px wide window with both sidebars open, their names and the document are very narrow.
- Each run of styled text is a label of its own, so a comma after struck-through text can start the next line.

## The exported page

`ui-check`, the check for web pages, ran on an exported page (`write_a_sample_page` writes one with everything in it, light and dark). Both code themes were in the page, the dark one under `prefers-color-scheme: dark` and the light one always, so in dark mode rules only the light theme has stayed in force: `fn` was dark red on dark grey, 1.87:1. Each theme now has its own media query. Also new: links are underlined, focus is visible, code blocks and formulas that scroll can be reached by keyboard, checkboxes have a name and no bullet. The page still has no `lang`: md-viewer does not know the document's language, and a wrong one is worse than none.

## README pictures

`scripts/readme-screenshots.sh <binary> [NAME ...]` takes them all of the real app on a virtual display, from the notes in `screenshots/demo`, which earlier pictures lacked in the repo.
