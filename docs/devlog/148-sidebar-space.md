# Fix: Sidebars leave the document room; the scrollbar shows only when needed

**Status:** ✅ Complete
**Branch:** `fix/sidebar-space` (PR #319)
**Date:** 2026-11-28

## Summary

The Explorer and the outline kept the widths they were dragged to whatever the
window's size. On a 1440 px wide portrait monitor at 122 % zoom (1179 pt), the
saved widths 404 and 458 pt left the document 317 pt, about 400 px. Each
sidebar is now drawn at its chosen width capped so the document keeps its
reading width, and has its chosen width back when the window is wide again.

The document's scrollbar was always on (b84b163), so a document shorter than
the pane got a bar that scrolls nothing when hovered. It now shows only when
the document is taller than the pane, for the floating bar md-viewer uses,
which takes no width from the column.

## Features

- [x] Sidebar widths capped by the window; the chosen widths kept and persisted
- [x] A divider drag stops at the cap; a narrow window never changes a chosen width
- [x] AccessKit resize of a divider still sets the chosen width
- [x] Explorer sort menu and outline Expand/Collapse All wrap in a capped sidebar
- [x] Document scrollbar only when needed, for bars that take no width
- [x] Unit and headless tests, each checked against a mutation
- [x] Xvfb: 1440 and 2560 px windows with the user's state, drag, restart
- [x] `scroll-regression.sh` and `visual-regression.sh`: pass

## The rule

`sidebar_cap(window, shown)`: the document keeps `CONTENT_OPTIMAL_WIDTH`
(600 pt), or 60 % of a window narrower than 1000 pt; the open sidebars share
the rest equally, each at least `SIDEBAR_MIN_WIDTH`. A sidebar is drawn at
`min(chosen, cap)`. The outline counts as open only when it is drawn (on, and
the active document has headings). A window of unknown width caps nothing.

| window | open | cap | 404 / 458 pt drawn at | document |
|---|---|---|---|---|
| 1040 pt (default window) | 2 | 220 | — (defaults 216 / 208 fit) | 616 |
| 1179 pt (1440 px at 122 %) | 2 | 289.5 | 289.5 / 289.5 | 600 |
| 1179 pt | 1 | 579 | 404 | 775 |
| 2096 pt (2560 px at 122 %) | 2 | 748 | 404 / 458 | 1234 |
| 655 pt (800 px at 122 %) | 2 | 131 | 131 / 131 | 393 |

The brief expected 282 / 282 for the portrait monitor; that needs the 16 pt
`PANEL_SEPARATORS` subtracted as well, which would cap the default sidebars in
the default window (212 < 216). The rule is kept as specified: the document's
central panel gets exactly 600 pt.

## Key Discoveries

### A panel driven by app state must forget egui's remembered width

egui draws a panel at `clamp(remembered width, size range)` and uses
`default_size` only when it remembers none (`Panel::outer_size`). The old code
fed `default_size` from `explorer_width`, which therefore only mattered on the
first frame after start; the panel's own memory decided the rest. A window
narrower than a cap would store the capped width there, and the panel would
stay capped after the window widened again.

`SidebarSizing::begin` removes the panel's `PanelState` before the panel is
shown, unless the user is resizing it, so `default_size` (the capped chosen
width) applies on every other frame. The headless test
`a_capped_sidebar_gets_its_chosen_width_back_when_the_window_widens` fails
without the removal.

`exact_size` would force the width too, but its range is a single point:
`Panel::cursor_icon` then treats the panel as being at its minimum and shows a
one-way resize cursor (`ResizeEast` / `ResizeWest`) on hover, and the AccessKit
node declares min = max with no Increment/Decrement actions. With the
remembered width forgotten instead, the range stays
`SIDEBAR_MIN_WIDTH..=cap`, so the cursor, the drag limit and the AccessKit node
are egui's own.

### What counts as a resize

`dragged() || drag_stopped()` on the divider's response (`panel_id.with
("__resize")`, read with `read_response` before the panel, as egui itself
does), or an AccessKit `Increment`, `Decrement` or `SetValue` request for it
this frame. Only on such a frame does a drawn width that differs from the
capped one by more than 0.5 pt become the chosen width. Every other difference
is not the user's: egui squeezes a panel into the room left when the window is
tiny, and a narrow window draws it at the cap. A drag against the cap draws the
cap, which equals the capped width, so a wider chosen width survives it.

### A right panel whose content overflows shifts into the document

With a cap, a sidebar can be narrower than a row of buttons in it. For the
left panel egui clamps the overflowing rect at its fixed left edge, and the row
is clipped at the divider. For the right panel, `set_rect_size` keeps the
*overflowed* right edge and moves the left edge right by the overflow; the
document then starts further right and paints over the outline's first
columns. At 800 px the outline lost its fold markers and "Exp" of Expand All.
Both header rows (outline Expand/Collapse All, Explorer sort menu) are now
`horizontal_wrapped`, so a narrow sidebar puts the second button or the menu on
a second row. Side effect: the outline can be dragged narrower than that row
now (on `main` it snapped back to the row's width).

### The scrollbar can only flip the column when it takes width

egui subtracts `ScrollStyle::allocated_width()` from the content for a shown
bar: the full bar for a solid one, `floating_allocated_width` (0 by default)
for a floating one. md-viewer's floating bar takes nothing, and the column
already leaves a gutter for it (devlog 111) whether or not it is drawn, so
`VisibleWhenNeeded` cannot change the layout signature. `AlwaysVisible` stays
for bars that take width, the case b84b163 fixed. The gutter stays reserved on
a short document, so a document that grows past the pane height (live reload)
does not re-flow.

### Testing on Xvfb reaches the real desktop through the session bus

One `xdotool` Ctrl+Shift+O arrived as Ctrl+O under load (the modifier race in
LESSONS), and md-viewer opened its file dialog through the XDG portal on the
session bus, on the real desktop, blocking the test instance. Test instances
now run with `DBUS_SESSION_BUS_ADDRESS` pointing nowhere; the picker then falls
back to Tk on the virtual display. Recorded in LESSONS.

## Architecture

- `sidebar_cap(window, shown)`: the cap, pure.
- `SidebarSizing { width, cap, resizing }`:
  - `begin(ctx, panel_id, chosen, cap)`: reads the divider's response and
    AccessKit requests, forgets the panel's `PanelState` unless resizing.
  - `size(panel)`: `default_size(width).size_range(SIDEBAR_MIN_WIDTH..=cap)`.
  - `chosen_after(chosen, drawn)`: the chosen width after the frame.
- `MarkdownApp::outline_shown()`: the condition `render_outline` returns early
  on, shared with `current_sidebar_cap(ctx)` (window width from
  `ctx.content_rect()`, sidebars counted).
- `render_file_explorer` / `render_outline`: compute the panel id once, size
  the panel through `SidebarSizing`, and pass the same id to
  `paint_sidebar_resize_affordance`. Frames, margins, grab radius and gutters
  are unchanged.
- `explorer_width` / `outline_width` and their persistence are unchanged in
  shape; they now hold only what the user chose.
- Renderer: `show_scrollable` picks `VisibleWhenNeeded` when
  `ui.spacing().scroll.allocated_width() <= 0.0`, else `AlwaysVisible`.

## Testing

- `src/main.rs`: `sidebars_are_capped_so_the_document_keeps_its_room`,
  `only_a_resize_by_the_user_changes_a_sidebars_chosen_width`, and three
  headless egui runs of a real resizable panel sized by `SidebarSizing`:
  narrow then wide window, a drag past the cap and a narrower drag, and an
  AccessKit Increment. Mutations, each caught: no `PanelState` removal, no
  AccessKit detection, no resizing gate, no drag detection.
- `tests/scrollbar_visibility.rs` (renderer): a short document has no floating
  bar while the pointer rests on it, a long one has, the column is the same
  for both, a solid bar stays beside a short document. Run with default
  features and with md-viewer's (the code block's background is the syntax
  theme's there). The old `AlwaysVisible` fails the first and third; always
  `VisibleWhenNeeded` fails the fourth.
- Xvfb with a copy of the user's state (404 / 458 pt, 122 %): at 1440 px both
  sidebars at 289.5 pt and the document at 600 pt; at 2560 px back to 404 /
  458 at once; a drag of the Explorer's divider to x = 600 stops at the cap; a
  narrower outline drag to 237.4 pt survives Ctrl+Q and a restart, with
  `explorer_width` still 404.06 in `app.ron`; at 1000 px both capped at
  163.7 pt and `app.ron` unchanged after quitting. Outline hidden, or a
  document without headings: the Explorer gets its 404 pt.
- Scrollbar on Xvfb: main's build shows a full-height bar beside a short
  document on hover and after wheel scrolling; this build shows none. A long
  document shows its bar; at its bottom, 16 captures 50–100 ms apart are
  identical.
- `scroll-regression.sh` (151 frames) and `visual-regression.sh`: PASS, run
  from copies with their own `TAG` so a concurrent run cannot share `/tmp`
  paths.

## Future Improvements

- [ ] The Explorer's ⊞ ⊟ ↻ row still clips below about 86 pt.
- [ ] When one sidebar is narrower than its share, the other could take the
      rest; each is capped at half the room for now.
- [ ] Upstream: egui's right panel moving its left edge by the content's
      overflow (`set_rect_size` after `Frame::show`).
