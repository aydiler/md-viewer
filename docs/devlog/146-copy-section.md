# Feature: Copy Section as Markdown

**Status:** ✅ Complete
**Branch:** `feature/copy-section` (PR #317)
**Date:** 2026-11-28
**Lines Changed:** +274 / -14 in `src/main.rs` (about 100 of them code: `Header`, `HeaderCollector`, `Tab::section_source`, `render_outline`, the editor in `render_tab_content`; the rest tests)

## Summary

To hand one part of a long plan or report back to an agent, you want that
part's Markdown source, not its rendered text. md-viewer could copy a whole
file (the Explorer's "Copy Contents") but not one section; Skim calls this
"Copy for AI".

Right-clicking a heading in the outline now opens a context menu with
**Copy Section as Markdown**. It copies the heading's section: from the start
of the heading's line to just before the next heading of the same or a higher
level (an h2 section stops at the next h1 or h2 and includes its h3s), or to
the end of the file. Trailing blank lines are dropped; everything else is
byte for byte. In Edit mode it copies the text as it stands in the editor.

## Features

- [x] `Header::section`: each heading's section as a byte range, computed by
  the parse that builds the outline (`HeaderCollector::finish`), so `#` lines
  in code blocks never end a section and setext headings work
- [x] Outline row context menu; the copy runs after the panel, like the
  row's click (`copy_section_index`)
- [x] Edit mode: the copy reads the editor's text, unsaved changes included
  (`Tab::outline_stale`)
- [x] MCP registration `Outline: Copy Section as Markdown` (not compiled, see
  below)
- [x] Unit tests; E2E on Xvfb with the X clipboard read back

## Key Discoveries

### A heading's Start event begins after its container markers

pulldown-cmark 0.13 starts a heading's range at the `#`, after indentation
and after the `> ` or `- ` of the blockquote or list item that holds it:

| source | Start range |
|---|---|
| `   ## Indented atx` | 3.. (`## Indented atx`) |
| `> ## Quoted` | 2.. (`## Quoted`) |
| `- item\n- ## Listed` | 9.. (`## Listed`) |
| `Setext\n======` | 0.. (both lines) |

Cutting at `source_start` would start a quoted heading's section without its
`> ` and end the section before it with a dangling `> `. A section therefore
runs from the start of its heading's line to the start of the next boundary
heading's line; `HeaderCollector` already has the line starts.

### An untitled `##` is a heading the outline does not list

`##` alone is an empty h2. `HeaderCollector` dropped it as it went, so nothing
after the parse knew it was there. It now keeps every heading until
`finish`, computes the sections, and only then drops the untitled ones, so an
empty heading still ends the section above it.

### The outline does not follow the editor

The Edit-mode `TextEdit` edits `tab.content` itself; there is no separate
buffer. The outline, though, is parsed only by `Tab::new` and
`apply_loaded_content`. Typing, leaving Edit mode and Ctrl+S do not parse it
again; after a save, the watcher's reload of our own write does, and under
`--no-watch` nothing does. Slicing the edited text with the outline's offsets
would copy the wrong lines, or panic on a char boundary.

The editor now sets `outline_stale` when its response reports `changed()`
(typing, paste, undo and redo all do); a load or reload clears it. While it
is set, `section_source` parses the current text with `parse_headers` and
takes the heading with the row's title there, counting the earlier headings
with that title, so a body edit, an inserted heading or a duplicate title
does not move the copy to another section. If the editor renamed or removed
the heading, there is nothing to copy: the error bar says so and the
clipboard keeps what it had. Without edits, the copy reads the outline's
ranges and parses nothing.

### The first h1 is an outline row

`ARCHITECTURE.md` described `outline_headers` as the headings after the first
h1 (corrected here), and comments on `FragmentTarget::DocumentTop` and in a
test still say the outline excludes it. That was true of the first outline (`08af9c8`); since
`eb969b6` ("Include h1 header in outline sidebar") the first h1 is a row like
any other. Its section runs to the next h1 or the end of the file.

### The MCP registration is not compiled

The `mcp` feature is commented out in `Cargo.toml` (the bridge does not build
against egui 0.37), so the new `widget_data.push` copies the shape of the
outline's other registrations without having been compiled.

## Architecture

### New/Modified Structs

```rust
struct Header {
    // ...
    /// From the start of the heading's line to the start of the line of the
    /// next heading of the same or a higher level, or the end of the text.
    section: std::ops::Range<usize>,
}

struct Tab {
    // ...
    /// The editor changed `content` since the outline was parsed.
    outline_stale: bool,
}
```

`HeaderCollector` gains `text_len`, the default section end.

### New Functions

| Function | Purpose |
|----------|---------|
| `Tab::section_source(index)` | The section of outline row `index` in `content`; parses the current text when `outline_stale` |
| `section_markdown(content, header)` | Slices `header.section` out of the text it was parsed from, without trailing blank lines |
| `trim_trailing_blank_lines(text)` | Drops trailing lines of spaces, tabs and line breaks; the last line with content keeps its line break |

`parse_headers` is no longer test-only: `section_source` uses it.

### Data flow

```
render_outline: row response .context_menu → "Copy Section as Markdown"
  → copy_section_index = Some(idx)           (inside the panel)
after the panel:
  tab.section_source(idx)
    ├─ outline current → section_markdown(content, outline_headers[idx])
    └─ outline_stale   → parse_headers(content), same title + occurrence
  → ctx.copy_text(..)   or   error_message when the heading is gone
```

The ranges cost one forward scan per heading in `finish`. A scan only passes
deeper headings, and with six levels at most five headings pass over any
given one, so the whole pass is linear.

## Testing Notes

Unit tests (`src/main.rs`):

- `a_section_runs_to_the_next_heading_of_its_level_or_higher`: nested levels,
  a later h1, the first h1 (the document title) as a row of its own, the last
  section running to the end
- `hash_lines_in_code_blocks_do_not_end_a_section`: backtick and tilde fences,
  indented code
- `setext_headings_have_sections`
- `a_section_drops_only_its_trailing_blank_lines`: blank and whitespace-only
  lines, CRLF, no final newline; trailing spaces on the last line stay
- `sections_follow_headings_that_have_no_title_or_sit_in_containers`: an
  untitled `##`, a quoted and a listed heading
- `a_section_is_copied_from_the_edited_text`: stale outline, inserted heading,
  duplicate titles, renamed heading, reload
- `one_document_parse_matches_the_separate_outline_and_link_passes` now
  compares the sections too

E2E on Xvfb (`:104`, isolated XDG dirs), right-click a row, click the menu
item, read the X clipboard back with tkinter and compare it with the bytes of
the file between the two headings:

| row | expected end | result |
|---|---|---|
| `## Phase 1: Setup` (h3s and a fence with `#` lines inside) | `## Phase 2: Build` | match |
| `Review Notes` (setext h2) | `# Appendix` | match |
| `# Agent Plan` (first h1) | `# Appendix` | match |
| `# Appendix` (last) | end of file | match |
| `### Step 1.1` | `### Step 1.2` | match |
| `## Phase 2: Build` | the setext h2 | match |
| Edit mode, unsaved: text appended, `## Inserted heading` typed | the inserted heading | match, with the edit |
| Edit mode: the heading renamed in the editor | — | error bar, clipboard unchanged |
| after Ctrl+S (watcher reload) | refreshed outline | match |

A right-click does not scroll the document; a left-click on the same row
still jumps to the heading.

`cargo fmt --check`, `cargo clippy -- -D warnings` (also with
`--all-targets`) and `cargo test` pass: 123 unit tests pass (the 6 new ones
among them) and 10 are ignored as before; the 4 integration tests pass.

## Future Improvements

- [ ] Parse the outline again after edits (debounced), so the outline, its
  clicks and its fold state follow the editor; `outline_stale` is the
  trigger. Outline clicks after an unsaved edit still use the old
  `source_start` keys.
- [ ] Take along the link reference definitions and footnotes the section
  uses but that are defined elsewhere in the file.
- [ ] The same menu on headings in the document itself.
- [ ] A short "Copied" confirmation.
