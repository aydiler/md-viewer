# Feature: Fold headings in the document

**Status:** ✅ Complete
**Branch:** `feature/heading-fold`
**Date:** 2026-12-04

## Summary

A ▸/▾ toggle beside each top-level heading hides the section under it, up to
the next heading of the same or a higher level (or the end of the document),
and a second click shows it again. The heading row stays. Long agent reports
and design documents can be read a part at a time.

It reuses the `<details>` folding machinery (devlogs 152, 164) instead of a
second one: a section is a `DetailsRegion` with `heading: Some(level)`.

## Features

- [x] `CommonMarkViewer::heading_folding(bool)`, off by default; md-viewer sets it
- [x] Sections in the `<details>` map (`folding_map`, `DetailsCollector::fold_headings`)
- [x] Toggle: painted, AccessKit disclosure triangle, no layout room
- [x] Folded section skipped as one block; split point after it
- [x] Extent estimate, digest, reveal: the `<details>` paths
- [x] A new `ScrollAnchor::Source` reveals too (Back/Forward places)
- [x] `CommonMarkViewer::fold_scope`: folds kept per document within a tab
- [x] Right-to-left headings: toggle on the right

## Behaviour

- **Which headings:** top-level ones only (event depth 0). A heading inside a
  list item, blockquote or footnote gets no toggle, nor does one with nothing
  under it (`## A` right before `## B`).
- **Where a section ends:** the next heading of the same or a higher level in
  the same container, where the container is the document or the innermost
  `<details>` body holding the heading. A section inside a `<details>` body
  ends at its `</details>`; a heading inside a region does not end a section
  outside it. So sections and regions always nest, and a folded section is
  whole top-level blocks.
- **Toggle:** a triangle, open ▾ in the weak text colour, folded ▸ in the
  text colour, strong on hover, pointer cursor. It sits in the margin left of
  the column, vertically on the heading's first row. When the pane has no
  margin there (Full Width, or a window narrower than the column) it goes
  after the end of the heading's last row instead. For a right-to-left heading
  it goes in the margin on the right, else before the start of its last row.
  It takes no layout room, so the document lays out exactly as without the
  option.
- **State:** egui temp data under the viewer id, the document's `fold_scope`
  (md-viewer: its path) and the section's key (heading text and occurrence),
  so a live reload, or an edit elsewhere, keeps it. An app restart keeps it
  since devlog 200.
- **Jumps:** anything that passes a `measure_to_source` target (find bar,
  outline click, `#fragment`, Ctrl+↑/↓, F7 change jumps, footnote jumps) or a
  new `ScrollAnchor::Source` (Back/Forward, devlog 192) inside a folded
  section unfolds it and its folded ancestors. A jump to the heading itself
  leaves its section folded.
- **Outline and find:** the outline lists every heading. The find bar searches
  the text, so it finds matches inside a fold, and jumping to one unfolds it.

## Key Discoveries

### Draw the toggle where nothing is laid out

The toggle is painted and hit-tested only (`ui.interact` on a rect), like the
change bars. Reserving room for it in the heading row would shift heading text
in every document and make the decision depend on the pane's margin, which the
measuring children, laid out off-screen, do not know. So the painted passes
record the pane's x extent (`pane_x`, set in `show_measuring` and the slice
pass) and the toggle uses the margin when the column leaves one. Measuring
passes are invisible and return before interacting.

### Skip before the heading's `End` is laid out

At `End(Heading)` the folded body is skipped *before* `end_tag` runs. When the
section runs to the end of the document, `events.peek()` is then empty and the
trailing newline is turned off, as `details_block` does; skipped after, the
document kept one blank row below a folded last heading
(`a_folded_last_section_runs_to_the_end_of_the_document`).

### Section ends need event indices, not just bytes

A folded section is skipped by event count. The collector records the event
index and source start of each top-level block; a section ending at a
`</details>` finds the closer's event index by binary search on the source
start. Ends come from one pass with a stack per container: a heading closes
the open headings of its container at its level or deeper.

