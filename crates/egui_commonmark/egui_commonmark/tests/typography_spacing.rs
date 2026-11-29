//! Spacing above and below headings and after paragraphs (devlog 143).
//!
//! The document is laid out in a wrapping left-to-right layout, where
//! `ui.add_space` moves the cursor sideways. The spacing settings md-viewer uses
//! (`heading_spacing_above(2.0)`, `heading_spacing_below(0.75)`,
//! `paragraph_spacing(2.0)`) therefore pushed the cursor 2 em or 0.75 em to the
//! right. After a block that ends at the column's right edge, as every
//! right-to-left heading does, that went past the column: the layout's bounds
//! grew, and a table after it was laid out wider than the column. Before the
//! heading, the push made a right-to-left heading start 2 em in from the left
//! edge, so it wrapped earlier than an English heading.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const PANE_WIDTH: f32 = 1000.0;
const COLUMN_WIDTH: usize = 600;

const ENGLISH: &str = "Reference paragraph that is long enough to wrap onto a second \
row of the reading column so that its left edge marks where the column starts.";

const TABLE: &str = "| Key | Value |\n|---|---|\n| a | one |\n| b | two |\n";

#[derive(Debug)]
struct Painted {
    texts: Vec<(String, Rect)>,
    /// Each text's wrap width.
    wraps: Vec<(String, f32)>,
    rects: Vec<Rect>,
}

fn walk(shape: &Shape, out: &mut Painted) {
    match shape {
        Shape::Text(t) => {
            out.texts.push((
                t.galley.job.text.clone(),
                t.galley.rect.translate(t.pos.to_vec2()),
            ));
            out.wraps
                .push((t.galley.job.text.clone(), t.galley.job.wrap.max_width));
        }
        Shape::Rect(r) => out.rects.push(r.rect),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
        _ => {}
    }
}

/// Three frames with md-viewer's spacing settings; the last frame's shapes.
fn render(markdown: &str) -> Painted {
    let ctx = Context::default();
    let mut style = (*ctx.global_style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, egui::FontId::proportional(16.0));
    ctx.set_global_style(style);
    let mut cache = CommonMarkCache::default();
    let mut painted = Painted {
        texts: Vec::new(),
        wraps: Vec::new(),
        rects: Vec::new(),
    };
    for _ in 0..3 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(PANE_WIDTH, 800.0))),
            ..Default::default()
        };
        let full = ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(COLUMN_WIDTH))
                    // As md-viewer: tables may grow to the pane, and are capped
                    // at the layout's right edge (devlog 111).
                    .table_max_width(Some(PANE_WIDTH as usize))
                    .paragraph_spacing(2.0)
                    .heading_spacing_above(2.0)
                    .heading_spacing_below(0.75)
                    .show_scrollable("doc", ui, &mut cache, markdown);
            });
        });
        painted = Painted {
            texts: Vec::new(),
            wraps: Vec::new(),
            rects: Vec::new(),
        };
        for clipped in full.shapes {
            walk(&clipped.shape, &mut painted);
        }
    }
    painted
}

fn text<'a>(painted: &'a Painted, marker: &str) -> &'a Rect {
    &painted
        .texts
        .iter()
        .find(|(t, _)| t.contains(marker))
        .unwrap_or_else(|| panic!("{marker:?} was not painted: {:#?}", painted.texts))
        .1
}

/// (left, right) of the reading column, from the English paragraph.
fn column(painted: &Painted) -> (f32, f32) {
    let left = text(painted, "Reference paragraph").left();
    (left, left + COLUMN_WIDTH as f32)
}

/// The table's frame: the smallest painted rectangle around all its cells.
fn table_frame(painted: &Painted) -> Rect {
    let cells = ["Key", "Value", "one", "two"]
        .iter()
        .fold(Rect::NOTHING, |all, cell| all.union(*text(painted, cell)));
    painted
        .rects
        .iter()
        .filter(|r| r.contains_rect(cells))
        .min_by(|a, b| a.width().total_cmp(&b.width()))
        .copied()
        .unwrap_or_else(|| panic!("no table frame around {cells:?}"))
}

fn assert_table_in_column(doc: &str, what: &str) {
    let painted = render(doc);
    let (left, right) = column(&painted);
    let frame = table_frame(&painted);
    assert!(
        frame.left() >= left - 0.5 && frame.right() <= right + 0.5,
        "{what}: the table {:.1}..{:.1} leaves the column {left:.1}..{right:.1}",
        frame.left(),
        frame.right()
    );
}

#[test]
fn a_table_after_a_right_to_left_heading_stays_in_the_column() {
    assert_table_in_column(
        &format!("{ENGLISH}\n\n## שלום עולם\n\n{TABLE}"),
        "after an RTL heading",
    );
}

#[test]
fn a_table_after_a_right_to_left_paragraph_stays_in_the_column() {
    assert_table_in_column(
        &format!("{ENGLISH}\n\nשלום עולם\n\n{TABLE}"),
        "after an RTL paragraph",
    );
}

#[test]
fn a_table_after_an_english_heading_stays_in_the_column() {
    assert_table_in_column(
        &format!("{ENGLISH}\n\n## Hello world\n\n{TABLE}"),
        "after an English heading",
    );
}

/// A long right-to-left heading wraps at the column's width, as an English
/// one does.
#[test]
fn a_long_right_to_left_heading_wraps_at_the_column_width() {
    let words = "שלום עולם כותרת ארוכה מאוד ".repeat(8);
    let painted = render(&format!("{ENGLISH}\n\n## {words}\n"));
    let (_, right) = column(&painted);
    let heading = text(&painted, "כותרת");
    assert!(
        (heading.right() - right).abs() <= 1.0,
        "the heading ends at {:.1}, the column at {right:.1}",
        heading.right()
    );
    let wrap = painted
        .wraps
        .iter()
        .find(|(t, _)| t.contains("כותרת"))
        .expect("the heading")
        .1;
    assert!(
        (wrap - COLUMN_WIDTH as f32).abs() <= 1.0,
        "the heading wraps at {wrap:.1}, the column is {COLUMN_WIDTH} wide"
    );
}
