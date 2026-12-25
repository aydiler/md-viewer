# 276: Preview selects and copies over any number of screens

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

A selection in Preview went away as soon as one of its ends was scrolled out of view, so nothing
longer than a screen could be copied. Preview now uses the selection Edit has (devlog 274), read
only, and copies the text the page shows.

## Features

- [x] The selection holds while the page scrolls, and scrolls it at the edges
- [x] Ctrl+A, Shift+click, Shift+↑ / ↓, Esc; a double click takes a word, a triple click a line
- [x] Copy gives the shown text: a tab between table cells, formulas as they are written, `[1]` for a
  footnote, nothing of a folded section
- [x] A reload keeps the selection when the selected text stayed the same

## Key Discoveries

- egui's `LabelSelectionState` drops a selection when an end of it was not drawn in a pass
  (`on_end_pass`). Labels off screen are not drawn here at all, so it could not be kept there.
- The text off screen has no galleys either: the copy is read from the parsed events.
- egui does not give out how many clicks a press is the last of (`press_click_count` is private).
  `Clicks` counts them; a drag is not one.

## Architecture

- `src/page_text.rs`: `visit` walks the events and gives the shown text with its source bytes and
  the gaps between; `plain` is the copy, `word_at` the word for a double click.
- `Tab::page_selection_text` gives Markdown in Edit and `plain` in Preview. `page_selection_keys`
  takes only the keys that change nothing in Preview.
- `PageSelection::grows_by`: the word or line a double or triple click began with.
- `Tab::selection_after` / `keep_selection`: the selection across a reload.
- `Tab::wants_text_places`: in Preview the rows are noted only with a selection or a button down.
- Renderer: `shown_text` (the pieces of a text event, emoji expanded); `html_table` re-exported.

## Limits

- Text whose source is not known (tables in HTML, front matter, notes beside the text) keeps egui's
  own selection, which still ends when scrolled away. There is one of the two at a time.
- Shift+← / → no longer change a selection by a letter in Preview.
