# Feature: Collapsible `<details>` blocks

**Status:** ✅ Complete
**Branch:** `feature/details` (PR #338)
**Date:** 2026-11-29

## Summary

GitHub-style `<details><summary>…</summary> … </details>` blocks, common in
AI-agent output, pull request bodies and READMEs, used to show as raw HTML:
the renderer printed a non-table HTML block's source. They now render as on
GitHub: a summary row with a disclosure triangle, closed unless the tag says
`open`, and a click opens or closes the Markdown between the tags. Find-bar,
outline and `#fragment` jumps into a closed block open it, as browsers do for
find-in-page.

## Features

- [x] Refactor first, no behaviour change: `ScrollableCache::forget_layout`,
      `render_html_text`
- [x] `CommonMarkViewer::details(bool)`, off by default; md-viewer sets it
- [x] Detection per parse (`details_map`, `DetailsCollector`)
- [x] Summary row, toggle, closed body skipped
- [x] Split points and progressive measurement around regions
- [x] Per-viewer invalidation when a region opens or closes
- [x] Reveal on search, outline and `#fragment` jumps
- [x] Extent estimate counts only shown bytes
- [x] Find bar skips tag text

## Behaviour

- **Recognised:** top-level HTML blocks only (and the blocks of an open
  body, which are top level too):
  - the GitHub form: `<details>` and `<summary>…</summary>`, a blank line,
    Markdown, a blank line, `</details>`;
  - `open` in any spelling (`<DETAILS OPEN>`, `open=""`, among other
    attributes);
  - a `<summary>` in its own block right after the opener;
  - no summary at all, which shows "Details";
  - the one-block form without blank lines, whose body is shown as text
    with the tags dropped;
  - nesting;
  - a `</details>` and the next `<details>` in one block (FAQ lists without
    blank lines between them).
- **Not recognised,** so they stay plain HTML as before: `<details>` inside a
  list item, quote, footnote or table cell; inline `<details>` in a paragraph;
  unbalanced tags; other HTML before the opener in its block; an unclosed
  `<summary>`; the `commonmark!` macro.
- **Summary row:** one widget, a triangle and the summary text with tags
  dropped and entities decoded. It has a pointer cursor and is an AccessKit
  disclosure triangle with its expanded state. It is not a selectable label,
  which would take the clicks.
- **Spacing:** an open region follows the HTML-block rule (a newline before
  the summary, none after), so the body sits right under it. A closed region
  is one block, like a paragraph. So is an open region written as one block,
  since that block holds the whole region.
- **State:** egui temp data under the document's source id and the region's
  key: its summary text and its occurrence among regions with the same
  summary. A live reload of the same text, or an edit elsewhere, keeps a
  reader's choice. An app restart does not.
- **Jumps:** a `measure_to_source` target inside a closed body (find bar,
  outline click, `#fragment` link) opens that region and its closed
  ancestors, so the jump lands on visible text.
- **Find bar:** tag text is not counted (`<details>`, `<summary>`,
  `</details>` and tags inside a raw body). Summary and body text are.
  Matches in a summary are highlighted, and the active one is scrolled to.

## Key Discoveries

### `details` and `summary` are type-6 HTML blocks

They end at a blank line, so the usual layout arrives as an HTML block,
ordinary top-level Markdown, and another HTML block. Nothing nests in the
event stream: a pass over the parsed events pairs the blocks
(`details_map`, next to `rtl_block_starts` and `alert_quote_starts` in
`parsed_events`). Without blank lines everything is one HTML block and the
body is raw HTML.

### Invalidate per viewer, not through `layout_revision`

`CommonMarkCache::mark_layout_changed` (used by images, math and mermaid)
feeds both table cache keys, so every table would measure all its rows again
on each toggle, and every viewer sharing the cache would re-measure.
`show_scrollable` instead compares a digest of the regions' open states with
`ScrollableCache::details_digest`. On a change it forgets this viewer's layout
(`forget_layout`) and its heading positions and active match. Tables keep
their measurements (`a_toggle_measures_no_table_again`).

### State changes only between frames

One frame lays the document out several times: the bootstrap or the
measuring chunks, the viewport slice, then more measurement after the slice.
A click lands in the slice. If it flipped the state then, the later passes of
the same frame would measure the other state. So clicks are queued in the
cache (`queue_details_toggle`) and applied, together with the reveal, before
anything reads the state in the next frame (`apply_details_changes`). Passes
only read the state (`get_temp(..).unwrap_or(default_open)`). Measuring
passes are invisible but still hit-tested, so the summary row only calls
`interact` when `ui.is_visible()`.

### A unit's events never reach the HTML-block handling

`process_event` hands a claimed `Start(HtmlBlock)` to `details_block` before
`self.event` runs. The wrapper takes the block's remaining events itself
(`nth`, with a `debug_assert` that it ends on `End(HtmlBlock)`, as tables
do), so neither `try_insert_start`, the `html_block` accumulation nor the
literal fallback sees them. A closed region skips its body's events and a
closing block that only closes. `details_unit_end` then tells `run_events`
that a block ended there:
- its split index is the next event's, as for atomic tables;
- the frontier's source end is the end of what was skipped, or
  `measured_source_end` and the extent estimate would treat a closed body as
  unmeasured.

No split point is recorded right before a block that only closes regions. A
pass starting there would clear its first-block flag on a block that draws
nothing. The point before and the point after such a block have the same y,
and the slice takes the later one, so a mutation test does not catch this
rule. It stays because it costs nothing.

### The extent estimate counts shown bytes

Progressive measurement extrapolates the extent as `frontier y × total bytes /
measured bytes`. A closed body has bytes but no height: a large one behind the
frontier made the estimate several times too small. `estimated_extent` now
divides shown bytes by shown bytes, using the outermost closed bodies
(`ScrollableCache::details_closed`).

### Headings at a slice start drifted, with or without regions

The first version of the slice test failed: a slice that started at a
`### heading` painted it, and everything after, 7.5 pt lower than one pass. A
probe with only paragraphs and `###` headings, the option off, showed the same
+7.5 pt: the renderer bug noted in devlog 145, not this feature. The test used
bold paragraphs instead of headings until #329 (devlog 153) fixed that bug on
`main`. Rebased onto it, the test has its headings back, an `###` inside an
open region and an `##` between regions, and passes; with #329's rule switched
off it fails again, "Open heading 19" 7.4 pt low.

### A click on a summary releases a scroll anchor

After a live reload the view keeps a scroll anchor (#335, devlog 157) until
the reader moves. Opening a region is the reader's move as well, but
nothing released the anchor for it: anchored on a block after the region,
the view kept that block where it was and pushed the summary just clicked
up, away from the pointer, by the height of the opened body.
`apply_details_changes` now says whether a click was applied, and
`show_scrollable` releases the viewer's anchor then, as it does for a
scroll (`a_click_on_a_summary_releases_a_scroll_anchor`: the summary stays
at 108 pt; without the release it moves to 63).

## Architecture

```rust
// backend details.rs
pub struct DetailsMap { units: HashMap<usize, DetailsUnit>, regions: Vec<DetailsRegion>, hidden: Vec<Range<usize>> }
pub struct DetailsUnit { event_count, source_end, opens: Option<usize>, trailing_html: Option<String> }
pub struct DetailsRegion { key, parent, default_open, summary: Vec<SummaryPiece>, raw_body, body_events, closer, body }
pub fn details_map(events, source) -> DetailsMap;     // DetailsCollector over a stream
pub fn html_text(html) -> String;                      // raw HTML shown as text
// ScrollableCache
pub details_digest: u64;
pub details_closed: Vec<Range<usize>>;
pub fn forget_layout(&mut self);
```

| Function | Purpose |
|----------|---------|
| `parsed_events` | Stores `details_map` with each parse (`CommonMarkCache::set_details`) |
| `process_event` | Hands a claimed `Start(HtmlBlock)` to `details_block` |
| `details_block` | Summary row, raw body, skip of a closed body, `details_unit_end` |
| `details_summary_row` | Triangle and summary as one widget; highlights; click queues a toggle |
| `apply_details_changes` | Frame start: queued toggles, reveal, digest, closed bodies |
| `run_events` | Split points after units (peek index), none before a bare closer |
| `estimated_extent` | Shown-bytes ratio |
| App `parse_document` | `DetailsCollector` for the hidden tag spans; `find_matches` skips them |

## Testing Notes

- Backend unit tests (`details.rs`, 11): the GitHub form, `open` spellings,
  a summary block, no summary, one block, nesting, a closing-and-opening
  block, unbalanced input and HTML in code fences, lists and quotes, summary
  pieces with tags and entities, keys across an edit above, trailing HTML,
  `html_text`.
- Renderer integration tests (`tests/details.rs`, 9, all with
  `.details(true)`):
  - a closed body is not painted and the next block moves up; without the
    option the tags are plain text;
  - `open` lays the body out; a click opens and closes;
  - nested regions; the one-block form, whose next block sits as far from
    its text as from a paragraph;
  - a `measure_to_source` inside a closed body opens it and records the
    heading's position;
  - a reader's choice survives a reload with text added above;
  - a toggle measures no table again;
  - on a long document with every form, measured two blocks at a time,
    slices at every 222 pt paint every unique text where one pass does.
  - Mutants: the plain `index + 1` split index after a unit fails the slice
    test (a slice started inside a unit); dropping the bare-closer rule does
    not (see above).
- `estimated_extent` unit test: no regions, a closed body behind the frontier,
  ahead of it, across it.
- App: `find_matches_skips_details_tags_but_not_their_summary_or_body`.
- On Xvfb (:101, no session bus), with a document that holds every form:
  - Closed and open regions render as on GitHub.
  - A click on a summary opens its region: heading, paragraph, code block
    and list sit right under the summary. A second click closes it and the
    page is as before.
  - Ctrl+F for a word that appears only in a closed body opened the region
    and highlighted the match (1/1).
  - With the region closed again, its heading in the outline opened it and
    scrolled the heading to the top of the pane.
  - With two regions opened by hand, a paragraph added at the top of the file
    on disk reloaded the document, and both stayed open.
- Found on Xvfb: an open region written as one block left no gap before the
  next block (15 pt where a paragraph leaves 30). It followed the HTML-block
  rule although its block holds the whole region. It now ends like a closed
  region (`try_insert_end`). The one-block test compares the gap with two
  paragraphs' and fails without the fix.
- Against a build of the base commit, on Xvfb with both sidebars hidden in
  the copied state: KEYBOARD_SHORTCUTS (3 screens), README (7) and CHANGELOG
  (5) render pixel for pixel the same. The one exception is 218 pixels on
  README's first screen, inside its shields.io badges, which each run fetched
  for itself.
- After the rebase onto `main` 62e23a6, against a build of it: README and
  CHANGELOG render pixel for pixel the same, and the click and find-bar
  checks above give the same result. From KEYBOARD_SHORTCUTS' second screen
  on, the Navigation and Search tables fill the column in some launches and
  take their content's width in others, `main` against `main` too (3 of 7
  launches of `main` filled it). Every launch of the branch took the
  content's width, pixel for pixel like `main`'s launches that did.

## Future Improvements

- Re-measure from the toggled region instead of the top: keep the split
  points before it and resume from a frontier saved at each opener. Today a
  toggle deep in a multi-MB document lays everything above the view out in
  one frame, as an image load does.
- ~~`<details>` inside list items and quotes~~ (devlog 164); inline
  `<details>`; the macro path.
- Keep a reader's choices across restarts.
