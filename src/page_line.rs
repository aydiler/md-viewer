commit 93783e877cb5a72dfcc43dbb3e7c763d09f5a16e
Author: aydiler <ahmet.diler@hotmail.de>
Date:   Thu Dec 24 03:08:45 2026 +0100

    A short line level with the pointer to drag the page's width by (devlog 263)

diff --git a/docs/ARCHITECTURE.md b/docs/ARCHITECTURE.md
index 97922a5..f4269b4 100644
--- a/docs/ARCHITECTURE.md
+++ b/docs/ARCHITECTURE.md
@@ -135,7 +135,7 @@ Rust desktop application (most of it in `src/main.rs`, ~26,000 lines with its te
 - **Quick open (Ctrl+P, devlog 158)**: `QuickOpenState` on `MarkdownApp`. Opening it (`open_quick_open`, also File → Quick Open…) calls `FileExplorer::request_folder_notes`, so the folder's notes are walked in the background if they are not listed yet. `refresh_quick_open` rebuilds `entries` when the root or `tree_version` changed: `quick_open_entries` puts the recent files that exist (not the current document) before `FileExplorer::note_paths` (the loaded tree's files and the walked notes, sorted, each once), and ranks them with `quick_open_rank` when the query changed: `fuzzy_score`, the best alignment of the query as a subsequence (word starts and runs score, gaps cost up to 10), in the file name before the path, then the shorter name. `render_quick_open` draws a dimmed backdrop and a centred `Area` with the text field and at most `QUICK_OPEN_ROWS` rows, the list sized from the row height up front. While it is open the shortcut block handles only its keys (Esc, ↑/↓ or Ctrl+P/Ctrl+N through `palette_move`, Enter, Ctrl+Enter; devlog 236) and returns before the document shortcuts and scroll keys. `apply_quick_open` opens the choice (`QuickOpenTarget`) as an Explorer click does: `navigate_active_tab_to`, or `open_in_new_tab` with Ctrl. Devlog 166: `fuzzy_score` is `fuzzy_match`, which also keeps the positions of its alignment (a predecessor per step, through the far-gap shortcut too); `QuickOpenState::rank` marks the letters of the rows shown (`RowMarks`, byte ranges from `lowered`, which maps each lower-cased character to the character it came from; a path match split between folder and name), drawn by `append_marked` in the link colour, or the selection's text colour on the selected row, underlined. A query that starts with `#` (`heading_query`) ranks `QuickOpenHeading`s instead (`quick_open_heading_rank`: score, shorter title, then the current document's headings first and files by path). They come from `QuickOpenState::heading_index`, read by a `heading-scan` thread (`refresh_heading_index` → `scan_headings`: `parse_headers` per file, `HEADING_SCAN_MAX_BYTES` at most, a file with the same length and modification time as in the last index kept unread) for the `note_paths` plus the current document; it is read again when the root, `tree_version`, the palette opening (`openings`) or the current document changed. A heading row opens its file and `jump_to_named_heading` jumps with `Tab::jump_to_header` (the outline click's jump) to `Tab::outline_heading`: the heading at its index if the title still matches, else the first with its title.
 - **Command search (F1, devlog 254)**: `src/commands.rs`. A third mode of the Quick Open palette, for a query that starts with `>` (`command_query`, `QuickOpenState::command_mode`). `MarkdownApp::commands` builds the rows that do something now (`CommandRow`: `Command`, label, keys, other words), the last used first; `rank_commands` takes whole word beginnings of the name, then of the other words, and loose letters only when neither finds anything. Enter gives `QuickOpenTarget::Command`, which `apply_quick_open` passes to `run_command`. A new menu entry gets a `Command` too.
 - **Comments beside the text (devlog 256)**: `render_comments` decides each frame, before the document, whether the comments fit beside it (`Beside::width`: Preview only, the text at least `NARROWEST_TEXT` wide, and their estimated heights no more than the document's) and keeps the notes' width in `Comments::beside`; the bottom panel is then its two head rows only. `Beside::new` gives the notes' x range and the `side_room` the viewer has to leave, 0 where the centred column's margin is wide enough. `CommonMarkViewer::side_room` adds it to the scrollbar gutter, so the column moves left before it narrows, and is part of the layout signature; `Tab::keep_side_room` anchors the top text and parks the layout when it changes. After the pass `Comments::show_beside` measures notes it has not drawn in an invisible child, places them with `stack` (none over another; `front`, the one last clicked, at its text) in document coordinates and draws those on screen, cut to `NOTE_ROWS` rows unless `opened`, while the viewer leaves out its bars (`set_note_bars`); a button's `Action` waits in `asked` for `render_comment_box`. The box to write in, for a new comment as for an edited one, takes part in the same stack (devlog 260): `show_beside` puts it at its text but within the view, in front of the others, leaves `box_height` for it and tells `render_comment_box` where (`edit_spot`). A comment being written makes room for the notes even with the comments closed (`writing` in `render_comments`), and the line it is about stays where it is on screen (`Comments::kept_place`).
-- **The page's width (devlog 259)**: `render_tab_content` sets `MarkdownApp::text_column` (`TextColumn`: where the text is across the screen, the widest it could be, and whether comments pin its right edge; `None` in Split mode and without a document). The scroll area still fills the document area, so the wheel works beside the page too; only the sheet of a look that has one is painted around the text (`TextColumn::page`, a shape reserved before the document, with the page's colour in the ui stack for what fades into it), and `CommonMarkViewer::fade_x` / `paint_page_fades` keep the fades at top and bottom on it. `page_edges` puts a handle on each edge: dragged, `TextColumn::dragged` gives the width, `PageWidth::Custom` (saved as `page_column` beside the nearest named width, which older versions read) or `Full` near the area's edge. `Tab::keep_column` anchors the row at the pane's top while the width changes.
+- **The page's width (devlog 259)**: `render_tab_content` sets `MarkdownApp::text_column` (`TextColumn`: where the text is across the screen, the widest it could be, and whether comments pin its right edge; `None` in Split mode and without a document). The scroll area still fills the document area, so the wheel works beside the page too; only the sheet of a look that has one is painted around the text (`TextColumn::page`, a shape reserved before the document, with the page's colour in the ui stack for what fades into it), and `CommonMarkViewer::fade_x` / `paint_page_fades` keep the fades at top and bottom on it. `page_edges` puts a handle beside each edge where `page_line::edges` finds room between the sidebar's handle, the text's margin and the scroll bar, and `page_line::paint` draws its short line level with the pointer, faint within `NEAR` of it and clear once it can be taken (devlog 263): dragged, `TextColumn::dragged` gives the width, `PageWidth::Custom` (saved as `page_column` beside the nearest named width, which older versions read) or `Full` near the area's edge. `Tab::keep_column` anchors the row at the pane's top while the width changes.
 - **Open page and side notes (devlog 261)**: `framed_page` (off by default) chooses between the page set off from the panels and one ground for all: `theme::palette(look, dark, framed)` gives the panels the page's colour, `has_sheet` / `has_panel_lines` say what else is drawn, and `row_fill` is `None`, so `SideRow` marks the current row in bold. `CommonMarkViewer::wide` lets a table, picture or diagram that starts a row of the page (`wide_here`) reach past the text; it takes a row of the text's width and is drawn past it by `wide`'s left and right share (with notes beside the text only to the right, `Beside::past_text`, over their column: `wide_block_places` says where, and `clear_of` moves the notes off; pictures stay in the text there), and `note_wide_block` keeps the bars of changes and comments clear of it. `title_scale` enlarges first-level headings as far as the title fits on one row. `src/side_notes.rs` holds the document's footnotes (`SideNotes`, from the renderer's `FootnoteIndex`), which `Comments::show_notes` stacks with the comments; `footnotes_changed` discards the first pass of a text that turns out to have some.
 - **Notes at their lines (devlog 262)**: a comment beside the text has a line above it only when `Comment::has_head`; `note_buttons` puts Edit and Delete at the end of its last row, or below it if that is full (the note pointed at is then drawn last and stays pointed at over those buttons only, `buttons_below`), and shows them while it is pointed at or one has the keyboard. `footnotes_apart` finds the footnotes a text ends with, which get `footnote_rule` above them; as text added after them takes it away, `reusable_prefix` measures them again. A table is fitted again when the body font or table style changes (`_last_table_look`). `ParagraphRows::nested` records the place of one-row text inside a list item, so a comment on a nested item stands at its line. `Tab::scroll_bar_shown` (`CommonMarkViewer::bar_opacity`) fades the document's own scroll bar while pointer and page rest, not those of its tables and code.
 - **Changed comments (devlog 257)**: `Place::follow` gives a comment whose text a change touched the range of what replaced it (`Place::replacement`: the text itself if it still stands in the line, else the words that differ, `kept_ends` of the old and new lines) and keeps that text in `Place::now`, by which `relocate_changed` finds it after a restart. `Comments::mark` passes the renderer `NoteMark`s; a `changed` one is drawn in the change bar's green with a line under it.
diff --git a/docs/devlog/263-page-width-line.md b/docs/devlog/263-page-width-line.md
index cadab31..ae77cc0 100644
--- a/docs/devlog/263-page-width-line.md
+++ b/docs/devlog/263-page-width-line.md
@@ -1,24 +1,31 @@
 # 263: The line the page's width is dragged by
 
-**Status:** Trial, one of the designs is to be chosen
+**Status:** Complete
 **Branch:** `trial/page-line`
 **Date:** 2026-12-24
 
 ## Summary
 
-The full-height accent line on both edges is loud for something used now and
-then. `src/page_line.rs` holds six designs; `MDV_LINE_TRIAL=1` shows a bar to
-switch between them: a short faint line that fades at both ends, the same line
-at the pointer's height, one that comes up as the pointer gets near, a grip that
-is always there, one that shows the width and holds at the named ones, and the
-line as before.
+The full-height accent line on both edges was loud for something used now and
+then. Now it is one short line (`src/page_line.rs`) that fades at both ends and
+is level with the pointer. It comes up faintly as the pointer gets within 90
+points and is clear once it can be dragged.
 
 ## Key discoveries
 
-- Wide tables and pictures reach the page's edge, so without a sheet the line
-  stands `OUT` further out.
+- A first version was as faint as a chat app's (2.2 to 1) and showed only over a
+  10 point strip. In an ordinary window with both sidebars that strip lies beside
+  the sidebar's own handle, whose line is full height and 6.5 to 1: a reader looking
+  for the new line never saw it and dragged the sidebar. Try such things at the size
+  the window really has.
+- The strip is now up to 24 points wide (`page_line::edges`), between the sidebar's
+  handle and the text's margin, and leaves the scroll bar alone. It is held where it
+  was taken (`page edge` / `taken`), or the text would jump by twice the distance.
+- Pictures and tables can reach past the line. It has an edge in the page's colour,
+  so it shows on them too.
 
-## Open
+## Limits
 
-- In text narrower than its pictures the line crosses them.
-- In a narrow document area the right line comes close to the scroll bar.
+- With notes beside the text only the left line is there (devlog 259).
+- Without room beside the text the right line stands between the scroll bar and the
+  outline, where the strip is 9 points wide.
diff --git a/src/main.rs b/src/main.rs
index a92d910..b03f8d0 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -8715,10 +8715,6 @@ struct MarkdownApp {
     document_rect: egui::Rect,
     /// The document's text this frame, `None` in Split mode and without one.
     text_column: Option<TextColumn>,
-    /// What the text's width is dragged by.
-    page_line: page_line::PageLine,
-    /// The bar to choose it with is shown.
-    page_line_trial: bool,
     /// The sheet's right edge, in a look that has one.
     sheet_right: Option<f32>,
     // File watcher state (inotify for local, poll for GVFS/remote)
@@ -9153,8 +9149,6 @@ impl MarkdownApp {
             is_dragging: false,
             document_rect: egui::Rect::NOTHING,
             text_column: None,
-            page_line: page_line::PageLine::default(),
-            page_line_trial: std::env::var_os("MDV_LINE_TRIAL").is_some(),
             sheet_right: None,
             watcher: None,
             watcher_rx: None,
@@ -11407,7 +11401,6 @@ impl MarkdownApp {
     /// wide the text is, and both move. A double-click brings the normal
     /// width back.
     fn page_edges(&mut self, ui: &mut egui::Ui, area: egui::Rect, sheet: bool) {
-        const GRAB: f32 = 5.0;
         const STEP: f32 = 16.0;
         let Some(text) = self.text_column else {
             return;
@@ -11416,25 +11409,13 @@ impl MarkdownApp {
             return;
         }
         let page = text.page(area.x_range());
-        // Without a sheet the sidebar's own handle is at the area's edge.
-        let inset = if sheet { 0.0 } else { 2.0 * GRAB };
-        // Clear of wide tables and pictures, which reach the page's edge.
-        let out = if sheet || self.page_line == page_line::PageLine::Full {
-            0.0
-        } else {
-            page_line::OUT
-        };
-        let edges = [
-            ((page.min - out).max(area.left() + inset), "left"),
-            ((page.max + out).min(area.right() - inset), "right"),
-        ];
         let id = egui::Id::unique("page edge");
-        let mut lines = Vec::with_capacity(2);
-        for (x, side) in edges {
+        let edges = page_line::edges(page, text.x, area.x_range(), sheet);
+        for (page_line::Edge { x, grab }, side) in edges.into_iter().zip(["left", "right"]) {
             if side == "right" && text.pinned {
                 continue;
             }
-            let handle = egui::Rect::from_x_y_ranges(x - GRAB..=x + GRAB, area.y_range());
+            let handle = egui::Rect::from_x_y_ranges(grab, area.y_range());
             // One stop for the keyboard is enough.
             let sense = if side == "left" {
                 egui::Sense::click_and_drag()
@@ -11459,11 +11440,15 @@ impl MarkdownApp {
                 wanted = PageWidth::Normal;
             } else if edge.dragged() {
                 if let Some(pointer) = edge.interact_pointer_pos() {
-                    let out = if side == "left" { out } else { -out };
-                    wanted = text.dragged(pointer.x + out);
-                    if self.page_line == page_line::PageLine::Measures {
-                        wanted = page_line::held(wanted);
+                    // It is held where it was taken, or the text jumps.
+                    let taken = id.with("taken");
+                    if edge.drag_started() {
+                        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
+                        let page_edge = if side == "left" { page.min } else { page.max };
+                        ui.data_mut(|d| d.insert_temp(taken, page_edge - from.x));
                     }
+                    let to_page: f32 = ui.data(|d| d.get_temp(taken)).unwrap_or(0.0);
+                    wanted = text.dragged(pointer.x + to_page);
                 }
             } else if edge.has_focus() {
                 // The arrows move it instead of the focus.
@@ -11488,19 +11473,7 @@ impl MarkdownApp {
             if edge.hovered() || edge.dragged() {
                 ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
             }
-            lines.push(page_line::Edge {
-                x,
-                hovered: edge.hovered(),
-                dragged: edge.dragged(),
-                focused: edge.has_focus(),
-            });
-        }
-        let corner = if sheet { SHEET_CORNER } else { 0.0 };
-        page_line::paint(ui, self.page_line, &lines, area.y_range(), corner);
-        if self.page_line == page_line::PageLine::Measures {
-            if let Some(line) = lines.iter().find(|line| line.dragged) {
-                page_line::show_width(ui, line.x, self.page_width, area);
-            }
+            page_line::paint(ui, x, &edge, area);
         }
     }
 
@@ -17378,9 +17351,6 @@ impl eframe::App for MarkdownApp {
             let right = sheet.then_some(self.text_column).flatten();
             self.sheet_right = right.map(|text| text.page(area.x_range()).max);
             self.page_edges(ui, area, sheet);
-            if self.page_line_trial {
-                page_line::trial_bar(ui.ctx(), &mut self.page_line);
-            }
             page.response
         });
         let page_rect = if sheet {
@@ -27781,7 +27751,8 @@ mod tests {
         let before = top(&app);
         assert!(before > 80);
         let column = app.text_column.unwrap().x;
-        let edge = egui::pos2(column.max + 32.0 + page_line::OUT, 400.0);
+        // Off the line itself, which must not make the text jump.
+        let edge = egui::pos2(column.max + 41.0, 400.0);
         let button = |pressed| egui::Event::PointerButton {
             pos: edge,
             button: egui::PointerButton::Primary,
diff --git a/src/page_line.rs b/src/page_line.rs
index 13f998c..8aba2f6 100644
--- a/src/page_line.rs
+++ b/src/page_line.rs
@@ -1,78 +1,73 @@
-//! The line the text's width is dragged by, in several designs to choose from
-//! (devlog 263).
+//! The line the text's width is dragged by (devlog 263): short, faint and
+//! level with the pointer. It comes up as the pointer gets near and is clear
+//! once it can be dragged.
 
-use crate::egui::{self, epaint, pos2, vec2, Color32, Pos2, Rangef, Rect};
-use crate::{PageWidth, CONTENT_OPTIMAL_WIDTH};
+use crate::egui::{self, epaint, pos2, Color32, Pos2, Rangef, Rect};
 
-#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
-pub(crate) enum PageLine {
-    /// A short faint line at half height; it goes with the pointer once it is
-    /// dragged.
-    #[default]
-    Short,
-    /// The same line, always at the pointer's height.
-    Follows,
-    /// It comes up on its own as the pointer gets near.
-    Near,
-    /// A small grip on both sides that never goes away.
-    Grip,
-    /// Dragging says how wide the text is and holds at the named widths.
-    Measures,
-    /// The full-height line in the accent colour, on both sides.
-    Full,
+/// One of the two lines.
+#[derive(Clone, Copy, Debug, PartialEq)]
+pub(crate) struct Edge {
+    pub(crate) x: f32,
+    /// Where the pointer takes hold of it.
+    pub(crate) grab: Rangef,
 }
 
-impl PageLine {
-    pub(crate) const ALL: [Self; 6] = [
-        Self::Short,
-        Self::Follows,
-        Self::Near,
-        Self::Grip,
-        Self::Measures,
-        Self::Full,
-    ];
+/// How far outside the page a line stands.
+const OUT: f32 = 14.0;
+/// How far from the line it can be taken.
+const GRAB: f32 = 12.0;
+/// The margin next to the text, with the headings' fold toggles.
+const MARGIN: f32 = 36.0;
+/// The sidebar's own handle, at the edge of the document area.
+const SIDEBAR: f32 = 4.0;
+/// Where the scroll bar is, from the document area's right edge.
+const BAR: Rangef = Rangef {
+    min: 13.0,
+    max: 20.0,
+};
 
-    pub(crate) fn label(self) -> &'static str {
-        match self {
-            Self::Short => "1 Short line",
-            Self::Follows => "2 Follows mouse",
-            Self::Near => "3 Comes up nearby",
-            Self::Grip => "4 Always there",
-            Self::Measures => "5 Shows width",
-            Self::Full => "6 As before",
-        }
+/// The lines beside a page `page` wide around the text `text`, in the document
+/// area `area`: left and right. On a sheet they are its edges.
+pub(crate) fn edges(page: Rangef, text: Rangef, area: Rangef, sheet: bool) -> [Edge; 2] {
+    let out = if sheet { 0.0 } else { OUT };
+    let left = (page.min - out).max(area.min + SIDEBAR + 5.0);
+    let mut right = page.max + out;
+    let bar = Rangef::new(area.max - BAR.max, area.max - BAR.min);
+    if right > bar.min {
+        right = area.max - SIDEBAR - 4.0;
     }
-}
-
-/// How a line at one edge stands this frame.
-#[derive(Clone, Copy)]
-pub(crate) struct Edge {
-    pub(crate) x: f32,
-    pub(crate) hovered: bool,
-    pub(crate) dragged: bool,
-    pub(crate) focused: bool,
+    let mut grab = Rangef::new(right - GRAB, right + GRAB);
+    grab.min = grab.min.max(text.max + MARGIN).min(right - 4.0);
+    // The scroll bar keeps its place.
+    if right > bar.max {
+        grab.min = grab.min.max(bar.max);
+        grab.max = grab.max.min(area.max - SIDEBAR);
+    } else {
+        grab.max = grab.max.min(bar.min).max(right);
+    }
+    [
+        Edge {
+            x: left,
+            grab: Rangef::new(
+                (left - GRAB).max(area.min + SIDEBAR),
+                (left + GRAB).min(text.min - MARGIN).max(left + 4.0),
+            ),
+        },
+        Edge { x: right, grab },
+    ]
 }
 
 /// Half the line's height, and half of the part that does not fade.
-const REACH: f32 = 36.0;
-const SOLID: f32 = 8.0;
-const THICK: f32 = 2.0;
-/// How far outside the page the line stands.
-pub(crate) const OUT: f32 = 14.0;
-/// From how far away `Near` sees the pointer.
-const NEAR: f32 = 110.0;
-/// How close a dragged width has to come to a named one to hold there.
-const HOLD: f32 = 14.0;
-
-fn mixed(visuals: &egui::Visuals, share: f32) -> Color32 {
-    visuals
-        .panel_fill
-        .lerp_to_gamma(visuals.text_color(), share)
-}
+const REACH: f32 = 40.0;
+const SOLID: f32 = 14.0;
+const THICK: f32 = 3.0;
+/// From how far away the pointer brings it up.
+const NEAR: f32 = 90.0;
 
 /// A line `REACH` up and down from `at` that fades at both ends.
-fn faded(painter: &egui::Painter, at: Pos2, colour: Color32) {
-    let left = painter.round_to_pixel_center(at.x - THICK / 2.0) - 0.5 / painter.pixels_per_point();
+fn faded(painter: &egui::Painter, at: Pos2, colour: Color32, thick: f32) {
+    let pixel = 1.0 / painter.pixels_per_point();
+    let left = ((at.x - thick / 2.0) / pixel).round() * pixel;
     let mut mesh = epaint::Mesh::default();
     for (y, colour) in [
         (-REACH, Color32::TRANSPARENT),
@@ -81,7 +76,7 @@ fn faded(painter: &egui::Painter, at: Pos2, colour: Color32) {
         (REACH, Color32::TRANSPARENT),
     ] {
         mesh.colored_vertex(pos2(left, at.y + y), colour);
-        mesh.colored_vertex(pos2(left + THICK, at.y + y), colour);
+        mesh.colored_vertex(pos2(left + thick, at.y + y), colour);
     }
     for row in [0, 2, 4] {
         mesh.add_triangle(row, row + 1, row + 2);
@@ -90,154 +85,78 @@ fn faded(painter: &egui::Painter, at: Pos2, colour: Color32) {
     painter.add(mesh);
 }
 
-/// Draw `design` at `edges`, which run over `y`.
-pub(crate) fn paint(ui: &egui::Ui, design: PageLine, edges: &[Edge], y: Rangef, inset: f32) {
+/// Draw the line at `x` of the document area `area`.
+pub(crate) fn paint(ui: &egui::Ui, x: f32, held: &egui::Response, area: Rect) {
     let visuals = ui.visuals();
-    let accent = visuals.hyperlink_color;
-    let painter = ui.painter();
+    let painter = ui.painter().with_clip_rect(area);
+    let mixed = |share| {
+        visuals
+            .panel_fill
+            .lerp_to_gamma(visuals.text_color(), share)
+    };
     let pointer = ui.input(|i| i.pointer.latest_pos());
-    let dragged = edges.iter().any(|edge| edge.dragged);
-    for (side, edge) in edges.iter().enumerate() {
-        let active = edge.hovered || edge.dragged;
-        let last = egui::Id::unique("page line").with(side);
-        let middle = ui.data(|d| d.get_temp(last)).unwrap_or(y.center());
-        let under = pointer.map_or(middle, |p| y.clamp(p.y));
-        if edge.dragged {
-            ui.data_mut(|d| d.insert_temp(last, under));
-        }
-        let fade = |to: bool, seconds| {
-            ui.ctx()
-                .animate_bool_with_time(last.with(("fade", design as u8)), to, seconds)
-        };
-        let line = |height: f32, strength: f32, colour: Color32| {
-            if strength > 0.0 {
-                faded(
-                    painter,
-                    pos2(edge.x, height),
-                    colour.gamma_multiply(strength),
-                );
-            }
-        };
-        let faint = mixed(visuals, 0.28);
+    if held.hovered() || held.dragged() {
+        let y = pointer.map_or(area.center().y, |p| area.y_range().clamp(p.y));
+        // Wide tables and pictures can lie under it.
+        faded(&painter, pos2(x, y), visuals.panel_fill, THICK + 2.0);
+        faded(&painter, pos2(x, y), mixed(0.6), THICK);
+    } else if held.has_focus() {
         // Who uses the keyboard has no pointer to look at.
-        if edge.focused && !active && design != PageLine::Full {
-            line(middle, 1.0, accent);
-            continue;
-        }
-        match design {
-            PageLine::Short => {
-                let height = if edge.dragged { under } else { middle };
-                line(height, f32::from(active), faint);
-            }
-            PageLine::Follows | PageLine::Measures => {
-                line(under, fade(active, 0.12), faint);
-            }
-            PageLine::Near => {
-                let close = pointer.map_or(0.0, |p| {
-                    let away = (p.x - edge.x).abs();
-                    if y.contains(p.y) && (!dragged || edge.dragged) {
-                        (1.0 - away / NEAR).clamp(0.0, 1.0)
-                    } else {
-                        0.0
-                    }
-                });
-                let strength = if active { 1.0 } else { close * 0.8 };
-                line(under, strength, mixed(visuals, 0.34));
-            }
-            PageLine::Grip => {
-                let grown = fade(active, 0.12);
-                let size = vec2(4.0, egui::lerp(32.0..=44.0, grown));
-                let grip = Rect::from_center_size(pos2(edge.x, y.center()), size);
-                let colour = mixed(visuals, egui::lerp(0.16..=0.45, grown));
-                painter.rect_filled(grip, 2.0, colour);
-            }
-            PageLine::Full => {
-                // Both, as both move.
-                if edges.iter().any(|e| e.hovered || e.dragged || e.focused) {
-                    painter.vline(edge.x, y.shrink(inset), egui::Stroke::new(2.0, accent));
-                }
-            }
+        faded(
+            &painter,
+            pos2(x, area.center().y),
+            visuals.hyperlink_color,
+            THICK,
+        );
+    } else if let Some(p) = pointer {
+        // Not for a pointer that selects text or is over a menu.
+        let free = area.contains(p)
+            && !ui.input(|i| i.pointer.any_down())
+            && ui
+                .ctx()
+                .layer_id_at(p)
+                .is_none_or(|layer| layer == ui.layer_id());
+        let away = (p.x - x).abs() / NEAR;
+        if free && away < 1.0 {
+            let strength = (1.0 - away).sqrt();
+            faded(
+                &painter,
+                pos2(x, p.y),
+                mixed(0.35).gamma_multiply(strength),
+                THICK,
+            );
         }
     }
 }
 
-/// A dragged width that is close to a named one is that one.
-pub(crate) fn held(width: PageWidth) -> PageWidth {
-    let PageWidth::Custom(points) = width else {
-        return width;
-    };
-    [PageWidth::Normal, PageWidth::Wide]
-        .into_iter()
-        .find(|named| {
-            named
-                .column()
-                .is_some_and(|column| (column as f32 - f32::from(points)).abs() <= HOLD)
-        })
-        .unwrap_or(width)
-}
+#[cfg(test)]
+mod tests {
+    use super::*;
 
-/// How wide the text is, in words.
-fn in_words(width: PageWidth) -> String {
-    let Some(column) = width.column() else {
-        return "Full width".to_owned();
-    };
-    // The normal column holds about 80 characters.
-    let characters = (column as f32 * 80.0 / CONTENT_OPTIMAL_WIDTH / 5.0).round() * 5.0;
-    let line = format!("about {characters} characters a line");
-    match width {
-        PageWidth::Normal | PageWidth::Wide => format!("{}: {line}", width.label()),
-        _ => format!("A{}", &line[1..]),
-    }
-}
-
-/// The width beside a line that is dragged.
-pub(crate) fn show_width(ui: &egui::Ui, x: f32, width: PageWidth, room: Rect) {
-    let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else {
-        return;
-    };
-    let visuals = ui.visuals();
-    let font = egui::TextStyle::Small.resolve(ui.style());
-    let text = ui
-        .painter()
-        .layout_no_wrap(in_words(width), font, visuals.text_color());
-    let size = text.size() + vec2(16.0, 8.0);
-    // On the side with nothing to read; at the window's edge, on the other.
-    let outward = if x < room.center().x { -1.0 } else { 1.0 };
-    let mut left = if outward < 0.0 {
-        x - 12.0 - size.x
-    } else {
-        x + 12.0
-    };
-    if left < room.left() + 4.0 {
-        left = x + 12.0;
-    } else if left + size.x > room.right() - 4.0 {
-        left = x - 12.0 - size.x;
+    /// The lines stand clear of text, scroll bar and sidebars, and there
+    /// is room to take them.
+    #[test]
+    fn the_lines_have_room_of_their_own() {
+        let area = Rangef::new(346.0, 1146.0);
+        for column in [360.0, 560.0, 640.0, 660.0, 687.0, 700.0, 736.0] {
+            let middle = area.center();
+            let text = Rangef::new(middle - column / 2.0, middle + column / 2.0);
+            let page = Rangef::new(text.min - 32.0, text.max + 32.0);
+            for sheet in [false, true] {
+                let [left, right] = edges(page, text, area, sheet);
+                for edge in [left, right] {
+                    assert!(edge.grab.contains(edge.x), "{column} {edge:?}");
+                    assert!(edge.grab.span() >= 8.0, "{column} {edge:?}");
+                }
+                assert!(left.grab.min >= area.min + SIDEBAR);
+                assert!(right.grab.max <= area.max - SIDEBAR);
+                let bar = Rangef::new(area.max - BAR.max, area.max - BAR.min);
+                assert!(right.grab.max <= bar.min || right.grab.min >= bar.max);
+                // Text that fills the area has no margin.
+                if !sheet && text.min - MARGIN > area.min + 10.0 {
+                    assert!(left.x < text.min - MARGIN && right.x > text.max + MARGIN);
+                }
+            }
+        }
     }
-    let top = (pointer.y - size.y / 2.0).clamp(room.top() + 4.0, room.bottom() - size.y - 4.0);
-    let label = Rect::from_min_size(pos2(left, top), size);
-    let painter = ui.painter();
-    painter.rect(
-        label,
-        6.0,
-        visuals.window_fill,
-        visuals.window_stroke,
-        egui::StrokeKind::Inside,
-    );
-    painter.galley(label.min + vec2(8.0, 4.0), text, visuals.text_color());
-}
-
-/// The bar to try the designs with, for a start with `MDV_LINE_TRIAL`.
-pub(crate) fn trial_bar(ctx: &egui::Context, design: &mut PageLine) {
-    egui::Area::new(egui::Id::unique("page line trial"))
-        .order(egui::Order::Foreground)
-        .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -12.0))
-        .show(ctx, |ui| {
-            egui::Frame::popup(ui.style()).show(ui, |ui| {
-                ui.horizontal(|ui| {
-                    for each in PageLine::ALL {
-                        ui.selectable_value(design, each, each.label());
-                    }
-                });
-            });
-        });
 }
diff --git a/src/ui_check/screens.rs b/src/ui_check/screens.rs
index 351ac79..2d580df 100644
--- a/src/ui_check/screens.rs
+++ b/src/ui_check/screens.rs
@@ -365,16 +365,10 @@ const SCREENS: &[(&str, bool, Setup)] = &[
         b.settle();
         let text = b.app.text_column.unwrap().x;
         let page = b.app.document_rect;
-        let out = if b.app.has_sheet() {
-            0.0
-        } else {
-            crate::page_line::OUT
-        };
-        // At the window's edge the line stands closer.
-        let edge = Pos2::new(
-            (text.min - 32.0 - out).max(page.left() + 10.0),
-            page.center().y,
-        );
+        let area = page.x_range();
+        let around = b.app.text_column.unwrap().page(area);
+        let [left, _] = crate::page_line::edges(around, text, area, b.app.has_sheet());
+        let edge = Pos2::new(left.x, page.center().y);
         let button = |pos, pressed| egui::Event::PointerButton {
             pos,
             button: egui::PointerButton::Primary,
