# Feature: Search in Folder

**Status:** ✅ Complete
**Branch:** `feature/folder-search`
**Date:** 2026-12-03

## Summary

Item 2 of the third gap review: Ctrl+F searches one document and Ctrl+P matches file names and headings, but nothing
searched the text of every note in the open folder, as Obsidian, Typora and VS Code do. Search in Folder
(Ctrl+Shift+F, File → Search in Folder…) is a palette over the window like Quick Open: a query field with the find
bar's options (Aa, ab, .*), the matches grouped by file with their line number and an excerpt, the match marked. ↑/↓
move, Enter opens a hit in the current tab (Ctrl+Enter, or Ctrl+click, in a new one), Esc closes. The file opens with
the find bar on the same query, landed on that occurrence.

## Architecture

- `src/folder_search.rs`:
  - `search_files(paths, root, query, options, cancel)` reads each file (at most `HEADING_SCAN_MAX_BYTES`, as the
    heading scan; larger ones are counted in `skipped_large`) and runs `find_matches_with` on it, with the hidden
    `<details>` tag spans the tab computes (`hidden_spans`: the `DetailsCollector` over one pulldown pass, only for
    text that holds `<details`). Hits are `FolderHit { occurrence, line_number, excerpt, mark }`, grouped in
    `FileHits` with the file's total; at most `FOLDER_SEARCH_MAX_FILE_HITS` (100) per file and
    `FOLDER_SEARCH_MAX_HITS` (1,000) in all (`truncated`). `excerpt` keeps 60 characters each side of the match,
    cut on character boundaries with "…".
  - `FolderSearchState::update(key, paths, now)` takes a finished search, and starts a `folder-search` thread when
    the `FolderSearchKey` (query, options, root, `tree_version`) differs from the results' and the running search's,
    once typing paused for `FOLDER_SEARCH_DEBOUNCE` (200 ms). A running search for another key is cancelled
    (`AtomicBool`, checked between files). It returns how long to wait, which the app passes to
    `request_repaint_after`.
- App (`src/main.rs`): `MarkdownApp::folder_search`; `open_folder_search` (keeps the last query and results, asks the
  Explorer for the folder's notes like Quick Open), `refresh_folder_search`, `render_folder_search` (an `Area` over a
  dimmed backdrop; the list sized for its rows up front, as Quick Open's), `open_folder_search_hit`. The options are
  `SearchState`'s, shared with the find bar, so Alt+C / Alt+W / Alt+R (`raw_input_hook`) toggle them in either. While
  the palette is open the shortcut block handles only its keys, as for Quick Open; the two never show together.
- **Landing on the occurrence:** `occurrence` is the hit's index among the file's `find_matches_with` results, with
  the same text, options and hidden spans the tab uses for its `search_matches`. `open_folder_search_hit` opens the
  file, sets the find bar's query, forces a rebuild (`last_tab = None`, `maybe_rebuild_search`), then sets
  `active_match_index` to the occurrence and starts the find bar's jump (`scroll_to_active_match`).

## Testing

- `folder_search::tests` (9): grouping, lines and excerpts; occurrences equal the find bar's list (link URL skipped);
  a `<details>` tag is no hit; the options, an invalid regex; the per-file and total caps; the size cap; a cancelled
  search returns nothing; excerpt cutting on multi-byte text; debounce, cancelling on a new query, and the results
  landing.
- Mutants, each caught: occurrence always 0, hidden spans ignored, no per-file cap, cancel ignored, no debounce, size
  cap ignored.
- Xvfb (:109): three needles in two files listed and marked; the third hit opened `sub/plan.md` with the find bar on
  "2 / 2" at that line; Alt+C narrowed to the two lower-case hits without typing a "c"; Ctrl+Enter opened a second tab;
  `(e` with .* shows "Invalid pattern" with the reason on hover.

## Future Improvements

- Results for an edited, unsaved tab come from the file on disk; the occurrence can be off until it is saved.
- Replace across files is out of scope for a viewer.
