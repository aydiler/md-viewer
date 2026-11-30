# Feature: A reload keeps the line being read inside a long paragraph

**Status:** ✅ Complete
**Branch:** `feature/paragraph-anchor-units` (PR #351)
**Date:** 2026-11-30

## Summary

The last open point of the reload anchor (devlogs 157, 162, 165). A
paragraph was one anchor unit: when an agent added or rewrote a sentence in
a long paragraph above where the reader was, the text they were on moved
down. Two things stood in the way, and both had to change:

1. **The renderer** recorded rows for tables and code blocks only. Prose is
   drawn label by label in a wrapping flow, and its rows exist only inside
   each label's galley.
2. **The diff** is by lines. Agents write a paragraph as one long line, so
   any edit in it replaced the whole line: every unit inside counted as
   changed, and `map` was only proportional there. Row units alone would
   have helped hard-wrapped Markdown and nothing an agent writes.

## Features

- [x] `TextChange` keeps, for each replaced stretch, the bytes its old and
      new text start and end with in common (`kept_ends`, cut to character
      boundaries, together no longer than the shorter text). `map` is exact
      there and `changed` says unchanged for a range wholly inside them.
- [x] The renderer records every left-to-right paragraph's wrapped rows of
      two or more as a `BlockRows`, so `segments`, `measured_units` and
      `measured_unit_span` treat them as they do a code block's lines.
- [x] Works at the top level, in list items and in quotes, and for
      paragraphs written as one line or wrapped in the source.

## Key Discoveries

### "The line is unchanged" and "the offset is exact" are two things

`Mapped::unchanged` meant both. The first version set it for kept bytes
too, and `a_heading_jump_that_survives_a_reload_keeps_its_outline_highlight`
failed: `## Target` renamed to `## Target, renamed` keeps its first bytes,
so the outline's pinned heading survived a rename. Pending heading and
search jumps and the pin need their *line* to be unchanged; the reload
anchor only needs an exact offset. `Mapped::exact` is the second, and
`ReloadAnchor::mapped` goes by it.

### The rows of a label are in its galley, so draw the label yourself

`ui.add(egui::Label::new(job))` returns a `Response` without the galley.
`add_prose_label` does what egui 0.37's `Label::ui` does with public API
(`Label::layout_in_ui`, `widget_info`, `LabelSelectionState::
label_text_selection` or a `TextShape`, the same colour and underline) and
returns the galley and where it was painted. Text selection still paints
(checked on Xvfb by dragging across a paragraph). The elided-text tooltip is
left out: prose labels are never elided.

### A label's source bytes

`emit_text` now takes the label's source range. A highlight or emoji
segment is a slice of its event's text, so `piece_span` finds its source by
pointer offset when the text is its source byte for byte; an emoji
replacement passes its source range. Inside a label a character maps to
its byte exactly when the label's text is as long as its source, else in
proportion. A row whose top equals the last recorded one continues it: the
label began after other text on that row.

### Anchors are per unit, and tests that took them per block broke

The renderer caps an anchor's `delta` at its unit's height. The app always
takes `(source, delta)` from `measured_units`, but several renderer tests
took them from `measured_blocks`: a 17.5 pt delta into a paragraph, which
now resolves to its first row. They now take the unit, as the app does, and
the painted label from the unit's block.

### A short insertion can move nothing

A sentence about one row long, added at a paragraph's start, can be taken
up by the slack at the ends of the rows it rewraps, leaving the reader's
row where it was without the view moving. The renderer test adds some four
rows of text so the view has to move.

### What stays in place is the row, not each word

When text is added above, the rest of the paragraph rewraps: the row that
holds the anchored byte keeps its height, but the words in it slide along
the row by up to a row's worth. On Xvfb `main` moved the reader's text
down two rows and more for each of two edits; the branch kept the row, the
words in it shifting sideways.

## Architecture

```rust
// src/reload_diff.rs
struct TextChange { /* + */ kept: Vec<(usize, usize)> }
struct Mapped { /* + */ exact: bool }
fn kept_ends(old: &str, new: &str) -> (usize, usize);

// renderer parsers/pulldown.rs
struct ParagraphRows { start, end, rows: Vec<(f32, usize)>, bottom: f32 }
fn ParagraphRows::add_label(&mut self, galley_pos, galley, source);
fn piece_span(text, piece, span) -> Option<Range<usize>>;
fn add_prose_label(ui, job) -> (Response, Pos2, Arc<Galley>);
fn CommonMarkViewerInternal::finish_paragraph_rows(&mut self, cache);
// CommonMarkViewerInternal: + paragraph_rows: Option<ParagraphRows>
// emit_text(.., source: Option<Range<usize>>, ..)
```

No public API changed; the renderer needs a patch-level bump at the next
release.

## Testing

- `reload_diff`: `a_replaced_line_keeps_the_text_it_starts_and_ends_with`
  (a sentence inserted inside a one-line paragraph: before and after it
  exact, ranges inside them unchanged, a range across the insertion
  changed, one mark for the line; a word rewritten in the middle) and
  `kept_ends_stop_at_character_boundaries_and_do_not_overlap`.
- Renderer `a_long_paragraph_keeps_the_row_being_read`, at the top level,
  in a list item and in a quote: more than 20 row units that tile the block
  and whose sources follow one another, each starting at a word; four rows
  of text added at the paragraph's start keep the row being read within
  1 pt. `a_one_row_paragraph_is_one_unit`.
- App `a_sentence_added_earlier_in_a_long_paragraph_keeps_the_line_being_read`,
  through `Tab::reload`, for a one-line and a hard-wrapped paragraph.
- Mutants, each failing a test: no kept ends; the suffix mapped like the
  prefix; no same-row skip; a row keyed at its label's start.
- Xvfb (`scratchpad/para/scenario.sh`): a one-line paragraph of 1,200
  sentences read four pages down; three sentences added near its start,
  then one rewritten above the reader. Compared with `main` at 5d97386
  (screenshots side by side, since rewrapping changes most pixels either
  way).
- `scripts/scroll-regression.sh`, `scripts/visual-regression.sh`.

## Future Improvements

- ~~Right-to-left paragraphs (one galley from `render_rtl_block`) record
  no rows.~~ They do since devlog 172. Headings still record none; tight
  list items do since devlog 168.
- The words of the kept row slide as the paragraph rewraps; keeping the
  anchored byte's x would need its glyph position and a horizontal measure
  of "the same place".
