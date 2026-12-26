# Feature: Coloured Markdown Editor

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-22

## Summary

Step 3 of `docs/EDITING_PLAN.md`: the editor shows headings, bold, italic, links, code, tables and quotes as what they are, with their signs dimmed. The text stays the file's, character for character.

## Features

- [x] Styles per line, code blocks and front matter across lines
- [x] Only the changed lines are laid out
- [x] A background for code blocks and inline code
- [x] The preview's line height, so the panes of Split mode match better

## Key Discoveries

### Keeping a galley per line beats egui's own cache

egui hashes the whole text every frame, and after an edit splits and hashes every paragraph. `EditorText` compares the text with the last one and joins kept galleys. `editor_typing_cost`, 3 MB, one key, median, same machine:

| | before | after |
|---|---|---|
| Edit, cursor at the top | 55 ms | 22 ms |
| Edit, cursor at the end | 72 ms | 35 ms |
| Split, cursor at the top | 64 ms | 27 ms |
| Split, cursor at the end | 81 ms | 42 ms |

### Fonts can change under a kept galley

See `docs/LESSONS.md`, "A kept `Galley` goes stale": the probe.

### The preview's parser on one line

pulldown-cmark reads each line's inline Markdown, so `snake_case`, `2 * 3` and nested marks come out as in the preview. The price: a link or emphasis that goes on in the next source line is not shown, and `[text][label]` is not either.

## Testing Notes

- `edits_give_what_a_fresh_layout_gives`: 600 random edits, rows and states equal to a fresh layout
- `plain_text_lies_where_egui_puts_it`
- `scripts/typing-regression.sh`: one scenario once found no save with the typed text and passed on its retry. 30 repeats of that scenario, 12 of them with every core busy, lost nothing; the cause is not known. The script now prints what the file held

## Future Improvements

- [ ] In Split mode, opening a code fence at the top of a 3 MB document makes one frame of about 3 s. It was so before the colouring (3.1 s without it)
- [ ] Emphasis across source lines
- [ ] A hanging indent for wrapped list items (needs egui 0.38)
