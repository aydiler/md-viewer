# Feature: footnote back links in the HTML export

**Status:** ✅ Complete
**Branch:** `feature/export-footnote-backlinks`
**Date:** 2026-12-02

## Summary

A Future Improvement of devlog 181. In md-viewer a note's number leads back to the reference (devlog 177), but the
exported page had only the way there: pulldown-cmark's HTML writer gives a reference no id and a note no link back.
Each cited note in the export now ends in a ↩ that goes back to its first reference.

## Architecture

`rewrite_events` (`src/export_html.rs`) writes footnotes itself instead of leaving them to `push_html`:

- `FootnoteReference(label)` → `<sup class="footnote-reference" id="fnref-<label>-<n>"><a href="#<label>">N</a></sup>`,
  `<n>` counting this label's references from 1.
- `Start(FootnoteDefinition(label))` → `<div class="footnote-definition" id="<label>">` with the number, as
  `push_html` writes it, so `#label` links still land on the note.
- `End(FootnoteDefinition)` → ` <a href="#fnref-<label>-1" class="footnote-backref">↩</a></div>` when anything cites
  the note (a first pass collects the cited labels); a note nobody cites gets no ↩.
- `footnote_number` numbers them by `push_html`'s rule: in order of first sight, reference or note.

## Key Discoveries

- **The Ctrl+Click fix planned beside this was not needed.** Ctrl+Click on a document link reads the frame's
  modifiers (`ctrl_held`), the pattern #368 replaced for keys. On Xvfb a fast `keydown ctrl click 1 keyup ctrl`
  already opens a new tab with the current release once the window has focus, so the change was dropped. (Without
  `windowfocus`, XTEST's Ctrl reaches no window and every build "fails": a test-setup trap, not a bug.)

## Testing

- `footnotes_link_both_ways`: two references to one note and one to another (ids `fnref-b-1`, `fnref-b-2`,
  `fnref-a-1`, numbers by first sight), ↩ to each first reference, none for an uncited note, one `div` per note.
- Xvfb: File → Export as HTML… of the fixture; headless Chrome shows the ↩ after the note, and the page opened at
  `#fnref-n-1` lands on the reference's line.
