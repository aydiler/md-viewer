# Feature: Ctrl+P quick open

**Status:** ✅ Complete
**Branch:** `feature/quick-open`
**Date:** 2026-11-29

## Summary

Ctrl+P (or File → Quick Open…) opens a palette over the document: type part of
a file name, pick a Markdown file under the Explorer's folder, Enter opens it in
the current tab, Ctrl+Enter in a new one. With no query it lists recent files,
then the folder's files.

## Plan

- `QuickOpenState` on `MarkdownApp`; the file list from
  `FileExplorer::note_paths` (the folder's walked notes merged with the loaded
  tree), rebuilt when `tree_version` changes.
- A pure fuzzy ranking (`quick_open_rank`): subsequence match, the file name
  before the path, contiguous runs and word starts first.
- `render_quick_open`: backdrop and centred `Area`, like the lightbox; keys
  handled in the shortcut block, other shortcuts suppressed while it is open.

## Key Discoveries

- **The list's height must be set up front.** A `ScrollArea` takes its height
  from the previous frame's content; after a keystroke an idle window draws no
  further frame, so the list stayed at the previous query's height and cut rows
  off. `min_scrolled_height` = rows × row height (text height plus button
  padding, or the interact height, plus item spacing), capped at 360.
- **A greedy subsequence match ranks badly.** Taking the first matching
  character from each start paired "rd" in `red-dog.md` with the `d` of "red",
  not the word start of "dog". `fuzzy_score` takes the best alignment by
  dynamic programming; gaps longer than 10 cost the same, so a running maximum
  keeps it at about 11 steps per character.
- **The current document is left out of the recent files**, so the top of the
  empty list is the previous file: Ctrl+P, Enter switches back, as in editors.
- **On Xvfb, Ctrl+P needs the modifier held** (`xdotool keydown ctrl`, `key
  --delay 150 p`, `keyup ctrl`) after `windowfocus --sync`, per LESSONS.

## Testing

- Unit tests: ranking (name before path, runs before scattered letters, the
  shorter name on a tie, word starts before inner runs, best alignment,
  case and spaces), `quick_open_entries` (recent first, once, whole folder
  outside the root), `note_paths` before and after the walk (sorted, once).
- Mutations, each caught: the run bonus, the word-start bonus, the gap cost,
  name before path, shorter name first, the entry de-duplication, the path
  de-duplication, the walked notes.
- Xvfb, release build: Ctrl+P, "inst" lists `install.md`, `old-install.md`,
  `installation-notes.md`; ↓ Enter opens the second in the current tab; Ctrl+P
  "gam" Ctrl+Enter opens `notes/deep/gamma.md` (a folder the Explorer had not
  expanded) in a new tab; Esc closes; the empty list shows six rows with the
  previous file first and Enter returns to it; dark and light themes.

## Future Improvements

- Highlight the matched letters in each row.
- Search headings across files (`#` prefix), as editors' symbol search does.