### Parents across both kinds

`regions_holding` sorts by depth through `parent`, and the closed bodies the
extent estimate subtracts are those whose ancestors are all open. Both need a
`<details>` region inside a section to have the section as its parent. After
the sections are added, each section takes the smallest region whose body
holds its heading, and a `<details>` region takes a section that holds it when
that section is smaller than its current parent.

### One viewer id, many documents

The `<details>` state was keyed by the viewer id (md-viewer: the tab) and the
region's key. With headings that collides often: fold "Installation" in one
README, follow a link in the same tab to another README, and its
"Installation" was folded too. `fold_scope` adds the document's identity to the
id; md-viewer passes the path. This also keeps `<details>` choices per
document now.

## Architecture

```rust
// backend details.rs
pub struct DetailsRegion { /* … */ pub heading: Option<u8> }
pub struct DetailsMap { /* … */ pub headings: HashMap<usize, usize> }
pub fn folding_map(events, source, details: bool, headings: bool) -> DetailsMap;
impl DetailsCollector { pub fn pair_details(self, bool) -> Self; pub fn fold_headings(self, bool) -> Self; }
// backend misc.rs
CommonMarkOptions { heading_folding: bool, fold_scope: Option<u64> }
CommonMarkOptions::folding(&self) -> bool
// renderer pulldown.rs
CommonMarkViewerInternal { fold_heading: Option<(usize, bool)>, pane_x: Option<(f32, f32)> }
struct FoldSpot { rtl, lead_x, top, trail, height }
```

| Function | Purpose |
|----------|---------|
| `add_heading_sections` | Sections, their ends, keys and parents |
| `process_event` | Notes the heading's region; skips a folded body at `End(Heading)` |
| `end_tag` (Heading) | Computes the `FoldSpot` and draws the toggle |
| `heading_fold_toggle` | Painted triangle, click → `queue_details_toggle`, AccessKit node |
| `apply_details_changes` | Now takes several reveal targets (measure target, new anchor) |
| `details_id` | Adds `fold_scope` |
| App `with_folding` | `details`, `heading_folding`, `fold_scope(path)` for the preview |

## Testing Notes

- Backend (`details.rs`, 5 new): nested levels with bodies, parents and
  `regions_holding`; the last section to the end; headings in a list or quote
  and an empty section get none; a section inside a `<details>` body ends at
  its closer and the three nest; with `details` off only sections; keys
  survive text added above.
- Renderer (`tests/heading_fold.rs`, 13): a folded body is not painted, what
  follows moves up and the extent shrinks, and a second click restores both
  (with and without a margin); the toggle's place (margin, after the text,
  right for RTL); a folded last section leaves no trailing row; a folded outer
  section hides inner ones and keeps their state; no toggle in lists and
  quotes; AccessKit disclosure triangles with labels and expanded state; off
  by default; a `measure_to_source` target and a new scroll anchor inside a
  fold unfold it, a jump to the heading does not; the fold survives a reload
  and text added above; `fold_scope` keeps documents apart; slices and
  stepwise measurement of a long document with six folded sections paint
  every text where one pass does.
- App: `jumps_into_a_folded_section_unfold_it` — an outline click
  (`jump_to_header`), a source jump (`jump_to_source`, the footnote and F7
  path) and a Back/Forward place (`go_to_place`) each unfold a section folded
  by a click on its toggle; the outline keeps every heading and the find bar
  finds the folded text.
- Mutant: with `self.details_unit_end = folded_end;` in `process_event`
  replaced by `let _ = folded_end;`, the slice test fails ("Section 2" painted
  at 514.5, one pass at 439.5): a slice started inside the folded body. Restored.
- Xvfb: see the PR.

## Future Improvements

- Fold All / Unfold All, and a keyboard shortcut for the section at the
  reading line.
- ~~Keep folds across restarts.~~ Done in devlog 200.
- Show a hint (line count) after a folded heading.
- Folding from the outline (its own − / + fold only the outline's tree).
