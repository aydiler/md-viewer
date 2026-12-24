//! Footnotes beside the text (devlog 261): each stands at the line that
//! refers to it, so that the reader need not go to the end of the document
//! and back.

use std::{ops::Range, sync::Arc};

use egui_commonmark_extended::{follow_link, CommonMarkCache, FootnoteIndex};

use crate::{egui, icons, MarkdownApp, PageWidth, Tab, ViewMode};

/// How wide notes beside the text are, where there is room.
const NOTE_WIDTH: f32 = 300.0;
const NARROWEST_NOTE: f32 = 230.0;
/// Between the text and the notes: the page's margin and a little more.
const NOTE_GAP: f32 = crate::CONTENT_SIDE_MARGIN as f32 + 14.0;
/// The text gets no narrower than this for the notes.
const NARROWEST_TEXT: f32 = 500.0;
/// Right of the notes: the scrollbar's.
const NOTE_EDGE: f32 = 22.0;
/// Between two notes.
const BETWEEN_NOTES: f32 = 4.0;
/// The room a wide table or picture keeps from the notes above and below it.
const AROUND_BLOCKS: f32 = 9.0;

/// A footnote at the first place that refers to it.
pub(crate) struct SideNote {
    /// Where the reference starts in the source.
    pub(crate) at: usize,
    label: String,
    text: String,
    /// The links in `text` and where they lead.
    links: Vec<(Range<usize>, String)>,
}

/// The side notes of the document last shown.
#[derive(Default)]
pub(crate) struct SideNotes {
    of: Arc<FootnoteIndex>,
    notes: Vec<SideNote>,
    /// The reference whose note is pointed at, or that is itself.
    lit: Option<usize>,
    /// How wide the notes stand beside the text, if they do.
    pub(crate) beside: Option<f32>,
    /// The note that stands right at its text; the others make room.
    front: Option<usize>,
}

/// What a click on a side note asks for.
enum Click {
    /// Bring it to its line.
    Front,
    /// Go to the footnote itself, at the end of the document.
    Definition,
    Link(String),
}

impl SideNotes {
    /// Whether these are not the footnotes the cache has.
    fn stale(&self, cache: &CommonMarkCache) -> bool {
        !Arc::ptr_eq(&self.of, &cache.footnotes())
    }

    fn update(&mut self, cache: &CommonMarkCache) {
        if self.stale(cache) {
            self.of = cache.footnotes();
            self.notes = side_notes(&self.of);
            self.lit = None;
            self.front = None;
        }
    }

    /// Before a preview pass: which footnotes stand beside the text.
    pub(crate) fn mark(&self, tab: &mut Tab) {
        let beside = self.beside.is_some() && tab.view_mode == ViewMode::Preview;
        let notes = self.notes.iter().filter(|_| beside);
        tab.cache
            .set_footnotes_beside(notes.map(|note| note.at).collect(), self.lit);
    }

    /// Whether the first pass on a text found footnotes to put beside it, or
    /// none, which the room beside it was not made for.
    pub(crate) fn changed(&mut self, tab: &Tab) -> bool {
        if !self.stale(&tab.cache) {
            return false;
        }
        let had = !self.notes.is_empty();
        self.update(&tab.cache);
        had == self.notes.is_empty()
    }

    /// The notes beside the text, over the preview's `pane` just drawn, in
    /// which the document is `height` high.
    pub(crate) fn show_beside(
        &mut self,
        ui: &egui::Ui,
        tab: &mut Tab,
        pane: egui::Rect,
        height: f32,
        beside: &Beside,
    ) {
        let followed = self.show_notes(ui, tab, pane, height, beside);
        match followed {
            Some((_, Click::Link(to))) => follow_link(ui, &mut tab.cache, &to),
            Some((index, Click::Definition)) => {
                let note = &self.notes[index];
                tab.cache.follow_footnote_reference(&note.label, note.at);
            }
            _ => {}
        }
    }

