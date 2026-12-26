// SPDX-License-Identifier: GPL-3.0-or-later
//! The place in the document (devlog 281): the outline shows it as a band
//! behind the headings on screen, which can be dragged like a scroll bar, and
//! a click on a heading takes the page there in sight. Without an outline a
//! slim bar stands at the window's right edge.

use std::rc::Rc;

use crate::egui::{self, Rangef};
use crate::{MarkdownApp, Tab, HEADER_JUMP_INSET as INSET};

/// Which row of the outline goes with which height of the document.
pub(crate) struct Places {
    /// (row, y), both rising; the last one is the end of both.
    knots: Vec<(f32, f32)>,
    most: f32,
    view: f32,
}

/// What `Places` are made from: they are looked up again when it changes.
#[derive(Clone, PartialEq)]
struct PlacesOf {
    tab: egui::Id,
    version: u64,
    rows: Vec<usize>,
    measured: Option<usize>,
    /// The view's height, the document's and the text's width.
    sizes: [f32; 3],
}

impl Places {
    /// `None` when the document does not scroll or the outline says nothing
    /// about where one is. `rows` are the headings shown.
    fn of(tab: &Tab, rows: &[usize]) -> Option<Self> {
        let (view, height) = (tab.last_viewport_height, tab.last_content_height);
        let most = height - view;
        if rows.len() < 2 || most < 1.0 {
            return None;
        }
        // Headings not laid out yet are guessed from their place in the text.
        let measured = tab.cache.measured_source_end(tab.id);
        let mut known = (0.0, 0.0);
        let mut knots: Vec<(f32, f32)> = Vec::new();
        for (row, &index) in rows.iter().enumerate() {
            let start = tab.outline_headers[index].source_start;
            let y = if measured.is_none_or(|end| start < end) {
                let key = crate::header_position_key(start);
                let Some(y) = tab.cache.get_header_position(&key) else {
                    // Folded away in the document.
                    continue;
                };
                known = (start as f32, y);
                y
            } else {
                let left = (tab.content.len() as f32 - known.0).max(1.0);
                known.1 + (start as f32 - known.0) / left * (height - known.1)
            };
            if y < height && knots.last().is_none_or(|last| y > last.1) {
                knots.push((row as f32, y));
            }
        }
        if knots.len() < 2 {
            return None;
        }
        knots.push((rows.len() as f32, height));
        Some(Self { knots, most, view })
    }

    fn row_at(&self, y: f32) -> f32 {
        let next = self.knots.partition_point(|knot| knot.1 <= y);
        if next == 0 {
            return self.knots[0].0;
        }
        let (from, Some(to)) = (self.knots[next - 1], self.knots.get(next)) else {
            return self.knots[next - 1].0;
        };
        from.0 + (y - from.1) / (to.1 - from.1) * (to.0 - from.0)
    }

    /// Where in the rows the text on screen begins and ends.
    pub(crate) fn band(&self, offset: f32) -> (f32, f32) {
        let offset = offset.clamp(0.0, self.most);
        let top = self.row_at(offset + offset.min(INSET));
        (top, self.row_at(offset + self.view))
    }

    /// Where the document is with the band's top at `row`.
    fn offset_at(&self, row: f32) -> f32 {
        if row <= self.knots[0].0 {
            return 0.0;
        }
        let next = self.knots.partition_point(|knot| knot.0 <= row);
        let y = match (self.knots[next - 1], self.knots.get(next)) {
            (from, Some(to)) => from.1 + (row - from.0) / (to.0 - from.0) * (to.1 - from.1),
            (from, None) => from.1,
        };
        let offset = if y < 2.0 * INSET { y / 2.0 } else { y - INSET };
        offset.clamp(0.0, self.most)
    }
}

