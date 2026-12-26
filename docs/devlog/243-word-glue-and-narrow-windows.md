# 243 — Words keep their punctuation, narrow windows, tighter alerts

The faults left open by the redesign (devlogs 237–242), and what CI found on other systems.

## Punctuation after styled text

Prose is one egui label per styled piece, and each wraps on its own. In `**new shop**, and` the word "shop" could end a row with no room for the comma, which then started the next row. It was older than the redesign and happened with every style, link and bare address.

- `glue_index` (backend `glue.rs`), a walk beside the footnote index, records what follows each `Text` or `Code` event without a space: `leading_run`, at most 16 characters, only the leading punctuation of longer runs and of scripts that break between characters.
- `layout_label` lays a piece out like `egui::Label::layout_in_ui`. When its last row has no room for the glue, it is laid out again that much narrower, so the last word moves down with it. A word that fills a row stays.
- Pieces cut by a search highlight, an auto-link or a heading take their glue from the text beside them. Table cells do not: their row heights are measured without it.
- The room includes the space after the glue, since epaint breaks only after a space that fits, and one point for egui's rounding.

egui makes every row of a label a widget, so a link over three rows was three Tab stops, two without a name. Only the first row takes the keyboard now.

## One sidebar in a narrow window

Below `BOTH_SIDEBARS_MIN_WIDTH` (600 pt) both sidebars got about 80 points each. Now one is drawn, the one opened last (`outline_in_front`; the outline at start). Opening the covered one brings it to the front; closing one shows the other. The settings stay as they are, so a wider window shows both again.

Still narrower, a sidebar left no column to read, and Split had three. Below `SIDEBAR_WINDOW_MIN_WIDTH` (500 pt, in Split 700; both sidebars in Split need 900) a sidebar shows only once it is opened in that window (`sidebar_asked`), not because it was on before (`size_up_window`).

## Alerts and quotes

The blank line under an alert's title is a gap of 6 points, and the bar is as long as the text (`BLOCKQUOTE_BAR_INSET` 5 → 12).

## From CI

- The window check depends on the fonts installed. With a small set (DejaVu only) it found the nameless link rows; on Windows a find bar whose "Invalid pattern" left no room for the field. In a narrow window that text is now "!", and "No matches" is "0".
- To try a small font set: a `fonts.conf` naming one folder, in `FONTCONFIG_FILE`.
- On Windows a tab holds the canonical path (`\\?\C:\…`), so tests that compare paths must use it.

## From the second design review

- Straight flowchart lines vanished when a wide diagram was shrunk to the column: the texture was sampled without mipmaps, so a thin line could fall between two samples. Diagrams now use them.
- The copy button had the code running through it. It has an opaque ground.
- A piece that starts with a space and has no room on its row started the next row with that space (`hide_first_space`). Not in table cells (`glue` is `None` there): their heights are measured with egui's own layout, and the hidden space made a cell's text reach past its edge. Only the tests with the `math` feature showed it: run the renderer suite with CI's `RENDERER_FEATURES`.
- The frame of a block being edited lost its left border in a narrow window: `with_clip_rect` only narrows a clip rect, so the frame has a painter of its own.

## The display guards

- They killed whatever server ran on their display and typed into its windows. They now refuse a display in use, and the README pictures pick a free one.
- The typing guard failed on a busy machine with "no save held the typed text". Keys that reach the app in the same frame as the click into the editor are lost, and the first editor frame of a 3 MB document can take seconds then. v0.3.22 does the same. The guard now types a letter, waits until a save holds it, and takes it back before it measures.
- Its limit of 0.8 s is for a machine that is not busy. Under load, compare two builds side by side with `MDV_TYPING_LIMIT=20`.

## Paper size of a PDF

Headless Chromium goes by the language alone, so an English desktop with German formats got US Letter. `paper_size` reads the region from `LC_ALL`, `LC_PAPER`, `LC_MEASUREMENT`, `LC_MONETARY`, `LC_TIME`, then `LANG`. Without a region the browser decides, as before. Print leaves the paper to the print dialog, which `@page` would lock.

## Trying every feature by hand

The features the tests only cover in pieces were used in a real window: on X11, and on Wayland in weston inside an Xvfb, with a private D-Bus session and a stand-in portal (file dialogs, light or dark). Found:

- "Link" beside a mention had `interact_size.x` as its width, less than its text since the redesign's padding. It is measured now, 24 pt high and inside its row; the window check has a "mentions" screen.
- Esc did not close Fonts and Colors.
- **Dropping a file does nothing on Wayland.** winit 0.30 handles drops on X11, Windows and macOS only. Not new; the README says so now.
- Chromium aborts when its temp folder's path is too long for a socket (about 100 characters), so a PDF export under such a `TMPDIR` fails with an error.
