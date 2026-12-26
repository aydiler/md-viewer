//! Where the document's text lies on screen and which source bytes it shows
//! (md-viewer devlog 274), for an app that selects text by its source.
//!
//! The labels leave what they drew here while a pass with `text_places`
//! draws; the end of the pass finds the source bytes of those that do not
//! know theirs, and gives the rows to `CommonMarkCache::text_rows`.

use std::ops::Range;
use std::sync::Arc;

use egui::{Galley, Pos2, Rangef, Rect, Response, Ui};
use pulldown_cmark::Event;

/// A piece of a label: its bytes in the label's text and in the source.
pub type TextPiece = (Range<usize>, Option<Range<usize>>);

/// A character on screen.
#[derive(Clone, Debug, PartialEq)]
struct Letter {
    /// The source bytes it shows. Where the source is not the text itself
    /// (`&amp;`), those of the whole piece.
    source: Range<usize>,
    x: Rangef,
    rtl: bool,
}

/// One row of a piece of text on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRow {
    /// Where it lies, cut to what is visible.
    pub rect: Rect,
    letters: Vec<Letter>,
}

impl TextRow {
    /// The source bytes it shows, from its first character to its last.
    pub fn source(&self) -> Range<usize> {
        let start = self.letters.iter().map(|letter| letter.source.start).min();
        let end = self.letters.iter().map(|letter| letter.source.end).max();
        start.unwrap_or(0)..end.unwrap_or(0)
    }

    /// The place between two characters nearest to `x`, as a source byte.
    fn source_at(&self, x: f32) -> usize {
        let away = |letter: &&Letter| (letter.x.min - x).max(x - letter.x.max).max(0.0);
        let Some(near) = self
            .letters
            .iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)))
        else {
            return 0;
        };
        // A piece that is one for the source is taken whole or not at all.
        let whole = self
            .letters
            .iter()
            .filter(|letter| letter.source == near.source)
            .fold(Rangef::NOTHING, |all, letter| {
                Rangef::new(all.min.min(letter.x.min), all.max.max(letter.x.max))
            });
        if (x < whole.center()) == near.rtl {
            near.source.end
        } else {
            near.source.start
        }
    }

    /// The stretches of the row that show bytes of `range`.
    pub fn marked(&self, range: &Range<usize>) -> Vec<Rect> {
        let mut found: Vec<Rangef> = Vec::new();
        for letter in &self.letters {
            if letter.source.end <= range.start || range.end <= letter.source.start {
                continue;
            }
            match found.last_mut() {
                Some(last)
                    if letter.x.min <= last.max + 3.0 && last.min <= letter.x.max + 3.0 =>
                {
                    *last = Rangef::new(last.min.min(letter.x.min), last.max.max(letter.x.max));
                }
                _ => found.push(letter.x),
            }
        }
        found
            .into_iter()
            .map(|x| Rect::from_x_y_ranges(x, self.rect.y_range()).intersect(self.rect))
            .filter(|rect| rect.is_positive())
            .collect()
    }
}

