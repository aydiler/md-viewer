# Perf: a large table stops copying all its events on every frame

**Status:** ✅ Complete
**Branch:** `perf/table-parse-cache` (PR #311)
**Date:** 2026-11-28

## Summary

After #308 a settled table measures nothing while it scrolls, but a 1 MB table
still cost 37 ms per frame, against about 0.5 ms for prose. Devlog 131's
callgrind found two per-frame costs proportional to the whole table:
`parse_table`, which copies every event of the table into header, rows and
cells (30 % of all instructions), and the viewport slice's `to_vec()` of its
events, which holds the whole table when a table is on screen.

## Features

- [x] `SharedEvents`: iterates the shared stream in place, `nth` jumps without cloning
- [x] Slice and measuring passes use it instead of `to_vec()` / `iter().cloned().enumerate()`
- [x] Parsed table kept in `CommonMarkCache` for the cached stream, its events skipped on a hit
- [x] Tests, mutations
- [x] Measured before/after
- [x] Xvfb: document pane identical to main

## Measured

Release probe builds, Xvfb, `main` (1f6494f) and the branch alternating, 3
rounds, load average 8–18 on 16 cores. Walk median per frame and the first
frame:

| document | main, per frame | branch, per frame | main, first frame | branch, first frame |
|---|---|---|---|---|
| one table, 1 MB | 27.7–30.5 ms | 0.7–0.9 ms | 0.84–1.45 s | 0.77–0.90 s |
| one table, 200 KB | 6.0–6.7 ms | 0.5–0.6 ms | 180–346 ms | 190–238 ms |
| prose 1 MB (control) | 0.7–0.8 ms | 0.7–0.8 ms | 43–46 ms | 44–46 ms |

## Verification

- Renderer suites with default features and with the app's feature set,
  backend unit tests, app tests, clippy (no new warnings),
  `visual-regression.sh` and `scroll-regression.sh`: all pass.
- Xvfb, `main` and the branch on a 400-row table: the document pane is
  pixel-identical (0 px) after opening, dragging the Note column narrower,
  wheel scrolling, Page Down, a find-bar search and a live edit that makes a
  row taller.

## Architecture

- `SharedEvents` (backend `pulldown.rs`): yields `events[start..end]` with
  absolute indices, one clone at a time; `nth` is an O(1) jump.
- `ParsedTable` (backend `pulldown.rs`, with `TableRow`/`TableCell`): rows
  with the header first, empty rows dropped, `has_header`, `num_cols`, and
  `event_count`, the events from after `Start(Table)` up to its `End(Table)`.
- `CommonMarkCache::parsed_tables`, by table id, each with the content hash it
  was parsed from: `parsed_table` / `store_parsed_table`. Emptied whenever
  the cached events change to another text, so it only ever holds the current
  document's tables. Not egui temp data: table ids contain the source offset,
  so every edit above a large table would have left another full copy behind.
- `parsed_table()` (renderer): on a hit, `nth(event_count - 1)` and a
  `debug_assert` that the skip ended on `End(Table)`; on a miss, `parse_table`
  through a counting `inspect`, `into_static()`, and a store only when the
  parse ended on `End(Table)`.
- `tables_parsed_for_test()`, a thread-local counter.

## Tests

`tests/table_parse_cache.rs` (5): scrolling a settled 2,000-row table parses
nothing and paints the deep rows in order; the block after a skipped table is
a heading below the last row and the document height equals the parsing
frame's; an edit inside the table and one above it both parse again; two
tables keep their own rows; a table at the end of the document and one after
a list. Backend unit tests: `SharedEvents` against `next` for every start and
skip length, and through `Peekable`.

Mutations, all caught: skip one event too few, one too many, a parse not keyed
by content, never stored, `nth` off by one. Skipping one too few first went
uncaught by the new tests: the leftover `End(Table)` reaches the outer loop as
a harmless block end. The `debug_assert` on the skip's last event now catches
it in every test.

## Found on the way (also on `main`)

- **A find-bar jump to a match deep inside a large table doesn't scroll to
  it.** The bar reports the match (1/1 for "for row 350" in a 400-row table),
  but the view stays at the table's top. A table is one block, so the jump
  scrolls to its measured top, and egui_extras never lays out the matching
  row there, so its position is never recorded. Identical on `main`.

## Key Discoveries

- `Cloned`, `Map` and `Enumerate` don't override `nth`; skipping through them
  calls `next` and clones every skipped event. `Peekable::nth` and
  `Enumerate::nth` do forward to the inner iterator's `nth`.
- Egui temp data keyed by table id would have leaked: the id contains the
  source offset, so an edit above a large table makes a new key and leaves
  the old copy behind.

## Future Improvements

- A find-bar jump into a large table (above).
- The first frame still measures every row of a table once.
- Huge blockquotes (20 ms per frame at 1 MB) are still one block.
