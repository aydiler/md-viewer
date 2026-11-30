# Feature: Right-to-left paragraphs keep the row being read

**Status:** ✅ Complete
**Branch:** `feature/rtl-paragraph-rows`
**Date:** 2026-11-30

## Summary

The open point of devlogs 167 and 168. Left-to-right paragraphs and list
items record their wrapped rows, so a live reload that adds a sentence early
in a long one keeps the row being read. A right-to-left paragraph or bullet
(Hebrew, Arabic) was still one unit: the renderer collects its text into an
`RtlBlock` and draws it as one galley (`render_rtl_block`), and nothing
recorded its rows, so the line being read moved by as much as was added.
Now its rows are recorded as well.

## Key Discoveries

### One galley, many pieces

A left-to-right label is one piece of text with one source range. A
right-to-left galley is built from many: the paragraph's text events, soft
and hard breaks, link text, formula placeholders. `RtlBlock::sources` keeps
the source bytes of each text piece (`push_text`), `render_rtl_block` notes
where each lands in the galley's text (`RtlPiece`), and `rtl_source_of` maps
a row's first byte back: exact inside a piece as long as its source, in
proportion inside another, and the end of the last sourced piece for a
link's or formula's text, which has no source of its own. The mapping never
decreases, which `add_rows` relies on.

### The renderer's tests run on stock epaint

The first renderer test failed with rows starting mid-word, the error
growing row by row. The galley had 10,399 glyphs for 7,199 characters. The
`crates/egui_commonmark` workspace has no `[patch]`, so its tests use
crates.io epaint 0.37, which has no bidi layout and lays out right-to-left
text with nearly two glyphs per character (`שלום, עולם!`: 21 for 11). The
app, built with the vendored epaint, has exactly one glyph per character
(checked on Xvfb: 7,199 for 7,199). LESSONS already said the renderer's
tests do not exercise the vendored epaint; it now also names this symptom.

So:
- the long right-to-left tests live in the app crate
  (`a_sentence_added_earlier_in_a_long_rtl_paragraph_keeps_the_line_being_read`,
  `a_long_rtl_paragraph_is_measured_row_by_row`);
- `add_rtl_rows` checks the glyph count against the character count and
  records nothing when they differ, so a crates.io build of the renderer
  keeps the paragraph one unit, as before; the renderer test
  `a_long_rtl_paragraph_without_bidi_layout_stays_one_unit` checks that.

### An item's galley is drawn at its end

At `End(Item)` the rows were stored before `finish_rtl_item` drew the
galley, so a tight right-to-left bullet recorded nothing. The two calls are
swapped; for a left-to-right item `finish_rtl_item` does nothing.

### A scenario at the document's end tests the end anchor

The first Xvfb run paged past the paragraph's end. There the reload follows
the end (`ScrollAnchor::End`), and main and the branch behaved the same.
With the reader in the middle of a 1,500-word paragraph, main moved the view
by the inserted rows (word 0427 to 0409 at the top) and the branch kept the
row (0427 still in the top row, its words sliding along it).

## Architecture

- `ParagraphRows::add_rows(galley_top, galley, source_of)`: the row walk;
  `add_label` is it with the exact-or-proportional mapping it always had.
- `RtlBlock::sources`, `RtlBlock::push_text`.
- `RtlPiece`, `RtlPlaced`, `rtl_source_of`.
- `render_rtl_block` returns the pieces with the galley and its rect;
  `render_rtl_item` returns the placed galley with the checkbox toggle.
- `add_rtl_rows`, called after the galley is drawn at `End(Paragraph)` and in
  `finish_rtl_item`.
- `paragraph_rows` opens for right-to-left paragraphs and items too; still
  not in table cells, nor for headings.

## Testing

- App:
  - the line being read is kept for a one-line paragraph, in a quote, after a
    left-to-right item's lead, in a tight bullet, hard-wrapped, and with
    links between the words;
  - the rows tile, follow one another and each starts at a word.
- Renderer: on stock epaint a long right-to-left paragraph stays one unit; a
  short one is one unit.
- Mutants, each fails a test:
  - rows still closed for right to left;
  - the piece offset ignored;
  - link text mapped to the block start;
  - no glyph-count guard.
- Xvfb:
  - the 1,500-word Hebrew paragraph, before and after an insert at its
    start, on main and the branch (above);
  - a mixed right-to-left document (links, inline math, tight and loose
    lists, a task item, a quote, a table) is pixel-identical to main.
- `scripts/scroll-regression.sh`, `scripts/visual-regression.sh`.

## Future Improvements

- Headings record no rows; one wrapped over several rows moves as one.
- Right-to-left table cells record none, as left-to-right ones.
