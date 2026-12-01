# Feature: footnotes lead to their notes and back

**Status:** ✅ Complete
**Branch:** `feature/footnote-navigation`
**Date:** 2026-12-01

## Summary

First finding of the second 2026-12-01 gap review. A footnote reference
(`claim.[^src]`) was a raised label and nothing more: reading the note meant
scrolling to the end of the document and finding the way back by hand.
Obsidian and GitHub have click-to-note, a hover preview and a way back. Now:

- a reference is drawn in the link colour and shows its note's text on hover;
- a click brings the note to the reading line (a third of the way down), or as
  far as the view goes when the notes end the document;
- the note's number ("src.") leads back to the reference that was followed,
  else the first one ("Back to reference" on hover).

## Key Discoveries

- **The renderer knows the footnotes; the app knows how to scroll.** The
  index is built once per parse in `parsed_events`, like the right-to-left
  starts and `<details>` regions (`footnote_index`: each label's first
  definition with its source start and a plain-text preview, and every
  reference's source start). A click only records a source byte
  (`take_footnote_jump`), and the app scrolls there with the change jump
  (devlog 169): `take_scroll_requests` measures toward it and
  `settle_change_jump` puts its unit on the reading line once measured, so a
  note far below the measured part works on a fresh open.
- **pulldown-cmark leaves a reference without a definition as text.**
  `[^nope]` with no `[^nope]:` never becomes `Event::FootnoteReference`, so
  every reference the renderer sees has a definition. The unlinked style is
  kept for the macro path, which draws references without an index.
- **A jump near the end was clamped against an extent still settling.** The
  first request stopped 30 pt short of the real end, the last line of the
  notes cut by the window's bottom edge; a second request reached it. The
  reveal now asks again until the offset holds where the last request left
  it, or after `CHANGE_JUMP_REVEALS` requests (`change_jump_landing`). F7
  takes the same path, so a change at the very end lands fully in view too.
- **A label wider than four spaces was drawn left of the column** ("ong."
  for `[^long]`), pre-existing. Now that the number is a click target, its
  slot widens to the label.
- **The reference row and the definition row run through `process_event` and
  `start_tag`**, and `start_tag` has no cache: `process_event` marks whether
  the definition has a reference (`footnote_back`) before it, and applies
  the number's click after it.

## Architecture

- Backend `misc.rs`: `FootnoteIndex`, `FootnoteDefinition`, `footnote_index`,
  `FOOTNOTE_PREVIEW_CHARS` (300); `CommonMarkCache::set_footnotes`,
  `footnotes`, `follow_footnote_reference`, `follow_footnote_back`,
  `take_footnote_jump`, with `footnote_refs_used` (the reference last followed
  per label, cleared with a new parse).
- Backend `elements.rs`: `footnote_reference` and `footnote_number` return
  their `Response`; `footnote_start` and `footnote` (the macro path) call them
  unlinked.
- Renderer `pulldown.rs`: the reference's hover preview
  (`FOOTNOTE_PREVIEW_WIDTH`, 360 pt) and click; `footnote_back` for the
  definition's number.
- App: `Tab::jump_to_source`; `change_jump_reveal` and `change_jump_landing`
  in `settle_change_jump`.

## Testing

- Backend: the index (first definition wins, nested blocks in the preview,
  references in order) and the preview cap.
- Renderer (`tests/rtl_alignment.rs`): real clicks on both references and on
  the number: back goes to the first reference before any was followed, then
  to the one followed.
- App: a note 300 paragraphs below the measured part lands in view at the
  very end, and the number brings the reference to the reading line;
  `change_jump_landing` in every case.
- Mutants caught: back to the first reference instead of the one followed,
  an uncapped preview, a single reveal request.
- Xvfb: hover preview, click to the notes, back to the top reference, the
  later reference followed and back to it, "long." no longer clipped.

## Future Improvements

- A footnote inside a right-to-left paragraph keeps that paragraph left to
  right (`rtl_block_starts` excludes it); collecting references in
  `RtlBlock` like links would lift that.
- The macro path (`commonmark!`) draws references unlinked.
