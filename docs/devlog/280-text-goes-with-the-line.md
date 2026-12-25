# 280: The text goes with the line it is resized by

**Status:** Complete
**Branch:** `feature/visual-redesign`
**Date:** 2026-12-25

> Devlog 281 replaced the text that goes with a line; the rest stays.

## Summary

Dragging a sidebar's line moved the text half as far, since it was centred again, so the line's distance
from the text changed all the time. Now the text's edge goes with the line and its other edge stays.

Around it, what made resizing look rough:

- A sidebar dragged very narrow left a black bar beside it.
- Its buttons dropped to a second row on the way, which pushed the list down.
- The title shrank at once when the text got narrower than 600 points, and all below it moved up.
- A double-click on a sidebar's line did nothing; now it brings the text's normal width back, as on the
  text's own line.
- A sidebar dragged on past its smallest width closes, with all widths as they were before.

## Key Discoveries

- **egui reserves what a panel's contents need, not what it draws.** `Panel::show` clips the panel to the
  dragged width, but moves the parent's cursor past the contents' own rect. Contents wider than the
  panel leave a strip that nobody paints. `SidebarSizing::inside` lays them out in a child ui that does not
  report its size.
- **A centred text with a constant gap is one whose width follows the area's.** So the lock needs no
  position of its own: `PageWidth::Custom` takes the text's width before the drag plus what the area has
  gained or lost since. Counted from before the drag, not from the last frame, going back gives the same
  width again, also after the text could not get narrower.
- **The page's widgets lie over half of a divider.** egui looks for the click and the drag target apart:
  drags reached the divider, clicks the page, where they could open a block in Edit. A strip that only
  senses clicks lies on top now.
- `resize_grab_radius_side` is for tables' columns too; the page's ui keeps the smaller one.

## Architecture

- `BeforeResize` (`MarkdownApp::before_resize`) holds the widths of the last frame without a resize;
  `sidebar_resizing` is set by either sidebar. `text_follows_sidebar` runs after both and before the page is
  laid out. The page width chosen before stays where it comes to the same text; Full is left alone.
- `page_margins` gives the margins beside the text; between 640 and 760 points they change little by
  little.
- `sidebar_divider` closes a sidebar (`SidebarSizing::closes`), `divider_clicks` has the double-click.
- `SIDEBAR_MIN_WIDTH` is 160 (70 before): title and buttons fit in one row at any width.
- `Tab::title_scale` fades out between 600 and 480 points.
- Test: `the_text_goes_with_a_sidebars_line`.

## Limits

- Only a line at most 200 points from the text (`FARTHEST_LINE`) takes its edge along. In a wider window
  the text keeps its width and stays in the middle, or it would get narrower beside empty room.
- egui counts a movement as a drag after 6 points; the line catches up with the pointer then.
