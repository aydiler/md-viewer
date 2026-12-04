# Feature: Unlinked mentions

**Status:** ✅ Complete
**Branch:** `feature/unlinked-mentions`
**Date:** 2026-12-04

## Summary

"Linked from" (devlog 193) lists the notes that link to the current document. Notes that talk about it without a link were invisible: a log saying "talked about hover cards today" next to a note titled "Hover Cards". Below "Linked from", a collapsible "Unlinked mentions (n)" section (closed at first) now lists the notes of the open folder that name the document in their prose but do not link to it, one row per note at the first mention, with its line and an excerpt; a click opens the note there, as a backlink's does.

## Features

- [x] Mentions by the document's title (its first h1), its file name without the extension, and that name with `-` and `_` read as spaces (`link-preview` as "link preview")
- [x] Case-insensitive, whole words, any whitespace between the words of a name
- [x] Prose only: not code, HTML, front matter, or a link's or an image's text
- [x] A note that links to the document is listed under "Linked from" only
- [x] Names shorter than three characters are not looked for
- [x] Same scan, same thread, same key (plus the title) as the backlinks

## Key Discoveries

### One text event at a time

pulldown-cmark splits a paragraph's text at a soft line break, around `[`, entities and emphasis. The pattern runs on each `Text` event, so a name broken by a line break ("Hover\ncards") is not found. Searching the joined text of a paragraph would need a map back to source bytes; one event keeps the offset exact (the event's range is its text, checked before use, which also skips text with resolved escapes).

### Two tests shared a temp folder

The new test first used the folder name `mentions`, which `mentions_that_are_no_links_do_not_count` already used; with two test threads one removed the other's files. Each test needs its own name in `folder()`.

## Architecture

- `BacklinkResults::mentions: Vec<Backlink>` (the `mark` on the name).
- `mention_pattern(stem, title)`: one case-insensitive `\b(?:…)\b` regex, longest name first, `\s+` between words; `None` when every name is under `MENTION_MIN_CHARS`.
- `first_mention(content, pattern)`: one pulldown pass, skipping `Text` inside links, images, code blocks, HTML blocks and metadata blocks.
- `find_backlinks(document, title, …)`: a note whose links reach the document gives backlinks; otherwise, if the pattern matches its text at all, its first mention (at most `BACKLINKS_MAX`). `row_at` builds both kinds of row.
- `BacklinksKey::title` (from `Tab::document_title`), so a retitled document is scanned again.
- `BacklinksState::show_section` draws the second header; `rows_list` draws both lists.

## Testing

- `notes_naming_the_document_without_a_link_are_mentions`: a mention by file name across case, a linking note not listed twice, code and inline code ignored, a link's text ignored, no partial words, a name split by a line break not found. Fails if mentions in code count, or if a linking note is listed as a mention too.
- `short_names_are_not_looked_for`, and `mentions_that_are_no_links_do_not_count` now checks its prose mention is listed as one.
- Xvfb: "Hover Cards" (`link-preview.md`) shows "Linked from (1)" (plan.md) and "Unlinked mentions (2)": ideas.md ("link preview") and log.md ("hover cards"); a click opens log.md.

## Future Improvements

- A "Link" button per mention that turns the name into a `[[wikilink]]`.
- Mentions split across a line break.
