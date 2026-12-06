# Perf: the renderer's parse of a new text, 327 → 87 ms at 3 MB

**Status:** ✅ Complete
**Branch:** `perf/renderer-parse`
**Date:** 2026-12-06
**Lines Changed:** `crates/egui_commonmark/egui_commonmark/src/parsers/latex_delimiters.rs` (an opener test, a bounded walk, tests), `crates/egui_commonmark/egui_commonmark_backend/src/pulldown.rs` (a prefix test, a test), `crates/egui_commonmark/egui_commonmark/src/parsers/pulldown.rs` (a timing test)

## Summary

Every new text the preview shows goes through `CommonMarkViewerInternal::parsed_events`: a file load, a live reload, and in Split mode every edit the preview takes (devlog 213, 215). On a 3 MB document that took 327 ms, while pulldown-cmark's own parse of the text takes 25 ms. Two steps cost most of it, and both did their work for nothing on almost every text:

- `latex_delimiters::find_rewrites` (219 ms). The app enables `math`, so the renderer looks for LaTeX-style `\(…\)` / `\[…\]` pairs to rewrite as `$…$`. To know where those may sit it parses the whole text a second time (`context_ranges`), then for every block walks the whole list of protected ranges (inline code, HTML, code blocks) in `unprotected_runs`: blocks × protected ranges, 33,092 × 16,546 here (550 million steps). It did all of that even for a text with no `\(` or `\[` at all, where `scan_run` can never rewrite anything.
- `front_matter_end` (14 ms). It builds a `pulldown_cmark::Parser` to read the first event and see whether it is a metadata block. `Parser::new_ext` runs pulldown's block pass over the whole text first, so every text paid a third of a parse to learn that it has no front matter.

Now `find_rewrites` returns at once for a text without an opener, `unprotected_runs` starts at the first protected range that can touch the block (binary search) and stops at the first that starts past it, and `front_matter_end` builds the parser only for a text that starts with `---` or `+++`. Each change keeps the output the same: the tests compare it with the old code on the renderer's example documents and crafted texts.

## Features

- [x] `has_opener(text)`: `find_rewrites` runs only for a text that holds `\(` or `\[`.
- [x] `unprotected_runs`: `partition_point(|p| p.end <= range.start)`, then `break` at the first `p.start >= range.end`.
- [x] `front_matter_end`: `None` unless the text starts with `---` or `+++`.
- [x] Tests: `unprotected_runs_match_the_full_walk` (every block `0..=27` against a fixed merged list), `rewrites_match_the_full_walk_on_every_document` (the nine example documents, eleven crafted texts and a 200-section one, against the old `find_rewrites`), `front_matter_end_matches_the_parser_without_building_it` (twenty texts × four flag sets, against the parser).
- [x] Timing test `parse_cost_on_a_large_document` (`#[ignore]`), step by step.

## Measurements

`cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture parse_cost`, best of 3, a generated 3 MB document (546,018 events: headings, paragraphs with inline code and links, lists, code blocks, tables, quotes):

| Step | main | this branch |
|------|-----:|------------:|
| pulldown-cmark alone | 25.1 ms | 25.4 ms |
| `front_matter_end` | 14.2 ms | 0.0 ms |
| `find_rewrites`, no `\(` | 218.8 ms | 0.1 ms |
| `find_rewrites`, one `\(x\)` | 219.2 ms | 25.1 ms |
| `parse_events`, no `\(` | 293.1 ms | 68.1 ms |
| `parse_events`, one `\(x\)` | 306.1 ms | 95.7 ms |
| `rtl_block_starts` / `alert_quote_starts` / `folding_map` / `footnote_index` | 4.4 / 2.2 / 8.3 / 2.4 ms | 4.1 / 2.1 / 6.9 / 2.0 ms |
| **`parsed_events`, no `\(`** | **326.9 ms** | **87.2 ms** |
| **`parsed_events`, one `\(x\)`** | **331.2 ms** | **121.3 ms** |

What a user sees: the app's `split_mode_edit_cost_on_a_large_document` (`--profile release-dev`, the app's test binary built once against main's renderer and once against this branch's, run alternately three times each with nothing else building). The first preview pass after a keystroke in Split mode parses the new text:

| Document | main | this branch |
|----------|------|-------------|
| 300 KB | 21.5 / 21.6 / 21.3 ms | 15.9 / 16.1 / 16.2 ms |
| 1 MB | 73.9 / 75.2 / 73.1 ms | 35.0 / 35.9 / 37.2 ms |
| 3 MB | 418.3 / 412.4 / 412.8 ms | 92.4 / 88.3 / 93.8 ms |

A steady pass (no new text) stays at 4.5–6 ms. The app's own re-parse after a pause (outline, links, word count) goes through `parse_with_front_matter` too and drops from 67–75 ms to 55–66 ms at 3 MB (`front_matter_end`). Above `SPLIT_LIVE_BUDGET` (32 ms) the preview waits for a pause in typing (devlog 215); a 1 MB document is now just above it, a 300 KB one well below.

