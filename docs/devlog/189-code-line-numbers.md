# Feature: line numbers beside code blocks

**Status:** ✅ Complete
**Branch:** `feature/code-line-numbers`
**Date:** 2026-12-03

## Summary

From the third gap review: when an agent's report says "line 40 of the snippet", there was no way to find line 40
but counting. View → Code Line Numbers (off by default, remembered across runs) numbers the lines of every fenced or
indented code block in a gutter on its left. Mermaid diagrams get none.

## Architecture

- `CommonMarkOptions::code_line_numbers` (backend `misc.rs`), set by `CommonMarkViewer::code_line_numbers`.
  `CodeBlock::end` hands it to `elements::code_block_with_line_numbers`; `elements::code_block` keeps its signature
  and calls it with `false`.
- With numbers on, the code block's frame lays out a top-aligned row: `line_number_gutter`, then the existing
  horizontal `ScrollArea` with the code label. The gutter is a galley painted with `painter().galley` on a
  `Sense::hover` rect, in the code's first section's `TextFormat` (font and code line height) with the weak text
  colour, so each number sits on its line's row. One em separates it from the code (the reading column sets item
  spacing to 0).
- `line_number_gutter_text(lines)`: `1`..`lines`, right-aligned to the widest number. `code_block_line_count`: the
  trailing newline ends the last line.
- App: `MarkdownApp::code_line_numbers`, `PersistedState::code_line_numbers` (`None` in older state: off), View →
  Code Line Numbers.

## Key Discoveries

- **The scroll anchor measures only the code text's rect, and only its y.** `end_code_block` splits the label's rect
  into one row per line (devlog 162). The gutter sits beside the label in the same frame, top-aligned, so the rect's
  top and height do not change and the measured units and change bars stay where they were: no new state to keep
  in step.
- **Painted, not a label.** A `Label` gutter would join the selection when the reader drags over the code. Painting
  the galley keeps the numbers out of every selection, and the copy button copies `text` as before.
- **Off-screen blocks (devlog 101) keep their size**: the gutter uses the same format for the plain and the
  highlighted job.

## Testing

- `tests/code_line_numbers.rs` (renderer): every number on its code row and left of the code, none with the option
  off; three digits make a wider gutter and move the code right; the 12 measured code-line units, the code rows and
  a change bar are identical with the option on and off; the copy button copies the code without numbers.
- `line_number_tests` (backend): right alignment and the trailing-newline count.
- App: `code_line_numbers_survive_a_persistence_roundtrip`.
- Mutants, all caught: numbers without the code's line height, copy including the numbers, the trailing newline
  counted as a line, the code shifted down beside the gutter, a gutter drawn with the option off.
- Xvfb (:104): the View menu entry, numbers 1–12 right-aligned beside a Rust block and 1–2 beside an indented one, no
  gutter on a mermaid diagram, the block's outline identical with and without numbers, and a drag selection over
  the code copied with Ctrl+C without numbers.

## Future Improvements

- Start a block's numbers at a value given in its info string (`` ```rust {start=40} ``).
