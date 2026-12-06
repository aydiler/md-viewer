# Perf: typing in a large document

**Status:** ✅ Complete
**Branch:** `perf/editor-typing`
**Date:** 2026-12-06
**Lines Changed:** `src/main.rs` (`coalesce_typed_text` in `raw_input_hook`, the Edit-mode word count after a pause, `galley_row_start_at` and a faster `char_index_to_byte` in `Tab::editor_frame`; tests), `docs/ARCHITECTURE.md`, `docs/LESSONS.md`

## Summary

Typing in a 3 MB document lagged behind the keyboard: in Edit mode the editor had taken 16 of 30 keys typed 30 ms apart when the typing ended (devlog 215). Three costs added up, each measured before it was changed:

1. **One layout per key, not per frame.** egui's `TextEdit` lays its whole text out again after every event that changes it (`egui-0.37.0/src/widgets/text_edit/builder.rs`, `*galley = layouter(..)` inside the event loop). winit sends a typed key as a key press, its `Text` and a release (a capital also as Shift's own key and two modifier changes), so the texts of a frame's keys are never next to each other. When a frame is slow, keys queue, and the next frame lays the document out once for each of them: k keys, k layouts, which makes that frame slower still.
2. **Edit mode counted the words every 0.3 s while the text changed**, a full pulldown parse (`count_words`, 50 ms at 3 MB), and the first key after a pause paid for it on the next frame.
3. **Every editor frame looked up the text at the pane's top with `Galley::cursor_from_pos`**, which asks `Row::char_at` for a column on every row above the point. With the vendored epaint's bidi layout `char_at` first scans the row's glyphs for a right-to-left one, so at the end of a 3 MB text the lookup read every glyph of the document: 16 ms each frame, idle frames included.

Now `raw_input_hook` joins the typed text of a frame into one `Text` event, so k keys cost one layout. Edit mode counts the words once typing pauses. `editor_frame` finds the top row by a binary search over the rows.

## Features

- [x] `coalesce_typed_text(&mut events)` in `MarkdownApp::raw_input_hook`, after the find bar's Alt toggles: a `Text` joins the one before it when every event between them is a key release, a press, without Ctrl, Alt or Command, of a key on the `TYPING_KEYS` allowlist (letters, digits, punctuation, Space, `ShiftLeft`, `ShiftRight`), or a `ModifiersChanged` without Ctrl, Alt or Command. Never across Backspace, Delete, Enter, Tab, arrows, Home/End, Escape, any chord, paste/copy/cut, IME, pointer events; never with an empty text or one holding `"\n"` / `"\r"`. Key events keep their places.
- [x] Edit mode's word count waits for a pause: `Tab::words_edited(now)` records the edit's time, `refresh_word_count` counts once typing has paused for `word_count_pause(word_count_cost)` (ten times what the last count took, 0.15–1 s) and times the count.
- [x] `galley_row_start_at(galley, y)` replaces `cursor_from_pos` in `Tab::editor_frame`; `char_index_to_byte` skips 4 KiB blocks with `chars().count()`.
- [x] Tests: `typed_text_is_joined_only_across_keys_a_text_field_passes_over` (capitals as egui-winit sends them on X11, `shifted_key`; a `ModifiersChanged` with Ctrl, Alt or Command keeps texts apart), `joined_keys_edit_the_text_as_the_keys_one_by_one_do` (whole app frames, with and without the hook), `edit_mode_counts_the_words_once_typing_pauses`, `character_index_to_byte_skips_whole_blocks`, `the_editor_top_row_is_the_row_cursor_from_pos_finds`; timing test `editor_typing_cost_on_a_large_document` (`#[ignore]`).

## Measurements

`cargo test --profile release-dev -- --ignored --nocapture editor_typing_cost` (whole app frames on a generated 3 MB document, 182,007 editor rows; medians of 8, the quiet run). "As sent" gives egui the keys as winit sends them, as main does; "joined" goes through `raw_input_hook`:

| Frame | Edit, top | Edit, end | Split, top | Split, end |
|-------|----------:|----------:|-----------:|-----------:|
| idle | 4.7 ms | 10.2 ms (27.4 before `galley_row_start_at`) | 9.5 ms | 46.3 ms |
| 1 key, as sent | 55.5 ms | 66.9 ms | 60.1 ms | 101.1 ms |
| 5 keys, as sent | 235.5 ms | 267.3 ms | 251.9 ms | 330.2 ms |
| 1 key, joined | 50.2 ms | 67.5 ms | 58.6 ms | 67.6 ms |
| **5 keys, joined** | **51.1 ms** | **71.9 ms** | **58.9 ms** | **65.3 ms** |

`count_words` on the same text: 68.9 ms, now run only after a pause of 0.69 s (ten times that).

Xvfb (1280×900), the same 3 MB document, release-dev binaries of main (b271d64) and this branch: `xdotool type --delay 30` types 30 characters (`QWERTYUIOPASDFGHJKLZXCVBNM1234`, capitals with Shift, and a space), then Ctrl+S every 100 ms until the file holds them; the time from the last key to that save is the window's backlog. Three runs each, alternating:

| Mode, cursor | main | this branch |
|--------------|------|-------------|
| Edit, top | 1.84 / 1.71 / 1.58 s | 0.27 / 0.13 / 0.13 s |
| Edit, end | 1.83 / 2.12 / 1.97 s | 0.26 / 0.13 / 0.13 s |
| Split, top | 2.37 / 2.64 / 1.32 s | 0.13 / 0.29 / 0.13 s |
| Split, end | 3.03 / 2.91 / 2.76 s | 0.26 / 0.27 / 0.27 s |

0.13 s is the first Ctrl+S after the typing, the script's floor: the branch keeps up with 30 ms typing in both modes, main falls 1.3–3 s behind. A traced build of the branch (removed again) showed the 31 texts going to the editor as 7 in Edit mode (`1, 4→1, 6→1, 11→1, 3→1, 3→1, 3→1`) at 88–302 ms a frame, and every key held by the first save.

## Key Discoveries

### A text field acts on a typed letter's key press only for a few keys