    fn show_notes(
        &mut self,
        ui: &egui::Ui,
        tab: &mut Tab,
        pane: egui::Rect,
        height: f32,
        beside: &Beside,
    ) -> Option<(usize, Click)> {
        let ctx = ui.ctx();
        let style = ctx.global_style();
        let page = egui::Rect::from_x_y_ranges(beside.x, pane.y_range());
        let area = page.expand2(egui::vec2(NOTE_GAP, 0.0)).intersect(pane);
        let child = |rect: egui::Rect, id: egui::Id, hidden: bool| {
            let mut builder = egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min))
                .style(style.clone());
            if hidden {
                builder = builder.invisible();
            }
            builder
        };
        let mut layer = egui::Ui::new(
            ctx.clone(),
            tab.id.with("notes"),
            egui::UiBuilder::new()
                .layer_id(ui.layer_id())
                .max_rect(area),
        );
        layer.set_clip_rect(area.intersect(ui.clip_rect()));

        // Where each should stand; a place not laid out yet has none.
        let view = tab.scroll_offset..tab.scroll_offset + pane.height();
        let ahead = tab
            .cache
            .shows_place_ahead(tab.id)
            .then(|| tab.cache.measured_units(tab.id, view));
        let top_at = |at: usize| match &ahead {
            Some(units) => units
                .iter()
                .find(|unit| unit.source.contains(&at))
                .map(|unit| unit.top),
            None => tab.cache.measured_unit_top(tab.id, at),
        };
        // Each note with its top and height.
        let mut shown = Vec::new();
        for (index, note) in self.notes.iter().enumerate() {
            // Not one in a folded section.
            if tab.cache.closed_range_at(tab.id, note.at).is_some() {
                continue;
            }
            let Some(top) = top_at(note.at) else {
                continue;
            };
            let id = egui::Id::unique("footnote height");
            let hidden = layer.new_child(child(page, id, true));
            // Its first row in line with the text's.
            shown.push((index, (top + 4.0, note.height_shown(&hidden))));
        }
        shown.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
        let front = shown
            .iter()
            .position(|(index, _)| Some(*index) == self.front);
        let places: Vec<_> = shown.iter().map(|(_, place)| *place).collect();
        let mut ys = stack(&places, front, height.max(pane.height()));
        let mut blocks: Vec<(f32, f32)> = tab
            .cache
            .wide_block_places(tab.id)
            .into_iter()
            .filter(|block| block.right > NOTE_GAP - 12.0)
            .map(|block| (block.top, block.bottom))
            .collect();
        blocks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let heights: Vec<_> = places.iter().map(|place| place.1).collect();
        clear_of(&mut ys, &heights, &blocks);

        let line = style.visuals.hyperlink_color;
        let from_text = tab.cache.take_hovered_footnote();
        let reference = tab.cache.take_lit_footnote_rect();
        let over_text = ui.painter().with_clip_rect(pane.intersect(ui.clip_rect()));
        let mut lit = None;
        let mut asked = None;
        let on_screen = |y: f32| pane.top() + y - tab.scroll_offset;
        for ((index, (_, height)), y) in shown.into_iter().zip(ys) {
            let rect = egui::Rect::from_min_size(
                egui::pos2(page.left(), on_screen(y)),
                egui::vec2(page.width(), height),
            );
            if !rect.intersects(pane) {
                continue;
            }
            let id = tab.id.with(("footnote", index));
            let mut ui = layer.new_child(child(rect, id, false));
            let note = &self.notes[index];
            let was = self.lit == Some(note.at);
            let (response, click) = note.show(&mut ui, id, was);
            if response.contains_pointer() || from_text == Some(note.at) {
                lit = Some(note.at);
                // From under the reference along its row, then to the note.
                if let Some(reference) = reference {
                    let row = reference.bottom() + 1.0;
                    let first = rect.top() + 10.0;
                    let mut points = vec![
                        egui::pos2(reference.right(), row),
                        egui::pos2(page.left() - NOTE_GAP + 8.0, row),
                    ];
                    // Not across a table between the two.
                    let (from, to) = (row.min(first), row.max(first));
                    if !blocks
                        .iter()
                        .any(|(top, bottom)| on_screen(*top) < to && on_screen(*bottom) > from)
                    {
                        points.push(egui::pos2(rect.left() - 8.0, first));
                    }
                    over_text.line(points, egui::Stroke::new(1.0, line));
                }
            }
            if let Some(click) = click {
                self.front = Some(index);
                ctx.request_repaint();
                asked = Some((index, click));
            }
        }
        if self.lit != lit {
            self.lit = lit;
            ctx.request_repaint();
        }
        asked
    }

    /// Whether the document last shown has any.
    fn any(&self) -> bool {
        !self.notes.is_empty()
    }
}

