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

## Alerts and quotes

The blank line under an alert's title is a gap of 6 points, and the bar is as long as the text (`BLOCKQUOTE_BAR_INSET` 5 → 12).

## From CI

- The window check depends on the fonts installed. With a small set (DejaVu only) it found the nameless link rows; on Windows a find bar whose "Invalid pattern" left no room for the field. In a narrow window that text is now "!", and "No matches" is "0".
- To try a small font set: a `fonts.conf` naming one folder, in `FONTCONFIG_FILE`.
- On Windows a tab holds the canonical path (`\\?\C:\…`), so tests that compare paths must use it.
