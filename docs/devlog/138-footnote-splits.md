# Fix: a pass that starts inside a footnote definition

**Status:** 🚧 In progress
**Branch:** `fix/footnote-splits`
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

## Tests

`tests/footnote_split_points.rs` (3): a slice inside a long footnote with a
quote, a list and 300 paragraphs paints where one pass does; the same for a
footnote holding a 400-line quote (failed on `main`); stepped measurement ends
with the one-shot geometry (failed on `main`), with exactly one split point for
the whole definition and the blocks after it split again.

Mutations, all caught: no gate on block splits, no gate on item boundaries,
the flag not cleared at the definition's end.
