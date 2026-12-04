# Feature: Hover preview of a linked note

**Status:** ✅ Complete
**Branch:** `feature/link-preview`
**Date:** 2026-12-04

## Summary

To see what a link to another note says you had to follow it and come back. Pointing at a link to a local Markdown
note, or at a `[[wikilink]]`, now shows a tooltip with the note's title (its first h1, else the file name) and the start
of its text. A link with a `#heading` fragment (`guide.md#setup`, `[[Guide#Setup]]`, or `#setup` within the document)
shows that heading's title and its section's text instead. A link that resolves to nothing shows "Not found" and the
file it looked for. The tooltip looks like a footnote reference's (devlog 177): as wide (360 pt), the text cut at the
same 300 characters with "…", shown after egui's tooltip delay. External links keep showing their address, and links
to source files (devlog 186) show nothing, as before.

## Architecture

- Renderer (`egui_commonmark_backend::misc`):
  - `CommonMarkCache::record_hovered_link` / `take_hovered_link`: `Link::end` (left to right) and `render_rtl_block`
    (right to left, the link under the pointer from the galley's link spans) record the hooked link the pointer is on.
    The app takes it after each frame's document pass, so it is the link hovered in that frame; there is no clearing at
    the start of a pass to get wrong across the viewport slice and measuring passes.
  - `CommonMarkCache::set_link_preview(Option<(destination, LinkPreview)>)` and `link_preview(destination)`: the app
    supplies one preview; a hooked link whose destination it matches shows it with `on_hover_ui` (left to right) or
    `on_hover_ui_at_pointer` (right to left, where the response is the whole block), drawn by `show_link_preview`
    (strong title, then the text, `HOVER_PREVIEW_WIDTH`). The renderer draws the tooltip itself, so egui's hover delay
    and tooltip placement apply unchanged; a consumer that sets no preview sees no change (hooks showed nothing on hover
    before).
  - `footnote_preview` is public and re-exported with `FOOTNOTE_PREVIEW_CHARS` and `LinkPreview`, so the app cuts the
    text the same way. `FOOTNOTE_PREVIEW_WIDTH` is now `HOVER_PREVIEW_WIDTH`.
- App (`src/link_preview.rs`):
  - `link_preview_target(tab, destination)` (in `main.rs`) resolves as a click does: a wikilink through
    `split_wikilink` and `Tab::wikilink_paths` (an empty note is the document itself), `#fragment` as the document, a
    source-file link as `Unpreviewed`, anything else through `split_link_fragment` and `Tab::resolve_link` (a missing
    file fails to canonicalize: `Missing`). It reads nothing but the link's own metadata, as the click path does.
  - `LinkPreviewState::update(hovered, document, resolve, open_text)`, called after the hook check in
    `render_tab_content`: a new destination is resolved once; a note starts a `link-preview` thread
    (`load_preview`), and a preview kept from before shows meanwhile. `poll` takes the result and asks for a repaint
    every 16 ms while one is pending. The pointer leaving clears it.
  - `load_preview(path, fragment, open, cached)`: the note's `Stamp` (length and modification time; for the document
    itself the tab's id and `content_version`, with the tab's text, so `#fragment` links work for standard input too);
    the cached preview when the stamp is the same, else at most `HEADING_SCAN_MAX_BYTES` read and `summarize`d.
    Unreadable: "Not found". At most `PREVIEW_CACHE_CAP` (32) previews are kept, per note and fragment.
  - `summarize(content, file_name, fragment)`: `parse_headers`, `find_fragment_target` for the fragment
    (`Header::section`), and `plain_text`: one pulldown pass of prose, inline code and math (code blocks, HTML, front
    matter and image text left out, the title heading not repeated), stopping at four times the cap, then
    `footnote_preview`. A fragment that names no heading gives the whole note's preview, as a click lands at its top.

## Key Discoveries

- Resolution stays on the UI thread on purpose: it is what a click does there (`canonicalize`), once per hovered
  destination, not per frame. Reading and parsing the note is the part that goes to the thread.
- egui hovers a widget from the previous pass's layout, so the app-level test moves the pointer and runs two passes per
  point before asking `take_hovered_link`.
- Since the renderer shows the preview only when the app has one, the first frames of a hover show nothing; the read
  usually ends well within egui's 0.5 s tooltip delay.

## Tests

- `link_preview::tests`: title and text, file name without an h1 (front matter, code and images skipped), a fragment's
  section, the cut, a missing file, an open tab's text, the cache read again on a length or mtime change (and kept on
  neither), and the state reading once and showing "Not found" without a read.
- `link_previews_resolve_links_as_a_click_does`: relative links with and without a fragment, wikilinks found in the
  folder, missing notes, in-document links, a source file.
- `hovering_a_note_link_reads_its_preview`: a pointer over a link in a real preview pass records it; the state then
  shows the target's `#setup` section.

## Future Improvements

- Preview images and external pages (Open Graph) — would need network access and a policy like remote images.
- Render the excerpt as Markdown rather than plain text.