Joining texts across key events is safe only if the field does nothing with those key events. In egui 0.37 a `TextEdit` handles a key press in `check_for_mutating_key_press` (Backspace, Delete, Ctrl+H, K, U, W), in its event loop (Enter, Tab, undo and redo with Command) and in `CCursorRange::on_key_press` (arrows, Home, End, Command+A, and the Mac's Ctrl+P/N/B/F/A/E). A plain or Shift letter, digit or punctuation press changes neither the text nor the cursor. That is why the joiner goes by an allowlist of keys and refuses every modifier but Shift: a key egui might handle in a later version, or one this list forgot, keeps the texts apart, which is only slower. `Text("\n")` and `"\r"` are ignored by `TextEdit` on purpose (a newline comes from `Key::Enter`), so such a text is never joined: as part of `"a\n"` it would insert the newline a second time.

### The word count's pause has to outlast a typist's gaps

The plan used Split mode's `split_pause` (twice the cost, 0.15–1 s). For a 48 ms count that is 0.15 s, shorter than many gaps between two keys, so the count would still run between keys, as often as the old 0.3 s interval. `word_count_pause` takes ten times the count instead: 0.5–0.7 s at 3 MB (a 50–69 ms count), the floor of 0.15 s for anything under 15 ms, which is every document below about a megabyte.

### A capital is seven events, and only the real window showed it

The first version of the joiner passed its unit tests and the whole-app test, and the timing test showed five keys in a frame costing what one does. In the Xvfb lag runs it changed nothing: the 3 MB document still saved 0.9–2.4 s after the last key, as on main. A temporary env-gated trace in `raw_input_hook` (texts per frame before and after joining, each frame's time) showed the joiner joining nothing but the last frame of a burst (`18->18`, then `5->1` for `1234 `), and a second trace printed the events of such a frame:

```
K+ShiftLeft[] M[S] K+W[S] T"W" K-ShiftLeft[S] M[] K-W[]
```

egui 0.37 sends Shift as a key of its own (`Key::ShiftLeft`), and egui-winit an `Event::ModifiersChanged` whenever the modifiers change; the burst (`QWERTY…`) was capitals, and the tests had modelled a key as press, text, release. Neither event concerns the text: no `TextEdit` code matches `ShiftLeft`, and `InputState` reads `ModifiersChanged` only to set the frame's final modifiers, which joining does not reorder. The joiner now passes over both (a `ModifiersChanged` holding Ctrl, Alt or Command still keeps texts apart), the tests send capitals as the trace showed them (`shifted_key`), and the same trace then read `11->1`, `6->1`, … : the burst saved 0.13 s after the last key in Edit mode and 0.27 s in Split. Typing is not checked until it is checked in a real window with the keys a person types.

### `cursor_from_pos` costs the whole text above the point

`Galley::cursor_from_pos` walks every row and, while the distance to the point shrinks, asks `char_at` for the column: on the way down to a point near the end, that is every row. Upstream `char_at` stops at the first glyph for x = 0, but the bidi layout (emilk/egui#8822, vendored) begins with `self.glyphs.iter().any(Glyph::is_rtl)`, a scan of the row. At the end of a 3 MB document (182,007 rows) that is 15.9 ms; finding the row by `partition_point` on `max_y` and summing the rows' `char_count_including_newline` gives the same index in 0.16 ms (scratch benchmark against the vendored epaint). The app called it every frame from `editor_frame`, which is how an idle Edit-mode frame at the end cost 27 ms against 6 ms at the top. egui's `TextEdit` calls it only while the pointer presses on the field (`interact_pointer_pos`) and for a middle-click paste.

### In a test, an arrow key right after the click leaves the editor

`joined_keys_edit_the_text_as_the_keys_one_by_one_do` first lost the second burst on main's code too: the editor had lost the keyboard. egui keeps a text field's arrow keys from moving the focus with the filter the field sets each frame (`set_focus_lock_filter`), but sets it only when the field also had the focus in the previous frame (`had_focus_last_frame`). The click's release frame gives the focus, so the burst in the very next frame was read with the default filter, and its ArrowLeft moved the focus left, out of the editor. A real window repaints many times between a click and the first arrow; the test now runs one idle frame after the click.

## Architecture

### New/Modified Fields (`Tab`)

| Field | Meaning |
|-------|---------|
| `words_edited_at: f64` | When the editor last changed `content` (egui's `input.time`); replaces `words_counted_at` |
| `word_count_cost: f64` | What Edit mode's last `count_words` took, in seconds |

### New Functions

| Function | Purpose |
|----------|---------|
| `coalesce_typed_text(events)` | Joins a frame's typed `Text` events across the key events a text field passes over |
| `word_count_pause(cost)` | How long typing must pause before Edit mode counts again |
| `Tab::words_edited(now)` | Marks the count stale and records when |
| `galley_row_start_at(galley, y)` | The character index where the galley's row at `y` starts |

## Testing Notes

- `cargo test` (app): 398 passed, 14 ignored; clippy `--all-targets -D warnings` and `cargo fmt --check` clean.
- The new tests under a CPU quota (`systemd-run --user --scope -p CPUQuota=25% -p CPUQuotaPeriodSec=2ms`, three runs): 9 passed each time.
- Mutants, each turning a test red: joining across any key, across chords, across a `ModifiersChanged` with Ctrl/Alt/Command, not across Shift's key or its `ModifiersChanged`, joining `"\n"`; the word count without a pause; the top row by `min_y`; `char_index_to_byte` skipping one character too many per block.
- `scripts/scroll-regression.sh` and `scripts/visual-regression.sh` on Xvfb: PASS.
- Xvfb lag runs and the traced build: see Measurements.

## Future Improvements

- [ ] A frame with one key still lays the whole 3 MB galley out once (about 50 ms): `TextEdit` has no way to re-lay out only the changed paragraph, though epaint caches each paragraph's layout. An epaint/egui change, or an editor that lays out only the rows in view, would take the rest.
- [ ] egui's `TextEdit` copies the text each frame for its undoer and `prev_text`; fixed per-frame costs at 3 MB.
- [ ] `Galley::cursor_from_pos` in the vendored epaint could compute `char_at` only for the row it returns; a pointer click near the end of a large document still pays the scan once.
