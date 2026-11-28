# Perf: a large table stops copying all its events on every frame

**Status:** 🚧 In progress
**Branch:** `perf/table-parse-cache`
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
- [ ] Measured before/after
- [ ] Xvfb: document pane identical to main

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

## Key Discoveries

- `Cloned`, `Map` and `Enumerate` don't override `nth`; skipping through them
  calls `next` and clones every skipped event. `Peekable::nth` and
  `Enumerate::nth` do forward to the inner iterator's `nth`.
