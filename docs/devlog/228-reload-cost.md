# Perf: what a live reload of a large file costs

**Status:** 🚧 In Progress
**Branch:** `perf/reload-cost`
**Date:** 2026-12-07
**Lines Changed:** TBD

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

It then shortens the largest piece left on the UI thread.

## Features

- [x] `reload_cost_on_a_large_document`: the timing test (`reload_edits` makes the four edits)
- [ ] The change the numbers call for
- [ ] Tests, docs

## Key Discoveries

### The cost of a reload is the first preview pass, and it grows with how far down the reader is

The renderer throws away every measurement on a new text: `show_scrollable` calls `forget_layout`. The view is still at the reader's old offset, since the tab's id and so the `ScrollArea`'s state are unchanged.

The viewport pass then catches its measurement up to a screen past that offset before choosing the slice (devlog 103). It has no time budget (`MeasureBudget::Nothing`), and it runs before the 100 ms bootstrap cap of the anchor's own measuring can apply. So the first pass lays out the whole document from the top down to the reader:
- a reader in the middle of 3 MB waits about 0.65 s;
- a reader following the end (End) waits about 2.5 s on every append.

Measured against that, every step of `Tab::reload` together is a tenth or less.

### A placed anchor is held until the reader moves

`ScrollAnchorStatus::Placed` stays until input, a requested offset or a width change releases it. A test that waits for `Released` waits forever: the first version of the timing test ran into its 300-pass cap. "Settled" is `Placed` with no `pending_move`, and every reload here got there in its first pass.

### `changed_headers` is O(headings × marks)

`changed_headers` checks every mark against every heading. When the second half of 3 MB is rewritten and the diff finishes inside its 50 ms timeout, there are thousands of marks: 57 ms. When the diff times out instead, its coarser result gives few marks and it takes 0 ms.

The marks come from `merge_marks`, sorted and disjoint, so a binary search per heading would do.

The two cases are anti-correlated: a fine diff means a slow `changed_headers`, and a timed-out diff a fast one. The best-of-three per column therefore understates the "half rewritten" sum; `reload()` timed whole is the honest total there.

## Architecture

## Results

`reload_cost_on_a_large_document` (`cargo test --profile release-dev -- --ignored --nocapture reload_cost`):
- **Document:** `large_document` in a 640 × 400 pane.
- **Edits:** written to disk, alternating, best of 3 per run; the table gives the median of 5 runs.
- **Load:** average 2.0–3.8.
- **Anchor:** `reload_anchor_for` took under 0.01 ms in every case and is left out.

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

## Verification

## Future Improvements
