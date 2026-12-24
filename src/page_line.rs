commit 91439e004fa7f940cfd95592807c46bb135497bc
Author: aydiler <ahmet.diler@hotmail.de>
Date:   Thu Dec 24 02:51:15 2026 +0100

    Trial: designs for the line the page's width is dragged by (devlog 263)

diff --git a/docs/devlog/263-page-width-line.md b/docs/devlog/263-page-width-line.md
new file mode 100644
index 0000000..cadab31
--- /dev/null
+++ b/docs/devlog/263-page-width-line.md
@@ -0,0 +1,24 @@
+# 263: The line the page's width is dragged by
+
+**Status:** Trial, one of the designs is to be chosen
+**Branch:** `trial/page-line`
+**Date:** 2026-12-24
+
+## Summary
+
+The full-height accent line on both edges is loud for something used now and
+then. `src/page_line.rs` holds six designs; `MDV_LINE_TRIAL=1` shows a bar to
+switch between them: a short faint line that fades at both ends, the same line
+at the pointer's height, one that comes up as the pointer gets near, a grip that
+is always there, one that shows the width and holds at the named ones, and the
+line as before.
+
+## Key discoveries
+
+- Wide tables and pictures reach the page's edge, so without a sheet the line
+  stands `OUT` further out.
+
+## Open
+
+- In text narrower than its pictures the line crosses them.
+- In a narrow document area the right line comes close to the scroll bar.
diff --git a/src/main.rs b/src/main.rs
index 937d203..a92d910 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -45,6 +45,7 @@ mod icons;
 mod link_preview;
 mod md_edit;
 mod one_window;
+mod page_line;
 mod print_pdf;
 mod reload_diff;
 mod review;