/// The band behind the outline's rows, before they are drawn: `first` is where
/// the first row begins, `step` how far apart they are. A click still reaches
/// the headings. Gives the offset to scroll to, and how far past the list's
/// edge the band is held.
pub(crate) fn outline_band(
    ui: &egui::Ui,
    places: &Places,
    offset: f32,
    first: f32,
    step: f32,
) -> (Option<f32>, f32) {
    const SHORTEST: f32 = 12.0;
    let (top, bottom) = places.band(offset);
    // Whole rows, moving over to the next ones; not when the list scrolls.
    let eased = |name, row: f32| {
        let id = band_id().with(name);
        first + ui.animate_value_with_time(id, row * step, 0.1)
    };
    let y = Rangef::new(
        eased("top", (top + 0.01).floor()),
        eased("bottom", (bottom - 0.01).ceil()) - 1.0,
    );
    let rect = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), y);
    let held = ui.interact(rect, band_id(), egui::Sense::DRAG);
    // The place itself.
    let (from, until) = (first + top * step, first + bottom * step - 1.0);
    let short = (SHORTEST - (until - from)).max(0.0) / 2.0;
    let place = Rangef::new(from - short, until + short);
    let place = if place.max > y.max {
        Rangef::new((y.max - place.span()).max(y.min), y.max)
    } else {
        Rangef::new(
            place.min.max(y.min),
            place.max.max(y.min + SHORTEST).min(y.max),
        )
    };
    let mut to = None;
    let mut past = 0.0;
    if let Some(pointer) = held.interact_pointer_pos().filter(|_| held.dragged()) {
        let taken = band_id().with("taken");
        if held.drag_started() {
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
            ui.data_mut(|d| d.insert_temp(taken, from.y - (first + top * step)));
        }
        let from: f32 = ui.data(|d| d.get_temp(taken)).unwrap_or(0.0);
        // It stays in sight; the list goes along at its edges.
        let list = ui.clip_rect().y_range();
        let wished = pointer.y - from;
        let lowest = (list.max - (bottom - top) * step).max(list.min);
        let at = wished.clamp(list.min, lowest);
        past = wished - at;
        to = Some(places.offset_at((at - first) / step));
        ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.request_repaint();
    }
    let on = held.hovered() || held.dragged();
    let on = ui.animate_bool_with_time(band_id().with("on"), on, 0.1);
    let colour = ui.visuals().text_color();
    let colour = colour.gamma_multiply(egui::lerp(0.05..=0.07, on));
    ui.painter().rect_filled(rect, 5.0, colour);
    let x = Rangef::new(rect.right() - 6.0 - on, rect.right() - 3.0);
    let line = egui::Rect::from_x_y_ranges(x, place.shrink(1.0));
    let colour = ui.visuals().text_color();
    let colour = colour.gamma_multiply(egui::lerp(0.45..=0.7, on));
    ui.painter().rect_filled(line, 1.5, colour);
    (to, past)
}

pub(crate) fn band_id() -> egui::Id {
    egui::Id::unique("outline band")
}

/// The page on its way to a heading.
struct Trip {
    tab: egui::Id,
    index: usize,
    from: f32,
    to: f32,
    since: f64,
    /// Where the last frame put it.
    at: f32,
}

/// How long the page takes to a heading, and how much of the way it shows, in
/// screens.
const TRIP: f64 = 0.28;
const TRIP_SCREENS: f32 = 1.2;
/// How long the heading arrived at is lit up.
const LIT: f64 = 1.3;

/// The page's scrolling besides the wheel and the keys.
#[derive(Default)]
pub(crate) struct PageScroll {
    places: Option<(PlacesOf, Option<Rc<Places>>)>,
    /// The outline has the band this frame, and stands in for the bar.
    banded: bool,
    /// Where the document was when the outline was drawn.
    drawn_at: f32,
    /// After a click in the outline: the list does not move under the pointer.
    pub(crate) quiet: bool,
    /// How far past the list's edge the band is held.
    pub(crate) past: f32,
    /// The page's way to the heading clicked.
    trip: Option<Trip>,
    /// The heading clicked, by its tab, and since when it is lit up.
    lit: Option<(egui::Id, usize, Option<f64>)>,
}

