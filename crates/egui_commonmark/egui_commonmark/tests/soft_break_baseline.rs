//! Issue #369: in a hard-wrapped paragraph (single line breaks in the
//! source), the text after each line break sat lower than the words before it
//! on the same row, with a font whose own height is more than the body line
//! height.
//!
//! egui's `Label` gives a label's first row at least the current row's height
//! (`first_row_min_height`), while its wrapped rows take the text's line
//! height. Two things made that first row taller than the row it joins: the
//! reading column started its rows at the body font's own height, and a soft
//! break was a bare `ui.label(" ")` without the line height, which stretched
//! the row. A system sans-serif taller than 1.5 em is rare; here egui's bundled
//! font with a body line height of 1.0 (below that font's own height) sets up
//! the same condition.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

/// One painted text row: its text and its baseline on screen.
struct Row {
    text: String,
    baseline: f32,
}

fn collect(shape: &Shape, out: &mut Vec<Row>) {
    match shape {
        Shape::Text(t) => {
            for row in &t.galley.rows {
                let Some(first) = row.glyphs.first() else {
                    continue;
                };
                out.push(Row {
                    text: row.glyphs.iter().map(|g| g.chr).collect(),
                    baseline: t.pos.y + row.pos.y + first.pos.y,
                });
            }
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

/// The rows a hard-wrapped paragraph paints in a 600-point column, after a
/// bootstrap pass and two slice passes.
fn rows(markdown: &str, line_height: f32) -> Vec<Row> {
    let ctx = Context::default();
    let mut style = (*ctx.global_style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, egui::FontId::proportional(16.0));
    ctx.set_global_style(style);
    let mut cache = CommonMarkCache::default();
    let input = || RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
        ..Default::default()
    };
    let mut rows = Vec::new();
    for _ in 0..3 {
        let full = ctx.run_frame(input(), |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(600))
                    .line_height(line_height)
                    .show_scrollable("soft-break", ui, &mut cache, markdown);
            });
        });
        rows.clear();
        for clipped in full.shapes {
            collect(&clipped.shape, &mut rows);
        }
    }
    rows
}

const HARD_WRAPPED: &str = "The goal is to import the familiar world built over more than 35 \
years, while improving\nits flexibility, security, and maintainability. Existing MUF\nprograms \
will need rewriting, currently intended primarily in JavaScript; the\nextension design can \
accommodate other languages.";

/// The baselines of the painted rows, grouped into screen rows: two text
/// pieces whose baselines differ by less than half the line height share a
/// row, and must then share the baseline exactly.
fn assert_rows_share_baselines(rows: &[Row], line: f32) {
    let mut lines: Vec<(f32, Vec<&Row>)> = Vec::new();
    for row in rows {
        match lines
            .iter_mut()
            .find(|(top, _)| (row.baseline - *top).abs() < 0.5 * line)
        {
            Some((_, members)) => members.push(row),
            None => lines.push((row.baseline, vec![row])),
        }
    }
    assert!(
        lines.len() >= 3,
        "the paragraph should wrap onto several rows"
    );
    for (_, members) in &lines {
        let first = members[0].baseline;
        for member in members {
            assert_eq!(
                member.baseline,
                first,
                "{:?} sits {} pt off the baseline of {:?} on the same row",
                member.text,
                member.baseline - first,
                members[0].text
            );
        }
    }
    // And the rows are one line height apart, the first one included.
    let mut baselines: Vec<f32> = lines.iter().map(|(_, m)| m[0].baseline).collect();
    baselines.sort_by(f32::total_cmp);
    for pair in baselines.windows(2) {
        assert_eq!(pair[1] - pair[0], line, "rows {baselines:?}");
    }
}

#[test]
fn text_after_a_soft_break_keeps_the_rows_baseline_with_a_tall_font() {
    // 16 pt at a line height of 1.0: shorter than the bundled font's own height.
    let rows = rows(HARD_WRAPPED, 1.0);
    assert_rows_share_baselines(&rows, 16.0);
}

#[test]
fn text_after_a_soft_break_keeps_the_rows_baseline_at_the_usual_line_height() {
    let rows = rows(HARD_WRAPPED, 1.5);
    assert_rows_share_baselines(&rows, 24.0);
}

#[test]
fn a_soft_break_is_a_space_in_the_texts_own_style() {
    // Two source lines that fit one row read as one line with a space between.
    let rows = rows("alpha\nbeta", 1.0);
    let text: String = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(text, "alpha beta");
    assert!(rows.iter().all(|r| r.baseline == rows[0].baseline));
}
