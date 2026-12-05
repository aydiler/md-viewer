# Feature: bookmarks

**Status:** ✅ Complete
**Branch:** `feature/bookmarks`
**Date:** 2026-12-05

## Summary

Mark places in a document and go back to them. Navigate → Add Bookmark (Ctrl+B) bookmarks the line at the top of the pane. The document's bookmarks are listed in Navigate → Bookmarks and in a collapsible "Bookmarks" section at the top of the outline. A click goes to the line, as a Back step, opening a folded section that holds it, and a right-click on an outline row removes it. Bookmarks are remembered per document across restarts, for the 200 documents used last.

## Features

- [x] Add Bookmark (menu, Ctrl+B) at the reading place; the same line twice keeps one
- [x] Navigate → Bookmarks submenu and an outline section; click jumps (Back returns), right-click removes
- [x] Survives edits: a bookmark is found again by its line's text, nearest its old place
- [x] Persisted; deleted documents forgotten at start; none for stdin, none added in Edit mode
- [x] A line that is gone is reported in the error bar

## Key Discoveries

- Byte offsets alone do not survive a file edited while it was closed, and a reload's `TextChange` only exists for open documents. Keeping the line's text and finding the nearest line with that text handles both, and duplicates resolve to the nearer one.
- `go_to_place`'s `ScrollAnchor::Source` already reveals folds holding the source (devlog 195), so a jump into a folded section needed nothing new.

## Architecture

- `src/bookmarks.rs`: `Bookmark { source, text }` (`Bookmark::at`, `label`), `BookmarkEntry`, `BookmarkMemory` (`from_saved`, `forget_missing`, `saved`, `get`, `add`, `remove`), `locate`.
- `main.rs`: `PersistedState::bookmarks`, `MarkdownApp::bookmarks`, `restored_bookmarks`, `BOOKMARK_INSET`, `add_bookmark` / `jump_to_bookmark` / `remove_bookmark`; Ctrl+B in the shortcut block (not while a text field has focus); Navigate menu items; the outline section (`bookmark_labels`, `bookmark_action`).

## Testing

- `src/bookmarks.rs`: `a_bookmark_is_its_line_and_shows_without_markers`, `a_bookmark_follows_its_line_through_edits` (moved, removed, duplicated, CRLF), `adding_a_line_twice_keeps_one_bookmark_in_line_order`, `the_memory_keeps_recent_documents_and_forgets_missing_ones`.
- `main.rs`: `a_bookmark_jump_opens_the_fold_holding_it_and_bookmarks_persist` (folded section opened by the jump, persistence round trip, legacy state, deleted document dropped).
- Xvfb: three bookmarks added with Ctrl+B, listed in the outline and the menu; after a restart a click jumps to each.

## Future Improvements

- Named bookmarks (a label of one's own), and bookmarks across documents in one list (Quick Open with a prefix).
