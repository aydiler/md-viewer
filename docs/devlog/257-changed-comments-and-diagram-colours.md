# 257: Changed comments and diagram colours

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

A comment whose text changed kept no mark in the text. Diagrams of many kinds had
mermaid's own colours, and some could not be read at all.

## Key discoveries

- merman writes no rules for the branches of a git graph or the boxes of a kanban
  board. Without a fill SVG draws black: the names were black on black, the
  connections missing. Looking at all 22 kinds at once showed it; the two known
  ones had hidden the others.
- A dark page turns the lightness of every pixel round, so white text on a fill
  became dark text on a dark fill. Fills that hold text are pale now and their
  text dark, which reads both ways round.
- The turn is its own inverse. A colour picked for the dark page can be sent
  through it first (`before_dark`) and comes out as picked.
- The order of the colours is what keeps neighbours apart for colour-blind
  readers. All rotations that start near a theme's accent pass the check too.
- The words that replaced a commented text are found from the two lines' common
  start and end. A mapped byte range fits only when the length stayed.

## Limits

- More than eight parts repeat colours.
- C4, architecture, packet and block diagrams keep mermaid's colours.
- A text that was removed has no mark; its note says Changed.
