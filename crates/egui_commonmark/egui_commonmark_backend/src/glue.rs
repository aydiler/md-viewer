//! Keeps a word together with the text that follows it without a space
//! (md-viewer devlog 243).
//!
//! Prose is one label per styled piece, and egui wraps each label on its own:
//! in `**new shop**, and`, the word "shop" could end a row that had no room
//! for the comma, which then started the next one. A piece is therefore laid
//! out knowing the *glue*, the text that must stay on its last row.

use egui::{pos2, Pos2, Sense, Ui};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Longer runs are not kept whole, only the punctuation they start with.
const MAX_RUN_CHARS: usize = 16;

/// How much of what follows an opening bracket is kept beside it.
const MAX_OPENED_CHARS: usize = 56;

/// The start of `next` that belongs to the word before it: everything up to
/// the first space. Of a long run, or one in a script that breaks between
/// characters, only the punctuation in front. Empty when nothing sticks.
pub fn leading_run(next: &str) -> &str {
    let run = next.split(char::is_whitespace).next().unwrap_or("");
    let breaks_inside = |c: char| c >= '\u{2E80}';
    if run.chars().count() <= MAX_RUN_CHARS && !run.chars().any(breaks_inside) {
        return run;
    }
    let end = run
        .char_indices()
        .take(MAX_RUN_CHARS)
        .find(|&(_, c)| c.is_alphanumeric())
        .map_or(run.len(), |(at, _)| at);
    let punctuation = &run[..end];
    if punctuation.chars().count() < MAX_RUN_CHARS {
        punctuation
    } else {
        ""
    }
}

/// Whether `text` ends with a bracket or quote that opens what comes next. A
/// row never ends with one (md-viewer devlog 248).
fn ends_with_opener(text: &str) -> bool {
    let mut back = text.chars().rev();
    match back.next() {
        Some('(' | '[' | '{' | '“' | '„' | '‚' | '«' | '‹' | '¿' | '¡') => true,
        Some('"' | '\'' | '‘') => back.next().is_none_or(char::is_whitespace),
        _ => false,
    }
}

/// The glue of each piece of inline text that has any, by the source start of
/// the piece's event.
pub fn glue_index(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
) -> HashMap<usize, Box<str>> {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let mut index = HashMap::new();
    // The last piece, while nothing but inline tags came after it.
    let mut before: Option<(usize, bool)> = None;
    for (event, span) in events {
        match event {
            Event::Text(text) | Event::Code(text) => {
                if let Some((before, opens)) = before {
                    let first = text.split(char::is_whitespace).next().unwrap_or("");
                    let run = if opens && first.chars().count() <= MAX_OPENED_CHARS {
                        first
                    } else {
                        leading_run(text)
                    };
                    if !run.is_empty() {
                        index.insert(before, run.into());
                    }
                }
                before = (!text.ends_with(char::is_whitespace)).then(|| {
                    let opens = matches!(event, Event::Text(_)) && ends_with_opener(text);
                    (span.start, opens)
                });
            }
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Superscript
                | Tag::Subscript,
            )
            | Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Superscript
                | TagEnd::Subscript,
            ) => {}
            _ => before = None,
        }
    }
    index
}

/// [`egui::Label::layout_in_ui`], with room for `glue` after the last word.
///
/// When the label's last row has none, its last word moves to a row of its
/// own and the glue finds room beside it. A word that has the row for itself
/// already stays where it was.
///
/// Only the first row of a label that takes clicks takes the keyboard: egui
/// makes every row a widget, so a link over two rows was two Tab stops, the
/// second without a name.
///
/// `glue` is `None` in a table cell: its height was measured with egui's own
/// layout, so it is laid out like that.
pub fn layout_label(
    ui: &mut Ui,
    job: egui::text::LayoutJob,
    sense: Option<Sense>,
    selectable: bool,
    glue: Option<&str>,
    body: Option<BodyRow>,
) -> (Pos2, Arc<egui::Galley>, egui::Response) {
    let shift = body.map_or((0.0, 0.0), |body| body.shift(ui, &job));
    if let Some((pos, galley)) = wrapped(ui, &job, glue) {
        // From here on what the wrapping branch of `Label::layout_in_ui` does.
        let mut sense = sense.unwrap_or_else(|| {
            if ui.memory(|mem| mem.options.screen_reader) {
                Sense::focusable_noninteractive()
            } else {
                Sense::hover()
            }
        });
        if selectable {
            let mut select = if ui.input(|i| i.has_touch_screen()) {
                Sense::click()
            } else {
                Sense::click_and_drag()
            };
            select -= Sense::FOCUSABLE;
            sense |= select;
        }
        let first = galley.rows[0]
            .rect_without_leading_space()
            .translate(pos.to_vec2());
        let mut response = ui.allocate_rect(first, sense);
        response.set_intrinsic_size(galley.intrinsic_size());
        let rest = sense - Sense::FOCUSABLE;
        for row in galley.rows.iter().skip(1) {
            response |= ui.allocate_rect(row.rect().translate(pos.to_vec2()), rest);
        }
        return (pos, lowered(galley, shift), response);
    }
    let mut label = egui::Label::new(job).selectable(selectable);
    if let Some(sense) = sense {
        label = label.sense(sense);
    }
    let (pos, galley, response) = label.layout_in_ui(ui);
    (pos, lowered(galley, shift), response)
}