impl MarkdownApp {
    /// Before the document is drawn in a page area this wide: whether its
    /// footnotes stand beside the text, where there is room for all of them.
    pub(crate) fn make_room_for_footnotes(&mut self, width: f32) {
        self.footnotes.beside = None;
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        self.footnotes.update(&tab.cache);
        let mut pane =
            width - f32::from(crate::CONTENT_SIDE_MARGIN + crate::CONTENT_SIDE_MARGIN / 2);
        if self.has_sheet() {
            pane -= 2.0 * f32::from(crate::SHEET_GAP);
        }
        if !self.side_notes || !self.footnotes.any() || tab.view_mode != ViewMode::Preview {
            return;
        }
        self.footnotes.beside = Beside::width(pane, self.page_width).filter(|width| {
            let notes = self.footnotes.notes.iter();
            let needed: f32 = notes.map(|note| note.height(*width) + BETWEEN_NOTES).sum();
            needed <= tab.last_content_height.max(tab.last_viewport_height)
        });
    }
}

/// Where the notes beside the text stand.
pub(crate) struct Beside {
    /// The text's width.
    pub(crate) column: f32,
    /// What the text has to leave free at its right, 0 if it does anyway.
    pub(crate) room: f32,
    pub(crate) x: egui::Rangef,
}

impl Beside {
    /// What notes this wide take of the pane, with the gap to the text.
    pub(crate) fn taken(width: f32) -> f32 {
        NOTE_GAP + width
    }

    /// Where the text ends.
    pub(crate) fn text_right(&self) -> f32 {
        self.x.min - NOTE_GAP
    }

    /// The width of notes beside the text of a pane this wide, if there is
    /// room for them.
    fn width(pane: f32, page: PageWidth) -> Option<f32> {
        let free = pane - NOTE_EDGE - NOTE_GAP;
        let text = page.column().map_or(f32::INFINITY, |width| width as f32);
        // As wide as fits beside text in the middle, so it moves least.
        let beside = (pane - text) / 2.0 - NOTE_EDGE - NOTE_GAP;
        let width = beside.clamp(NARROWEST_NOTE, NOTE_WIDTH);
        (free - width >= NARROWEST_TEXT).then_some(width)
    }

    /// How far from the text the notes' column ends.
    pub(crate) fn past_text(&self) -> f32 {
        NOTE_GAP + self.x.span()
    }

    pub(crate) fn new(pane: egui::Rect, page: PageWidth, width: f32) -> Self {
        let taken = NOTE_GAP + width;
        let free = pane.width() - NOTE_EDGE - taken;
        let (side, column) = crate::editor_column(pane.width(), page);
        if side + column <= free {
            // The margin is wide enough as it is.
            let left = pane.left() + side + column + NOTE_GAP;
            return Self {
                column,
                room: 0.0,
                x: egui::Rangef::new(left, left + width),
            };
        }
        let left = pane.left() + free + NOTE_GAP;
        Self {
            column: column.min(free),
            room: taken,
            x: egui::Rangef::new(left, left + width),
        }
    }
}

/// Move notes at `ys`, with those heights, off the `blocks` (tops and
/// bottoms, in order) that reach into their column: above one where that is
/// nearer and free, else below it.
fn clear_of(ys: &mut [f32], heights: &[f32], blocks: &[(f32, f32)]) {
    let mut from = 0.0_f32;
    for (y, height) in ys.iter_mut().zip(heights) {
        *y = y.max(from);
        for (top, bottom) in blocks {
            if *y < bottom + AROUND_BLOCKS && *y + height > top - AROUND_BLOCKS {
                let above = top - AROUND_BLOCKS - height;
                let below = bottom + AROUND_BLOCKS;
                let nearer = above >= from && *y - above <= below - *y;
                *y = if nearer { above } else { below };
            }
        }
        from = *y + height + BETWEEN_NOTES;
    }
}

/// Where notes go that should stand at `notes`' tops, with those heights, in
/// a document `room` high: none over another, and the one in `front` where
/// it should be.
fn stack(notes: &[(f32, f32)], front: Option<usize>, room: f32) -> Vec<f32> {
    let mut ys: Vec<f32> = notes.iter().map(|note| note.0).collect();
    let front = front.filter(|&front| front < notes.len()).unwrap_or(0);
    for index in front + 1..notes.len() {
        ys[index] = ys[index].max(ys[index - 1] + notes[index - 1].1 + BETWEEN_NOTES);
    }
    for index in (0..front).rev() {
        ys[index] = ys[index].min(ys[index + 1] - notes[index].1 - BETWEEN_NOTES);
    }
    let mut limit = room;
    for (y, note) in ys.iter_mut().zip(notes).rev() {
        *y = y.min(limit - note.1);
        limit = *y - BETWEEN_NOTES;
    }
    let mut from = 0.0;
    for (y, note) in ys.iter_mut().zip(notes) {
        *y = y.max(from);
        from = *y + note.1 + BETWEEN_NOTES;
    }
    ys
}

