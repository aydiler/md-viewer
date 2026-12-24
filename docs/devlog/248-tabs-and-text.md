# 248: Opening tabs, and faults in the text

**Status:** Complete
**Branch:** `feature/change-review`
**Date:** 2026-12-23

## Summary

A user did not find out how to open several tabs and saw faults in the text.
A test page with every kind of inline content, looked at enlarged and at the
sizes of real monitors, showed what was wrong.

## What was wrong

- A click in the file explorer replaces the document. Nothing on screen said
  how to get a second tab, + opened a file dialog, and a middle click closed.
- Inline HTML was printed as written, `<sub>` and `<sup>` were dropped.
- Table alignment was ignored.
- Links and inline code stood a pixel high: egui centres each font in the row.
- The chip behind inline code covered half of the spaces beside it.
- "(" stayed alone at the end of a row before inline code.
- To make room for a comma, the whole paragraph was laid out narrower, so every
  row ended early.
- Arrows came from the CJK font: too wide, and above the line.
- Nested lists were indented further with each level.
- One notch of Ctrl+wheel zoomed from 100 % to 223 %: egui multiplies the zoom
  with the scroll speed, which devlog 089 had raised.
- `│` in a code block is as tall as the font, not as the row. `box_lines.rs`
  hides such characters and draws lines in their cells.

## Key discoveries

- Rewriting HTML pairs in the event stream, before anything reads it, keeps
  drawing and table measuring in step.
- A replaced space (`\n`, one byte) breaks a row where we want it; the galley's
  job can be swapped back afterwards, so copying still gives a space.
- fontconfig's first maths font may be DejaVu Math TeX Gyre, which draws ○
  filled in epaint. Only Noto Sans Math goes before the script fonts (since devlog 270 only before the CJK ones).
- The interface tests' fonts did not show any of this. Look at the real program
  with real documents.

## Limits

- A cell whose text wraps stays left-aligned.
- Box-drawing characters in running text are still wide; in code blocks they
  are right.
- A file opened from the file manager starts another window.
