# Fix: only the first block is front matter (#390)

**Status:** ✅ Complete
**Branch:** `feature/front-matter-first`
**Date:** 2026-12-05

## Summary

Issue #390: after front matter, a body section written between two `---` lines rendered as one raw metadata box ("## B heading Body B"), and its heading was missing from the outline. Only a metadata block that is the document's first block is front matter now. A later `---` block reads as GitHub shows it: a thematic break, then ordinary Markdown (a paragraph followed by `---` is a setext heading, as on GitHub).

## Features

- [x] Front matter at the very start still renders as the metadata box
- [x] A later `---` … `---` block renders as a rule and Markdown, in the viewer, the outline, search, the word count, backlinks, link previews and the HTML/PDF export
- [x] Byte ranges still refer to the whole text (change marks, jumps, search)

## Key Discoveries

- pulldown-cmark 0.13.6 calls `scan_metadata_block` at every unindented block start (`firstpass.rs:320`), not only at offset 0, and has no option to restrict it. The renderer enabled `ENABLE_YAML_STYLE_METADATA_BLOCKS` and the app's own parses used `Options::all()`, which includes it, so every parse agreed on the wrong reading.
- Parsing the body slice separately is exact: front matter ends at a line end, so the body starts a fresh block, and a reference definition inside YAML no longer leaks into the body.

## Architecture

- Backend `pulldown.rs`: `front_matter_end(text, options)` (the end of a metadata block that is the first event, at offset 0) and `parse_with_front_matter(text, options)`: the front matter parsed with the flags, chained with `&text[end..]` parsed without them, ranges shifted by `end`. Re-exported by `egui_commonmark_extended`.
- Renderer `parse_owned` (`latex_delimiters.rs`) and the app's parses (`backlinks.rs` ×2, `export_html.rs`, `link_preview.rs`, `folder_search.rs`, `main.rs` ×4) go through it.

## Testing

- Backend: `only_the_first_block_is_front_matter` (the reporter's document: one MetadataBlock, then Rule, the `## B heading` h2 and the setext h2, ranges into the original), `a_dash_block_without_front_matter_is_markdown`, `front_matter_end_needs_the_flag_and_the_first_block` (no flags: identical to a plain parse).
- App: `a_body_dash_block_lists_its_headings` (outline and word count), `a_dash_block_in_the_body_is_not_front_matter` (export).
- Xvfb: the reporter's document shows the front matter box, a rule, "B heading" and "Body B" as headings, and both in the outline.
