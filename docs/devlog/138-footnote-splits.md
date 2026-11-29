# Fix: footnote definitions: one block, and their later blocks on their own rows

**Status:** ✅ Complete
**Branch:** `fix/footnote-splits` (PR #316)
**Date:** 2026-11-29

## Summary

A footnote definition turns the newline rules off for its body
(`Tag::FootnoteDefinition`). `run_events` recorded split points inside it like
anywhere else, so a viewport slice or a resumed measurement that started
inside a long footnote began from a fresh renderer with the rules on and laid
the rest of the note out differently from one pass from the top: in a long
quote inside a footnote, "note quote 14 line" painted at 534 instead of 129,
and stepped measurement recorded different split points. Found while
building #313 (devlog 136); also on 0.3.15.

## Fix

An `in_footnote` flag, set at `Start(FootnoteDefinition)` and cleared at its
end; `safe_for_split` and `item_boundary` require it to be false, so a footnote
definition is one block. Quote boundaries are already kept out by #313's gate
on the newline rules. A long footnote is now laid out whole whenever part of
it is on screen; footnotes are short.

## Found while verifying: a footnote's later blocks ran on in one row

On Xvfb, the branch above laid the 300-line quote inside a footnote out in
two columns at every scroll position. That is how one pass from the top lays
it out on `main` too: the definition turns the newline rules off for its whole
body, not only for the first paragraph that sits on the number's row, so
every later paragraph and quoted line ran on in that row. `main` only looked
right where a slice happened to start inside the footnote with fresh rules.
Making slices agree with one pass would have made long footnotes consistently
wrong, so this PR fixes the layout too:

- `footnote_lead_done` is set when the definition's first paragraph ends
  (outside a list). When the next block starts (paragraph, heading, quote,
  code block, list, table, HTML), the newline rules come back and the lead's
  row is ended, as its closing newline would; the block then lays out as it
  would outside a footnote.
- `TagEnd::FootnoteDefinition` ends the row only if no later block already
  did, so a footnote of one paragraph is laid out exactly as before.
- A quote inside a footnote keeps the collect-all path (`!self.in_footnote`
  in `blockquote()`).

## Tests

`tests/footnote_split_points.rs` (5): a slice inside a long footnote with a
quote, a list and 300 paragraphs paints where one pass does; the same for a
footnote holding a 400-line quote (failed on `main`); stepped measurement ends
with the one-shot geometry (failed on `main`), with exactly one split point for
the whole definition and the blocks after it split again.

Plus: a footnote's second paragraph and its quote's lines each start on a row
of their own (failed on `main`: the second paragraph shared the first's row),
with positions pinned; footnotes of one paragraph keep the positions measured
on `main`.

Mutations, all caught: no gate on block splits, no gate on item boundaries,
the flag not cleared at the definition's end, later blocks keep the rules off,
the footnote's end always ends the row, the lead never marked done, a quote in
a footnote not kept whole.

## Verification

- Renderer suites with default features and with the app's feature set,
  backend unit tests, app tests, clippy (no new warnings),
  `visual-regression.sh` and `scroll-regression.sh`: all pass.
- Xvfb, release builds of `main` and the branch: a document with 80
  paragraphs and five one-paragraph footnotes is pixel-identical after
  opening, wheel scrolling and two Page Down steps. A document with a footnote
  holding a 300-line quote shows one quoted line per row at every scroll
  position on the branch; on `main` the same lines ran on in two columns
  unless the view started inside the footnote.
