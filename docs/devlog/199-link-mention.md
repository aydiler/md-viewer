# Feature: Link an unlinked mention

**Status:** ✅ Complete
**Branch:** `feature/link-mention`
**Date:** 2026-12-04

## Summary

"Unlinked mentions" (devlog 198) found the notes that name the current document without linking to it, but making one a link meant opening the note in an editor. Each mention row now has a **Link** button at its top right. A click turns the name in that note into a wikilink to the document, keeping how the text reads: `[[link-preview|link preview]]`, or `[[roadmap]]` when the name is written exactly as the target. The note then appears under "Linked from".

## Features

- [x] `[[target]]` when the name equals the target, else `[[target|name]]`
- [x] The target is the document's file name without its extension, or its path from the folder's root when the bare name would lead to another note from the mentioning note's folder (`resolve_wikilink` checks either one)
- [x] No button when neither target leads back, or the name holds `[`, `]` or `|`
- [x] The note is written on a `mention-link` thread (temporary file, then rename), never on the UI thread
- [x] A note that changed since the scan (the name is no longer at that place) is not written: the error bar says so and the mentions are scanned again
- [x] After a write, the same document is scanned again, the old rows shown meanwhile

## Key Discoveries

### A finished write must force a scan with the same key

`BacklinksKey` is root, `tree_version`, document and title. A note's content changing bumps none of them unless the watcher reports its folder. `BacklinksState::stale` makes `update` scan again for the same key, and `has` report false so the folder's notes are requested as for a new key.

### The button goes over the row, not beside it

A row is one wrapped selectable button. A horizontal layout with a button beside it would cut the excerpt's width. The Link button is put (`ui.put`) after the row, over its first line at the list's right edge, so egui hands it the click there. Anchoring it to the row's own rect made the buttons ragged, since each row is only as wide as its text.

## Architecture

- `Backlink::link: Option<MentionLink>` (`range`, `text` as read, `target`), set for mentions by `find_backlinks` through `mention_target(document, root, note_dir, index)`.
- `link_mention(content, link) -> Option<String>`, pure; `write_mention_link(path, link) -> Result<(), String>`.
- `BacklinksState::{link_mention, linking, take_link_result}`, plus a `stale` flag; `BacklinkAction::{Open, Link}` replaces the bare `BacklinkOpen` that `show` returned.
- `MarkdownApp::render_outline` starts the write after the panel (a deferred action); `refresh_backlinks` takes the result and puts an error in the error bar.

## Testing

- `a_mention_becomes_a_wikilink_that_reads_the_same`: plain and piped forms; a name that changed or a range past the end gives `None`.
- `linking_a_mention_moves_the_note_to_linked_from`: in a folder with `notes/plan.md` and `other/plan.md`, a note in `other/` gets `[[notes/plan|PLAN]]` and one at the root `[[plan]]`. After the writes both notes are backlinks and nothing is a mention, and writing a stale mention again fails without touching the note.
- `the_state_scans_once_per_key_…` now also checks that a finished link write rescans the same key.
- Mutants caught: always using the bare name, skipping the stale check, and not rescanning after a write.
- Xvfb: two mentions with a Link button each; a click rewrote ideas.md to `The [[link-preview|link preview]] should…` and moved it to "Linked from (2)". With log.md changed on disk first, a click wrote nothing, the error bar said "log.md changed since it was searched; its mentions are searched again", and the row showed the new text.

## Future Improvements

- Link every mention in a note, not only the first.
- A very long note name can run under the button.