@@ -8714,6 +8715,10 @@ struct MarkdownApp {
     document_rect: egui::Rect,
     /// The document's text this frame, `None` in Split mode and without one.
     text_column: Option<TextColumn>,
+    /// What the text's width is dragged by.
+    page_line: page_line::PageLine,
+    /// The bar to choose it with is shown.
+    page_line_trial: bool,
     /// The sheet's right edge, in a look that has one.
     sheet_right: Option<f32>,
     // File watcher state (inotify for local, poll for GVFS/remote)
@@ -9148,6 +9153,8 @@ impl MarkdownApp {
             is_dragging: false,
             document_rect: egui::Rect::NOTHING,
             text_column: None,
+            page_line: page_line::PageLine::default(),
+            page_line_trial: std::env::var_os("MDV_LINE_TRIAL").is_some(),
             sheet_right: None,
             watcher: None,
             watcher_rx: None,
@@ -11400,7 +11407,7 @@ impl MarkdownApp {
     /// wide the text is, and both move. A double-click brings the normal
     /// width back.
     fn page_edges(&mut self, ui: &mut egui::Ui, area: egui::Rect, sheet: bool) {
-        const GRAB: f32 = 4.0;
+        const GRAB: f32 = 5.0;
         const STEP: f32 = 16.0;
         let Some(text) = self.text_column else {
             return;
@@ -11411,12 +11418,18 @@ impl MarkdownApp {
         let page = text.page(area.x_range());
         // Without a sheet the sidebar's own handle is at the area's edge.
         let inset = if sheet { 0.0 } else { 2.0 * GRAB };
+        // Clear of wide tables and pictures, which reach the page's edge.
+        let out = if sheet || self.page_line == page_line::PageLine::Full {
+            0.0
+        } else {
+            page_line::OUT
+        };
         let edges = [
-            (page.min.max(area.left() + inset), "left"),
-            (page.max.min(area.right() - inset), "right"),
+            ((page.min - out).max(area.left() + inset), "left"),
+            ((page.max + out).min(area.right() - inset), "right"),
         ];
         let id = egui::Id::unique("page edge");
-        let mut lit = false;
+        let mut lines = Vec::with_capacity(2);
         for (x, side) in edges {
             if side == "right" && text.pinned {
                 continue;
@@ -11446,7 +11459,11 @@ impl MarkdownApp {
                 wanted = PageWidth::Normal;
             } else if edge.dragged() {
                 if let Some(pointer) = edge.interact_pointer_pos() {
-                    wanted = text.dragged(pointer.x);
+                    let out = if side == "left" { out } else { -out };
+                    wanted = text.dragged(pointer.x + out);
+                    if self.page_line == page_line::PageLine::Measures {
+                        wanted = page_line::held(wanted);
+                    }
                 }
             } else if edge.has_focus() {
                 // The arrows move it instead of the focus.
@@ -11471,17 +11488,18 @@ impl MarkdownApp {
             if edge.hovered() || edge.dragged() {
                 ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
             }
-            lit |= edge.hovered() || edge.dragged() || edge.has_focus();
+            lines.push(page_line::Edge {
+                x,
+                hovered: edge.hovered(),
+                dragged: edge.dragged(),
+                focused: edge.has_focus(),
+            });
         }
-        if lit {
-            // Both, as both move.
-            let stroke = egui::Stroke::new(2.0, ui.visuals().hyperlink_color);
-            let corner = if sheet { SHEET_CORNER } else { 0.0 };
-            let y = area.y_range().shrink(corner);
-            for (x, side) in edges {
-                if side == "left" || !text.pinned {
-                    ui.painter().vline(x, y, stroke);
-                }
+        let corner = if sheet { SHEET_CORNER } else { 0.0 };
+        page_line::paint(ui, self.page_line, &lines, area.y_range(), corner);
+        if self.page_line == page_line::PageLine::Measures {
+            if let Some(line) = lines.iter().find(|line| line.dragged) {
+                page_line::show_width(ui, line.x, self.page_width, area);
             }
         }
     }
@@ -17360,6 +17378,9 @@ impl eframe::App for MarkdownApp {
             let right = sheet.then_some(self.text_column).flatten();
             self.sheet_right = right.map(|text| text.page(area.x_range()).max);
             self.page_edges(ui, area, sheet);
+            if self.page_line_trial {
+                page_line::trial_bar(ui.ctx(), &mut self.page_line);
+            }
             page.response
         });
         let page_rect = if sheet {
@@ -27760,7 +27781,7 @@ mod tests {
         let before = top(&app);
         assert!(before > 80);
         let column = app.text_column.unwrap().x;
-        let edge = egui::pos2(column.max + 32.0, 400.0);
+        let edge = egui::pos2(column.max + 32.0 + page_line::OUT, 400.0);
         let button = |pressed| egui::Event::PointerButton {
             pos: edge,
             button: egui::PointerButton::Primary,
diff --git a/src/page_line.rs b/src/page_line.rs
new file mode 100644
index 0000000..13f998c
--- /dev/null
+++ b/src/page_line.rs
@@ -0,0 +1,243 @@
+//! The line the text's width is dragged by, in several designs to choose from
+//! (devlog 263).
+
+use crate::egui::{self, epaint, pos2, vec2, Color32, Pos2, Rangef, Rect};
+use crate::{PageWidth, CONTENT_OPTIMAL_WIDTH};
+
+#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
+pub(crate) enum PageLine {
+    /// A short faint line at half height; it goes with the pointer once it is
+    /// dragged.
+    #[default]
+    Short,
+    /// The same line, always at the pointer's height.
+    Follows,
+    /// It comes up on its own as the pointer gets near.
+    Near,
+    /// A small grip on both sides that never goes away.
+    Grip,
+    /// Dragging says how wide the text is and holds at the named widths.
+    Measures,
+    /// The full-height line in the accent colour, on both sides.
+    Full,
+}
+
+impl PageLine {
+    pub(crate) const ALL: [Self; 6] = [
+        Self::Short,
+        Self::Follows,
+        Self::Near,
+        Self::Grip,
+        Self::Measures,
+        Self::Full,
+    ];
+
+    pub(crate) fn label(self) -> &'static str {
+        match self {
+            Self::Short => "1 Short line",
+            Self::Follows => "2 Follows mouse",
+            Self::Near => "3 Comes up nearby",
+            Self::Grip => "4 Always there",
+            Self::Measures => "5 Shows width",
+            Self::Full => "6 As before",
+        }
+    }
+}
+
+/// How a line at one edge stands this frame.
+#[derive(Clone, Copy)]
+pub(crate) struct Edge {
+    pub(crate) x: f32,
+    pub(crate) hovered: bool,
+    pub(crate) dragged: bool,
+    pub(crate) focused: bool,
+}
+
+/// Half the line's height, and half of the part that does not fade.
+const REACH: f32 = 36.0;
+const SOLID: f32 = 8.0;
+const THICK: f32 = 2.0;
+/// How far outside the page the line stands.
+pub(crate) const OUT: f32 = 14.0;
+/// From how far away `Near` sees the pointer.
+const NEAR: f32 = 110.0;
+/// How close a dragged width has to come to a named one to hold there.
+const HOLD: f32 = 14.0;
+
+fn mixed(visuals: &egui::Visuals, share: f32) -> Color32 {
+    visuals
+        .panel_fill
+        .lerp_to_gamma(visuals.text_color(), share)
+}
+
+/// A line `REACH` up and down from `at` that fades at both ends.
+fn faded(painter: &egui::Painter, at: Pos2, colour: Color32) {
+    let left = painter.round_to_pixel_center(at.x - THICK / 2.0) - 0.5 / painter.pixels_per_point();
+    let mut mesh = epaint::Mesh::default();
+    for (y, colour) in [
+        (-REACH, Color32::TRANSPARENT),
+        (-SOLID, colour),
+        (SOLID, colour),
+        (REACH, Color32::TRANSPARENT),
+    ] {
+        mesh.colored_vertex(pos2(left, at.y + y), colour);
+        mesh.colored_vertex(pos2(left + THICK, at.y + y), colour);
+    }
+    for row in [0, 2, 4] {
+        mesh.add_triangle(row, row + 1, row + 2);
+        mesh.add_triangle(row + 1, row + 2, row + 3);
+    }
+    painter.add(mesh);
+}
+
+/// Draw `design` at `edges`, which run over `y`.
+pub(crate) fn paint(ui: &egui::Ui, design: PageLine, edges: &[Edge], y: Rangef, inset: f32) {
+    let visuals = ui.visuals();
+    let accent = visuals.hyperlink_color;
+    let painter = ui.painter();
+    let pointer = ui.input(|i| i.pointer.latest_pos());
+    let dragged = edges.iter().any(|edge| edge.dragged);
+    for (side, edge) in edges.iter().enumerate() {
+        let active = edge.hovered || edge.dragged;
+        let last = egui::Id::unique("page line").with(side);
+        let middle = ui.data(|d| d.get_temp(last)).unwrap_or(y.center());
+        let under = pointer.map_or(middle, |p| y.clamp(p.y));
+        if edge.dragged {
+            ui.data_mut(|d| d.insert_temp(last, under));
+        }
+        let fade = |to: bool, seconds| {
+            ui.ctx()
+                .animate_bool_with_time(last.with(("fade", design as u8)), to, seconds)
+        };
+        let line = |height: f32, strength: f32, colour: Color32| {
+            if strength > 0.0 {
+                faded(
+                    painter,
+                    pos2(edge.x, height),
+                    colour.gamma_multiply(strength),
+                );
+            }
+        };
+        let faint = mixed(visuals, 0.28);
+        // Who uses the keyboard has no pointer to look at.
+        if edge.focused && !active && design != PageLine::Full {
+            line(middle, 1.0, accent);
+            continue;
+        }
+        match design {
+            PageLine::Short => {
+                let height = if edge.dragged { under } else { middle };
+                line(height, f32::from(active), faint);
+            }
+            PageLine::Follows | PageLine::Measures => {
+                line(under, fade(active, 0.12), faint);
+            }
+            PageLine::Near => {
+                let close = pointer.map_or(0.0, |p| {
+                    let away = (p.x - edge.x).abs();
+                    if y.contains(p.y) && (!dragged || edge.dragged) {
+                        (1.0 - away / NEAR).clamp(0.0, 1.0)
+                    } else {
+                        0.0
+                    }
+                });
+                let strength = if active { 1.0 } else { close * 0.8 };
+                line(under, strength, mixed(visuals, 0.34));
+            }
+            PageLine::Grip => {
+                let grown = fade(active, 0.12);
+                let size = vec2(4.0, egui::lerp(32.0..=44.0, grown));
+                let grip = Rect::from_center_size(pos2(edge.x, y.center()), size);
+                let colour = mixed(visuals, egui::lerp(0.16..=0.45, grown));
+                painter.rect_filled(grip, 2.0, colour);
+            }
+            PageLine::Full => {
+                // Both, as both move.
+                if edges.iter().any(|e| e.hovered || e.dragged || e.focused) {
+                    painter.vline(edge.x, y.shrink(inset), egui::Stroke::new(2.0, accent));
+                }
+            }
+        }
+    }
+}
+
+/// A dragged width that is close to a named one is that one.
+pub(crate) fn held(width: PageWidth) -> PageWidth {
+    let PageWidth::Custom(points) = width else {
+        return width;
+    };
+    [PageWidth::Normal, PageWidth::Wide]
+        .into_iter()
+        .find(|named| {
+            named
+                .column()
+                .is_some_and(|column| (column as f32 - f32::from(points)).abs() <= HOLD)
+        })
+        .unwrap_or(width)
+}
+
+/// How wide the text is, in words.
+fn in_words(width: PageWidth) -> String {
+    let Some(column) = width.column() else {
+        return "Full width".to_owned();
+    };
+    // The normal column holds about 80 characters.
+    let characters = (column as f32 * 80.0 / CONTENT_OPTIMAL_WIDTH / 5.0).round() * 5.0;
+    let line = format!("about {characters} characters a line");
+    match width {
+        PageWidth::Normal | PageWidth::Wide => format!("{}: {line}", width.label()),
+        _ => format!("A{}", &line[1..]),
+    }
+}
+
+/// The width beside a line that is dragged.
+pub(crate) fn show_width(ui: &egui::Ui, x: f32, width: PageWidth, room: Rect) {
+    let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else {
+        return;
+    };
+    let visuals = ui.visuals();
+    let font = egui::TextStyle::Small.resolve(ui.style());
+    let text = ui
+        .painter()
+        .layout_no_wrap(in_words(width), font, visuals.text_color());
+    let size = text.size() + vec2(16.0, 8.0);
+    // On the side with nothing to read; at the window's edge, on the other.
+    let outward = if x < room.center().x { -1.0 } else { 1.0 };
+    let mut left = if outward < 0.0 {
+        x - 12.0 - size.x
+    } else {
+        x + 12.0
+    };
+    if left < room.left() + 4.0 {
+        left = x + 12.0;
+    } else if left + size.x > room.right() - 4.0 {
+        left = x - 12.0 - size.x;
+    }
+    let top = (pointer.y - size.y / 2.0).clamp(room.top() + 4.0, room.bottom() - size.y - 4.0);
+    let label = Rect::from_min_size(pos2(left, top), size);
+    let painter = ui.painter();
+    painter.rect(
+        label,
+        6.0,
+        visuals.window_fill,
+        visuals.window_stroke,
+        egui::StrokeKind::Inside,
+    );
+    painter.galley(label.min + vec2(8.0, 4.0), text, visuals.text_color());
+}
+
+/// The bar to try the designs with, for a start with `MDV_LINE_TRIAL`.
+pub(crate) fn trial_bar(ctx: &egui::Context, design: &mut PageLine) {
+    egui::Area::new(egui::Id::unique("page line trial"))
+        .order(egui::Order::Foreground)
+        .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -12.0))
+        .show(ctx, |ui| {
+            egui::Frame::popup(ui.style()).show(ui, |ui| {
+                ui.horizontal(|ui| {
+                    for each in PageLine::ALL {
+                        ui.selectable_value(design, each, each.label());
+                    }
+                });
+            });
+        });
+}
diff --git a/src/ui_check/screens.rs b/src/ui_check/screens.rs
index 9a950a8..351ac79 100644
--- a/src/ui_check/screens.rs
+++ b/src/ui_check/screens.rs
@@ -365,7 +365,16 @@ const SCREENS: &[(&str, bool, Setup)] = &[
         b.settle();
         let text = b.app.text_column.unwrap().x;
         let page = b.app.document_rect;
-        let edge = Pos2::new(text.min - 32.0, page.center().y);
+        let out = if b.app.has_sheet() {
+            0.0
+        } else {
+            crate::page_line::OUT
+        };
+        // At the window's edge the line stands closer.
+        let edge = Pos2::new(
+            (text.min - 32.0 - out).max(page.left() + 10.0),
+            page.center().y,
+        );
         let button = |pos, pressed| egui::Event::PointerButton {
             pos,
             button: egui::PointerButton::Primary,
