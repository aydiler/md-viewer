# Feature: Split mode on a large document

**Status:** ✅ Complete
**Branch:** `perf/split-large`
**Date:** 2026-12-06

## Summary

Devlog 213 shipped Split mode without measuring it on a long document. In Split every keystroke gave the preview a new text, so the renderer parsed the whole document again and measured its first screens before the next frame, and the outline and the word count parsed it again every 0.3 s. On a 3 MB document that is a third of a second per key. A preview whose pass on a new text is slower than `SPLIT_LIVE_BUDGET` (32 ms) now keeps the text it shows while the reader types and takes the edited one once typing pauses; small documents still follow each keystroke.

## Measurements

`split_mode_edit_cost_on_a_large_document` (`#[ignore]`, `cargo test --profile release-dev -- --ignored --nocapture split_mode_edit_cost`) on a generated document of headings, paragraphs, lists, code, a table and a quote per section, 640×400 pane, with the check scripts of three other worktrees running beside it:

| Size | steady pass | first pass after a keystroke | outline/word re-parse | word count | pulldown alone |
|---|---|---|---|---|---|
| 300 KB | 0.2 ms | 20.8 ms | 6.2 ms | 4.4 ms | 3.2 ms |
| 1 MB | 4.7 ms | 70.9 ms | 19.2 ms | 15.2 ms | 11.2 ms |
| 3 MB | 4.7 ms | 364.8 ms | 66.5 ms | 48.0 ms | 36.7 ms |

The passes after that first one cost the steady 4.7 ms again: the cost is the new text, not the edit. At 300 KB a keystroke costs a frame and a bit, so it stays live; from about 500 KB it waits for a pause.

## Features

- [x] The first preview pass on each new text is timed (`preview_pass_timed`, `preview_change_cost`)
- [x] Above `SPLIT_LIVE_BUDGET` the Split preview shows a copy of the text as of the last pause (`split_preview`), and an edit only records its time (`split_edited_at`)
- [x] Typing paused for `split_pause` (twice the cost, 0.15–1 s): the preview, the outline, the link hooks, the `<details>` spans, the word count and the find bar's matches take the text together (`refresh_split_parse`)
- [x] A fast pass on a new text lets the preview follow each keystroke again
- [x] The panes do not sync while the preview's bytes are not the editor's
- [x] In Split the word count is counted once per parse, not twice

## Key Discoveries

### The renderer's version, not the text, says when to parse

`show_scrollable` keeps its parsed events while `content_version` is unchanged and never hashes the text then. So the preview cannot be shown `content` with the old version while it lags: it would index the new text with the old events' ranges. It gets its own copy (`preview_text`) and the version moves only when that copy does.

### Time only a pass on a new text

`set_view_mode` bumps `content_version` too, but the renderer finds the same text's events by its hash (`cached_events_shared`) and only lays it out again. Timing that pass would call a 3 MB document fast and make its first keystroke in Split pay the full parse. `time_next_pass` is set where the text changes: a load or reload (`apply_loaded_content`), an edit the preview takes (`preview_takes_content`).

### A pause scaled to the cost

A fixed 150 ms pause is shorter than the gap between a slow typist's keys, so on a 3 MB document the preview would catch up (365 ms) after nearly every key and typing would still stall. `split_pause` waits twice the measured cost, between 0.15 s and 1 s.

### The sync waits, and the catch-up is the layout's move

While the preview lags its bytes are not the editor's: an editor byte mapped into the preview, or the reverse into the editor's cursor, could land on another line or inside a character. `sync_split_panes` does nothing until the preview has the text. When it takes it, `SplitSync::preview_relaid_out` (formerly `resync`) syncs the editor's text into the new layout when the editor leads; when the pointer went to the preview meanwhile, the preview leads, and its new top is the layout's move, not the reader's, so the editor is not pulled away from the text being typed (`Synced::Moving`).

### The find bar searches what the preview shows

`rebuild_search` searches `preview_text`: the renderer splits text at the match ranges, so ranges of the editor's newer text would land mid-word in the older one.

## Architecture

### New/Modified Fields (`Tab`)

```rust
preview_change_cost: f64,       // seconds, the last preview pass on a new text
time_next_pass: bool,           // the text changed since the last preview pass
split_preview: Option<String>,  // Split on a slow document: the text as of the last pause
split_edited_at: Option<f64>,   // an edit the preview does not show yet
```

### New Functions

| Function | Purpose |
|----------|---------|
| `split_pause(cost)` | How long typing must pause before a slow preview takes the text |
| `Tab::preview_pass_timed` | Record the cost of the first pass on a new text; keep or drop `split_preview` |
| `Tab::preview_takes_content` | Version bump, find bar's matches cleared, panes resynced |
| `Tab::preview_text` | The text the preview shows |
| `Tab::split_preview_slow` | `preview_change_cost > SPLIT_LIVE_BUDGET` |
| `SplitSync::preview_relaid_out` | Replaces `resync`: sync the editor's text into a new layout, or absorb the new top when the preview leads |

## Testing Notes

On Xvfb (release-dev builds of main and of this branch, 1280×900, Explorer and outline shown): the cursor at the start of the first paragraph, 30 characters typed with `xdotool type --delay 30`, then Ctrl+S every 100 ms until the saved file holds every key.

| | all keys in, after the last key | keys shown 0.6 s into typing | when typing ended |
|---|---|---|---|
| 1 MB, Split before | 0.35 s | | |
| 1 MB, Split now | 0.22 s | | |
| 1 MB, Edit | 0.20 s | | |
| 3 MB, Split before | 2.06 s | 1 of ~20 | 1 of 30 |
| 3 MB, Split now | 1.68 s | 4 | 10 |
| 3 MB, Edit | 0.74 s | 7 | 16 |

At 1 MB Split now keeps up with the keys as Edit mode does, the preview showing the old paragraph while typing and the new one after the pause. At 3 MB the editor itself is the bottleneck: egui's `TextEdit` lays out the whole text again on each key, in Edit mode too, more so in Split's narrower pane. The catch-up (0.37 s of preview, 0.07 s of outline) then delays the next frame once.

The first runs of this check found an older bug: Ctrl+S saves the text as of before the frame it arrives in, so keys typed in the same frame (a busy frame on a large document, or a fast typist) are left out of the save and the tab stays unsaved. Fixed separately.

- `a_slow_split_preview_keeps_its_text_until_typing_pauses`: `split_pause` bounds; a slow load makes Split keep a copy; a mode switch's pass is not timed; edits keep the version and the preview's text, the panes do not sync, the find bar searches the preview's text, the outline and word count wait; at the pause everything takes the text; a fast pass goes live again, a slow live pass keeps a copy; Preview mode drops it.
- `split_sync_moves_the_follower_only_for_the_leaders_own_moves` covers `preview_relaid_out` with the preview leading.

## Future Improvements

- [ ] The renderer's parse of a new text costs about ten times pulldown's (365 ms against 37 ms at 3 MB): the LaTeX delimiter pass, the right-to-left, details, footnote and alert indexes and the owned event copy run one after another on the whole text. Profiling them, or parsing on a thread, would shorten the catch-up itself.
- [ ] Edit mode counts the words every 0.3 s while the text changes; at 3 MB that is 48 ms each time. It could wait for a pause as Split does.
- [ ] The editor lays out the whole text on each key (egui's `TextEdit`), which is what limits typing in a 3 MB document in both Edit and Split mode. A layouter that reuses the unchanged paragraphs' galleys, or an editor that lays out only the rows in view, would remove it.
