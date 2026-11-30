# Feature: Quick open marks the matched letters and goes to headings

**Status:** ✅ Complete
**Branch:** `feature/quick-open-headings` (PR #350)
**Date:** 2026-11-30

## Summary

Follow-up to devlog 158. Ctrl+P ranked files by a fuzzy subsequence score but
showed nothing of why a row matched, and it reached files only, not a place
inside one. The palettes of the editors and note apps md-viewer is compared
with mark the matched letters and have a heading (symbol) mode. Both are
app-side only; the renderer is untouched.

## Features

- [x] The letters that matched are marked in each row: in the file name, or
      in the folder and the name for a path match, or in a heading's title.
- [x] A query that starts with `#` lists headings: the current document's
      first, then every file's in the open folder.
- [x] Enter opens the file at the heading (in the current tab), Ctrl+Enter
      in a new tab; a heading of the current document jumps without
      navigating.
- [x] Headings are read in the background, and read again only for files
      whose length or modification time changed.

## Key Discoveries

### The marks need the matcher's own alignment

Marking "the first occurrence of each letter" would mark other letters than
the ones that scored: "rd" in `red-dog` scores the two word starts, not the
first `d`. `fuzzy_match` keeps, for each query character at each position,
the earlier position its best score came from, and backtracks from the best
end. The far-gap shortcut (the best score more than `MAX_GAP` characters
back, kept as a running maximum) needs its position kept as well; dropping it
gives positions that do not spell the query once a gap passes 10 characters,
which `fuzzy_match_scores_as_before_and_its_positions_spell_the_query`
catches. A tie takes the nearer earlier position, so marked letters sit
together. The scores equal those of devlog 158's matcher, which the test
keeps as `reference_fuzzy_score`.

### Lower-casing can change the number of characters

The matcher works on lower-cased characters, and `İ` lower-cases to two
(`i` and a combining dot). `lowered` maps every lower-cased character to the
byte range of the character it came from, so a mark is always a whole
character of the shown text; two marks from one character merge.

### A path match spans two pieces of the row

The row draws the name, then the folder, but a path match aligns against
`folder/name`. Each mark is one character, so the separator splits them
cleanly: those inside the folder mark the folder, those past the separator
mark the name shifted to its start.

### The selected row's fill swallows a link-coloured mark

Marks in `hyperlink_color` were nearly invisible on the selected row, whose
fill is the selection colour. The selected row's marks take the selection's
text colour instead, and every mark is underlined so it reads in both themes
without relying on colour alone.

### xdotool chords on Xvfb

`xdotool key ctrl+p` did not open the palette (Ctrl+D did nothing either),
while `keydown Control_L`, `key p`, `keyup Control_L` works: the known trap
in LESSONS ("A modifier shortcut sent by `xdotool` is lost when the whole
chord lands in one frame"), met again before looking it up. Not an
md-viewer bug.

## Architecture

### New/Modified Structs

```rust
struct QuickOpenEntry { /* + */ shown_path: String }
struct RowMarks { title: Vec<Range<usize>>, detail: Vec<Range<usize>> }
struct IndexedHeading { level: u8, title: String, index: usize }
struct IndexedFile { modified: Option<SystemTime>, len: u64, headings: Vec<IndexedHeading> }
type HeadingFiles = HashMap<PathBuf, Arc<IndexedFile>>;
struct QuickOpenHeading { path, title, index, title_lower, detail: Arc<str> }
struct HeadingScanKey { root, tree_version, opening, current }
struct HeadingIndex { key, files }
struct PendingHeadingScan { key, receiver }
enum QuickOpenTarget { File(PathBuf), Heading { path, index, title } }
// QuickOpenState: + marks, heading_mode, headings, headings_key,
//   heading_index, heading_index_version, pending_heading_scan, openings
// QuickOpenAction::Open { target, new_tab }
```

### New Functions

- `fuzzy_match` (`fuzzy_score` now calls it), `lowered`, `marked_ranges`,
  `QuickOpenEntry::marks`, `append_marked`.
- `quick_open_query_chars`, `heading_query`, `scan_headings`,
  `quick_open_headings`, `quick_open_heading_rank`.
- `QuickOpenState::{rows, row_text, target, rank}`.
- `MarkdownApp::refresh_heading_index`: polls the `heading-scan` thread and
  starts one when the index was read for another root, `tree_version`,
  palette opening or current document. The previous index goes to the
  thread, which keeps a file's headings when its length and modification
  time are unchanged (both, for file systems that keep whole seconds).
- `Tab::jump_to_header` (the outline click's jump, moved out of
  `render_outline`), `Tab::outline_heading` (the heading at its index if
  its title still matches, else the first with that title) and
  `jump_to_named_heading`.

## Testing

- `fuzzy_match_scores_as_before_and_its_positions_spell_the_query`: scores
  equal the old matcher's on the ranking cases and two long-gap cases; the
  positions ascend and spell the query; "rd" in `red-dog` is [0, 4].
- `quick_open_marks_the_matched_letters_of_the_name_or_the_path`: name
  marks, a path match split between folder and name, `İ` and `Ü`, and the
  runs `append_marked` produces.
- `a_query_starting_with_a_hash_searches_headings`.
- `the_heading_scan_reads_only_files_that_changed`: headings in the
  outline's order and indices; an unchanged file keeps its `Arc`, one
  rewritten at another length with the old modification time is read again.
- `quick_open_lists_and_ranks_headings`: current document first, empty files
  left out, ranking, duplicate titles keep their own indices.
- `a_heading_row_jumps_to_its_heading_in_the_file_it_opens`: another file
  than the tab's does nothing; the second "Usage" by its index; a heading
  that moved by its title; a removed one not at all.
- Mutants, each failing a test: no far-gap predecessor, no title check, the
  current document not first, touching marks merged, a rescan that ignores
  the length.
- Xvfb (`scratchpad/qo/scenario.sh`, a five-file vault, clean settings):
  file query marks in dark and light theme and on the selected row; `#linux`
  lists "Installing on Linux · install.md · guides"; Enter replaces the
  README with `install.md` scrolled to that heading, outline row
  highlighted; Ctrl+Enter on "Install options" opens `configuration.md` in a
  new tab at the heading (clamped at the document's end).
- `scripts/scroll-regression.sh`, `scripts/visual-regression.sh`.

## Future Improvements

- Heading rows could indent or tag by level; the title alone reads well so
  far.
- A heading of a document open in Edit mode comes from the file on disk,
  not the unsaved text.
- Each palette opening in heading mode checks every file's length and
  modification time again (one `stat` per file); the watcher could tell
  which files changed instead.
