# Fix: ask before losing unsaved edits

**Status:** ✅ Complete
**Branch:** `fix/unsaved-guard`
**Date:** 2026-12-06

## Summary

Unsaved edits were dropped without a word. Closing a tab, Close Others, Back/Forward to another document, opening another note in the tab (Explorer, Quick Open, folder search, backlinks, links) and quitting (Ctrl+Q, File → Quit, the window's close button) replaced or removed the text. Only a live reload already skipped an edited tab. Split mode (devlog 213) makes editing more common, so this came first.

Now two rules apply. Opening another document in an edited tab opens it in a new tab instead, so nothing is lost and nothing is asked. Closing, Close Others, a history step to another document and quitting ask Save / Don't Save / Cancel.

## Features

- [x] `Tab::has_unsaved_edits`, in any view mode, never for stdin or web documents
- [x] Explorer, Quick Open, folder search, backlinks and links open a new tab while the tab has unsaved edits
- [x] Close, Close Others, Back/Forward to another document, Ctrl+Q, File → Quit and the window's close request ask first
- [x] Save writes and then acts; a failed save goes to the error bar and nothing happens. Don't Save acts. Cancel, Esc or the backdrop drops it.
- [x] Saving meanwhile (Ctrl+S) makes the question moot; it then acts at once

## Key Discoveries

- Don't Save needs no revert: every guarded action removes the tab or replaces its text, so running the unguarded action is enough.
- A history step inside the same document keeps the text (`step_to` loads only another document), so it never asks (`Tab::history_leaves_document`).
- eframe closes the root window on a close request unless the app answers with `ViewportCommand::CancelClose` in that frame. Ctrl+Q and File → Quit check first; the window's close request is caught at the top of `ui()`, and `quit_confirmed` lets the `Close` sent after the answer through.
- Xvfb has no window manager, so `xdotool windowquit` does nothing; a `WM_DELETE_WINDOW` client message sent with python-xlib is what the window's × produces (LESSONS).

## Architecture

- `AfterPrompt` (`CloseTab`, `CloseOthers`, `History { tab, back }`, `Quit`; tabs by `egui::Id`), `PromptChoice`, `unsaved_tabs_for`, `unsaved_prompt_text`, `save_unsaved_tabs`.
- `MarkdownApp::unsaved_prompt`, `quit_confirmed`; `request_unsaved_action`, `perform_unsaved_action`, `request_quit`, `render_unsaved_prompt` (an `egui::Modal`).
- `close_tab`, Close Others (`render_tab_bar`) and `navigate_active_history` now ask; their old bodies are `close_tab_now`, `close_others_now` and `navigate_active_history_now`. `navigate_active_tab_to` and the link-click override (`leaves_document`) open a new tab for an edited tab.

## Testing

- `unsaved_edits_are_asked_about_only_where_an_action_loses_them`: each action's tabs; history within or across documents; a closed tab's id; stdin.
- `saving_unsaved_tabs_writes_them_or_stops_at_the_first_failure`: written and clean; a file whose folder is gone gives an error naming it and stays unsaved.
- `the_unsaved_question_names_the_document_and_what_happens_next`.
- Mutants caught: stdin and web documents counted as unsaved; every history step counted as leaving the document.
- Xvfb, editing notes.md:
  - Ctrl+W shows "Save changes to notes.md before closing?", and Cancel keeps the tab.
  - An Explorer click on other.md opens it in a new tab.
  - Ctrl+Q shows "…before quitting?", and Don't Save quits with the file unchanged.
  - A `WM_DELETE_WINDOW` close request shows the question, and Save writes the file and quits.

## Future Improvements

- Remember unsaved edits across a crash (an autosave or recovery copy).
