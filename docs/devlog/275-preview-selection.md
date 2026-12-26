# Feature: Preview's selection shows and copies all of the text

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-24
**Lines Changed:** `egui_commonmark_backend/src/{elements,misc}.rs`, `tests/label_selection.rs`

## Summary

Selecting text in Preview hid the first letter of many rows, with bullets and quote bars, and
left links unmarked. Copying was worse than it looked: the links' text was missing from the
clipboard ("take the  back on Sunday").

## Features

- [x] No mark on the empty rows between blocks
- [x] Links are marked and copied with the text around them
- [x] A click on a link still opens it; a drag that begins on one selects

## Key Discoveries

### The empty row between two blocks is a label

`newline` ends a row and leaves room with a label of `"\n"`. egui's label selection marks labels,
so it marked that one too: a box of half a row's height at the left edge. As the label is drawn
after its row began, the box lay over the first letter of the text there. It is not selectable
now. egui puts the blank line between two copied blocks by their distance, so copies keep it.

### A link was no part of the selection

`Link::end_before` painted its galley itself, without `LabelSelectionState::label_text_selection`,
which is what marks a label and adds its text to a copy. egui's own `Hyperlink` calls it.

## Architecture

- `elements::blank`: room without text, for `newline`.
- `Link::end_before`: selectable as the ui's labels are.

## Not done

- egui's selection still holds only what is drawn, and ends when one of its ends is scrolled out
  of view (`docs/LESSONS.md`). Edit's own selection (devlog 274) has no such limit, and
  since devlog 276 Preview uses that one.
- The indentation of a nested item is text, so that a copy keeps it, and shows a small mark.
