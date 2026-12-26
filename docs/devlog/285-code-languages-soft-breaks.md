# 285: More code languages, and wrapped paragraphs that open without growing

**Status:** ✅ Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

## Summary

Code in TypeScript, TOML, Kotlin, Swift, Dockerfile, PowerShell and many other languages had no colours. And a paragraph with line breaks in the file grew when it was opened for editing, by the rows its breaks made.

## Features

- [x] The language definitions of the `bat` project, through the `two-face` crate
- [x] PowerShell, with a small definition of our own
- [x] Common names no definition has: `shell`, `console`, `jsonc`, `golang`, `jsx`, `docker` …
- [x] A language is found with something after it: `rust,ignore`, `js title="a.js"`, `{.python}`
- [x] A block opened in place shows the breaks the page has as spaces as spaces

## Key Discoveries

- **two-face leaves out what fancy-regex cannot compile**, PowerShell and JavaScript (Babel) among it. The other engine, onig, is C code. JSX goes by TypeScriptReact, which reads it well.
- **Adding one language to the large set takes half a second** (`into_builder`, `build`), and loading the set as it is 2 ms. So PowerShell has a set of its own, made when it is first asked for.
- typst brings an older two-face already, but uses the data without line breaks at the ends of lines, so nothing is shared by taking its version.
- The viewer looked up everything after the opening fence, the exports only its first word.
- The definitions have some 70 licenses, permissive all of them. `THIRD_PARTY_NOTICES` has each text once, with the names it covers.
- **A break shown as a space may stand for several bytes**: a quote's next line starts with `> `, an item's with its indent. The text laid out has a space and then `NO_ROOM` signs for them, byte for byte as long as the file's, so every place in one is the same place in the other and nothing has to be mapped. `Style::hidden` draws the signs next to nothing wide, as it does a link's address.
- **Enter has to show.** A break typed while the block is open stays a row, though the page will have a space there. `SoftBreaks::follow` tells the typed ones from the others by the stretch of text that changed.

## Architecture

- `code_languages.rs` in the renderer's backend: `find(syntaxes, info)` gives the definition and the set it is in. The viewer, its colouring threads and the exports all use it.
- `src/soft_breaks.rs`, `SoftBreaks` in `EditorText::breaks`: `shown` gives the text to lay out, `gaps` finds the breaks with the viewer's parser. `edit_text::layout_block` uses it for everything but code and tables.
- `block_edit::keep_out_of_signs` runs before the open block's `TextEdit`: a caret never rests among the signs, and ← → Backspace and Delete take a break and its signs in one step.
- A double or triple click that opens a block selects in the text as laid out, so a triple click takes the whole paragraph, not one line of the file.

## Limits

- Ctrl+← and Ctrl+→ still go by the file's text.
- A break taken back with Ctrl+Z after it was deleted shows as a row until the block is closed, unless that is the text the block was opened with.
