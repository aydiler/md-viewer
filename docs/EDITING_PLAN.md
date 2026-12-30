# Editing: research and plan

Written 2026-12-22, after the visual redesign (devlog 237). The aim: read and edit Markdown with the comfort of Claude Docs, while the file on disk stays plain Markdown.

**Status:** steps 1 to 4 are done (devlogs 238 to 241), with no library added; the rest is proposed. Since devlog 272 editing in place is the only way to edit: the editor for the whole file and Split mode are gone.

## What Claude Docs does differently

Its technical design is not published, as far as a search on 2026-12-22 showed. This comes from its help page and its connector's own guide.

| | md-viewer | Claude Docs |
|---|---|---|
| Runs as | native Rust program (egui, glow) | web app |
| The document is | a plain `.md` file on disk | blocks with ids on a server; Markdown for import and export |
| Editing | the raw text in one `TextEdit`; since devlog 241 also a block in place | blocks, in place |
| Several people or programs | reloads when the file changes; an edit is merged with what another program wrote (devlog 300) | live, with comments and suggestions |
| History | none | numbered revisions that can be restored |

Live co-editing needs a server and is out of scope.

## Libraries looked at (2026-12-22)

READMEs and parts of the source were read. None of them was built or measured here.

| Library | Licence | egui | What it is | Verdict |
|---|---|---|---|---|
| [alumina-markdown](https://github.com/sapphire-turtle/alumina) 0.2.0 | MIT / Apache-2.0 | 0.37 | `TextEdit` with a Markdown layouter, shortcuts, list keys, toolbar | looked at its `command`, `indent` and `newline`; ours are our own (devlog 239) |
| alumina-markdown 0.2.1 and later | same | 0.38 | the same | only after an egui upgrade |
| [Vellum](https://github.com/k5njm/vellum) 0.2 (an app) | MIT | 0.31 | one `TextEdit` per block, tables edited in their cells | ideas only, see below |
| [egui_richedit](https://crates.io/crates/egui_richedit) 0.18 | MIT | 0.37 | one caret and selection across paragraphs the app draws itself | keep in mind for editing in place |
| [textloom](https://github.com/Cameron-Lyons/textloom) 1.0-rc | MIT | 0.37 | rich text with its own document model | no Markdown |
| [proseframe](https://github.com/proseframe/proseframe.rs) 0.1 | MIT / Apache-2.0 | 0.36 | rich text, made for collaboration | older egui, own document model |
| [rustext](https://github.com/zeuros/rustext) 0.4 | GPL-3.0 | 0.37 | code editor | made for code; licence |
| [egui-pop](https://github.com/quazardous/egui-pop), [shadcn-egui](https://github.com/oetiker/shadcn-egui) | permissive | 0.37 / 0.38 | component libraries with a look of their own | we have ours (`theme.rs`, `icons.rs`) |
| [markdown-engine-native](https://github.com/markdown-engine-native/markdown-engine-native) | MIT / Apache-2.0 | none | live preview as in Obsidian | macOS, Android and web only |

### alumina: the commands would fit, the editor would not

In the end `src/md_edit.rs` does the same without the dependency: it needs three small functions, whose known gaps below would have had to be worked around.

- `command(text, selection, Command)`, `indent` and `newline` return an `Edit` and touch no widget, so they work with our own `TextEdit`.
- Its layouter handles the whole document on each change. Its authors report 7.3 ms per changed frame for 10,010 lines ([issue 19](https://github.com/sapphire-turtle/alumina/issues/19)), and that test text is about 165 KB. If the time grows with the size, a 3 MB file costs more than 100 ms per key. That is an estimate, not a measurement.
- First published 2026-11-04, no stars yet: pin the exact version.
- Known gaps ([issue 20](https://github.com/sapphire-turtle/alumina/issues/20)): `snake_case` and `don't` count as two words, the numbers below a new item in an ordered list are not renumbered, link titles.
- It binds Ctrl+E to inline code and Ctrl+B to bold. Here Ctrl+E switches Edit mode and Ctrl+B adds a bookmark, so here Ctrl+E stays, inline code is `` Ctrl+` ``, and Ctrl+B is bold only in the editor.

### Vellum: do not write the file from a parsed model

`Document::to_markdown` writes the whole file again from its blocks: `*` bullets become `-`, table spacing changes, and its block types have none for footnotes, math or front matter. An editor here must replace only the bytes it edits.

### egui 0.38 (2026-12-01)

It adds rounded, padded inline code (`CodeVisuals`) and a hanging indent (`LayoutSection::wrap_indent`), which could replace `code_chip_rects`. The upgrade means carrying the epaint patches over (`crates/epaint/PATCH.md`); emilk/egui#8822 is still open.

## Proposed order

1. **Look variants.** Done: three looks under View → Theme (devlog 238).
2. **Text commands:** done (devlog 239).
3. **Markdown colouring in the editor:** done, with our own layouter (devlog 240); a key in a 3 MB document takes about half the time it did.
4. **Editing a block in place:** done (devlog 241). The clicked block opens as Markdown in the preview, and only its source range is replaced.
5. Later: local version history, then comments.

## Design rules to follow

Taken from research on web front ends (December 2026). Its tools (browser checks, Figma, shadcn/ui) do not work on egui, but the method carries over:

- Colours by role, never raw values (`src/theme.rs` does this).
- Text contrast at least 4.5:1 (tested); edges of fields and icons that carry meaning 3:1 (tested in every screen and look by `scripts/ui-check.sh`, devlog 242).
- Everything reachable with the keyboard; what opens takes the focus, what closes gives it back.
- Look at the tight cases: 1280 × 650 with both sidebars open, 760 pt, long names, empty, loading and error states.
- Offer several directions and let the user choose. A reviewer who gets only the pictures and the brief finds the faults.
- Serif headings with hairlines are on the research's list of machine-made looks. Our Paper look has them, after Claude Docs; the default, Slate, does not.