impl PageScroll {
    /// The places for the outline of `tab` drawn now, whose rows are the
    /// headings `rows`, and whether the document moved since the last time.
    pub(crate) fn places(&mut self, tab: &Tab, rows: &[usize]) -> (Option<Rc<Places>>, bool) {
        let of = PlacesOf {
            tab: tab.id,
            version: tab.content_version,
            rows: rows.to_vec(),
            measured: tab.cache.measured_source_end(tab.id),
            sizes: [
                tab.last_viewport_height,
                tab.last_content_height,
                tab.preview_column.map_or(0.0, |column| column.0),
            ],
        };
        let places = match self.places.take() {
            Some((last, places)) if last == of => places,
            _ => Places::of(tab, rows).map(Rc::new),
        };
        self.places = Some((of, places.clone()));
        self.banded = places.is_some();
        let moved = (self.drawn_at - tab.scroll_offset).abs() > 0.5;
        self.drawn_at = tab.scroll_offset;
        (places, moved)
    }

    /// After a jump to heading `index`: the page moves there in sight. One
    /// not laid out yet is jumped to as before.
    pub(crate) fn go_to(&mut self, tab: &mut Tab, index: usize, now: f64) {
        self.quiet = true;
        self.lit = Some((tab.id, index, None));
        self.trip = None;
        let Some(to) = tab.pending_scroll_offset else {
            return;
        };
        let most = (tab.last_content_height - tab.last_viewport_height).max(0.0);
        let way = to.min(most) - tab.scroll_offset;
        if way.abs() < 1.0 || tab.cache.shows_place_ahead(tab.id) {
            return;
        }
        let shown = TRIP_SCREENS * tab.last_viewport_height;
        tab.pending_scroll_offset = None;
        self.trip = Some(Trip {
            tab: tab.id,
            index,
            from: to.min(most) - way.clamp(-shown, shown),
            to,
            since: now,
            at: tab.scroll_offset,
        });
    }

    pub(crate) fn go_on(&mut self, tab: &mut Tab, ctx: &egui::Context) {
        let Some(trip) = &mut self.trip else {
            return;
        };
        // The reader scrolled, or went elsewhere.
        if trip.tab != tab.id
            || (tab.scroll_offset - trip.at).abs() > 2.0
            || tab.pending_scroll_offset.is_some()
        {
            self.trip = None;
            return;
        }
        let share = ((ctx.input(|i| i.time) - trip.since) / TRIP).clamp(0.0, 1.0) as f32;
        let left = (1.0 - share).powi(3);
        let most = (tab.last_content_height - tab.last_viewport_height).max(0.0);
        let to = trip.to.min(most);
        // The heading stays the one jumped to until the page is there.
        tab.jumped_header = Some(crate::JumpedHeader {
            index: trip.index,
            landed_at: None,
        });
        if share < 1.0 {
            trip.at = to + (trip.from - to) * left;
            tab.pending_scroll_offset = Some(trip.at);
        } else {
            tab.pending_scroll_offset = Some(trip.to);
            self.trip = None;
        }
        ctx.request_repaint();
    }
}

impl MarkdownApp {
    /// After the page: the heading clicked lights up, and the bar for a
    /// document without a band.
    pub(crate) fn page_place(&mut self, ui: &egui::Ui, area: egui::Rect) {
        self.light_up(ui, area);
        if !std::mem::take(&mut self.scroll.banded) {
            self.slim_bar(ui, area);
        } else if let Some(tab) = self.tabs.get(self.active_tab) {
            if (tab.scroll_offset - self.scroll.drawn_at).abs() > 0.1 {
                // The band follows.
                ui.ctx().request_repaint();
            }
        }
    }