/// `text` in one line of at most `most` characters.
pub(crate) fn one_line(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    }
}

fn side_notes(index: &FootnoteIndex) -> Vec<SideNote> {
    let mut notes: Vec<_> = index
        .references
        .iter()
        .filter_map(|(label, places)| {
            let note = index.definitions.get(label)?;
            let at = *places.first()?;
            (!note.preview.is_empty()).then(|| SideNote {
                at,
                label: label.clone(),
                text: note.preview.clone(),
                links: note.links.clone(),
            })
        })
        .collect();
    notes.sort_unstable_by_key(|note| note.at);
    notes
}

impl SideNote {
    /// About how high it is in a column `width` wide.
    fn height(&self, width: f32) -> f32 {
        let chars = self.text.chars().count() + self.label.len() + 2;
        20.0 * (1.0 + (chars as f32 * 7.6 / width).floor())
    }

    /// Its text, the label in front, and how many bytes that takes.
    fn job(&self, ui: &egui::Ui, lit: bool) -> (egui::text::LayoutJob, usize) {
        let size = egui::TextStyle::Button.resolve(ui.style()).size + 1.0;
        let visuals = ui.visuals();
        let color = if lit {
            visuals.text_color()
        } else {
            visuals.weak_text_color()
        };
        let format = |family, color| egui::TextFormat {
            font_id: egui::FontId::new(size, family),
            color,
            line_height: Some((size * 1.45).round()),
            ..Default::default()
        };
        let plain = || format(egui::FontFamily::Proportional, color);
        let accent = visuals.hyperlink_color;
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        job.append(
            &self.label,
            0.0,
            format(icons::strong_family(ui.ctx()), accent),
        );
        job.append("  ", 0.0, plain());
        let lead = job.text.len();
        let mut done = 0;
        for (range, _) in &self.links {
            // Links of a note come in order; one inside another is left out.
            if range.start < done {
                continue;
            }
            job.append(&self.text[done..range.start], 0.0, plain());
            let mut link = plain();
            link.color = accent;
            link.underline = egui::Stroke::new(1.0, accent);
            job.append(&self.text[range.clone()], 0.0, link);
            done = range.end;
        }
        job.append(&self.text[done..], 0.0, plain());
        (job, lead)
    }

    /// How high it is as [`Self::show`] draws it.
    fn height_shown(&self, ui: &egui::Ui) -> f32 {
        ui.painter().layout_job(self.job(ui, false).0).size().y
    }

