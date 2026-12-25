# 279: Open blocks hold still, tables keep their cells and words

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

Flaws found by using the app, in three groups.

- **Tables:** cells beyond the header's columns were missing without a sign, and words broke apart in
  narrow columns.
- **Editing in place:** a double click on a word selected another one or none, an opened paragraph with
  links pushed the text below it down, an opened list lost its indentation, and long lines of code
  wrapped.
- **Look:** long lines of code ended in a lighter strip, and the two smallest headings looked the same.

## Key Discoveries

- **pulldown-cmark gives no event for a row's cells past the header's**, as GitHub's rules say. A `|`
  inside code is enough to lose text that way. `keep_extra_cells` reads them from the source and gives
  the table columns without a name.
- **egui_extras keeps the column widths it drew last**, and asserts in a debug build when a table comes
  back with more columns. A file being written gains columns while it shows; this was so before.
- **egui's scroll fade paints with the ground of the innermost `Frame`.** The code block painted its
  ground by hand under a frame without a fill, so the fade had the page's colour.
- **Between the two clicks of a double click the text moves**: the first opens the block, whose signs
  shift the words. egui then selects what lies under the pointer now. `OpeningClick` keeps the byte the
  first click was on.
- A word that fits its column exactly leaves no room for the space after it, and epaint starts the next
  row with that space. `word_floor` includes it.

## Architecture

- `parsers/table_rest.rs` (`keep_extra_cells`), called by `parse_stream`, and by
  `ReadText::events_with_all_cells` for the exports. Links to files and pictures in such cells are plain
  text. The outline, the word count and the link hooks do not read these cells.
- `word_floor` breaks a word of more than 20 characters at its signs (`_`, `/`, `-` …) only.
  `with_whole_words` never goes below the floors: the table scrolls sideways (this reverses devlog 261,
  which cut words once the columns had no room). HTML tables do the same. `show_table_scroll_bar` keeps
  the bar in sight.
- `edit_text.rs`: `Style::hidden` draws a link's `(address)` next to nothing wide unless the caret is in
  the link (`EditorText::set_caret`). `Lists` sets the lines of a list in as `list_insets` says the page
  does; later rows hang under the item's text. Code is laid out unwrapped, in the scroll area an open
  table has.
- `paint_copy_icon` fades the line that runs under the copy button. The sixth heading level has the weak
  text colour, as on GitHub.
- The frame around the block under the pointer has its left side in a narrow window too.
- `page_line::paint_sidebar` brings a sidebar's line up faintly from `NEAR_SIDEBAR` (40 pt) away, as the
  text's line has done since devlog 263. Before, nothing showed between the scroll bar and the line.
- The open code block's scroll area fades into the code's ground (`code_fill`), as the page's does.

## Limits

- A paragraph with line breaks in its source still grows when opened, by the rows the breaks make. (No longer: devlog 285.)
- Moving the caret into a link shows its address, and the paragraph grows for as long as it is there.
- An open table shows its Markdown, addresses included.