    /// The heading a click in the outline led to, for a moment.
    fn light_up(&mut self, ui: &egui::Ui, area: egui::Rect) {
        let (Some((at, index, since)), Some(tab)) =
            (&mut self.scroll.lit, self.tabs.get(self.active_tab))
        else {
            return;
        };
        let ctx = ui.ctx();
        let now = ctx.input(|i| i.time);
        if tab.id != *at || tab.jumped_header.is_none_or(|jump| jump.index != *index) {
            self.scroll.lit = None;
            return;
        }
        if since.is_none()
            && tab
                .jumped_header
                .is_some_and(|jump| jump.landed_at.is_some())
        {
            *since = Some(now);
        }
        ctx.request_repaint();
        let Some(since) = *since else {
            return;
        };
        let left = 1.0 - (now - since) / LIT;
        let (Some(header), Some(text)) = (tab.outline_headers.get(*index), self.text_column) else {
            return;
        };
        if left <= 0.0 {
            self.scroll.lit = None;
            return;
        }
        let view = tab.scroll_offset..tab.scroll_offset + tab.last_viewport_height;
        let units = tab.cache.measured_units(tab.id, view);
        let start = header.source_start;
        let Some(unit) = units.iter().find(|unit| unit.source.contains(&start)) else {
            return;
        };
        // From where its words begin: a heading keeps room above itself.
        let words = tab
            .cache
            .get_header_position(&crate::header_position_key(start));
        let y = words.unwrap_or(unit.top).max(unit.top)..unit.bottom;
        let down = area.top() - tab.scroll_offset;
        // With the arrow beside it, without the room below it.
        let end = y.end - 0.7 * tab.last_body_line_height;
        let y = Rangef::new(y.start + down, end.max(y.start + 20.0) + down);
        let rect = egui::Rect::from_x_y_ranges(text.x.expand(24.0), y.expand(4.0));
        // Full at first, then fading.
        let strength = (left as f32 * 1.6).min(1.0) * 0.16;
        let colour = ui.visuals().hyperlink_color.gamma_multiply(strength);
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(rect, 8.0, colour);
    }

