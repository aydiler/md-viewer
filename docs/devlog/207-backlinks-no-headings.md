# Fix: "Linked from" for a document without headings

**Status:** ✅ Complete
**Branch:** `feature/backlinks-no-headings`
**Date:** 2026-12-05

## Summary

"Linked from" and "Unlinked mentions" live in the outline panel, which was drawn only for a document with headings. A note without any (a scratch list, a log, a quick capture) never showed which notes link to it or name it, even with the outline on. The panel is now drawn for such a note too when notes link to it or mention it, holding the section alone from the top. A note without headings and without links still shows no panel, and the outline toggle (Ctrl+Shift+O) still hides it.

## Features

- [x] A document without headings shows the outline panel when notes link to it or mention it, with "Linked from" at the top
- [x] Without headings and without links or mentions: no panel, as before
- [x] The outline turned off hides it, and then nothing is scanned

## Key Discoveries

- `render_outline` returned before `refresh_backlinks` whenever `outline_shown()` was false, so a document without headings was never even scanned. The scan now runs whenever the outline is on; whether the panel is drawn is decided after it.

## Architecture

- `main.rs`: `outline_panel_shown(show_outline, has_headings, backlink_rows)`, which `outline_shown` calls with `BacklinksState::has_rows`; `render_outline` refreshes the backlinks while `show_outline`, before that check, and with no headings draws `BacklinksState::show` straight into the panel instead of the bottom panel and heading list.
- `backlinks.rs`: `BacklinksState::has_rows` (the current document's results hold links or mentions).

## Testing

- `the_outline_shows_for_headings_or_for_linking_notes` (the rule's table), `rows_are_the_current_documents_links_or_mentions` (real scans: a link, a mention alone, none, another document's results).
- Mutants caught: `has_rows` always false; the rule ignoring linking notes.
- Xvfb: a note without headings linked from two notes shows "Linked from (2)", a row opens its note; a note without headings or links shows no panel; Ctrl+Shift+O hides the panel.

## Future Improvements

- None planned.
