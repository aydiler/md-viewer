# Feature: word count and reading time

**Status:** ✅ Complete
**Branch:** `feature/word-count`
**Date:** 2026-12-01

## Summary

From the second 2026-12-01 gap review: Obsidian, Typora and most editors show
how long a document is; md-viewer showed nothing. The top bar now reads
"6,455 words · 29 min" between the file path and LIVE, with "6,455 words,
about 29 minutes to read at 230 words a minute" on hover. In Edit mode it
follows the text as you type. The welcome page shows nothing, and neither
does a document without words.

## Key Discoveries

- **The load already makes one pass over the events** (`parse_document`:
  outline, link hooks, `<details>` spans), so the count is one more collector
  in it, `WordCounter`, and costs no extra parse on a load or reload.
- **Counting words means counting what is read, not the source.** Code
  blocks, HTML, front matter, math and image descriptions are skipped; inline
  code is read as part of its sentence. Inline tags (emphasis, strong, links,
  strikethrough, super- and subscript) do not end a word, so `**bold**er` is
  one word, while block boundaries and line breaks do.
- **A word is a run between whitespace that holds a letter or digit:** a
  lone dash is none and `don't` one. Han, Hiragana and Katakana are written
  without spaces, so each such character counts as a word. Hangul is written
  with spaces between words and counts by runs like Latin text.
- **The editor edits `content` in place and nothing parses it again** until
  a load, so an edit marks the count dirty and `Tab::refresh_word_count`
  counts again with `count_words` (a pulldown pass that does nothing else)
  at most every 0.3 s, asking for a repaint when an uncounted edit has to
  wait.

## Architecture

- `parse_document_with_stats` returns a `DocumentStats { words }` beside the
  outline, links and hidden spans; `parse_document` (tests only) drops it.
- `Tab::word_count`, `words_dirty`, `words_counted_at`.
- `word_count_label` ("1 word · 1 min", thousands grouped by
  `group_thousands`), `reading_minutes` (rounded up, 230 words a minute).
- The label sits in the top bar's right-to-left cluster before the path,
  registered for MCP as "Word Count".

## Testing

- Unit: prose and headings; fenced and indented code skipped, inline code
  counted; inline markup neither splitting nor joining words; links, lists,
  tables; front matter, HTML, math and image text skipped; ideographs and
  Hangul; the load's count; the label and rounding; the throttled recount.
- Mutants caught: code blocks counted; ideographs counted as runs; no
  throttle; inline tags ending a word.
- Xvfb: `docs/ARCHITECTURE.md` reads "6,455 words · 29 min"; four words typed
  in Edit mode make it 6,459; the welcome page has no label.