    /// Draw it in the width there is.
    fn show(&self, ui: &mut egui::Ui, id: egui::Id, lit: bool) -> (egui::Response, Option<Click>) {
        let (job, lead) = self.job(ui, lit);
        let galley = ui.painter().layout_job(job);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), galley.size().y),
            egui::Sense::hover(),
        );
        // The footnote at the end is the keyboard's; this is its second place.
        let note = ui.interact(rect, id, egui::Sense::CLICK);
        note.widget_info(|| {
            let name = format!("Footnote {}: {}", self.label, one_line(&self.text, 60));
            egui::WidgetInfo::labeled(egui::Role::Button, true, name)
        });
        ui.painter()
            .galley(rect.min, galley.clone(), ui.visuals().text_color());
        let byte = note.hover_pos().and_then(|pos| {
            let at = pos - rect.min;
            // Beside a row's end is no text.
            let row = galley
                .rows
                .iter()
                .find(|row| row.rect().y_range().contains(at.y))?;
            row.rect().x_range().contains(at.x).then(|| {
                // The character pointed at, not the gap nearest to it.
                let mut cursor = galley.cursor_from_pos(at);
                if galley.pos_from_cursor(cursor).left() > at.x {
                    cursor = galley.cursor_left_one_character(&cursor);
                }
                crate::char_index_to_byte(galley.text(), cursor.index.into())
            })
        });
        let link = byte
            .filter(|&byte| byte >= lead)
            .and_then(|byte| {
                let at = byte - lead;
                self.links.iter().find(|(range, _)| range.contains(&at))
            })
            .map(|(_, to)| to.clone());
        let label = byte.is_some_and(|byte| byte < self.label.len());
        let note = if link.is_some() || label {
            note.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            note
        };
        let click = note.clicked().then_some(match link {
            Some(to) => Click::Link(to),
            None if label => Click::Definition,
            None => Click::Front,
        });
        (note, click)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_commonmark_extended::CommonMarkViewer;

    pub(super) fn of(text: &str) -> Vec<SideNote> {
        let ctx = egui::Context::default();
        let mut cache = CommonMarkCache::default();
        ctx.run_ui(Default::default(), |ui| {
            CommonMarkViewer::new().show(ui, &mut cache, text);
        })
        .textures_delta
        .clear();
        let mut notes = SideNotes::default();
        assert!(notes.stale(&cache));
        notes.update(&cache);
        assert!(!notes.stale(&cache));
        notes.notes
    }

    #[test]
    fn a_note_stands_at_its_first_reference() {
        let text = "One[^b], two[^a], again[^b], none[^x].\n\n[^a]: First.\n[^b]: See [the\n  page](https://a.example/b) or https://c.example/d.\n[^c]: Unused.\n";
        let notes = of(text);
        let shown: Vec<_> = notes
            .iter()
            .map(|note| (note.at, note.label.as_str(), note.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    text.find("[^b]").unwrap(),
                    "b",
                    "See the page or https://c.example/d."
                ),
                (text.find("[^a]").unwrap(), "a", "First."),
            ]
        );
        let links: Vec<_> = notes[0]
            .links
            .iter()
            .map(|(range, to)| (&notes[0].text[range.clone()], to.as_str()))
            .collect();
        assert_eq!(
            links,
            [
                ("the page", "https://a.example/b"),
                ("https://c.example/d", "https://c.example/d"),
            ]
        );
    }

    #[test]
    fn a_long_note_is_cut_and_so_are_its_links() {
        let text = format!(
            "A[^1].\n\n[^1]: {} [{}](https://a.example) [z](https://b.example)\n",
            "word ".repeat(55),
            "link ".repeat(20).trim()
        );
        let note = &of(&text)[0];
        assert!(note.text.ends_with('…'));
        assert_eq!(note.links.len(), 1);
        assert!(note.text[note.links[0].0.clone()].starts_with("link"));
    }
    #[test]
    fn notes_beside_the_text_make_room_for_each_other() {
        // Apart, each at its text.
        assert_eq!(
            stack(&[(0.0, 50.0), (200.0, 50.0)], None, 900.0),
            [0.0, 200.0]
        );
        let close = [(100.0, 50.0), (110.0, 50.0), (400.0, 50.0)];
        assert_eq!(stack(&close, None, 900.0), [100.0, 154.0, 400.0]);
        // The one in front at its text, the one before it further up.
        assert_eq!(stack(&close, Some(1), 900.0), [56.0, 110.0, 400.0]);
        // None below the end of the document or above its start.
        assert_eq!(stack(&close, None, 420.0), [100.0, 154.0, 370.0]);
        assert_eq!(
            stack(&[(0.0, 50.0), (0.0, 50.0)], Some(1), 900.0),
            [0.0, 54.0]
        );
        assert!(stack(&[], Some(3), 900.0).is_empty());
    }

    #[test]
    fn notes_make_way_for_a_wide_table() {
        let table = [(200.0, 500.0)];
        // One stays above it, one that would reach into it moves up, the one
        // beside its end goes below, and the next after that.
        let mut ys = [20.0, 170.0, 480.0, 505.0];
        clear_of(&mut ys, &[50.0; 4], &table);
        assert_eq!(ys, [20.0, 141.0, 509.0, 563.0]);
        // No room above: below, though that is farther.
        let mut ys = [100.0, 170.0];
        clear_of(&mut ys, &[50.0; 2], &table);
        assert_eq!(ys, [100.0, 509.0]);
    }

    #[test]
    fn notes_take_the_margin_and_only_then_the_texts_room() {
        let pane =
            |width| egui::Rect::from_min_size(egui::pos2(10.0, 0.0), egui::vec2(width, 500.0));
        assert_eq!(Beside::width(700.0, PageWidth::Normal), None);
        // Room enough beside a centred column: it stays.
        let wide = Beside::new(pane(1600.0), PageWidth::Normal, NOTE_WIDTH);
        assert_eq!((wide.room, wide.column), (0.0, 672.0));
        assert_eq!(wide.x.min, 10.0 + 464.0 + 672.0 + NOTE_GAP);
        // The column moves, then narrows.
        for (width, column) in [(1100.0, 672.0), (900.0, 602.0)] {
            let note = Beside::width(width, PageWidth::Normal).unwrap();
            let beside = Beside::new(pane(width), PageWidth::Normal, note);
            assert_eq!((beside.column, beside.room), (column, note + NOTE_GAP));
            assert!(beside.x.max <= 10.0 + width - NOTE_EDGE);
        }
    }
}
