# Fix: a table inside a quote is drawn as a table, and no longer leaks table mode

**Status:** ✅ Complete
**Branch:** `fix/quote-tables`
**Date:** 2026-12-08
**Lines Changed:** renderer `pulldown.rs` +48 −3; tests +542 (`quote_tables.rs` new, `quote_split_points.rs`); docs

## Summary

Devlog 228 found that a GFM table inside a blockquote leaves `CommonMarkViewerInternal::is_table` set for the rest of the document. Both quote paths lay their events out through `event()` alone:
- `quote_event`, the open frame of a top-level quote (devlog 136);
- `quote_events`, the collected path of alerts and of quotes inside list items, definitions and footnotes.

Neither runs `process_event`, which is where `table()` takes a table: it consumes the table's events, draws it and resets the flag. So two things went wrong, and the second turned out much worse than devlog 228 thought:
1. **The table was not drawn as one.** `start_tag(Tag::Table)` set `is_table`, and the cells went through `event()`'s table-mode text path as wrapping labels, `end_tag(TableCell)` adding two spaces. They were painted on top of each other, all at one position.
2. **Everything after the quote was missing.** `is_table` stayed set, and `process_event` calls `table()` after every event. The first event after the quote therefore ran `table()`, whose `parse_table` collects events up to an `End(Table)` that never came: it took the rest of the document. With no table rows in it, `table()` drew nothing and returned. A stream that ends inside a table is not cached (`parsed_table` keeps only a complete parse), so every pass did it again. A 1 MB document with a quoted table near the top measured 147 pt: its title, the quote and the piled-up cells, then nothing, while each frame still copied the whole megabyte of events (10 ms).

Both quote paths now hand a table to `table()`, as `process_event` does.

## Features

- [x] `quote_event` and `quote_events` draw a table with `table()`
- [x] A pass can start right after a table in an open quote (`quote_boundary`)
- [x] `end_tag(TagEnd::Table)` resets `is_table` (guard)
- [x] Tests: drawn as a table in every container, split points after the quote, spacing after a quote, progressive geometry, find bar
- [x] Timing before / after on a 1 MB document
- [x] Docs: ARCHITECTURE, LESSONS, CHANGELOGs

## Key Discoveries

