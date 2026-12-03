# Feature: Linked from (backlinks)

**Status:** ✅ Complete
**Branch:** `feature/backlinks`
**Date:** 2026-12-03

## Summary

Obsidian, Logseq and Foam show which notes link to the one you read; md-viewer followed links only forward. A
collapsible "Linked from (N)" section at the bottom of the outline sidebar now lists every link to the current
document from the notes of the open folder: the linking note's name and the link's line, an excerpt of the line with
the link marked below, the note's path relative to the folder on hover. A click opens the note in the current tab
(Ctrl+click: a new tab) and brings the link to the reading line. "No notes link here" when none does; nothing with no
folder open, or for a document read from standard input.

The section lives in the outline panel and follows its visibility rules: the panel shows only when the document has
headings (`outline_shown`), so a document without headings shows no backlinks either.

## Architecture

- `src/backlinks.rs`:
  - `find_backlinks(document, paths, root, cancel)` reads each note (at most `HEADING_SCAN_MAX_BYTES`; larger ones are
    counted in `skipped_large`), skips the document itself and any note that cannot name it (`may_link_to`: the
    lower-cased text holds the document's file stem, or holds a `%`, for a percent-encoded link), and resolves its
    explicit links (`links_in`) the way a click would (`link_target`):
    - a Markdown link with `resolve_local_link_path` against the note's folder, then canonical, as `Tab::resolve_link`
      does (a `#fragment` or `?query` is dropped by `classify_destination`);
    - a `[[wikilink]]` (`split_wikilink`: note and heading; `[[#Heading]]` is the note itself) with `resolve_wikilink`
      over a `NoteIndex` built from the same notes (`FolderNotes::from_paths`, new, which `FolderNotes::walk` now
      ends with), so a note found by name anywhere in the folder resolves as `Tab::resolve_wikilinks` resolves it.
    A link whose target equals the canonical document is a `Backlink { path, shown, name, line_number, offset,
    excerpt, mark }`; at most `BACKLINKS_MAX` (500, then `truncated` and "N+" in the title). The excerpt is
    `folder_search::excerpt_with` (now public, with the context width as a parameter) at 30 characters each side, on
    the line the link starts on.
  - `links_in` is one pulldown-cmark pass with `Options::all()` and offsets. Wikilinks (links and `![[embeds]]`) count
    only when the renderer's own parse draws them as links (`wikilink_destinations`, LESSONS: the two parses differ on
    bracketed prose and `\(…\)` math); this pass gives their places. Bare mentions (`target.md` in prose or inline
    code), which the viewer also makes clickable, and images are not counted: a backlink is a link someone wrote.
  - `BacklinksState::update(key, walking, paths)` follows `FolderSearchState`: it takes a finished scan, starts a
    `backlinks` thread when the `BacklinksKey` (root, `tree_version`, document path) differs from the results' and the
    running scan's, and cancels a running scan for another key. While the folder's notes are walked nothing starts: the
    walk's end bumps `tree_version`, which starts the scan over every note, without a partial list first. Results for
    the same document stay shown while its folder is scanned again (`shown`), so the section does not flicker.
  - `BacklinksState::show` draws the section (`CollapsingHeader`, open by default, the list in a `ScrollArea` of at
    most 35 % of the window) and returns the row clicked (`BacklinkOpen`).
- App (`src/main.rs`): `MarkdownApp::backlinks`; `render_outline` calls `refresh_backlinks` (asks the Explorer for the
  folder's notes, `request_folder_notes`, when the key is new, as Quick Open does) and shows the section in a bottom
  `egui::Panel` inside the outline panel, added before the headings' `ScrollArea` so it keeps the panel's bottom.
  `open_backlink` navigates like an Explorer click (`navigate_active_tab_to`, or `open_in_new_tab` with Ctrl) and then
  `Tab::jump_to_source(offset)`, the footnote jump, once the note is the active tab.

## Key Discoveries

- `NoteIndex` borrows the Explorer's tree and walked notes, which cannot cross to a thread. Built from an empty tree
  and a `FolderNotes` made of `note_paths` (the tree's files and the walked notes), it gives the same answers.
- The key does not include the notes' contents, and needs not: every change the watcher reports under the root
  refreshes that folder in the Explorer (`reload_changed_tabs` → `refresh_directory`), which bumps `tree_version`,
  so a note that gains or loses a link is scanned again. Checked on Xvfb: with `plan.md` open, appending a link to
  it in another note of the root from a shell turned "Linked from (3)" into (4). The watcher sees the root, the
  expanded folders and the open documents (non-recursive watches); an edit in a collapsed folder shows at the next
  Refresh or document switch.

## Testing

- `backlinks::tests` (8): Markdown links relative to the linking note, `../`, `#fragment`, a same-name link from
  another folder that resolves elsewhere; wikilinks by name, with a path, with a heading and with a label; mentions,
  code blocks, `\(…\)` math and an image are no links; a note's links to itself are left out; a note over the size cap
  is skipped; a percent-encoded link is found; a cancelled scan returns nothing; the state starts nothing while the
  folder is walked, scans once per key and keeps the results shown for the same document.
- Mutants, each caught and restored: `link_target` resolving wikilinks without the folder index (`None`) fails
  `wikilinks_resolve_by_name_and_by_path`; not skipping the document itself fails
  `a_notes_links_to_itself_are_left_out`.
- Xvfb (:107), a folder with `plan.md`, `daily.md` (`[the plan](plan.md#steps)`), `sub/decision.md` (`[[plan]]`),
  `sub/log.md` (`[plan](../plan.md)` on line 163) and `unrelated.md` (the word "plan", no link), `sub` collapsed:
  "Linked from (3)" lists daily.md 5, decision.md 7 and log.md 163 with their excerpts, not unrelated.md; hover shows
  `sub/decision.md:7`; a click opens decision.md (its own section: "No notes link here"); log.md opens at its last
  line, the link in view; Ctrl+click on daily.md opens it in a second tab.

## Key Discoveries (layout)

- A bottom `egui::Panel` inside another panel neither grows to its content nor shrinks: a `ScrollArea` in it takes
  only the height the panel already has (`max_height` is an upper bound on the available height), and the panel stores
  a rect at least as tall as the one it was given. The section therefore measures itself (`ui.vertical`'s rect), the
  panel gets that height with `exact_size` on the next frame (`request_repaint` when it changed), and the list's
  `ScrollArea` uses `min_scrolled_height` so it is sized by its rows, not by the panel.

## Future Improvements

- Edits in collapsed folders: the Explorer does not watch them, so they show at the next Refresh.
- Unlinked mentions (the document's name in prose), as Obsidian lists separately.