/// How the body text around a piece in another font is laid out, so that the
/// piece stands on the same line (md-viewer devlog 248): egui centres each
/// font in the row, which put links and inline code a pixel higher.
#[derive(Clone, Debug)]
pub struct BodyRow {
    /// The font of the text around the piece: a heading can have its own.
    pub font: egui::FontId,
    /// `None` for the font's own.
    pub line_height: Option<f32>,
    pub valign: egui::Align,
}

impl BodyRow {
    /// How far down the first row of `job` has to move, and its other rows.
    fn shift(self, ui: &Ui, job: &egui::text::LayoutJob) -> (f32, f32) {
        let Some(section) = job.sections.first() else {
            return (0.0, 0.0);
        };
        let own = section.format.clone();
        let body = egui::TextFormat {
            font_id: self.font,
            line_height: self.line_height,
            valign: self.valign,
            ..Default::default()
        };
        let baseline = |format: &egui::TextFormat, height: f32| {
            let mut job = egui::text::LayoutJob::single_section("x".to_owned(), format.clone());
            job.first_row_min_height = height;
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            galley.rows[0]
                .glyphs
                .first()
                .map_or(0.0, |glyph| glyph.pos.y)
        };
        let down = |height: f32| baseline(&body, height) - baseline(&own, height);
        (down(ui.cursor().height()), down(0.0))
    }

    /// Keep the rows of a link as low as the line around it (md-viewer devlog
    /// 268). It has no line height, and in a font taller than its line it made
    /// its row higher: the text after it, centred in that row, stood lower
    /// than the text before.
    ///
    /// egui underlines at the row's bottom, which is then too near the
    /// letters. Returns how far below the baseline the line belongs, for the
    /// caller to draw; `None` if the rows were low enough.
    pub(crate) fn limit_rows(&self, ui: &Ui, job: &mut egui::text::LayoutJob) -> Option<f32> {
        let line_height = self.line_height?;
        let mut below = None;
        for section in &mut job.sections {
            let format = &mut section.format;
            let natural = egui::text::LayoutJob::single_section("x".to_owned(), format.clone());
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(natural));
            let row = &galley.rows[0];
            if row.height() > line_height {
                format.line_height = Some(line_height);
                let baseline = row.glyphs.first().map_or(0.0, |glyph| glyph.pos.y);
                below = Some((row.height() - baseline).max(below.unwrap_or(0.0)));
            }
        }
        if below.is_some() {
            for section in &mut job.sections {
                section.format.underline = egui::Stroke::NONE;
            }
        }
        below
    }
}

/// Underline the words of each row of `galley`, `below` points under their
/// baseline.
pub(crate) fn underline_rows(
    ui: &Ui,
    pos: Pos2,
    galley: &egui::Galley,
    below: f32,
    stroke: egui::Stroke,
) {
    for row in &galley.rows {
        let words = || row.glyphs.iter().filter(|glyph| !glyph.chr.is_whitespace());
        let Some(first) = words().next() else {
            continue;
        };
        let left = words().map(|glyph| glyph.pos.x).fold(f32::MAX, f32::min);
        let right = words().map(|glyph| glyph.max_x()).fold(f32::MIN, f32::max);
        let origin = pos + row.pos.to_vec2();
        let mut y = origin.y + first.pos.y + below;
        stroke.round_center_to_pixel(ui.ctx().pixels_per_point(), &mut y);
        ui.painter()
            .hline(origin.x + left..=origin.x + right, y, stroke);
    }
}

fn lowered(mut galley: Arc<egui::Galley>, (first, rest): (f32, f32)) -> Arc<egui::Galley> {
    if first != 0.0 || rest != 0.0 {
        for (index, row) in Arc::make_mut(&mut galley).rows.iter_mut().enumerate() {
            row.pos.y += if index == 0 { first } else { rest };
        }
    }
    galley
}