    /// The page's scroll bar at the window's right edge, past the outline: thin
    /// while the page scrolls, wider with the pointer on it.
    fn slim_bar(&mut self, ui: &egui::Ui, area: egui::Rect) {
        const REACH: f32 = 10.0;
        let ctx = ui.ctx();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        let scrolled = tab.just_scrolled(ctx);
        let most = tab.last_content_height - tab.last_viewport_height;
        let track = area.y_range().shrink(4.0);
        if most < 1.0 || track.span() < 60.0 {
            return;
        }
        let share = tab.last_viewport_height / tab.last_content_height;
        let length = (track.span() * share).clamp(32.0, track.span());
        let way = track.span() - length;
        let edge = ctx.content_rect().right();
        let strip = Rangef::new(edge - REACH, edge);
        let strip = egui::Rect::from_x_y_ranges(strip, area.y_range());
        let id = egui::Id::unique("slim bar");
        let bar = ui.interact(strip, id, egui::Sense::CLICK | egui::Sense::DRAG);
        #[cfg(feature = "mcp")]
        self.mcp_bridge
            .register_widget("Scroll bar", "slider", &bar, None);
        let top = |offset: f32| track.min + way * (offset / most).clamp(0.0, 1.0);
        let mut at = top(tab.scroll_offset);
        if let Some(pointer) = bar.interact_pointer_pos().filter(|_| way > 0.0) {
            // Held where it was taken; beside it, it comes to the pointer.
            let held = id.with("held");
            if ctx.input(|i| i.pointer.any_pressed()) {
                let on = Rangef::new(at, at + length).contains(pointer.y);
                let from = if on { pointer.y - at } else { length / 2.0 };
                ctx.data_mut(|d| d.insert_temp(held, from));
            }
            let from: f32 = ctx.data(|d| d.get_temp(held)).unwrap_or(length / 2.0);
            let offset = ((pointer.y - from - track.min) / way).clamp(0.0, 1.0) * most;
            if (offset - tab.scroll_offset).abs() > 0.5 {
                tab.pending_scroll_offset = Some(offset);
                ctx.request_repaint();
            }
            at = top(offset);
        }
        let on = bar.hovered() || bar.dragged();
        let shown = ctx.animate_bool_with_time(id.with("shown"), on || scrolled, 0.15);
        let wide = ctx.animate_bool_with_time(id.with("wide"), on, 0.1);
        let right = edge - 2.0;
        let x = Rangef::new(right - egui::lerp(3.0..=6.0, wide), right);
        let rect = egui::Rect::from_x_y_ranges(x, Rangef::new(at, at + length));
        let visuals = ui.visuals();
        let strength = shown * egui::lerp(0.4..=0.6, wide);
        let colour = visuals.text_color().gamma_multiply(strength);
        ui.painter().rect_filled(rect, 4.0, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{app_frame, in_place_app, page_button};

    #[test]
    fn the_slim_bar_scrolls() {
        let text = "Some words of a text.\n\n".repeat(300);
        let (_, ctx, mut app) = in_place_app("slim-bar", &text);
        app.show_outline = false;
        for _ in 0..60 {
            app_frame(&ctx, &mut app, Vec::new());
        }
        let area = app.document_rect;
        let tab = &app.tabs[0];
        let most = tab.last_content_height - tab.last_viewport_height;
        let (top, bottom) = (area.top() + 10.0, area.bottom() - 2.0);
        let at = |y: f32| egui::pos2(ctx.content_rect().right() - 5.0, y);
        app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(top))]);
        app_frame(&ctx, &mut app, page_button(at(top), true, false));
        assert!(app.tabs[0].scroll_offset < 1.0, "taken, not moved");
        for y in [top + 20.0, top + 100.0, bottom] {
            let before = app.tabs[0].scroll_offset;
            app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(y))]);
            for _ in 0..3 {
                app_frame(&ctx, &mut app, Vec::new());
            }
            assert!(app.tabs[0].scroll_offset > before);
        }
        let tab = &app.tabs[0];
        let now = tab.last_content_height - tab.last_viewport_height;
        let at = tab.scroll_offset;
        assert!(
            (at - now).abs() < 5.0,
            "the end: {at} of {now}, {most} before"
        );
    }

    #[test]
    fn the_band_goes_with_the_document() {
        let long = "Some words of a text.\n\n".repeat(60);
        let text =
            format!("# T\n\n## A\n\n{long}## B\n\nShort.\n\n## C\n\nShort.\n\n## D\n\n{long}");
        let (_, ctx, mut app) = in_place_app("band", &text);
        app.show_outline = true;
        for _ in 0..60 {
            app_frame(&ctx, &mut app, Vec::new());
        }
        let places = |app: &MarkdownApp| Places::of(&app.tabs[0], &[0, 1, 2, 3, 4]).unwrap();
        let now = places(&app);
        let mut before = -1.0;
        for step in 0..=200 {
            let offset = now.most * step as f32 / 200.0;
            let (top, bottom) = now.band(offset);
            assert!(top >= before && bottom > top && bottom <= 5.0);
            before = top;
            if offset > 2.0 * INSET {
                let back = now.offset_at(top);
                assert!((back - offset).abs() < 2.0, "{offset} {back}");
            }
        }
        // A heading jumped to has the band at its row.
        let c = now.knots.iter().find(|knot| knot.0 == 3.0).unwrap().1;
        assert!((now.band(c - INSET).0 - 3.0).abs() < 0.01);

        // Dragged half a row down, the document goes from A's text to B.
        app.tabs[0].pending_scroll_offset = Some(now.offset_at(1.5));
        for _ in 0..30 {
            app_frame(&ctx, &mut app, Vec::new());
        }
        assert_eq!(app.tabs[0].active_header, Some(1));
        let rect = ctx.read_response(band_id()).expect("the band").rect;
        let at = |y: f32| egui::pos2(rect.center().x, rect.top() + 5.0 + y);
        app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(0.0))]);
        app_frame(&ctx, &mut app, page_button(at(0.0), true, false));
        for y in [8.0, 12.0, (rect.height() + 1.0) / 2.0] {
            app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at(y))]);
            app_frame(&ctx, &mut app, Vec::new());
        }
        let top = places(&app).band(app.tabs[0].scroll_offset).0;
        assert!((top - 2.0).abs() < 0.1, "{top}");
        app_frame(&ctx, &mut app, page_button(at(12.0), false, false));
        // A click on a heading under the band still goes there.
        let on = at(rect.height());
        app_frame(&ctx, &mut app, page_button(on, true, false));
        app_frame(&ctx, &mut app, page_button(on, false, false));
        for _ in 0..5 {
            app_frame(&ctx, &mut app, Vec::new());
        }
        assert_eq!(app.tabs[0].active_header, Some(2));
    }

    /// Held at the window's edge the band stays whole in the list, which goes
    /// along to the last heading.
    #[test]
    fn a_band_held_at_the_edge_stays_in_sight() {
        let mut text = String::from("# T\n\n");
        for i in 0..90 {
            text += &format!("## Part {i}\n\nSome words.\n\nSome more words.\n\n");
        }
        let (_, ctx, mut app) = in_place_app("band-edge", &text);
        app.show_outline = true;
        for _ in 0..60 {
            app_frame(&ctx, &mut app, Vec::new());
        }
        let band = || ctx.read_response(band_id()).expect("the band").rect;
        let from = band().center();
        app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(from)]);
        app_frame(&ctx, &mut app, page_button(from, true, false));
        let bottom = ctx.content_rect().bottom();
        for y in [from.y + 10.0, bottom - 1.0] {
            let to = egui::pos2(from.x, y);
            app_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(to)]);
        }
        let tall = band().height();
        for frame in 0..1500 {
            app_frame(&ctx, &mut app, Vec::new());
            // Its easing takes a few frames.
            if frame > 20 {
                let rect = band();
                // It covers whole rows, the last one perhaps cut off.
                assert!(rect.bottom() < bottom + 26.0, "{frame}: {rect:?}");
                assert!(rect.height() > tall / 2.0);
            }
        }
        let tab = &app.tabs[0];
        let most = tab.last_content_height - tab.last_viewport_height;
        assert!((tab.scroll_offset - most).abs() < 2.0);
    }

    #[test]
    fn a_click_in_the_outline_takes_the_page_there() {
        let long = "Some words of a text.\n\n".repeat(40);
        let part = |name: &str| format!("## {name}\n\n{long}### Under {name}\n\n{long}");
        let text = format!("# T\n\n{}{}{}", part("A"), part("B"), part("C"));
        let (_, ctx, mut app) = in_place_app("outline-click", &text);
        app.show_outline = true;
        let settle = |app: &mut MarkdownApp| {
            for _ in 0..90 {
                app_frame(&ctx, app, Vec::new());
            }
        };
        settle(&mut app);
        // The band covers the title and A; the rows are as tall as its rows.
        let first = ctx.read_response(band_id()).expect("the band").rect;
        let step = (first.height() + 1.0) / 2.0;
        let row = |k: f32| egui::pos2(first.center().x, first.top() + step * (k + 0.5));
        let click = |app: &mut MarkdownApp, at| {
            app_frame(&ctx, app, vec![egui::Event::PointerMoved(at)]);
            app_frame(&ctx, app, page_button(at, true, false));
            app_frame(&ctx, app, page_button(at, false, false));
        };
        let y = |app: &MarkdownApp, index: usize| {
            let tab = &app.tabs[0];
            let key = crate::header_position_key(tab.outline_headers[index].source_start);
            tab.cache.get_header_position(&key).unwrap()
        };
        click(&mut app, row(3.0));
        assert!(app.scroll.trip.is_some(), "on its way");
        let mut before = 0.0;
        while app.scroll.trip.is_some() {
            app_frame(&ctx, &mut app, Vec::new());
            assert!(app.tabs[0].scroll_offset >= before - 0.5);
            before = app.tabs[0].scroll_offset;
        }
        settle(&mut app);
        assert!((app.tabs[0].scroll_offset - (y(&app, 3) - INSET)).abs() < 1.5);
        assert_eq!(app.tabs[0].active_header, Some(3));

        // The wheel stops it.
        click(&mut app, row(5.0));
        app_frame(&ctx, &mut app, Vec::new());
        app.tabs[0].pending_scroll_offset = Some(30.0);
        app_frame(&ctx, &mut app, Vec::new());
        assert!(app.scroll.trip.is_none());
        settle(&mut app);
        assert!((app.tabs[0].scroll_offset - 30.0).abs() < 1.0);

        // A double click folds a row; the title has nothing to fold.
        click(&mut app, row(3.0));
        app_frame(&ctx, &mut app, page_button(row(3.0), true, false));
        app_frame(&ctx, &mut app, page_button(row(3.0), false, false));
        assert!(app.tabs[0].collapsed_headers.contains(&3));
    }
}
