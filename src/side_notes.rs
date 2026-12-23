//! Footnotes beside the text (devlog 261): each stands at the line that
//! refers to it, in one column with the comments ([`crate::comments`]), so
//! that the reader need not go to the end of the document and back.

use std::{ops::Range, sync::Arc};

use egui_commonmark_extended::{CommonMarkCache, FootnoteIndex};

use crate::{comments::one_line, egui, icons};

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
    pub(crate) notes: Vec<SideNote>,
    /// The reference whose note is pointed at, or that is itself.
    pub(crate) lit: Option<usize>,
}

/// What a click on a side note asks for.
pub(crate) enum Click {
    /// Bring it to its line.
    Front,
    /// Go to the footnote itself, at the end of the document.
    Definition,
    Link(String),
}

impl SideNotes {
    /// Whether these are not the footnotes the cache has.
    pub(crate) fn stale(&self, cache: &CommonMarkCache) -> bool {
        !Arc::ptr_eq(&self.of, &cache.footnotes())
    }

    pub(crate) fn update(&mut self, cache: &CommonMarkCache) {
        if self.stale(cache) {
            self.of = cache.footnotes();
            self.notes = side_notes(&self.of);
            self.lit = None;
        }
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
    pub(crate) fn label(&self) -> &str {
        &self.label
    }

    /// About how high it is in a column `width` wide.
    pub(crate) fn height(&self, width: f32) -> f32 {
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
    pub(crate) fn height_shown(&self, ui: &egui::Ui) -> f32 {
        ui.painter().layout_job(self.job(ui, false).0).size().y
    }

    /// Draw it in the width there is.
    pub(crate) fn show(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        lit: bool,
    ) -> (egui::Response, Option<Click>) {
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
            .map(|note| (note.at, note.label(), note.text.as_str()))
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
}
