# 269: Footnotes on their own, AI features set aside

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-24

## Summary

Four features of this branch helped people work with AI programs: the review of
changes, comments, AI Memory and the link to a running agent. They are not part
of the redesign, so they were taken out to become an update of their own. Their
devlogs (244 to 247 and 260) went with them, which is why these numbers are
missing.

The change bars, F7 and the count beside LIVE (devlogs 157 to 171) are older and
stay.

## What had to be separated

Footnotes and comments shared the column beside the text, and all of its code was
in `comments.rs`. `side_notes.rs` now holds the footnotes' part: `Beside`,
`stack`, `clear_of` and `SideNotes::show_beside`. `make_room_for_footnotes`
replaces the panel's code that decided whether there is room.

Also gone: the comment tint and bars and the emphasised change in the renderer
(`NoteMark`, `set_note_marks`, `set_active_change`, `set_quiet_links`), and
helpers nothing else used (`Tab::replace_in_place`, `TextChange::hunks`).

## Settings from a version that had them

Unknown fields in the saved state are skipped, so an install that had comments
starts normally. It drops them the first time it saves.
