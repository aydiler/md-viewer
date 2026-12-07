# Perf: a live reload keeps the layout of the text it did not change

**Status:** ✅ Complete
**Branch:** `perf/reload-cost`
**Date:** 2026-12-07
**Lines Changed:** +2,140 / −50 in 10 files: renderer +371 / −32 (and 1,005 lines of tests in `tests/prefix_reuse.rs`), app +507 / −15 (most of it tests and the timing test), docs and changelogs +257 / −3

## Summary

Live reload is md-viewer's core use: a file rewritten on disk, often by an agent, while it is read. `Tab::reload` runs all of its steps on the UI thread, in the frame the watcher reports the change:
- the read and the comparison;
- the line diff (`TextChange::new`);
- the reload anchor;
- the new cache and the app's parse (`apply_loaded_content` → `parse_document_with_stats`);
- the marks, `changed_headers`, and the pending jumps and outline pin re-found in the new outline.

The next preview pass then parses the text for the renderer and measures toward the anchor. Nothing timed this path before.

This devlog measures each step at 300 KB / 1 MB / 3 MB, for four edit shapes:
- a paragraph appended at the end;
- one line changed in the middle;
- a block replaced near the reader;
- the second half rewritten.

The cost is the first preview pass, which measured the document from the top down to the reader. The change: a new text keeps the measured layout of the events it did not change, and measuring resumes at the last split point before the first change. A reload keeps its `CommonMarkCache` for that, as a Split edit already did.

## Features

- [x] `reload_cost_on_a_large_document`: the timing test (`reload_edits` makes the four edits), now timing the first pass both ways
- [x] Renderer: a frontier for every split point, and the layout kept up to the last one before the first change (`reusable_prefix`, `ScrollableCache::keep_layout_before`)
- [x] App: a reload keeps the cache and reports the link hooks it changed; a Split parse reports the hooks it adds
- [x] Renderer tests (`tests/prefix_reuse.rs`, 22), app tests, hand mutants
- [x] Docs: ARCHITECTURE, LESSONS

## Key Discoveries

### The cost of a reload is the first preview pass, and it grows with how far down the reader is

The renderer threw away every measurement on a new text: `show_scrollable` called `forget_layout`. The view is still at the reader's old offset, since the tab's id and so the `ScrollArea`'s state are unchanged.

The viewport pass then catches its measurement up to a screen past that offset before choosing the slice (devlog 103). It has no time budget (`MeasureBudget::Nothing`), and it runs before the 100 ms bootstrap cap of the anchor's own measuring can apply. So the first pass laid out the whole document from the top down to the reader:
- a reader in the middle of 3 MB waited about 0.65 s right after another reload, and about 1.4 s when the reader had read on for a few frames, as between two real writes (the timing below, under load);
- a reader following the end (End) waited about 2.5 s on every append.

Measured against that, every step of `Tab::reload` together is a tenth or less.

### A placed anchor is held until the reader moves

`ScrollAnchorStatus::Placed` stays until input, a requested offset or a width change releases it. A test that waits for `Released` waits forever: the first version of the timing test ran into its 300-pass cap. "Settled" is `Placed` with no `pending_move`, and every reload here got there in its first pass.

### `changed_headers` is O(headings × marks)

`changed_headers` checks every mark against every heading. When the second half of 3 MB is rewritten and the diff finishes inside its 50 ms timeout, there are thousands of marks: 57 ms. When the diff times out instead, its coarser result gives few marks and it takes 0 ms.

The marks come from `merge_marks`, sorted and disjoint, so a binary search per heading would do.

The two cases are anti-correlated: a fine diff means a slow `changed_headers`, and a timed-out diff a fast one. The best-of-three per column therefore understates the "half rewritten" sum; `reload()` timed whole is the honest total there.

### A `Start` event carries the range of its whole block

The first comparison of the two event streams was plain equality of `(Event, Range)`. It kept nothing for an edit inside a list or a quote: the `Start` of every block that encloses the edit has a range reaching past it, so it differs, and the cut fell before the whole list. `same_for_layout` compares a `Start` by its tag and its start alone; the edit itself, or the `End` whose range moved, is the first difference.

### An open list item's lead rows end before any cut inside it

