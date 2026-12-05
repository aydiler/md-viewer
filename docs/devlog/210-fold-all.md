# Feature: Fold All / Unfold All sections

**Status:** ✅ Complete
**Branch:** `feature/fold-all`
**Date:** 2026-12-05

## Summary

The follow-up devlog 195 left open: fold or unfold every heading section at once. Navigate → Fold All Sections folds them all, leaving the top headings as a table of contents; Navigate → Unfold All Sections opens them all. `<details>` blocks keep their own state. The reader stays put: Fold All leaves the heading they were reading under (the one that still shows) near the top of the pane, Unfold All keeps the text at the middle of the pane where it was.

## Features

- [x] Navigate → Fold All Sections / Unfold All Sections (enabled with headings, not in Edit mode)
- [x] `<details>` regions untouched
- [x] Reading place kept; nothing moves at the top of the document
- [x] Folds remembered across restarts like hand-made ones (devlog 200's digest records them)

## Key Discoveries

- A summary or toggle click releases the scroll anchor (`details_toggled`), since it is the reader's move. Fold All must not count as one, or the anchor the app gives for the same pass would be dropped. The fold digest is not part of the layout signature, so the anchor survives the re-layout the fold causes.
- `apply_details_changes` reveals a new anchor's source. Fold All anchors at a top-level heading, which no heading region holds, so nothing reopens; Unfold All leaves nothing closed to reveal.

## Architecture

- Renderer: `CommonMarkCache::queue_fold_all` / `take_fold_all`; `apply_details_changes` writes every heading region's state after the clicks and before the reveal.
- App: `Tab::fold_all(open)`, `outermost_section(headers, index)`, `FOLD_ALL_HEADING_INSET` (50 pt, where a heading jump leaves a heading); two Navigate menu items.

## Testing

- Renderer: `fold_all_closes_every_section_and_unfold_all_opens_them` (top headings stay, nested ones fold away, `<details>` keeps its state, unfolding returns to the defaults).
- App: `fold_all_keeps_the_heading_that_stays_visible`.
- Xvfb: a long document scrolled into a nested section; Fold All shows its top heading near the top; Unfold All keeps the text at the middle.

## Future Improvements

- A keyboard shortcut (none is free and obvious yet), and per-level folding ("fold to level 2").
