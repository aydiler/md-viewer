# Perf: `wikilink_destinations` reads the parse as it goes, 58 → 26 ms at 3 MB

**Status:** ✅ Complete
**Branch:** `perf/parse-events`
**Date:** 2026-12-06
**Lines Changed:** `crates/egui_commonmark/egui_commonmark/src/parsers/latex_delimiters.rs` (+205 −15: `visit_events`, `normalized`, `viewer_options`; the rest tests and the timing test), `parsers/wikilinks.rs` (+88 −17: `wikilink_destinations`, `settle_wikilinks` generic over the event lifetime, a test), `parsers/pulldown.rs` (`large_document` shared), `src/main.rs` (one timing row), `docs/ARCHITECTURE.md`, `docs/LESSONS.md`

## Summary

After devlog 222 the renderer's parse of a new 3 MB text spends about twice pulldown-cmark's own time in `parse_events`: every event made owned (`into_static`), wikilinks settled, adjacent text joined, all collected into one Vec. The plan was to make that cheaper in three ways, keeping each only if it saved at least ~3 ms at 3 MB:

1. reserve the stream's Vec up front;
2. join a run of text pieces into one growing buffer instead of a new String per piece;
3. let `wikilink_destinations` read the parse as it goes instead of building the owned stream.

Measuring first (`parse_events_breakdown_on_a_large_document`) settled it: only the third pays. The app calls `wikilink_destinations` for every text holding `[[` (`LinkCollector::add_wikilinks` on load and on Split's re-parse after a pause, and per note in the backlinks scan), and it built the whole owned, coalesced stream of 546,018 events only to read the `Start(Link)` of each wikilink. It now walks pulldown-cmark's borrowed events of the same text (or of its LaTeX-normalized copy) through `settle_wikilinks`, with no `into_static`, no Vec and no joining: 58 → 26 ms.

The renderer's own `parse_events`, and so the Split preview's first pass after an edit, is unchanged.

## Features

- [x] `latex_delimiters::visit_events(text, math, frontmatter, wikilinks, visit)`: every event `parse_events` reads, in order, borrowed (wikilinks settled, adjacent text not joined, ranges not mapped back).
- [x] `normalized` (the LaTeX-normalized copy and its offset map, or `None`) and `viewer_options` (the parse's options), shared by `parse_events`, `parse_owned` and `visit_events`.
- [x] `settle_wikilinks<'a>` takes and gives `Event<'a>`, so it settles a borrowed parse too.
- [x] `wikilink_destinations` on `visit_events`.
- [x] Tests against the old code:
  - `destinations_match_those_of_the_owned_stream`: the old `wikilink_destinations` kept as a test reference, over the shared corpus and thirteen crafted texts, in all four flag combinations;
  - `visit_events_reads_what_parse_events_keeps`: the visited events equal `parse_events`' with adjacent texts joined on both sides, in all eight flag combinations.
- [x] `equivalence_corpus()`: #415's corpus, now shared by its test and these two.
- [x] Timing test `parse_events_breakdown_on_a_large_document` (`#[ignore]`), and a with-a-wikilink row in the app's `split_mode_edit_cost_on_a_large_document`.
- [x] ~~Reserve the stream~~ and ~~join a run once~~: measured, not worth it (below).

## Key Discoveries

### The stream's Vec costs its memory, not its growth

At 3 MB the owned events cost about 10–15 ms more collected into a Vec than counted. Collecting into a Vec reserved to the exact count saved 1.3–3.8 ms of that over four runs. The code cannot know the count before parsing: the two measured documents have 0.018 and 0.18 events per byte after coalescing. An estimate either leaves most of the growth (the last doublings copy the most) or over-reserves by up to ten times, memory the cache then keeps for the document's life. The rest is writing 546,018 × 96 bytes ≈ 52 MB of fresh memory, which no reservation avoids. Dropped.

### Joining text pieces pays for itself

A join-heavy 3 MB text (snake_case names, bare URLs with `_(…)`, brackets that open no link, `&` and `<` in prose) gives 232,297 events, 53,607 after coalescing: 178,690 joins. Coalescing it took 22–25 ms against 22–24 ms for collecting the same events without joining, because each join also leaves an event out of the Vec. A run joined into one buffer could save at most the ~1 ms difference. Dropped.

### The 3 MB first pass is bimodal, and a timing row can warm it

At 3 MB the first preview pass after a keystroke took either about 115–140 ms or about 300–400 ms, in both builds, run to run, while the passes at 300 KB and 1 MB held within a millisecond or two. The first two runs happened to put the slow mode on the branch (188 and 208 ms against 72 and 82) and looked like a regression in code the pass does not even run.

A second effect was real but came from the test itself. The new with-a-wikilink row first ran just before the keystroke's pass. On main its `wikilink_destinations` allocated and freed a 52 MB stream, and the renderer's parse then reused that memory: main's fast mode was 70–82 ms against the branch's 95–101. Timed last, the row leaves the pass alone, and the two builds agree. Take several alternating runs and medians for a 3 MB pass, and time a step that allocates a lot after the steps it could warm.

### A reader that keeps nothing should not get owned events

`wikilink_destinations` called `parse_events` because it wanted "the events the viewer draws". That is right about which parse to read (the same options, the same LaTeX normalization, the same settling) and wrong about the form. `into_static`, coalescing and the Vec exist for the renderer's cache, which keeps the stream. A visitor over the same parse gives the same events for 45 % of the cost. The equivalence test pins "the same events": it compares the visited ones with `parse_events`' after joining adjacent text on both sides.

## Architecture

```
parse_events(text, …)  ──► normalized(text, math) ──► parse_owned(source, …) ──► Vec<(Event<'static>, Range)>  (the renderer's cache)
visit_events(text, …, visit) ──► normalized(text, math) ──► parse_with_front_matter(source, viewer_options(…))
                                                              └► settle_wikilinks (if wikilinks) ──► visit(Event<'_>)
wikilink_destinations(text, …) ──► visit_events ──► the WikiLink Start(Link) dest_urls, sorted and deduped
```

## Testing Notes

Renderer breakdown, `cargo test --release -p egui_commonmark_extended --features math --lib -- --ignored --nocapture parse_events_breakdown`, best of 3, the generated 3 MB document of devlog 222 (546,018 events, none joined), glibc's allocator, two runs each:

| Step | main | this branch |
|---|---:|---:|
| pulldown-cmark, borrowed | 24.5–24.6 ms | 25.0–26.4 ms |
| + `into_static` | 32.8–34.1 ms | 29.8–31.9 ms |
| collected into an empty Vec / a reserved one | 40.7–40.9 / 37.1–37.5 ms | 44.7–46.4 / 43.4–43.6 ms |
| `coalesce_adjacent_text` | 46.6–47.1 ms | 48.0–48.3 ms |
| `parse_events` (unchanged) | 53.6–55.4 ms | 53.5–54.6 ms |
| **`wikilink_destinations`** (the text with `[[x]]` before it) | **57.5–58.2 ms** | **26.1–26.9 ms** |

The branch's first five rows run the same code as main's; their spread is run-to-run noise. "main" is main's code with this timing test added.

What the app sees: `split_mode_edit_cost_on_a_large_document` (`--profile release-dev`, mimalloc), the app's test binary built once with the old `wikilink_destinations` body and once with the branch's, run alternately five times each with nothing else building. Medians, the spread in parentheses:

| Document | first preview pass after a keystroke, main | this branch | app re-parse of the text with one `[[x]]`, main | this branch |
|---|---:|---:|---:|---:|
| 300 KB | 14.8 ms | 15.1 ms | 10.8 ms (10.2–11.0) | **7.0 ms** (6.8–8.6) |
| 1 MB | 31.1 ms | 31.9 ms | 35.9 ms (35.1–44.8) | **24.3 ms** (23.5–24.4) |
| 3 MB | 141.6 ms (123–405) | 118.9 ms (115–333) | 167.8 ms (146–278) | **110.8 ms** (84–139) |

The same re-parse without a wikilink (which never reaches `wikilink_destinations`) is equal in both: 4.5–5.4, 15–17 and 48–54 ms. The first pass does not call it and does not change.

Mutants, each turning a test red:
- `visit_events` never settling wikilinks;
- parsing the text instead of its normalized copy;
- dropping the math flag, or the front-matter flag, from its options;
- `normalized` rewriting with math off;
- `wikilink_destinations` without `dedup`;
- `wikilink_destinations` taking any link, not only wikilinks. This one survived at first: no test text held a wikilink and an ordinary link together, and a text without `[[` returns early. Both tests now have one.

## Future Improvements

- [x] The renderer's `parse_events` still costs about twice pulldown-cmark's parse. Borrowing the events from the text instead of `'static` is devlog 226. A correction: the 52 MB is the Vec of events, which a borrowed stream writes too; borrowing saves the boxed copy of each text, the Strings joins allocate and the frees when the stream is dropped.
- [ ] Merging the four index walks after the parse (`rtl_block_starts`, `alert_quote_starts`, `folding_map`, `footnote_index`, 15 ms together at 3 MB) needs the two that look ahead rewritten as state machines.
