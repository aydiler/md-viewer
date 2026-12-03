# Feature: copy a link to a heading

**Status:** ✅ Complete
**Branch:** `feature/heading-link`
**Date:** 2026-12-03

## Summary

From the third gap review (item 6): GitHub shows an anchor beside each heading; md-viewer had no way to get a
heading's link. An outline row's context menu now has **Copy Link to Heading** (`#setup-1`) and **Copy Link with
File** (the document's path and the anchor; in angle brackets when the path has a space, as a Markdown link
destination needs; not for a stdin tab). The anchor is the one GitHub and md-viewer's HTML export give the heading,
so the link reaches it in md-viewer, in an exported page and on GitHub.

## Key Discoveries

- **There were two slug rules.** The app's `slugify_heading` (fragment links) lower-cased the whole title and kept
  edge whitespace as `-`; the export's `slug` trimmed and lower-cased per character. Both now use
  `heading_slug::heading_slug` (trim, full lower-casing, letters/digits/`-`/`_` kept, each whitespace a `-`).
- **`#setup-1` reached nothing.** Fragment links compared the fragment's slug with each title's slug, so a link to
  the second "Setup" (`#setup-1`, GitHub's and the export's id for it) found no heading, and an explicit `{#id}`
  was unreachable too. Each `Header` now carries its `anchor`, and `find_fragment_target` matches anchors first,
  then falls back to the title slug as before (which also keeps headings built by hand in tests working).
- **The anchor's text is the export's, not the title.** The outline's title shows a footnote reference as
  `[label]`; the export's id is made from text, code and math only. `HeaderCollector` keeps that text beside the
  title, and numbers anchors over every heading, untitled ones included, as the export and GitHub do.

## Architecture

- `src/heading_slug.rs`: `heading_slug`, and `HeadingAnchors::next(text, explicit_id)` (repeat suffixes; an explicit
  id is reserved so a later same slug gets `-1`).
- `export_html::heading_ids` uses `HeadingAnchors`; the wikilink `#heading` fragment uses `heading_slug`.
- `Header::anchor`, set in `HeaderCollector::finish`; `Tab::heading_link(index, with_file)` and
  `heading_link_text`; the outline menu sets `copy_link` and the copy happens after the panel, like Copy Section.

## Testing

- `outline_anchors_match_the_html_exports_ids`: repeats (`setup`, `setup-1`, `setup-2`), inline code, a footnote
  reference, `{#own-id}`, Unicode, `C++ & Rust?`; the outline's anchors equal `export_html::heading_ids`.
- `a_repeated_headings_anchor_reaches_that_heading`, `a_copied_heading_link_navigates_back_to_its_heading` (every
  heading's copied link navigates back to it), `a_heading_link_with_a_spaced_path_is_bracketed`, and the
  `heading_slug` unit tests.
- Mutants: no repeat suffix (5 tests fail), no anchor-first lookup (2 fail).
- Xvfb (:102, nonexistent bus): the menu on the second "Setup" copies `#setup-1` and
  `</…/my guide.md#setup-1>`; a `[…](#setup-1)` link in the document highlights the second "Setup" in the outline.

## Future Improvements

- An anchor icon beside headings in the document itself, as GitHub has.
