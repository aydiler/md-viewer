# Perf: the four index walks after the renderer's parse run in parallel

**Status:** ✅ Complete
**Branch:** `perf/index-walks`
**Date:** 2026-12-07
**Lines Changed:** +255 / -7 in `egui_commonmark/src/parsers/pulldown.rs` (96 lines of code, 153 of tests), +1 / -1 in `docs/ARCHITECTURE.md`

## Summary

`CommonMarkViewerInternal::parsed_events` builds four indexes over each new event stream, one after another: `rtl_block_starts`, `alert_quote_starts`, `details::folding_map` and `misc::footnote_index`. At 3 MB they take about 15 ms together (devlog 222), on top of `parse_events`. In Split mode that is part of the first preview pass after an edit, which decides whether the preview follows typing live (`SPLIT_LIVE_BUDGET`, 32 ms, devlog 215). At 1 MB that pass is 31–32 ms, right at the limit.

Merging the walks into one pass would mean rewriting the two that look ahead (`rtl_block_starts`, `alert_quote_starts`) as state machines. Each walk only reads the shared slice and returns owned data, so this PR runs them on scoped threads instead and leaves every rule as it is.

Step 1 also measures two other candidates before anything changes:
- a stream that borrows its texts from an owned copy of the source (devlog 224's Future Improvements; a separate PR if it clears its bar);
- `hash_content` (SipHash) against `egui::util::hash` (ahash).

## Features

- [x] Step 1: timing tests `index_walks_cost_on_a_large_document` (pulldown.rs) and `borrowed_stream_prototype_on_a_large_document` (latex_delimiters.rs, kept on the devlog 226 branch only), both `#[ignore]`
- [x] `stream_indexes`: the four walks on scoped threads from `THREADED_WALK_EVENTS` (20,000) events up, in a row below it, on wasm32, or for a walk whose thread could not be spawned
- [x] Tests: the same indexes threaded and in a row; the gate
- [x] Mutants: 5, all caught

## Step 1: what each candidate saves

The renderer's release lib tests (`cargo test --release -p egui_commonmark_extended --features math --lib`), best of three:

| At 3 MB | Before | Candidate | Saved |
|---|---:|---:|---:|
| The four walks, in a row vs on threads | 14.15 ms | 5.74 ms | 8.4 ms |
| `hash_content`, SipHash vs `egui::util::hash` (ahash) | 0.41 ms | 0.19 ms | 0.2 ms |
| `parse_events` + drop, owned vs a borrowed-stream prototype | 88.6 ms | 69.8 ms | 18.9 ms |

The walks at the other sizes: 3.68 → 1.62 ms at 1 MB (183,348 events), 1.01 → 0.56 ms at 300 KB (56,166 events). Spawning three empty scoped threads costs 0.05–0.06 ms.

Each change had a bar of about 3 ms at 3 MB, and the borrowed stream (a bigger refactor) one of 8 ms:
- the walks clear it, and are this PR;
- the hash swap does not (0.2 ms), and was dropped;
- the borrowed stream clears it, and is devlog 226, a separate PR.

## Key Discoveries

### Threads, not one merged walk

Two of the walks look ahead from a block's start before they decide on it: `rtl_block_starts` reads the block's inline content up to its first strong character (`block_is_rtl`), and `alert_quote_starts` reads a quote's text up to its first end tag or line break for a leading `[!`. Merging the four into one pass means rewriting those two as state machines and every rule with them. All four only read `&[(Event, Range)]` and return owned, `Send` data, so `std::thread::scope` runs them side by side without touching a rule. `folding_map` is the longest (6.9 ms at 3 MB), so it stays on the calling thread and the others go beside it; the wall time is about the longest walk plus the spawns.

### SipHash costs nothing here

I expected `hash_content` (std's SipHash over the whole text, once per new text) to cost 1.5–3 ms at 3 MB. It costs 0.41 ms, and ahash 0.19. Not worth a change.

### A walk that cannot run on a thread runs anyway

`Builder::spawn_scoped` returns an error instead of panicking when the OS refuses a thread. `.ok()` keeps that as `None`, and the walk runs on the calling thread after `folding_map`. A walk that panics on its thread is re-raised with `resume_unwind`, as it would have panicked in a row.

## Architecture

### New (renderer, `parsers/pulldown.rs`)

```rust
struct StreamIndexes { rtl, alerts, details: DetailsMap, footnotes: FootnoteIndex }
const THREADED_WALK_EVENTS: usize = 20_000;          // not on wasm32
thread_local! { static THREADED_WALKS: Cell<usize> } // streams walked on threads, for the gate test
fn stream_indexes(events, text, details, headings) -> StreamIndexes;
fn walk_in_a_row(..) -> StreamIndexes;
fn walk_on_threads(..) -> StreamIndexes;             // not on wasm32
```

`parsed_events` calls `stream_indexes` and stores its four fields where it stored the four walks' results. The walks themselves are unchanged.

## Testing Notes

- `indexes_walked_on_threads_equal_those_walked_in_a_row`: the corpus of devlog 222, `blockquotes.md`, a text with every index (right-to-left paragraph, heading, item and table cell, an alert, a plain quote, `<details>`, two footnotes) once and 400 times, and `large_document(300_000)`, each in all four `details` / `heading_folding` combinations. It checks the large inputs really fill each index (over 1,000 right-to-left starts, 400 alerts, 400 regions, 800 footnotes), so the comparison is not of empty sets.
- `only_a_large_stream_is_walked_on_threads`: one event under the gate leaves `THREADED_WALKS` alone, the gate itself raises it by one.
- Mutants, each caught: the gate inverted; the gate off by one; the right-to-left and alert results swapped; the alert thread running the right-to-left walk; the threaded `folding_map` with its two flags swapped.
- Against main (e1e327c): screenshots of five documents (right-to-left blocks, an alert, `<details>`, footnotes and folding; split prose and entities; wikilinks; front matter and LaTeX; 3 MB) differ in 0 pixels. The test inventories (`-- --list`, app, renderer with the app's features, backend) lose nothing; the renderer gains the three tests above. The typing guard passes (saves 0.13 s after the last key, limit 0.8 s), and so do the scroll and visual guards.
- The wasm32 target is not installed here and CI builds no wasm, so the `cfg(target_arch = "wasm32")` side is not compiled by anything. It is the code that ran before, `walk_in_a_row`.

### What the walks save

The renderer's release lib tests, with nothing of mine running:

| The four walks | In a row | On threads |
|---|---:|---:|
| 300 KB (56,166 events) | 1.12 ms | 0.47 ms |
| 1 MB (183,348 events) | 3.53 ms | 1.51 ms |
| 3 MB (546,018 events) | 13.26 ms | 5.13 ms |

What the app sees: the first Split preview pass after a keystroke (`split_mode_edit_cost_on_a_large_document`, `--profile release-dev`, mimalloc). Test binaries of main (e1e327c), this branch and devlog 226's branch, run in rotation 20 times each, so none always runs first. Medians, the range in parentheses:

| Document | main | this branch |
|---|---:|---:|
| 300 KB | 14.9 ms (14.4–15.5) | 14.0 ms (13.7–15.3) |
| 1 MB | 30.5 ms (29.3–35.7) | **28.2 ms** (26.8–32.1) |
| 3 MB | 184 ms (124–428) | 166 ms (111–454) |

At 1 MB the pass was at the edge of `SPLIT_LIVE_BUDGET` (32 ms), so a 1 MB document flipped between a live preview and one that waits for a pause; it now has about 4 ms to spare. The 3 MB pass is far over the budget either way, and its spread is the bimodal one devlog 224 saw.

## Future Improvements

- [ ] `parse_events` itself is the larger part of `parsed_events`. Devlog 226 makes its texts borrow from the stream's own copy of the text.