## Key Discoveries

### A pass that can only act after a marker should look for the marker first

`find_rewrites` was correct and its second parse was needed, but only for a text where `scan_run` could find something. `scan_run` records a rewrite only when a closer completes a pending opener, and an opener is the two bytes `\(` or `\[` (with an even number of backslashes before it). A text without either substring can have no rewrite, so the test `text.contains("\\(") || text.contains("\\[")` is exact, and costs two vectorised substring searches (0.1 ms at 3 MB).

### The walk that made one `\(` cost 200 ms

With an opener present the old code still cost 219 ms, nearly all of it in `unprotected_runs`, which skipped the protected ranges before and after each block with `continue` instead of not visiting them. `context_ranges` leaves the list sorted by start and merged (touching ranges too), so the ranges neither overlap nor touch: their ends increase as their starts do. The ranges that end before a block are therefore a prefix (`partition_point`), and once one starts at or past the block's end, all later ones do (`break`). The old `p.end <= cursor` test never skips anything after that prefix: each range visited sets `cursor` to its end, and the next one ends later. With the walk bounded, the 25 ms left is `context_ranges`' parse.

### Where a metadata block can start

pulldown-cmark 0.13 opens a metadata block in `parse_block` only when the line's indent is 0 (`firstpass.rs`, "metadata blocks cannot be indented") and `scan_metadata_block` sees exactly three `-` (YAML flag) or `+` (pluses flag) followed only by whitespace on the line. `front_matter_end` takes it only when it is the first event and starts at byte 0, which needs no container marker and no blank line before it. So the text's first three bytes are `---` or `+++`. A byte-order mark is not skipped by pulldown-cmark, so `\u{feff}---` has no front matter with or without the test; the equivalence test includes it.

### What was not worth changing

The plan also had `rtl_block_starts` stop at a block's first left-to-right character and count inline code without copying it into segments: 4.4 → 4.1 ms, within the run-to-run spread, so it was left out. The other indexes are 2–7 ms each. A gate on `[^` for `footnote_index` or `[!` for `alert_quote_starts` would save about 2 ms; `folding_map`'s `<details>` half does no work on a text without HTML blocks, and its heading half is needed for folding, so neither was added.

## Architecture

### New Functions

| Function | Purpose |
|----------|---------|
| `latex_delimiters::has_opener(text)` | Whether the text holds `\(` or `\[`, the only places `scan_run` starts a pair |

`find_rewrites` and `Rewrite` are `pub(super)` for the timing test in `pulldown.rs`.

## Testing Notes

- Renderer: `cargo test` in the CI configurations (default features, `$RENDERER_FEATURES`, the backend without and with all features, the macros crate, and `$RENDERER_FEATURES` on the vendored epaint, lockfile restored after): all pass. The three equivalence tests run in each.
- Renderer clippy, as CI runs it: no warning in the lines this branch adds (the existing ones in `misc.rs`, `html_table.rs` and elsewhere are unchanged).
- App: `cargo test` 394 passed, 13 ignored; clippy `-D warnings` and fmt (app and renderer) clean.
- Mutants, each turning a test red: `has_opener` always false; only `\(` as an opener; `partition_point` on `start` instead of `end`; no `break`; `front_matter_end` gated on `---` only; gated on `----`.
- Screenshots on Xvfb (1280×900), main's release-dev app against this branch's, `compare -metric AE`: 0 differing pixels for a document with YAML front matter, `\(…\)` inline, `\[…\]` display, the delimiters in inline code, a code block, inline HTML and a table cell; one with TOML front matter and `\[a = b\]`; one starting with a `----` rule (no front matter); and the 3 MB document.
- `scripts/scroll-regression.sh` and `scripts/visual-regression.sh`: PASS.

## Future Improvements

- [ ] `parse_events` still takes 68 ms where pulldown-cmark takes 25: `parse_owned` turns every event into an owned one (`into_static` allocates each borrowed text), `settle_wikilinks` and `coalesce_adjacent_text` copy the stream again. Keeping borrowed events against an `Arc<str>` of the text, or coalescing in place, would take most of it.
- [ ] With a `\(` the text is still parsed twice (`context_ranges`, then the rewritten copy). One parse could collect the protected ranges and blocks, and the rewritten text be parsed only when a pair was found.
- [ ] The four index walks (`rtl_block_starts`, `alert_quote_starts`, `folding_map`, `footnote_index`, 15 ms together) could be one pass.
- [ ] The app's `add_wikilinks` runs the renderer's whole `parse_events` again for a text holding `[[`; it could take the renderer's cached stream.
- [ ] Seen in the screenshot comparison, on main as on this branch: `<span>\(inside HTML\)</span>` shows as `<span>$inside HTML</span>`, an opening dollar and no formula. Text between inline HTML tags is not among the protected ranges, so the pair is probably rewritten and the result then fails to parse as math; the cause was not looked into.
