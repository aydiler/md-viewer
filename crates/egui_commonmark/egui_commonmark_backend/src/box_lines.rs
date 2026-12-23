//! Box-drawing characters in code blocks, drawn as lines (md-viewer devlog
//! 248). A font draws `│` as tall as its letters, but a code block's rows are
//! taller, so the lines of a folder tree had a gap at every row.

use egui::text::{ByteIndex, LayoutJob};
use egui::{pos2, Color32, Pos2, Stroke, Ui};

/// The sides of its cell a character's lines reach.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Arms {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    round: bool,
}

fn arms(c: char) -> Option<Arms> {
    let (up, down, left, right) = match c {
        '─' => (false, false, true, true),
        '│' => (true, true, false, false),
        '┌' | '╭' => (false, true, false, true),
        '┐' | '╮' => (false, true, true, false),
        '└' | '╰' => (true, false, false, true),
        '┘' | '╯' => (true, false, true, false),
        '├' => (true, true, false, true),
        '┤' => (true, true, true, false),
        '┬' => (false, true, true, true),
        '┴' => (true, false, true, true),
        '┼' => (true, true, true, true),
        _ => return None,
    };
    let round = matches!(c, '╭' | '╮' | '╰' | '╯');
    Some(Arms {
        up,
        down,
        left,
        right,
        round,
    })
}

/// The lines to draw over a label once it is laid out.
pub(crate) struct BoxLines {
    /// The label's job, with those characters made invisible.
    job: LayoutJob,
    /// The colour each of them had, in order.
    colors: Vec<Color32>,
}

/// Take the box-drawing characters out of `job`'s sight, if it has any.
pub(crate) fn take(job: &mut LayoutJob) -> Option<BoxLines> {
    if !job.text.chars().any(|c| arms(c).is_some()) {
        return None;
    }
    let mut colors = Vec::new();
    let mut sections = Vec::with_capacity(job.sections.len());
    for section in &job.sections {
        let (start, end) = (section.byte_range.start.0, section.byte_range.end.0);
        let mut from = start;
        let mut hidden = None;
        let mut push = |from: usize, to: usize, hidden: bool| {
            if from == to {
                return;
            }
            let mut piece = section.clone();
            piece.byte_range = ByteIndex(from)..ByteIndex(to);
            if from != start {
                piece.leading_space = 0.0;
            }
            if hidden {
                piece.format.color = Color32::TRANSPARENT;
            }
            sections.push(piece);
        };
        for (at, c) in job.text[start..end].char_indices() {
            let is_box = arms(c).is_some();
            if is_box {
                colors.push(section.format.color);
            }
            if hidden.is_some_and(|hidden| hidden != is_box) {
                push(from, start + at, !is_box);
                from = start + at;
            }
            hidden = Some(is_box);
        }
        push(from, end, hidden == Some(true));
    }
    job.sections = sections;
    Some(BoxLines {
        job: job.clone(),
        colors,
    })
}

impl BoxLines {
    /// Draw them for a label that was added with its top left at `pos` and
    /// does not wrap.
    pub(crate) fn paint(self, ui: &Ui, pos: Pos2) {
        let Self { mut job, colors } = self;
        job.wrap.max_width = f32::INFINITY;
        let size = job.sections.first().map_or(14.0, |s| s.format.font_id.size);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let painter = ui.painter();
        let clip = ui.clip_rect();
        let pixel = 1.0 / ui.pixels_per_point();
        let width = (size / 14.0).max(pixel);
        let mut colors = colors.into_iter();
        for row in &galley.rows {
            let rect = row.rect().translate(pos.to_vec2());
            for glyph in &row.glyphs {
                let Some(arms) = arms(glyph.chr) else {
                    continue;
                };
                let color = colors.next().unwrap_or(ui.visuals().text_color());
                if rect.bottom() < clip.top() || rect.top() > clip.bottom() {
                    continue;
                }
                let left = rect.left() + glyph.pos.x;
                let right = left + glyph.advance_width;
                let baseline = rect.top() + glyph.pos.y;
                // As high as the font's own dash.
                let centre = pos2(
                    painter.round_to_pixel_center((left + right) / 2.0),
                    painter.round_to_pixel_center(baseline - size * 0.32),
                );
                let stroke = Stroke::new(width, color);
                if arms.round {
                    let end = pos2(centre.x, if arms.up { rect.top() } else { rect.bottom() });
                    let side = pos2(if arms.left { left } else { right }, centre.y);
                    painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
                        [end, centre, side],
                        false,
                        Color32::TRANSPARENT,
                        stroke,
                    ));
                    continue;
                }
                if arms.up || arms.down {
                    let top = if arms.up { rect.top() } else { centre.y };
                    let bottom = if arms.down { rect.bottom() } else { centre.y };
                    painter.vline(centre.x, top..=bottom, stroke);
                }
                if arms.left || arms.right {
                    let from = if arms.left { left } else { centre.x };
                    let to = if arms.right { right } else { centre.x };
                    painter.hline(from..=to, centre.y, stroke);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_keeps_its_text_and_only_its_lines_vanish() {
        let format = egui::TextFormat::simple(egui::FontId::monospace(14.0), Color32::RED);
        let mut job = LayoutJob::single_section("├── src\n└── é".to_owned(), format);
        let lines = take(&mut job).unwrap();
        assert_eq!(lines.colors, [Color32::RED; 6]);
        let pieces: Vec<_> = job
            .sections
            .iter()
            .map(|s| {
                let text = &job.text[s.byte_range.start.0..s.byte_range.end.0];
                (text, s.format.color == Color32::TRANSPARENT)
            })
            .collect();
        assert_eq!(
            pieces,
            [
                ("├──", true),
                (" src\n", false),
                ("└──", true),
                (" é", false)
            ]
        );
        let mut plain = LayoutJob::simple("a - b".into(), Default::default(), Color32::RED, 9.0);
        assert!(take(&mut plain).is_none());
    }
}
