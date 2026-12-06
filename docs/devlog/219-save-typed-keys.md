# Fix: Ctrl+S saves the keys typed in the same frame

**Status:** ✅ Complete
**Branch:** `fix/save-typed-keys`
**Date:** 2026-12-06
**Lines Changed:** `src/main.rs` (the save and Print move after the document pass; one test and its frame helper)

## Summary

Ctrl+S could leave the last keys typed out of the file. The shortcut block in `MarkdownApp::ui` saved the active tab as soon as it read Ctrl+S, and that block runs before the CentralPanel, where the editor's `TextEdit` takes the frame's typed text. When the typing and Ctrl+S reached the app in one frame, the save wrote the text as it was before that frame. The dot for unsaved changes stayed lit, but nothing else said that the file on disk lacked the end of what was on screen.

On a small document a frame is shorter than the gap between two keys, so this rarely showed. On a large one each key costs a full `TextEdit` layout (devlog 215: in a 3 MB document in Edit mode the editor had taken 16 of 30 keys typed 30 ms apart when the typing ended), queued keys arrive together, and a quick Ctrl+S after a burst shares their frame. The bug was found while measuring Split mode on large documents (devlog 215).

## Features

- [x] Ctrl+S saves the active tab where it did (`save_tab`, `MarkdownApp::save_tab_edits`) and again after the CentralPanel, where the editor has taken the frame's typed keys. The second call writes only if the editor changed the text.
- [x] `save_tab_edits` asks for the next frame: the edit toolbar, which shows "Saved ✓" or "Save failed", is drawn before the document.
- [x] Print (Ctrl+Shift+P), which also writes the editor's text out, runs after the document pass too, so a page printed right after typing holds the last keys. Not covered by a test: it opens a browser.
- [x] Tests `ctrl_s_saves_the_keys_typed_in_the_same_frame` and `ctrl_s_then_ctrl_w_in_one_frame_saves_before_closing`, which drive whole app frames.

## Key Discoveries

### Shortcuts that act on the editor's text must run after the editor

The shortcut block reads the input before any panel is drawn, which is right for the shortcuts that change what the frame shows, such as a mode switch or a tab switch. A shortcut that reads `tab.content` sees the text without the frame's typing, because the `TextEdit` applies the typed text only while it is laid out, in `render_tab_content`.

### Moving the save alone would have lost edits another way

The first version only moved the save after the document pass. Between the old place and the CentralPanel the frame also handles Ctrl+W, Alt+← / Alt+→, and the close and navigation actions of the toolbar, the tab bar and the menus. On main, closing a tab or going Back drops its unsaved text without asking, so Ctrl+S then Ctrl+W, arriving in one frame of a busy window, would have closed the tab first and found nothing to save. The save therefore stays at its old place and runs once more after the pass; `save_tab_edits` returns at once when the text equals what was saved, so the second call costs nothing unless the editor took keys. A tab closed in the same frame never shows the keys typed with the close, so saving the text it had is all that can be kept.

A Ctrl+E pressed in the same frame still switches the mode before the save looks at `is_editing()`, as before. Keys typed after Ctrl+S in the same frame are saved too, so the file holds what the editor shows when the frame ends.

### eframe can build a whole app for a test

`eframe::CreationContext::_new_kittest(ctx)` and `eframe::Frame::_new_kittest()` are public (`#[doc(hidden)]`, meant for egui_kittest). With them a test calls `MarkdownApp::new` and then runs frames with `ctx.run_ui(input, |ui| app.ui(ui, &mut frame))`, after `raw_input_hook` as eframe calls it (`app_frame` in the tests). Without storage the app starts with default settings, and with `watch = false` it starts no file watcher. This is the first test that runs the whole `ui()`, so it can check the order of things inside one frame. The run takes about 0.3 s.

## Architecture

### New Functions

| Function | Purpose |
|----------|---------|
| `MarkdownApp::save_tab_edits(id, ctx)` | Writes tab `id`'s edit buffer when it is in Edit or Split mode with unsaved changes; sets `save_flash`, reports a failure in the error bar, and asks for a repaint |
| `tests::app_frame(ctx, app, events)` | Runs one frame of the whole app in a 1200 × 800 window |

## Testing Notes

- `ctrl_s_saves_the_keys_typed_in_the_same_frame` opens a file in Edit mode, clicks into the editor, then sends `Text("typed")` and Ctrl+S in one frame. The file must hold "typed", and the tab's text and saved text must be equal. Without the save after the pass the test fails: the first save finds nothing changed yet and writes nothing.
- `ctrl_s_then_ctrl_w_in_one_frame_saves_before_closing` edits the text, then sends Ctrl+S and Ctrl+W in one frame: the tab is closed and the file holds the edit. Without the save at the old place it fails.
- Xvfb, a 3 MB document, `xdotool type --delay 30 "KEYS0123456789 "` and then a single `xdotool key ctrl+s`; the file is read 15 s later (`burst.sh` in the session's scratchpad).

  | Build | Mode | Runs | Whole burst saved |
  |---|---|---|---|
  | main (e96e90a) | Edit | 5 | 2 (the others held `KEYS012345`, `KEYS0123`, `KEYS0123`) |
  | main (e96e90a) | Split | 2 | 0 (`KEYS012345678`, `KEYS0123456789` without the space) |
  | this branch, save after the pass only | Edit | 5 | 5 |
  | this branch, save after the pass only | Split | 2 | 2 |
  | this branch, final (both saves) | Edit | 3 | 3 |
  | this branch, final (both saves) | Split | 2 | 2 |

  With `xdotool key ctrl+s ctrl+w` right after the burst (final build, Edit, 2 runs) the tab closed to the welcome page and the file held the whole burst both times.

  After the fix the toolbar shows no unsaved-changes dot once the save is done.

## Future Improvements

- [ ] Export as HTML and Export as PDF read `tab.content` from the menu, before the document pass. A menu click cannot share a frame with typing in the editor, so they were left where they are.