/// The label's layout after what its row holds so far, narrower if the glue
/// needs it and that helps. `None` where labels do not wrap that way.
fn wrapped(
    ui: &Ui,
    job: &egui::text::LayoutJob,
    glue: Option<&str>,
) -> Option<(Pos2, Arc<egui::Galley>)> {
    let layout = ui.layout();
    let width = ui.available_width();
    if job.sections.is_empty()
        || ui.wrap_mode() != egui::TextWrapMode::Wrap
        || layout.main_dir() != egui::Direction::LeftToRight
        || !layout.main_wrap()
        || !width.is_finite()
    {
        return None;
    }
    let mut job = job.clone();
    job.wrap.max_width = width;
    job.first_row_min_height = ui.cursor().height();
    job.halign = egui::Align::Min;
    job.justify = false;
    job.sections[0].leading_space = width - ui.available_size_before_wrap().x;
    let pos = pos2(ui.max_rect().left(), ui.cursor().top());
    let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job.clone()));
    let Some(glue) = glue else {
        return Some((pos, galley));
    };
    if galley.rows.first()?.glyphs.is_empty() && job.text.starts_with(' ') {
        // The space had no room beside the piece before it and would indent
        // the next row. It stays in the text, too narrow to see.
        hide_first_space(&mut job);
        galley = ui.fonts_mut(|fonts| fonts.layout_job(job.clone()));
    }
    if glue.is_empty() || job.text.is_empty() || job.text.ends_with(char::is_whitespace) {
        return Some((pos, galley));
    }

    let font = egui::FontId::new(
        job.sections[0].format.font_id.size,
        egui::TextStyle::Body.resolve(ui.style()).family,
    );
    // The space after the glue too: epaint breaks a row only after a space
    // that fits on it. And a point for egui's rounding of positions.
    let width_in = |font: &egui::FontId| {
        ui.fonts_mut(|fonts| {
            let glyphs = glue.chars().chain([' ']);
            glyphs.map(|c| fonts.glyph_width(font, c)).sum::<f32>()
        })
    };
    // What a bracket opens is mostly code.
    let code = egui::FontId::new(font.size, egui::FontFamily::Monospace);
    let opened = ends_with_opener(&job.text);
    let glue_width = width_in(&font).max(if opened { width_in(&code) } else { 0.0 });
    // Inline code has some room of its own on both sides.
    let needed = 1.0 + glue_width + 2.0 * CODE_PAD;

    let fits = |galley: &egui::Galley| {
        let last = galley.rows.last();
        last.is_some_and(|row| row.rect().right() + needed <= width)
    };
    if !fits(&galley) {
        let words = job.text.trim_start().len();
        let space = job
            .text
            .rfind(' ')
            .filter(|at| *at > job.text.len() - words);
        if let Some(space) = space {
            // A break in the space's place, and only there: the rows above
            // keep their whole width.
            let mut broken = job.clone();
            broken.text.replace_range(space..=space, "\n");
            let mut moved = ui.fonts_mut(|fonts| fonts.layout_job(broken));
            if moved.rows.len() == galley.rows.len() + 1 {
                // The text itself, to copy and to find words in, has a space.
                Arc::make_mut(&mut moved).job = Arc::new(job);
                return Some((pos, moved));
            }
            return Some((pos, galley));
        }
        job.wrap.max_width = width - needed;
        let narrower = ui.fonts_mut(|fonts| fonts.layout_job(job));
        if fits(&narrower) {
            return Some((pos, narrower));
        }
    }
    Some((pos, galley))
}

/// The room inline code has on each side, which its chip fills.
pub const CODE_PAD: f32 = 3.0;

/// Give the job's first character, a space, a section with next to no width.
fn hide_first_space(job: &mut egui::text::LayoutJob) {
    let first = &mut job.sections[0];
    let mut space = first.clone();
    space.format.font_id.size = 1.0;
    space.format.extra_letter_spacing = 0.0;
    if first.byte_range.end <= first.byte_range.start + 1 {
        *first = space;
        return;
    }
    let after = first.byte_range.start + 1;
    space.byte_range.end = after;
    first.byte_range.start = after;
    first.leading_space = 0.0;
    job.sections.insert(0, space);
}

#[cfg(test)]
mod tests {
    use super::{ends_with_opener, leading_run};

    #[test]
    fn a_run_ends_at_a_space_and_long_ones_keep_their_punctuation() {
        assert_eq!(leading_run(", and"), ",");
        assert_eq!(leading_run("'s shop"), "'s");
        assert_eq!(leading_run(" and"), "");
        assert_eq!(leading_run(""), "");
        assert_eq!(leading_run("),https://example.org/long"), "),");
        assert_eq!(leading_run("https://example.org/long"), "");
        assert_eq!(leading_run("。次の文"), "。");
        assert_eq!(leading_run("は次の文"), "");
    }

    #[test]
    fn a_quote_opens_only_after_a_space() {
        assert!(ends_with_opener("a step ("));
        assert!(ends_with_opener("called \""));
        assert!(!ends_with_opener("called \"it\""));
        assert!(!ends_with_opener("(a)"));
    }
}