- **The leak swallowed the document, it did not only slow it down.** Devlog 228 read the leak as "no split points after the quote". Probing main with the new tests showed that nothing after a quoted table is painted at all: `table()` runs after every event in `process_event`, and with the flag left set the next block's call parsed the rest of the stream as one table. Its header row had no cells, so `num_cols == 0` drew nothing. The 200 paragraphs after an alert ending in a table, a heading after it, and in the 1 MB document 5,580 sections were simply gone.
- **A later table took everything before it.** In the real app (main's release build, a document with five quoted tables) the first quote's cells ran together on one line. The next `table()` call, from the first event after that quote, collected events up to the alert table's `End(Table)`: the alert's quote start, its `[!NOTE]` marker and its first paragraph became part of a made-up table whose header read "[!NOTE] An alert with a table:Key". The list item's quote and a wide quoted table came out the same way, a right-to-left table was drawn as a column of letters down the pane's right edge, and the heading and paragraph after the last quote were missing, though the outline listed them. A 1 MB document with one quoted table near the top showed its title and the quote, nothing else, while the outline listed 5,580 sections and the top bar counted 189,744 words; End did nothing.
- **The collected quote never runs out inside the quote.** `delayed_events` keeps the closing `End(BlockQuote)` in the collected events, so `table()` in `quote_events` always sees an event after the table and never clears `should_end_newline_forced`, the document-end rule. The plan's save and restore of that flag was not needed; a stream that does end inside the quote has nothing after it, where clearing the flag is right.
- **`quote_event` counts depth from the events it sees.** `table()` takes the table's `End(Table)`, so after it the open quote lowers its depth itself; without that a table left the quote one level deep and no quote boundary followed it (the mutant fails the geometry and slice tests).
- **The guard works on its own.** With `table()` removed from `quote_event` (a mutant), `end_tag(TagEnd::Table)` resetting the flag was enough to bring back the split points and the rest of the document; only the table drawing test failed. It is kept as a guard for any future path.

## Architecture

Renderer only (`crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs`); no app change.

- `quote_event`: after `event()` on a `Start(Table)`, `self.table(events, cache, options, &mut quote.prepared.content_ui, max_width, Some(start))`, then `quote.depth -= 1` (saturating).
- `quote_events`: the same with the collected iterator (`Peekable<Enumerate<vec::IntoIter<…>>>`, the `EventIteratorItem` `table()` takes).
- `run_events`: `quote_boundary` is `(is_block_end || is_atomic_table) && …`, as `safe_for_split`; its `split_index` is already the next event's for an atomic table.
- `end_tag(TagEnd::Table)`: `self.is_table = false`.

`table()` itself is unchanged: it is keyed by the table's source start (`markdown_table_id`), so its parse cache (devlog 134), measurements (devlog 131), find-bar row positions (devlog 135) and row units (devlog 162) work in a quote as elsewhere, and its width cap at the column (`scrollbar_gutter`) takes the quote frame's inner width.

## Testing Notes

New `tests/quote_tables.rs`, red on main, green now:
- `a_table_in_every_kind_of_quote_is_drawn_as_a_table`: a top-level quote, an alert, a quote in a list item and a nested quote; rows one below the other, each column's cells at one x, parsed once (`tables_parsed_for_test`), the text after the quote below the table. On main every cell was at one position.
- `the_blocks_after_a_quoted_table_have_split_points`: 200 paragraphs after the quote; main had 2 split points.
- `the_text_after_a_quote_ending_in_a_table_is_spaced_as_after_any_quote`: the gaps and x of the paragraphs after a quote ending in a table equal those after one ending in a paragraph. On main they were not painted.
- `a_match_deep_in_a_quoted_table_has_its_rows_position`: the find bar's computed row position in a 300-row quoted table equals the laid-out one.
- `timing_a_megabyte_with_a_quoted_table` (ignored): the first frame and a painted frame at the middle.

Added to `tests/quote_split_points.rs`, with `document_with_tables()` (a 300-block quote, a table every 25 blocks, the first block one): measured in steps it ends with the one-shot geometry and a boundary after every block but the last (main: 0 of 299), and a slice starting right after a table paints where one pass does, y and x.

Hand mutants (against `quote_tables` and `quote_split_points`):

| Mutant | Result |
|---|---|
| no `table()` in `quote_event` | killed (2 tests) |
| no `table()` in `quote_events` | killed (1 test) |
| no `depth -= 1` after a table | killed (2 tests) |
| `quote_boundary` without `is_atomic_table` | killed (1 test) |
| no guard reset at `End(Table)` | survives, as expected: no path reaches it now |

Timing (`--release`, renderer test, median of 5, 1,000,156 bytes, a quoted table near the top):

| | main 9c58e22 | branch |
|---|---|---|
| first frame | 27.7 ms | 14.1 ms |
| painted frame at the middle | 10.7 ms, nothing painted (extent 147 pt) | 0.2 ms (Section 2919 at 381,134 of 762,308 pt) |
| load | 6.6 | 7.5 |

Checks: the renderer's CI steps (clippy for the three crates, tests with the app's features, both backend configurations, the macros and the vendored epaint) and its tests with default features (481 passed), the app's tests (405 passed; no app file changed), clippy `--all-targets -D warnings`, fmt for both manifests. Guards on Xvfb, one at a time: scroll-regression and visual-regression PASS, typing-regression PASS in all 4 scenarios on a release build.

Real app on Xvfb (release builds, a copy of the settings):

| Document | main | branch |
|---|---|---|
| five quoted tables (quote, alert, list item, wide, right to left) | cells run together; later tables swallow the text before them; the RTL table a column of letters; "After the quotes" missing | every table with rows and columns; the RTL table right-aligned; the text after shown |
| 1 MB, a quoted table at the top | title and the quote only; End does nothing | Page Down ×20 to Section 90, End to "The end", an appended paragraph shows at the bottom after the live reload |

## Future Improvements

- [ ] The `commonmark!` macro generator (`egui_commonmark_macros/src/generator.rs`) has the same pattern: its blockquote lays the quote's events out without `table()`. md-viewer does not use the macro.
