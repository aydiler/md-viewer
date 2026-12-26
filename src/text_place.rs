// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the text stands (devlog 281): as wide as the page width allows, in the
//! middle of what the sidebars leave. A sidebar's line changes only its
//! sidebar. The text keeps still while it is dragged, unless the line reaches
//! it, and then glides back to the middle.

use crate::egui::{self, Rangef};
use crate::{MarkdownApp, PageWidth};

/// How long the text takes back to the middle.
const GLIDE: f64 = 0.22;

#[derive(Default)]
pub(crate) struct TextPlace {
    /// How wide the text is: the page width, or what there is room for.
    pub(crate) page: PageWidth,
    /// Where it begins.
    pub(crate) left: Option<f32>,
    /// It is on its way: what is wide keeps its room.
    pub(crate) gliding: bool,
    /// Where it began before a sidebar was dragged.
    held: Option<f32>,
    /// How far from its place it was, and when it set off.
    glide: Option<(f32, f64)>,
    /// The document area, the window and the tab of the last frame.
    last: Option<(Rangef, Rangef, egui::Id)>,
}

/// Between the text and what is beside it, in a document area this wide.
fn gap(area: f32) -> f32 {
    egui::remap_clamp(area, 480.0..=680.0, 24.0..=44.0).round()
}

impl MarkdownApp {
    /// Where the text stands in the document area `area`, before it is laid
    /// out.
    pub(crate) fn place_text(&mut self, ctx: &egui::Context, area: Rangef) {
        let window = ctx.content_rect().x_range();
        let was = self.text_column.map(|text| text.x.min);
        let resizing = self.sidebar_resizing;
        let page = self.page_width;
        let tab = self.tabs.get(self.active_tab).map(|tab| tab.id);
        let state = &mut self.text_place;
        state.gliding = false;
        let last = tab.and_then(|tab| state.last.replace((area, window, tab)));
        let gap = gap(area.span());
        let room = (area.span() - 2.0 * gap).floor().max(100.0);
        let width = page.column().map_or(room, |most| room.min(most as f32));
        state.page = PageWidth::Room(width as u16);
        let place = area.min + ((area.span() - width) / 2.0).floor();
        // As near to the lines as the text gets.
        let (from, to) = (area.min + gap, area.max - gap - width);
        let near = |x: f32| if from < to { x.clamp(from, to) } else { place };
        if resizing {
            // It stays until a line reaches it.
            let held = state.held.or(was).unwrap_or(place);
            state.held = Some(held);
            state.glide = None;
            state.left = Some(near(held));
            return;
        }
        let now = ctx.input(|i| i.time);
        let moved = last.is_some_and(|(before, around, tab_before)| {
            before != area && around == window && Some(tab_before) == tab
        });
        if state.held.take().is_some() || moved {
            state.glide = was.map(|was| (near(was) - place, now));
        }
        state.left = Some(place);
        let Some((off, since)) = state.glide else {
            return;
        };
        let left = 1.0 - ((now - since) / GLIDE).clamp(0.0, 1.0) as f32;
        if left > 0.0 && off.abs() >= 1.0 {
            state.left = Some(place + off * left * left * left);
            state.gliding = true;
            ctx.request_repaint();
        } else {
            state.glide = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{app_frame, in_place_app, page_button};

    #[test]
    fn a_sidebars_line_moves_only_its_sidebar() {
        let text = "# T\n\n## A long enough heading\n\nSome words of a text. \n\n".repeat(30);
        let (_, ctx, mut app) = in_place_app("text-place", &text);
        app.show_explorer = true;
        app.show_outline = true;
        app.explorer_width = 180.0;
        app.outline_width = 180.0;
        let settle = |app: &mut MarkdownApp| {
            for _ in 0..30 {
                app_frame(&ctx, app, Vec::new());
            }
        };
        let at = |x: f32| egui::pos2(x, 400.0);
        let text = |app: &MarkdownApp| app.text_column.unwrap().x;
        settle(&mut app);
        let before = text(&app);
        assert_eq!(before.span(), 672.0);
        assert!((before.center() - app.document_rect.center().x).abs() <= 1.0);

        // Out: the text waits for the line, then goes along and gets narrower.
        app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(180.0))]);
        app_frame(&ctx, &mut app, page_button(at(180.0), true, false));
        for to in (190..=350).step_by(10) {
            app_frame(
                &ctx,
                &mut app,
                vec![egui::Event::PointerMoved(at(to as f32))],
            );
            let (now, area) = (text(&app), app.document_rect);
            assert_eq!(area.left(), to as f32, "the line is under the pointer");
            assert!(now.min - area.left() >= 43.0, "{to}: {now:?}");
            if to <= 200 {
                assert_eq!(now, before, "{to}");
            }
        }
        assert!(text(&app).span() < 640.0);
        assert_eq!(app.outline_width, 180.0);
        // Let go, it stands in the middle again.
        app_frame(&ctx, &mut app, page_button(at(350.0), false, false));
        settle(&mut app);
        let middle = app.document_rect.center().x;
        assert!((text(&app).center() - middle).abs() <= 1.0);

        // To the window's edge: closed, and as wide as before once open again.
        app_frame(&ctx, &mut app, page_button(at(350.0), true, false));
        for to in [300.0, 150.0, 60.0] {
            app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(to))]);
        }
        assert!(!app.show_explorer, "closed");
        app_frame(&ctx, &mut app, page_button(at(60.0), false, false));
        settle(&mut app);
        assert_eq!(text(&app).span(), 672.0);
        app.toggle_explorer();
        settle(&mut app);
        assert_eq!(app.explorer_width, 350.0);

        // A double-click makes it as wide as its names; the page stays shut.
        app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(350.0))]);
        for pressed in [true, false, true, false] {
            app_frame(&ctx, &mut app, page_button(at(350.0), pressed, false));
        }
        settle(&mut app);
        assert_eq!(app.explorer_width, crate::SIDEBAR_MIN_WIDTH);
        assert!(!app.tabs[0].edits_block());
        assert_eq!(text(&app).span(), 672.0);
        assert_eq!(app.page_width, PageWidth::Normal);
    }

    #[test]
    fn the_text_glides_back_to_the_middle() {
        let (_, ctx, mut app) = in_place_app("text-glide", "Some words of a text.\n");
        app.show_explorer = true;
        for _ in 0..30 {
            app_frame(&ctx, &mut app, Vec::new());
        }
        let from = app.text_column.unwrap().x.min;
        app.toggle_explorer();
        let mut before = from;
        let mut on_the_way = 0;
        for _ in 0..60 {
            app_frame(&ctx, &mut app, Vec::new());
            let now = app.text_column.unwrap().x.min;
            assert!(now <= before, "one way only: {before} {now}");
            on_the_way += usize::from(app.text_place.gliding);
            before = now;
        }
        assert!(on_the_way > 3 && before < from - 40.0);
        assert!(!app.text_place.gliding);
    }
}
