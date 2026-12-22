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

/// The glue of each piece of inline text that has any, by the source start of
/// the piece's event.
pub fn glue_index(
    events: &[(pulldown_cmark::Event<'_>, Range<usize>)],
) -> HashMap<usize, Box<str>> {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let mut index = HashMap::new();
    // The last piece, while nothing but inline tags came after it.
    let mut before: Option<usize> = None;
    for (event, span) in events {
        match event {
            Event::Text(text) | Event::Code(text) => {
                if let Some(before) = before {
                    let run = leading_run(text);
                    if !run.is_empty() {
                        index.insert(before, run.into());
                    }
                }
                before = (!text.ends_with(char::is_whitespace)).then_some(span.start);
            }
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. })
            | Event::End(
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link,
            ) => {}
            _ => before = None,
        }
    }
    index
}

/// [`egui::Label::layout_in_ui`], with room for `glue` after the last word.
///
/// When the label's last row has none, the label is laid out again that much
/// narrower, so its last word moves to the next row and the glue finds room
/// beside it. A word that fills a whole row stays where it was.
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
) -> (Pos2, Arc<egui::Galley>, egui::Response) {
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
        return (pos, galley, response);
    }
    let mut label = egui::Label::new(job).selectable(selectable);
    if let Some(sense) = sense {
        label = label.sense(sense);
    }
    label.layout_in_ui(ui)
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
    let needed: f32 = 1.0
        + ui.fonts_mut(|fonts| {
            glue.chars()
                .chain([' '])
                .map(|c| fonts.glyph_width(&font, c))
                .sum::<f32>()
        });

    let fits = |galley: &egui::Galley| {
        let last = galley.rows.last();
        last.is_some_and(|row| row.rect().right() + needed <= width)
    };
    if !fits(&galley) {
        job.wrap.max_width = width - needed;
        let narrower = ui.fonts_mut(|fonts| fonts.layout_job(job));
        if fits(&narrower) {
            return Some((pos, narrower));
        }
    }
    Some((pos, galley))
}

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
    use super::leading_run;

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
}
