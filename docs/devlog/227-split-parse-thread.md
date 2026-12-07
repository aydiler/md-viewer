# Perf: Split mode parses the edited text on a background thread

**Status:** ✅ Complete
**Branch:** `perf/split-parse-thread`
**Date:** 2026-12-07
**Lines Changed:** +159 / -22 of code and +162 of tests in `src/main.rs`; ARCHITECTURE

## Summary

In Split mode (devlog 213) the app parses the edited text a second time for the outline, the link hooks, the hidden `<details>` spans and the word count. `Tab::refresh_split_parse` ran `parse_document_with_stats` on the UI thread. It runs every `WORD_RECOUNT_INTERVAL` (0.3 s) while the reader types into a live preview. For a preview too slow to follow each keystroke (devlog 215), it runs in the same frame in which the preview takes the text after a pause.

After devlogs 225 and 226 the renderer's parse of a new text takes 5.0 / 13.5 / 67 ms at 300 KB / 1 MB / 3 MB. The app's second parse takes about 4.7 / 16 / 50 ms. At 1 MB the preview's first pass fits the 32 ms budget, but each recount frame paid 16 ms more. At 3 MB the frame after a pause paid both parses.

This PR runs that parse on a `split-parse` thread and applies its result when it lands.

## Features

- [x] `SplitParse::of`: the parse and line count of a copy of the text, run on a `split-parse` thread
- [x] `refresh_split_parse` starts it instead of parsing; the pause path supersedes a pending parse, the interval path waits for it
- [x] `poll_split_parse` applies a result in any mode; `outline_stale` stays set when the text changed meanwhile
- [x] A load drops a pending parse
- [x] Tests, timing and docs

## Key Discoveries

### The result belongs to the text it copied

The thread parses a copy of `content` taken when it starts, so the reader may have typed by the time the result lands. Before, the parse read the current text, and `outline_stale = false` was always right. Now `apply_split_parse` compares the text it read with `content` (a memcmp, under a millisecond at 3 MB):
- the same: the outline's offsets are the current text's;
- different: `outline_stale` and `words_dirty` stay set, `section_source` parses the current text itself (devlog 146), and the next refresh parses again.

### Send, then ask for the frame

The thread sends its result first and calls `ctx.request_repaint()` after, as `url_fetch` does. The other way round, the frame it asks for can run before the result is in the channel, find nothing, and the result waits for the reader's next input. After a pause in typing there may be none.

### Which parse waits and which replaces

- **A live preview** parses every 0.3 s while the reader types. Its next parse waits for one still running instead of replacing it. A text that takes longer than the interval to parse would otherwise never see a parse land.
- **A slow preview** takes the editor's text at a pause, and the find bar's matches are that text's, with its `<details>` spans. A parse of an older text still running gives way: the receiver is dropped, and the old thread's send fails unseen.
- **A load** (`apply_loaded_content`) drops a running parse, since the text it read is gone.

### A result lands in any mode

`refresh_split_parse` polls first, before it checks the mode. A parse started in Split that lands after the switch to Preview or Edit still applies: it is the outline of the text the editor had.

## Architecture

- `Tab::pending_split_parse: Option<Receiver<SplitParse>>`: the parse on the thread.
- `SplitParse { text, headers, local_links, details_hidden, stats, lines }`, `SplitParse::of(text, path)`: `parse_document_with_stats` and the line count of a copy of the text.
- `Tab::refresh_split_parse(ctx, now)`:
  - `poll_split_parse` first;
  - then `start_split_parse_when_due`, the old timing rules;
  - then `start_split_parse`, which spawns the `split-parse` thread and, if it cannot, parses and applies on the UI thread.
- It returns `Ok(true)` when a parse applied, so `render_tab_content` rebuilds the find bar's matches as before. When a parse applied in the same call that would return a wait, it asks `ctx` for the repaint itself.
- `apply_split_parse` does what the inline parse did after `parse_document_with_stats`, with `outline_stale` and `words_dirty` set from the comparison and `content_lines` from the thread.
- `wait_split_parse` (tests only) blocks on the receiver and applies the result.

## Results

`split_mode_edit_cost_on_a_large_document` (`release-dev` test binary): a recount's work on the UI thread. The old path is the inline `parse_document_with_stats` plus line count. The new one is the start (a copy of the text and a thread) plus the apply. Each run takes the best of three, alternating; the table gives the median of 5 runs, on a loaded machine (load average 6, 9 GB in swap):

| Document | Parsed on the UI thread (main) | With the `split-parse` thread |
|---|---:|---:|
| 300 KB | 5.4 ms | 0.08 ms |
| 1 MB | 17.0 ms | 0.18 ms |
| 3 MB | 53.3 ms | 0.53 ms |

## Verification

- App tests: 401 passed, 14 ignored. The inventory against main only gains the three new tests (412 → 415).
- Renderer CI commands (untouched) pass; clippy `--all-targets -D warnings` and fmt are clean.
- Six hand mutants each fail a test:
  - the comparison dropped;
  - a load keeping the pending parse;
  - polling only in Split;
  - the interval path replacing a running parse;
  - the pause path waiting for one;
  - no repaint.
- Scroll and visual guards pass.
- Typing guard (release build): pass. In all four scenarios the save lands 0.13–0.26 s after the last key (limit 0.8 s).
- Real app on Xvfb, Split mode on a 1 MB document:
  - typing `## Fresh heading zebra` and a line under it adds the outline row, and the word count goes from 193,708 to 193,714;
  - the find bar counts `zebra` 1 / 2;
  - typing one more `zebra` into the title takes it to 1 / 3 and renames the outline row.

## Future Improvements

- [ ] The load and reload path (`apply_loaded_content`) still parses on the UI thread. A fragment jump after a load, the reload anchor, `changed_headers` and the find bar's rebuild after a reload read its outline in the same frame.
- [ ] Edit mode's `refresh_word_count` counts on the UI thread after a pause.