/// The place in the text nearest to `pos` on screen, as a source byte: on
/// the row at its height, else on the one nearest above or below.
pub fn source_at(rows: &[TextRow], pos: Pos2) -> Option<usize> {
    let away = |range: Rangef, at: f32| (range.min - at).max(at - range.max).max(0.0);
    rows.iter()
        .min_by(|a, b| {
            let distance = |row: &TextRow| {
                (
                    away(row.rect.y_range(), pos.y),
                    away(row.rect.x_range(), pos.x),
                )
            };
            let (a, b) = (distance(a), distance(b));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .map(|row| row.source_at(pos.x))
}

#[derive(Clone)]
struct Noted {
    pos: Pos2,
    galley: Arc<Galley>,
    clip: Rect,
    pieces: Vec<TextPiece>,
}

/// What the labels of the pass at hand left.
#[derive(Clone, Default)]
struct Places {
    wanted: bool,
    pressed: bool,
    noted: Vec<Noted>,
    /// The code block being drawn: its lines' source bytes come after it.
    code: Option<(Pos2, Arc<Galley>, Rect)>,
}

fn id() -> egui::Id {
    egui::Id::unique("egui_commonmark_text_places")
}

fn with<R>(ui: &Ui, run: impl FnOnce(&mut Places) -> R) -> R {
    ui.data_mut(|d| run(d.get_temp_mut_or_default::<Places>(id())))
}

/// Before the visible text is drawn.
pub fn begin(ui: &Ui) {
    with(ui, |places| {
        *places = Places {
            wanted: true,
            ..Default::default()
        }
    });
}

pub fn wanted(ui: &Ui) -> bool {
    with(ui, |places| places.wanted)
}

/// Note a label showing `galley` at `pos`, made of `pieces`.
pub fn note(ui: &Ui, response: &Response, pos: Pos2, galley: &Arc<Galley>, pieces: Vec<TextPiece>) {
    let clip = ui.clip_rect();
    let pressed = response.is_pointer_button_down_on();
    with(ui, |places| {
        if places.wanted {
            places.pressed |= pressed;
            places.noted.push(Noted {
                pos,
                galley: Arc::clone(galley),
                clip,
                pieces,
            });
        }
    });
}

/// [`note`] for a label that is one piece.
pub fn note_label(
    ui: &Ui,
    response: &Response,
    pos: Pos2,
    galley: &Arc<Galley>,
    source: Option<Range<usize>>,
) {
    if wanted(ui) {
        let pieces = match source {
            Some(source) => vec![(0..galley.text().len(), Some(source))],
            // Each style of a link's text is found by itself.
            None => galley
                .job
                .sections
                .iter()
                .map(|section| {
                    let bytes = &section.byte_range;
                    (bytes.start.into()..bytes.end.into(), None)
                })
                .collect(),
        };
        note(ui, response, pos, galley, pieces);
    }
}

/// Note the code of a code block, whose lines [`note_code_lines`] brings.
pub(crate) fn note_code(ui: &Ui, response: &Response, job: egui::text::LayoutJob) {
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let clip = ui.clip_rect();
    let pressed = response.is_pointer_button_down_on();
    with(ui, |places| {
        places.pressed |= pressed;
        places.code = Some((response.rect.min, galley, clip));
    });
}

/// The source bytes of the lines of the code block just drawn.
pub fn note_code_lines(ui: &Ui, lines: &[Range<usize>]) {
    with(ui, |places| {
        let Some((pos, galley, clip)) = places.code.take() else {
            return;
        };
        let mut at = 0;
        let pieces = galley
            .text()
            .split_inclusive('\n')
            .zip(lines)
            .map(|(line, source)| {
                let start = at;
                at += line.len();
                let len = line.trim_end_matches('\n').len();
                (start..start + len, Some(source.clone()))
            })
            .collect();
        places.noted.push(Noted {
            pos,
            galley,
            clip,
            pieces,
        });
    });
}

/// The rows noted since [`begin`], in the order of the text, and whether a
/// button is down on one of the labels. `events` holds the events of the
/// blocks on screen, and `text` is the source.
pub fn end(ui: &Ui, text: &str, events: &[(Event<'_>, Range<usize>)]) -> (Vec<TextRow>, bool) {
    let places = with(ui, std::mem::take);
    let mut rows = Vec::new();
    // Labels come in the order of the text: one without its source is looked
    // for after the one before it.
    let mut from = events.first().map_or(0, |(_, span)| span.start);
    let until = events
        .iter()
        .map(|(_, span)| span.end)
        .max()
        .unwrap_or_default();
    for noted in places.noted {
        let shown = noted.galley.text().to_owned();
        let pieces: Vec<(Range<usize>, Range<usize>)> = noted
            .pieces
            .into_iter()
            .filter_map(|(bytes, source)| {
                let source = source.or_else(|| {
                    let part = shown.get(bytes.clone()).filter(|part| !part.is_empty())?;
                    find(text, events, from..until, part)
                })?;
                from = from.max(source.end);
                Some((bytes, source))
            })
            .collect();
        if !pieces.is_empty() {
            add_rows(
                &mut rows,
                text,
                &noted.galley,
                noted.pos,
                noted.clip,
                &pieces,
            );
        }
    }
    (rows, places.pressed)
}

/// The source bytes in `within` of the text `part` as shown: a word for
/// word match, or the text of an event that is written another way there.
fn find(
    text: &str,
    events: &[(Event<'_>, Range<usize>)],
    within: Range<usize>,
    part: &str,
) -> Option<Range<usize>> {
    for (event, span) in events {
        let (Event::Text(shown) | Event::Code(shown)) = event else {
            continue;
        };
        // An end's span starts before it, so the starts are not in order.
        if span.end <= within.start {
            continue;
        }
        let source = text.get(span.clone())?;
        // Written as it is shown, or code between its backticks.
        let there = shown.find(part);
        match source.find(shown.as_ref()) {
            Some(lead) if source.len() == shown.len() || matches!(event, Event::Code(_)) => {
                // A piece may come a second time in the same text.
                let after = within.start.saturating_sub(span.start + lead);
                let next = shown.get(after..).and_then(|rest| rest.find(part));
                if let Some(at) = next.map(|at| at + after).or(there) {
                    let start = span.start + lead + at;
                    return Some(start..start + part.len());
                }
            }
            _ if there.is_some() => return Some(span.clone()),
            _ => {}
        }
    }
    let at = text.get(within.clone())?.find(part)?;
    Some(within.start + at..within.start + at + part.len())
}

/// The rows of `galley` within `clip`, their characters with their source.
fn add_rows(
    rows: &mut Vec<TextRow>,
    text: &str,
    galley: &Galley,
    pos: Pos2,
    clip: Rect,
    pieces: &[(Range<usize>, Range<usize>)],
) {
    let shown = galley.text();
    let mut chars = shown.char_indices();
    let mut piece = 0;
    for row in &galley.rows {
        let rect = row.rect().translate(pos.to_vec2());
        let visible = rect.y_range().intersects(clip.y_range());
        let mut letters = Vec::new();
        for (index, glyph) in row.glyphs.iter().enumerate() {
            let Some((byte, char)) = chars.next() else {
                break;
            };
            if !visible {
                continue;
            }
            while pieces.get(piece).is_some_and(|(bytes, _)| bytes.end <= byte) {
                piece += 1;
            }
            let Some((bytes, source)) = pieces.get(piece).filter(|(bytes, _)| bytes.contains(&byte))
            else {
                continue;
            };
            let same = bytes.len() == source.len()
                && (bytes.len() == 1 || text.get(source.clone()) == shown.get(bytes.clone()));
            let source = if same {
                let at = source.start + byte - bytes.start;
                at..at + char.len_utf8()
            } else {
                source.clone()
            };
            let left = row.pos.x + glyph.pos.x;
            let cursor = row.pos.x + row.x_offset(index.into());
            let x = Rangef::new(left, row.pos.x + glyph.max_x());
            letters.push(Letter {
                source,
                x: Rangef::new(x.min + pos.x, x.max + pos.x),
                rtl: cursor > left + 0.01,
            });
        }
        if row.ends_with_newline {
            chars.next();
        }
        if letters.is_empty() {
            continue;
        }
        let x = letters.iter().fold(Rangef::NOTHING, |all, letter| {
            Rangef::new(all.min.min(letter.x.min), all.max.max(letter.x.max))
        });
        let rect = Rect::from_x_y_ranges(x, rect.y_range()).intersect(clip);
        if rect.is_positive() {
            rows.push(TextRow { rect, letters });
        }
    }
}
