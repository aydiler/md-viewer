# Fix: HTML pictures, three follow-ups to #430

**Status:** ✅ Complete
**Branch:** `fix/html-image-follow-ups`
**Date:** 2026-12-21
**Lines Changed:** backend `html.rs` and `misc.rs`, renderer `pulldown.rs`, `tests/html_images.rs`

## Summary

Three things the review of #430 (devlog 233) found on a README-shaped fixture,
each with a test that failed before its fix:

- **`width="100px;"` was ignored.** The all-contributors table writes it, so
  its avatars drew at their natural size. `HtmlLength::parse` now reads a
  dimension the way a browser does: the leading number, a percentage when `%`
  follows it, the rest ignored.
- **`<a name>` and `<a id>` showed as raw markup.** `inline_html` hid `<a href>`
  and `</a>` but not an anchor without `href`, so `<a name="install"></a>`
  left `<a name="install">` on the page. `html::is_link_tag` covers both, in
  `inline_html` and in `is_hidden_tag`, which table cells measure their text
  with.
- **One picture at two sizes clipped a table row.** Painted sizes were kept per
  URI (`observe_image_size`), so an HTML table with the same picture at
  `width="300"` and `width="100"` reserved both rows at the size last painted,
  and the larger picture ran into the next row. `Image::size_key` adds the
  `width` and `height` an HTML `<img>` asks for to the key; Markdown images
  have neither, so their key is the URI as before.

The fourth finding, emoji drawn as boxes in HTML table cells, was the bold
font missing the emoji fallbacks. The cells were in the first row of a table
with only `<td>` cells, which `parse_html_table` takes as its header and draws
bold. #432 (devlog 234) fixes it for all bold text; with it applied the
fixture's 💻 draws in colour.

## Testing

- `tests/html_images.rs`: `a_width_with_trailing_characters_is_read`,
  `an_anchor_without_href_shows_no_markup`,
  `the_same_picture_at_two_sizes_in_a_table_keeps_both_rows` failed before the
  fixes; `the_same_picture_at_two_sizes_takes_the_room_of_each` (two HTML
  blocks) passed before and after, kept as a guard.
- Backend unit tests `lengths_read_the_leading_number`, `link_tags`.
- Xvfb, the README fixture: the avatars at 100 px, no `<a name>` markup; the
  same picture at 300 and 100 px in two blocks, each at its size.

## Future Improvements

- A paragraph that holds only a hidden anchor (`<a name="top"></a>`) still
  takes a paragraph's room, a blank line where a browser shows nothing.
  Dropping it means a paragraph that draws nothing must leave no newlines and
  no paragraph rows, in the code every scroll measurement runs through; left
  for now.
- A percentage width keys the size by the percentage, not the points it comes
  to, so the same picture at `50%` in two columns of different widths shares
  one size.
