# Fix: Text beside a tall inline image stays on one line

**Status:** ✅ Complete
**Branch:** `fix/inline-valign` (PR #336)
**Date:** 2026-11-29

## Summary

Found while testing wikilinks (#325): in a line with an inline image taller
than the text, such as `Embedded image: ![[pic.png]] and embedded note:
![[Beta]].`, the link "Beta" sat at the top of the row, well above "and
embedded note:" just before it. The same happens on `main` with a Markdown
`![](pic.png)` and `[Beta](Beta.md)`, so it is the renderer, not wikilinks.

## Cause

egui lays a wrapping row out one widget at a time, left to right, and a row
only grows downward (`Layout::next_frame_ignore_wrap`: "for horizontal layouts
we always want to expand down"). A label on a wrapping row is laid out with
`first_row_min_height = cursor.height()`, the row's height *so far*, and its
glyphs are placed in that box by the format's `valign` (docs/LESSONS.md, "On a
wrapping row, nothing about a label's position is knowable before the label
runs"). So within one row three alignments met:

- text **before** the image was laid out while the row was one line high, so
  it sat at the top;
- plain text **after** it was centred in the taller row: the renderer passed
  `ui.text_valign()`, which is egui's default `Style::override_text_valign =
  Some(Align::Center)` (md-viewer never changes it);
- **links** were top-aligned: `Link::end` passed `egui::Align::LEFT`, which is
  the same value as `Align::TOP`, as the vertical alignment (inherited from
  upstream egui_commonmark).

In the headless test with a 72 pt image the words after it sat 27 pt below the
words before it.

## Fix

Text added to a row that an inline image made taller than a line of text is
top-aligned, where the words before the image and the links are:

- `TagEnd::Image` (left-to-right path), after `Image::end`: when the cursor's
  row is taller than `body_line_height + 0.5`, it records the row as
  `tall_image_row = (ui.scope_id(), row top)`.
- `inline_text_valign(ui)` returns `Align::TOP` while the label goes into that
  row, else `ui.text_valign()`. `emit_text` uses it for prose and list items
  and for table cells (which now build their job, like prose).
- `first_line_baseline` (the list marker's reference galley) keeps the valign
  of the format it is given, the text's own job, and uses `ui.text_valign()`
  only for its default format, so a bullet before an image follows its text.
- `Link::end` says `Align::TOP` instead of `Align::LEFT`, with why: a link has
  no extra line height, and body text puts its extra height below the
  baseline, so in an ordinary row both baselines are the font's ascent below
  the row's top only when the link is top-aligned.

Everything else keeps its alignment: ordinary rows, headings, the `commonmark!`
macro's text, and right-to-left blocks, which are one galley, so epaint sees
the whole row before placing anything.

### Not chosen

- **All left-to-right text top-aligned.** The first version did this. It broke
  `tests/rtl_math.rs`: an inline formula such as `$x^2$` is also taller than a
  line (its box is the image plus a lift below it, devlog 040), and
  `render_math_with_layout` places the formula's baseline for the text after
  it as centred. Top-aligned, that text sat 4 px above the formula's baseline
  (the formula's bottom 7 px below the text's baseline instead of 3). Rows
  that a formula made taller therefore keep their alignment, and text before
  a tall formula still sits a little high, as before.
- **Links centred like the text**: the link would follow the words next to it,
  but the line would still step down after the image, and a link has no extra
  line height, so centred it would sit below the text on every ordinary line.
- **Text on the image's bottom edge, as browsers do**: needs the row's height
  before its first widget is placed. That means laying such a paragraph out as
  one galley with a reserved box for the image, as right-to-left blocks already
  do (devlog 141). A larger change, kept for later.

### Table cells

A cell's first row starts a little taller than a line of text, so centred text
sits 1 pt below links in every table row (measured: text at 55.0, a link at
54.0; in a paragraph both at 23.0). That is older than this fix and left
alone: top-aligning all cell text would fix it but would also move text after a
formula in a cell. With the fix, the words after an image in a cell join the
link's line, and the words before it keep their 1 pt.

## Testing

`tests/inline_alignment.rs` (renderer), with a 40 × 72 test image served by a
`test://` loader:

- `words_around_a_tall_inline_image_share_one_baseline`: a paragraph and a
  blockquote with text, the image, text, a link, text, inline code and text.
  On `main` "bravo" sits 27 pt below "alpha".
- `a_table_cell_with_a_tall_inline_image_keeps_its_words_on_the_links_line`:
  the words after the image, the link and the code share one baseline; the
  words before it are 0 to 1 pt below. On `main` "bravo" is 27 pt below the
  link.
- `a_bullet_before_a_tall_inline_image_stays_on_the_text_line`: an item led by
  the image and an item led by text; one baseline, and the bullet on the
  text's lowercase optical centre. On `main` the link in the image-led item is
  27 pt above the text.
- `an_ordinary_line_keeps_one_baseline`: text, a link, code, strong, emphasis
  and strikethrough without an image share one baseline (passes on `main`
  too).

`tests/rtl_math.rs` (app) passes again: the formula's bottom sits 3 px below
the text after it in both directions.

## Xvfb comparison with `main`

Release builds of `main` (c15d4a1) and of this branch, each with a fresh copy
of a user's settings (dark mode, 122 %), 1600 × 900, screenshots at the top
and after Page Down:

- README.md (three screens), CHANGELOG.md (three) and KEYBOARD_SHORTCUTS.md
  (two): pixel-identical.
- A test document with paragraphs, lists, task items, a quote, a table with a
  link and code, a 16 px inline image (shorter than the line), emoji, inline
  formulas, a footnote and Hebrew: identical above the table. The table's
  width follows the pane's, and the outline sidebar comes up 13 to 15 px
  wider or narrower from one launch to the next, `main` against `main` too,
  so the table and what follows differ between any two launches.
- The alignment test document: only the words after a tall image moved, up
  to the line of the words before it. `Short: ![](pic.png) and [Beta](Beta.md)
  here.` now reads as one line along the image's top edge; on `main` "and"
  and "here." sat 18 pt lower than "Short:" and "Beta". Lines with a formula
  are unchanged.
