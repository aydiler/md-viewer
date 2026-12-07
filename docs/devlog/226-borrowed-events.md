# Perf: the renderer caches its event stream borrowed from the text

**Status:** ✅ Complete
**Branch:** `perf/borrowed-events`
**Date:** 2026-12-07
**Lines Changed:** about 185 lines of code (backend `pulldown.rs` 75, `latex_delimiters.rs` 73, renderer `pulldown.rs` 23, `misc.rs` 13, `Cargo.toml` 1) and 305 of tests, in the renderer and its backend; ARCHITECTURE, devlogs 224 and 226

## Summary

`latex_delimiters::parse_events` turns pulldown-cmark's borrowed events into `Event<'static>` before the renderer caches them (`ParsedEvents = Arc<Vec<(Event<'static>, Range)>>`). That costs three things on each new text:
- `into_static` boxes every text longer than 22 bytes (a `CowStr::Boxed` allocation and copy);
- coalescing two neighbouring texts allocates a new `String`;
- dropping the old stream frees each boxed text.

This PR keeps the parsed source in the cache next to its events, so the events can borrow from it. `EventStream` is a `self_cell` (owner: the parsed text as `Box<str>`; dependent: `Vec<(Event<'a>, Range<usize>)>`).

Devlog 224 said borrowing would save "the 52 MB the owned stream writes". That is wrong: the stream still holds 546,018 events of 96 bytes each in one Vec at 3 MB. What borrowing saves is the three costs above. A test-only prototype measured it before any change (devlog 225, Step 1):

| At 3 MB | Owned | Borrowed prototype | Saved |
|---|---:|---:|---:|
| `parse_events` + drop | 88.6 ms | 69.8 ms | 18.9 ms |

That cleared the 8 ms bar the plan set for this refactor. The code itself saves less than the prototype suggested; see Results.

## Results

`borrowed_stream_cost_on_a_large_document` (release lib tests, `--features math`): the owned parse kept as a test reference against `parse_events`, each with the drop of what it built, best of five, alternating. Three runs with nothing of mine running; the range over the runs:

| Document | Owned | Stream | Saved |
|---|---:|---:|---:|
| 1 MB, `large_document` (183,348 events) | 24.8–26.2 ms | 21.1–21.6 ms | 3.5–4.6 ms |
| 3 MB, `large_document` (546,018 events) | 78.9–81.1 ms | 71.6–72.5 ms | 6.4–8.6 ms |
| 3 MB of prose pulldown-cmark splits (53,607 events) | 37.6–38.7 ms | 17.3–18.4 ms | 20.3–20.7 ms |

Every text of the stream borrows (`0 boxed` in all three). The prototype's 18.9 ms came from a run under heavy load from other programs, where the owned parse took 82 ms instead of 73. The stream's drop is no cheaper than the owned one at 3 MB (5.6–6.0 against 6.1–7.5 ms): most of it is freeing the 52 MB Vec, not the texts. What remains is the copy of each text `into_static` made and, where prose comes in pieces, the joined Strings.

What the app sees: the first Split preview pass after a keystroke (`split_mode_edit_cost_on_a_large_document`, `--profile release-dev`, mimalloc). Test binaries of main (e1e327c), this branch and devlog 225's branch, run in rotation 20 times each. Medians, the range in parentheses:

| Document | main | this branch |
|---|---:|---:|
| 300 KB | 14.9 ms (14.4–15.5) | 13.8 ms (13.6–14.7) |
| 1 MB | 30.5 ms (29.3–35.7) | **27.3 ms** (25.9–30.9) |
| 3 MB | 184 ms (124–428) | 150 ms (101–602) |

At 1 MB the pass was at the edge of `SPLIT_LIVE_BUDGET` (32 ms); it now has about 5 ms to spare. The 3 MB pass is far over the budget either way, and its spread is the bimodal one devlog 224 saw.

## Features

- [x] `EventStream` (`self_cell!`) and `ParsedEvents = Arc<EventStream>` in the backend
- [x] `parse_events` builds it; a coalescer that re-borrows two touching pieces of the source and makes a `String` otherwise
- [x] `SharedEvents<'a>` yields borrowed events
- [x] `CommonMarkCache`'s event API takes the new type
- [x] Tests: the same events and ranges as the owned parse, in every flag combination
- [x] Mutants: 7, all caught

## Key Discoveries

### A text as long as its range is not always the source

The coalescer has always joined two touching `Text` events whose length equals their range's, calling that "the source verbatim". It joined their *texts*, so it was right either way. Re-borrowing needs more: the joined slice is taken from the source, so both pieces must really be the source at their range.

They are not always. pulldown-cmark decodes an entity into a static string it borrows (`CowStr::Borrowed`), and 15 entities in its table decode to exactly as many bytes as they take: `&acE;` (U+223E U+0333, 5 bytes), `&nGg;`, `&nang;`, `&caps;` and others. `a&acE;b` passes the length check on every piece; slicing the source would show `a&acE;b` instead of `a∾̳b`. The variant does not tell either, since the static string is `Borrowed` too. `is_source_at` checks the address: the piece must start at `source + range.start`.

Pieces pulldown-cmark makes up itself have other shapes. The spaces a tab leaves in a code block are a static `"   "` with an empty range, which fails the length check. A character it puts in (a hard break's `\`, the `!` before a footnote reference) is `Inlined`. It passes the length check but not `is_source_at`, so it joins as a `String`, as before.

### The rewritten copy is the owner on the LaTeX path

With `\(…\)` pairs, pulldown-cmark reads the rewritten copy, so the events borrow from it while their ranges are mapped back to the document. Coalescing runs before the ranges are mapped, so its pointer check compares the copy with its own ranges. The map runs after, through `with_dependent_mut`. Nothing slices the document with an event's pointer: the ranges index the document, the texts read the copy.

### self_cell needs no unsafe here

`self_cell` 1.3 was already in both lockfiles (epaint depends on it). The macro checks covariance at compile time. `Event<'a>` is covariant, so `borrow_dependent` hands out `&'q [(Event<'q>, Range)]` tied to the borrow of the stream. A place that would keep an event past the `Arc` no longer compiles. The renderer's internals were already generic over the event lifetime (`run_events<'e>`, the table, list and quote helpers), and the parsed tables still `into_static` their cells, so the change stayed at the edges: `parsed_events`, the three places that build a `SharedEvents`, and the cache API.

## Architecture

### New

```rust
// egui_commonmark_backend/src/pulldown.rs
pub type ParsedEvents = Arc<EventStream>;            // was Arc<Vec<(Event<'static>, Range)>>
pub type StreamEvents<'a> = Vec<(Event<'a>, Range<usize>)>;
self_cell!(pub struct EventStream { owner: Box<str>, #[covariant] dependent: StreamEvents, } impl {Debug});
impl EventStream {
    pub fn from_owned(events: Vec<(Event<'static>, Range<usize>)>) -> Self; // empty source
    pub fn events(&self) -> &[(Event<'_>, Range<usize>)];
    pub fn source(&self) -> &str;
    pub fn len(&self) -> usize; pub fn is_empty(&self) -> bool;
    pub fn to_owned_events(&self) -> Vec<(Event<'static>, Range<usize>)>;
}
impl Default for EventStream;                           // ScrollableCache derives Default
pub struct SharedEvents<'a>;                            // now yields EventIteratorItem<'a>
```

### Changed

- `latex_delimiters::parse_events` returns an `EventStream`. `parse_stream` (was `parse_owned`) builds it from a `Box<str>`: a copy of the text, or the rewritten copy moved in.
- `coalesce_adjacent_text(source, events)` re-borrows two touching pieces that are both `is_source_at`, and joins any other pair into a `String`, as before.
- `CommonMarkCache::get_cached_events` returns a slice tied to the cache's borrow. `set_cached_events` (owned events) wraps them with an empty source. `take_cached_events` returns owned copies. None of the three has a caller in this repository.
- `record_image_gallery`, the slice pass, the measuring child and `show()` read the stream through `events()`.

## Testing Notes

- `owned_parse_events`, the parse as it was (every event `into_static`, every join a `String`), is kept as a test reference.
- `stream_matches_the_owned_parse`: the same events and ranges, every text compared as a string, over the corpus of devlog 222, the texts of `joining_texts` and all of those 40 times over, in all eight flag combinations. `joining_texts` has every kind of piece the coalescer meets: prose split at `_`, `(` and `[`; the entities as long as their source (`&acE;`, `&nGg;`, `&nang;`) beside others; backslash escapes; code lines with CRLF and tabs in a list item; wikilinks that stay text; LaTeX delimiters, also in a table; front matter.
- `joined_prose_borrows_from_the_parsed_source`: a run of prose split into pieces comes out as one text that borrows the stream's source, with and without math on. With `\(…\)` the pieces borrow the rewritten copy, and each still reads `text[range]` of the original. `a&acE;b c_d` comes out as one `String` with the decoded text.
- `event_stream_texts_borrow_its_source_wherever_it_moves` (backend): a stream moved into the `Arc` the cache keeps still reads its texts from its own copy. `SharedEvents` and `to_owned_events` give the same events as an owned parse, and `from_owned` and `Default` work.
- The `Arc` the scroll cache holds is still the one `CommonMarkCache` holds (`scrollable_and_bootstrap_share_one_parsed_stream`, which now reads the stream through `events()`).
- The tests that read `parse_events` as owned events (`latex_delimiters`, `wikilinks`) go through a local `parse_events` that returns `to_owned_events()`, so they are unchanged.
- Mutants, each caught:
  - re-borrowing by length, without the pointer check (`&acE;`);
  - joining without the touching check;
  - the slice starting at the second piece;
  - never re-borrowing (only the borrow test sees it: the texts are equal);
  - the LaTeX path parsing the original text;
  - the LaTeX path keeping the copy's ranges;
  - `SharedEvents::nth` skipping one more.
- Against main (e1e327c): screenshots of five documents (right-to-left blocks, an alert, `<details>`, footnotes and folding; split prose and entities; wikilinks; front matter and LaTeX; 3 MB) differ in 0 pixels. The test inventories (`-- --list`, app, renderer with the app's features, backend) lose nothing; the renderer gains the three tests above, the backend one. The typing guard passes (saves 0.13 s after the last key, limit 0.8 s), and so do the scroll and visual guards.

## Future Improvements

- [ ] Dropping the 3 MB stream still takes about 6 ms, nearly all of it freeing the Vec of 546,018 events at 96 bytes each. A smaller event (ranges as `u32`, a compact enum for the few kinds the renderer reads) would shrink both the build and the drop. Not measured.
- [ ] The parsed tables (`ParsedTable`, devlog 134) still `into_static` their cells. They could borrow from the stream too if each kept the `Arc<EventStream>` it was parsed from.
- [ ] `CommonMarkCache::take_cached_events` now copies every event, and nothing in this repository calls it. It could go in a later minor bump of the fork.
