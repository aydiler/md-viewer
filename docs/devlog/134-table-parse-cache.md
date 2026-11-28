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
- [ ] Parsed table cached per content id, its events skipped on a hit
- [ ] Tests, mutations
- [ ] Measured before/after
- [ ] Xvfb: document pane identical to main

## Key Discoveries

- `Cloned`, `Map` and `Enumerate` don't override `nth`; skipping through them
  calls `next` and clones every skipped event. `Peekable::nth` and
  `Enumerate::nth` do forward to the inner iterator's `nth`.