A cut may lie between two nested items of a top-level item (devlog 151). The rows of the item's lead text are recorded from `Start(Item)` with the item's whole range, so a first version gave kept rows that end past the cut the new item's end. A hand mutant that dropped it survived every test, and a test with a lead of two rows showed why: any block's `Start` finishes the rows at its own start (devlog 168), so the lead's rows end at the first nested block, before every cut between nested items. The fix-up was removed.

### Link hooks are matched on the decoded text, not the source bytes

The renderer links prose and inline code that spell a registered destination (`registered_auto_link_ranges`, `registered_exact_auto_link`). A hook added or removed therefore changes the layout of text far above the change. The first design had the app pass a byte limit (the first occurrence of the hook in the source). That misses text the parse decodes: an entity or an escape spells the destination in the event and not in the source. The app passes the changed destinations instead (`CommonMarkCache::link_hooks_changed`), and the renderer cuts before the first event whose text, or whose link or image destination, contains one (`mentions_any_hook`; a wikilink hook `[[t]]` by `t`).

### A Split parse only adds hooks

`apply_split_parse` registers the hooks of links typed and never removes the hooks of links typed away. The reload's changed set is therefore taken against the hooks the cache holds, not against `local_links`.

### A kept start needs the bootstrap's caps

With the layout kept, the first pass is no bootstrap, and a normal pass also measures 4 ms more after painting, and its anchor measuring has the 32 ms target budget. The first pass on a kept start is treated as a bootstrap for both (`first_pass`): no continued measuring, and the anchor's 100 ms cap.

### Two reloads back to back read egui's layout cache

Step 1 timed a reader in the middle at 36 / 137 / 645 ms. The "before" of the new test (the same cache, the layout forgotten) gave 60 / 230 / 900 ms for the same pass. The reader's offset was the same, and so was the path (`reload` or its steps one by one), and a fresh cache cost the same. Recording no frontiers (so every new text forgets, as on main) brought it back to 38 ms.

The difference was what the pass before laid out. egui keeps a laid-out text (`GalleyCache`) only while each pass uses it. On main, the test's reload back to the base text measured the document from the top to the reader again, so every paragraph above the reader was still in that cache when the edit's first pass measured them once more. With the layout kept, the base text's pass measured only from the cut, and the edit's pass laid the paragraphs above out cold.

A reader does not reload twice in a row: md-viewer paints a frame every 100 ms while it watches, and each frame evicts what it did not draw. The timing test now lets three passes run after each reload before the next one (`read_on`). With them, the "before" costs the same whether the base text was kept or measured again from the top, as main does (300 KB, under the same load: 76–111 ms and 74–97 ms). Without them, main's path took 46–58 ms. Step 1's middle row was the cached case.

### A table inside a blockquote leaves `is_table` set (not fixed here)

While checking which state crosses a cut, a test showed that a GFM table inside a blockquote never resets `CommonMarkViewerInternal::is_table`: `start_tag` sets it for `Tag::Table`, and only `table()` resets it, which the quote's own event path (`quote_event`) does not call. Every block after such a quote then records no split point: slices and measuring treat the rest of the document as one block. It predates this change and is reported separately.

## Architecture

### Renderer (`crates/egui_commonmark`)

