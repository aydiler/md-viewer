# Feature: Back, Forward and reopening keep your place

**Status:** ✅ Complete
**Branch:** `feature/history-place`
**Date:** 2026-12-03

## Summary

Item 1 of the third gap review. Two gaps:

- **Jumps within a document were not history.** An outline click, a `#fragment` link, a wikilink to a heading, a
  `#heading` from Quick Open or a footnote moved the reader, and Back could not undo the jump. Back went to the
  previous file, or did nothing.
- **A document opened again started at its top.** This covered a file reopened from the Explorer, Quick Open or the
  welcome page, and every tab restored at the next start.

Browsers, VS Code, Obsidian and Okular return to the place the reader left.

Now each of those jumps is a Back step, and Back returns to the exact line. Each recent file remembers where it was
left. Opening it again, including when the session is restored, goes back there.

Within one session, Back to another file already landed near the old place on main. egui keeps each scroll area's
offset in its memory under the tab's id, which comes from the path. That offset is in pixels, not text, so it does not
survive a reload that changed the text above, a zoom, or a new layout. History now holds a source position instead.

## Architecture

- **`ReadingPlace { source, delta }`** (`Serialize`): the `ScrollAnchor::Source` a live reload and leaving Edit mode
  use. It holds the source byte of the unit at the top of the pane and how far the pane's top is below it.
  - `Tab::reading_place()` takes it from `measured_units` at the scroll offset, as Ctrl+E does. It is `None` at the
    top, in Edit mode, and before anything is measured.
  - `ReadingPlace::within(content)` keeps it valid in a text that changed: back to a character boundary, or the top
    when the text got shorter than that.
- **`HistoryEntry { path, place }`** replaces the paths in `history_back` and `history_forward`. `Tab::here()` is the
  current one.
  - `push_history_step(here)` records a step and does not record the same entry twice in a row.
  - Callers that move to another file: `navigate_to_link`, `navigate_to_path`.
  - Callers that jump within the document:
    - a `#fragment` link;
    - an outline click (`render_outline`);
    - a footnote jump;
    - a wikilink `[[#Heading]]` in the same document;
    - Quick Open's `#heading` in the current document (`jump_to_named_heading`);
    - `open_in_new_tab_with_fragment` on an open tab.
  - Ctrl+↑/↓, F7 and find-bar jumps are not steps: they step through a document rather than leave a place.
- **`Tab::step_to(entry)`**, used by Back and Forward:
  - it loads the document only when it is another one;
  - `go_to_place` then sets the reload anchor `ScrollAnchor::Source`, or offset 0 for the top, and drops jumps in
    progress (`take_scroll_requests` would let them win over the anchor).
- **Recent files:**
  - `RecentEntry::place` (`#[serde(default)]`; older state loads with none).
  - `push_recent` keeps an entry's place when it moves to the front.
  - `remember_place` sets it, only for a file that has an entry.
  - `Tab::left_place` holds the document a tab last left. `MarkdownApp::remember_tab_places` collects these each frame
    after the central panel. On save it also records every open tab's place. `close_tab` records the closed tab's
    place.
  - `open_in_new_tab_with_fragment` (without a fragment) and `navigate_active_tab_to` go to `remembered_place`.
  - Session restore applies each restored tab's place from the persisted recent files.

## Tests

- **Unit tests:**
  - `a_reading_place_is_kept_inside_a_text_that_changed`: end, character boundary, NaN.
  - `recent_files_keep_where_they_were_left`: kept across `push_recent`; no entry is added; legacy state with no
    place; save round-trip.
- **App tests with `tab_at` + `preview_pass`:**
  - `back_returns_to_the_place_left_in_another_document`: offset 1200, another document, Back puts the top text where
    it was, within 1 pt. Forward goes to the other document's top.
  - `back_undoes_a_jump_within_the_document`: an outline jump to a far heading, then Back and Forward.
- **Mutant:** with `step_to` going to the top, both app tests fail.
- **Existing tests updated:** `same_document_fragment_scrolls_without_touching_history` became
  `…_and_is_a_back_step`, and the wikilink `[[#Tail]]` test now expects one step.
- **Xvfb** (1200 × 850, two linked documents):
  - Page down to Section 34 of alpha, Quick Open beta, then Alt+Left: Section 34 on the branch. Also Section 34 on
    main, through egui's pixel offset.
  - Quick Open `#Section 60`, then Alt+Left: Section 34 on the branch; main stays at Section 60.
  - Ctrl+Q, then relaunch with no file: Section 34 on the branch; main opens alpha at its top.

## Future Improvements

- A place remembered for a file that changed while closed is clamped, not mapped. Mapping it through a diff would
  need the old text, which the recent list does not keep.