- `ScrollableCache::split_frontiers` (backend `pulldown.rs`): a `MeasureFrontier` for every split point, recorded where `run_events` pushes one, with the values a measuring stop there returns (`row_top` and `min_rect_bottom` from the open item's, open quote's or `ui`'s cursor and rect). Any split point is then a place to resume measuring, as a chunk boundary already was (devlogs 103, 122). `forget_layout` clears it.
- `ScrollableCache::details_map` keeps the `DetailsMap` of the stream the layout was measured for, and `changed_hooks` the destinations the app reported.
- `reusable_prefix` (renderer `pulldown.rs`), in `show_scrollable`'s new-text branch, when progressive measurement is on and a layout exists under the same signature and revision:
  - the first event that differs (`same_for_layout`), and the source byte where the change starts (`change_position`: an `End`'s end, else an event's start);
  - the last split point strictly before it, and at or before the first event that mentions a changed hook;
  - whose measured part ends at or before the opener of every `<details>` region, in either text, that reaches the change, and the region of every outermost closed body found in one text's closed list and not the other's.
- `ScrollableCache::keep_layout_before(cut)` keeps the split points, resumes, quote boundaries and frontiers up to the cut and the `block_rows` before its source end, and makes the cut's frontier the measuring frontier. The extent is `estimated_extent` from there, header positions before the frontier stay (`CommonMarkCache::keep_header_positions_before`), and `details_digest` is taken without forgetting. Anything else falls back to `forget_layout`.
- `CommonMarkCache::link_hooks_changed(source_id, destinations)` records hooks the app registered or removed; the next new text takes them.

Everything else a block's layout reads is in its own events or in those before it: one-event look-ahead (the unchanged event at the cut), the RTL, alert, footnote and table indexes, list numbering, and keys by source start. Image, math and diagram sizes still bump `layout_revision` and forget the whole layout.

### App (`src/main.rs`)

- `Tab::apply_loaded_content(.., reset_scroll: false)` (a reload) keeps `cache`: no `CommonMarkCache::default()`, so no `restore_fold_states` either. It drops the hovered link and the link preview, clears the hooks and registers the new ones, and reports the symmetric difference with the cache's old hooks through `link_hooks_changed`. Loading another document still takes a new cache.
- `Tab::apply_split_parse` reports the hooks it adds.

## Results

`reload_cost_on_a_large_document` and `split_mode_edit_cost_on_a_large_document` (`cargo test --profile release-dev -- --ignored --nocapture reload_cost split_mode_edit_cost`):
- **Document:** `large_document` in a 640 × 400 pane.
- **Method:** each edit written to disk and reloaded, three passes run before the next one (`read_on`); before and now alternate in the same run, best of 3 per run, median of 5 runs.
- **"Before":** the same binary with the layout forgotten on the new text (`forget_layout_on_next_text`), the path every new text took before this change.
- **Load:** these runs shared the machine with a game using about four cores at raised priority, and 14 GB was swapped out (load average 8–12). All times are higher than on an idle machine (Step 1 below ran at 2–4). Before and now ran under the same load.

### The first preview pass after a reload, before → now (ms)

| Reader | Edit | 300 KB | 1 MB | 3 MB |
|---|---|---:|---:|---:|
| in the middle | paragraph appended | 85.2 → 6.9 | 339.8 → 22.6 | 1,346.9 → 74.2 |
| in the middle | one line in the middle | 82.6 → 7.0 | 342.7 → 29.4 | 1,365.1 → 115.3 |
| in the middle | the section after the reader replaced | 84.9 → 6.5 | 332.1 → 21.6 | 1,381.7 → 72.9 |
| in the middle | second half rewritten | 83.7 → 9.2 | 356.6 → 29.0 | 1,424.5 → 135.8 |
| at the top | one line in the middle | 13.9 → 6.1 | 28.6 → 21.1 | 74.4 → 74.1 |
| following the end (End) | paragraph appended | 167.4 → 6.9 | 710.1 → 23.2 | 2,819.6 → 83.4 |

What is left is mostly the renderer's parse of the new text: 21 ms at 1 MB and 72 ms at 3 MB on an idle machine (devlog 226). The pass also measures from the cut to two screens past the reader, so an edit above the reader costs more than an append below it. A reader at the top had nothing to measure before either.

### Split mode: the first preview pass after a keystroke at a reader in the middle (ms)

| | 300 KB | 1 MB | 3 MB |
|---|---:|---:|---:|
| before | 90.7 | 344.5 | 1,429.7 |
| now | 8.1 | 28.2 | 355.5 |

At 3 MB the parse dominated, and it swung between runs: devlog 226 already saw a keystroke's first pass at 3 MB spread over 101–602 ms with the reader at the top. A run with the steps timed separately had the parse and its indexes at 87–2,418 ms for the same text, while finding the cut (`reusable_prefix`) took 3.7–4.7 ms and the rest of the kept start 10–15 ms. A 3 MB document is past `SPLIT_LIVE_BUDGET` anyway: its preview takes the text after a pause in typing (devlog 215), not at each key.

### `Tab::reload` itself (ms)

`reload()` timed whole, median: 6.2–6.9 at 300 KB (11.3 for the second half rewritten), 22–23 at 1 MB (42.9), 71–75 at 3 MB (183.8). The change does not touch it; the half-rewritten case is the line diff (49 ms at 3 MB) and `changed_headers` (0–65 ms, see Key Discoveries).

### Step 1: what main measured

Before this change, on main, at load 2.0–3.8 (the old cache dropped as part of `apply_loaded_content`):

A reader in the middle of the document, all times in ms:

| Size | Edit | read + compare | diff | old cache drop | apply (its parse) | marks + headers | `reload()` whole | find bar rebuild | first preview pass |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 300 KB | append | 0.11 | 0.50 | 0.58 | 5.25 (4.63) | 0.00 | 6.45 | 0.49 | 36.2 |
| 300 KB | one line | 0.10 | 0.50 | 0.55 | 5.25 (4.64) | 0.00 | 6.52 | 0.48 | 36.1 |
| 300 KB | section near | 0.10 | 0.52 | 0.56 | 5.26 (4.61) | 0.00 | 6.56 | 0.49 | 37.1 |
| 300 KB | half rewritten | 0.10 | 3.48 | 0.60 | 5.31 (4.62) | 0.62 | 10.37 | 0.49 | 36.4 |
| 1 MB | append | 0.37 | 1.65 | 2.23 | 16.41 (16.15) | 0.00 | 21.90 | 3.38 | 137.1 |
| 1 MB | one line | 0.33 | 1.60 | 2.19 | 16.40 (16.06) | 0.01 | 20.89 | 3.38 | 136.9 |
| 1 MB | section near | 0.35 | 1.61 | 2.32 | 16.45 (16.35) | 0.01 | 20.86 | 3.38 | 139.7 |
| 1 MB | half rewritten | 0.34 | 11.50 | 2.30 | 16.10 (15.92) | 6.32 | 38.48 | 3.34 | 137.2 |
| 3 MB | append | 1.36 | 6.98 | 7.24 | 59.77 (49.98) | 0.01 | 71.21 | 25.02 | 675.4 |
| 3 MB | one line | 1.05 | 6.36 | 7.51 | 55.17 (50.13) | 0.01 | 79.92 | 24.72 | 645.2 |
| 3 MB | section near | 1.05 | 5.94 | 7.38 | 53.31 (49.92) | 0.02 | 70.51 | 24.97 | 670.5 |
| 3 MB | half rewritten | 1.05 | 36.11 | 7.39 | 49.57 (49.97) | 10.87 (0–57) | 200.87 | 25.00 | 679.8 |

The first preview pass by where the reader is (`reload()` whole in brackets):

| Reader | Edit | 300 KB | 1 MB | 3 MB |
|---|---|---:|---:|---:|
| at the top | one line in the middle | 12.0 (6.3) | 21.5 (19.8) | 52.0 (61.9) |
| in the middle | one line in the middle | 36.1 (6.5) | 136.9 (20.9) | 645.2 (79.9) |
| following the end (End) | append | 116.7 (7.2) | 469.8 (23.4) | 2462.2 (102.6) |

In every case no pass after the first was needed: the anchor was placed in the first one.

The middle row there is lower than the "before" above: those reloads ran back to back, so the edit's pass found the paragraphs above the reader still in egui's layout cache (Key Discoveries, "Two reloads back to back read egui's layout cache"). The top and End rows agree with the "before" above, the End row up to the load.

## Verification

- **Renderer, `tests/prefix_reuse.rs` (22 tests).** Each case measures text A, shows text B in the same cache and asserts:
  - where the first frame on B keeps the layout up to (or that it keeps nothing);
  - that no heading past the kept layout has a position yet;
  - that B's geometry, once measured, equals B measured again from the top in the same context (split points, extent, heading positions, recorded rows, frontiers), and, where no fold or table history differs, a one-shot layout.

  The cases:
  - appends, a line changed, blocks inserted and removed, a block replaced by one of the same length;
  - pulldown resolving later text into earlier events (a setext underline, a list turned loose, a link reference definition);
  - items appended to a list (one after an item holding a `<details>` region), a footnote definition appended;
  - a code fence opened, a table edited, cuts inside a quote and between nested items, edited front matter, a right-to-left paragraph above the change;
  - an old text measured only in part;
  - a `<details>` region reaching the change, folded sections before and across it, a link hook registered since;
  - a reader in the middle: painted passes keep the measured frontiers, an edit on screen, and the first frame lays out little (items counted);
  - the extent estimated over a longer text, and the old end's extent floor dropped for a shorter one.
- **Renderer, `prefix_compare_cost_on_a_large_document`** (`#[ignore]`, release): finding the first difference costs 0.5 / 2.1 / 5.9 ms at 300 KB / 1 MB / 3 MB for an append, which compares the whole stream, and 0.1 / 0.6 / 2.8 ms for a line changed in the middle (under the same load).
- **App:** `a_reload_keeps_the_layout_measured_above_the_change`, `a_reload_that_adds_or_removes_a_link_lays_its_mentions_out_again`, `a_link_typed_in_split_lays_its_mentions_out_again_on_the_next_edit`, `a_reload_keeps_a_folded_section_folded`. Two existing tests assumed a reload empties the cache and were updated: `a_reload_of_the_same_text_changes_nothing` and `a_reload_keeps_the_active_heading_until_positions_return`.
- **Hand mutants:** 19, 18 killed.
  - The first run (20 mutants) left 6 alive. Tests were added for four: the heading check in every case, the same-length block, the extent estimate and the extent floor. The item appended after a `<details>` region was added beside them; its first version picked its bound on another section's "- second item".
  - The fifth showed `renew_open_row_ends` did nothing (Key Discoveries), and it was removed.
  - The survivor, a frontier recorded by the last pass instead of the first, is equivalent: painted passes record the same frontier as measuring, which `a_reader_in_the_middle_keeps_the_frontiers_measured_there` asserts.
- **Inventory:** no test removed against main; added the four app tests, the two timing tests and `prefix_reuse.rs`.
- **Checks:**
  - fmt; clippy `--all-targets -D warnings` (app);
  - app tests (405 passed, 15 ignored);
  - the renderer's CI steps: its features, the backend with and without its features, the macros, and the vendored epaint.
  - The renderer's clippy under `-D warnings` stops at 47 lints, none in a line this branch changed; CI does not deny them.
- **Guards** (`MDV_DISPLAY=103`, one at a time):
  - `scroll-regression.sh` PASS (bottom reached at frame 56 of 150);
  - `visual-regression.sh` PASS;
  - `typing-regression.sh` on a release build PASS (split/end over the limit once, 1.07 s, and 0.40 s on its retry; the other three 0.13–0.27 s).
- **Real app on Xvfb** (`target/release/md-viewer`, a 3 MB file of 8,273 sections, 1600 × 1000):
  - A reader in the middle (Section 4136) kept the same text at the top through:
    - an edit two sections below (the count read "1 change", and the edited section's heading in the outline got the green dot);
    - a section appended at the end;
    - the second half rewritten ("8242 changes").
  - A reader following the end (End) saw each appended section arrive at the bottom with its change bar and the outline dot.
  - In Split, opened at the end, typing into a heading and a list item showed in the preview within 3 s, both panes at the same text, and the outline took the new heading.
  - Seen on the way, the same on main (a release binary of 2026-12-06): right after Split opens on the 3 MB file, the preview shows the top of the document for 10 s or more while it lays the text out at its new width, then joins the editor.

## Future Improvements

- **The layout after an edit above the reader.** The cut keeps only what is before the first change, so an edit far above the reader still measures from the edit down to them. The part after the change could be kept too, shifted by the change's event index and source length and its height difference, once measured past the change's end.
- **A fold toggle forgets the whole layout.** A changed `details_digest` still calls `forget_layout`. The same cut, at the region toggled, would keep the layout before it.
- **Caches per content grow across reloads.** `syntax_layouts`, `math_states` and `mermaid_states` have no bound, and a kept cache now collects the entries of every version a file went through, as Split mode's edits already did. A sweep of the entries the current stream no longer has, on a new text, would bound them.
- **A size that becomes known keeps its source position.** An image, formula or diagram that finishes loading bumps `layout_revision`, which forgets everything. The cut could start at the first block holding the item.
- **`changed_headers` per heading by binary search** over the sorted, disjoint marks.
