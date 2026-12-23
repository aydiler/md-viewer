//! A table measures its cells from width bounds where it can (devlog 160).
//!
//! Opening a 1 MB table shaped every cell to find each column's widest one
//! and each row's height, most of a second. An upper bound on a text's width
//! from its characters' advances settles most cells without shaping: a cell
//! whose bound is below the widest width found so far cannot be the widest,
//! and one whose bound fits its column is one line high. The result must be
//! the layout shaping every cell gives, which these tests compare.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_extended::{
    set_table_width_bounds_for_test, table_texts_shaped_for_test, CommonMarkCache, CommonMarkViewer,
};

/// Small enough for the height optimizer (4,096 cells), so the columns'
/// widths are exact.
const ROWS: usize = 200;
/// Too large for it: the columns take their cells' width bounds.
const LONG_ROWS: usize = 1_000;

/// A table of short and long cells: words, inline code, emphasis, links,
/// accented and Cyrillic text, a few cells the bounds refuse (emoji, right to
/// left, a line break), and one column that wraps.
fn document(rows: usize) -> String {
    let mut md = String::from(
        "# Table\n\nIntro paragraph.\n\n| Key | Date | Value | Note | Mixed |\n|---|---|---|---|---|\n",
    );
    let words = [
        "alpha",
        "beta",
        "gamma",
        "delta",
        "façade",
        "Привет",
        "WWW",
        "iii",
        "naïve",
    ];
    for i in 0..rows {
        let word = words[i % words.len()];
        let value = match i % 7 {
            0 => format!("`value_{i}`"),
            1 => format!("**{word}** and *{word}*"),
            2 => format!("[{word}](page.md) {i}"),
            _ => format!("{word} {i}"),
        };
        let note = (0..(i % 5) * 4 + 1)
            .map(|k| words[(i + k) % words.len()])
            .collect::<Vec<_>>()
            .join(" ");
        let mixed = match i % 11 {
            0 => "😀 emoji".to_owned(),
            3 => "שלום עולם".to_owned(),
            5 => "line<br>break".to_owned(),
            7 => format!("`a_long_code_value_that_is_wider_than_its_column_{i}`"),
            _ => format!("m{i}"),
        };
        let date = format!("2026-{:02}-{:02}", i % 12 + 1, i % 28 + 1);
        md.push_str(&format!(
            "| key_{i} | {date} | {value} | {note} | {mixed} |\n"
        ));
    }
    md.push_str("\n## After\n\nClosing paragraph.\n");
    md
}

struct Frame {
    height: f32,
    texts: Vec<(String, Rect)>,
}

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, offset: Option<f32>) -> Frame {
    let width = 640.0;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(width + 40.0, 900.0),
        )),
        ..Default::default()
    };
    let mut height = 0.0;
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(width);
            height = CommonMarkViewer::new()
                .default_width(Some(width as usize))
                .table_max_width(Some(width as usize))
                .pending_scroll_offset(offset)
                .show_scrollable("doc", ui, cache, md)
                .content_size
                .y;
        });
    });
    let mut texts = Vec::new();
    for clipped in full.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    Frame { height, texts }
}

fn collect_texts(shape: &Shape, texts: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(text) => texts.push((
            text.galley.text().to_owned(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, texts)),
        _ => {}
    }
}

/// The frames of a fresh viewer: settling at the top, then scrolled to the
/// middle and the end of the table. Returns them and the texts shaped.
fn frames(bounds: bool, rows: usize) -> (Vec<Frame>, usize) {
    set_table_width_bounds_for_test(bounds);
    let md = document(rows);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let shaped_before = table_texts_shaped_for_test();
    let mut frames = Vec::new();
    let middle = rows as f32 * 17.0;
    let end = rows as f32 * 34.0;
    for offset in [None, None, None, None, Some(middle), None, Some(end), None] {
        frames.push(render(&ctx, &mut cache, &md, offset));
    }
    let shaped = table_texts_shaped_for_test() - shaped_before;
    set_table_width_bounds_for_test(true);
    (frames, shaped)
}

#[test]
fn a_table_lays_out_the_same_with_width_bounds() {
    let (bounded, bounded_shapes) = frames(true, ROWS);
    let (shaped, all_shapes) = frames(false, ROWS);
    for (index, (with, without)) in bounded.iter().zip(&shaped).enumerate() {
        assert_eq!(
            with.height, without.height,
            "frame {index}: document height"
        );
        assert_eq!(
            with.texts.len(),
            without.texts.len(),
            "frame {index}: painted texts"
        );
        for ((text, rect), (other_text, other_rect)) in with.texts.iter().zip(&without.texts) {
            assert_eq!(text, other_text, "frame {index}");
            assert_eq!(rect, other_rect, "frame {index}: {text:?}");
        }
    }
    // The bottom of the table was painted, not only its top.
    assert!(
        bounded.last().unwrap().texts.iter().any(|(text, _)| text
            .strip_prefix("key_")
            .and_then(|n| n.parse::<usize>().ok())
            .is_some_and(|n| n >= ROWS / 2)),
        "the last frame painted no row near the end of the table"
    );
    // Half of the cells are settled by their bounds. The ones with a `<br>`,
    // a line break since devlog 248, never are.
    assert!(
        bounded_shapes * 10 < all_shapes * 6,
        "shaped {bounded_shapes} texts with bounds, {all_shapes} without"
    );
}

/// Every painted row starts below the text of the row above it: a row height
/// measured too small lets a wrapping cell run into the next row.
fn assert_rows_stacked(frame: &Frame, rows: usize) -> usize {
    let row_rects = |row: usize| -> Option<(Rect, Rect)> {
        let key = format!("key_{row}");
        let top = frame.texts.iter().find(|(text, _)| *text == key)?.1;
        // The row's texts: those between its key and the next key.
        let next = format!("key_{}", row + 1);
        let next_top = frame.texts.iter().find(|(text, _)| *text == next)?.1;
        let bottom = frame
            .texts
            .iter()
            .filter(|(_, rect)| rect.top() >= top.top() - 0.5 && rect.top() < next_top.top() - 0.5)
            .map(|(_, rect)| *rect)
            .fold(top, |a, b| a.union(b));
        Some((bottom, next_top))
    };
    let mut pairs = 0;
    for row in 0..rows - 1 {
        if let Some((row_rect, next)) = row_rects(row) {
            assert!(
                next.top() >= row_rect.bottom() - 0.5,
                "row {} starts at {:.1}, inside row {row}, which ends at {:.1}",
                row + 1,
                next.top(),
                row_rect.bottom()
            );
            pairs += 1;
        }
    }
    pairs
}

#[test]
fn a_long_table_with_bounded_column_widths_stacks_its_rows() {
    let (bounded, bounded_shapes) = frames(true, LONG_ROWS);
    let (_, all_shapes) = frames(false, LONG_ROWS);
    assert!(
        bounded_shapes * 2 < all_shapes,
        "shaped {bounded_shapes} texts with bounds, {all_shapes} without"
    );
    let mut pairs = 0;
    for frame in &bounded {
        pairs += assert_rows_stacked(frame, LONG_ROWS);
    }
    assert!(pairs > 50, "only {pairs} painted row pairs checked");
    // The fitted widths move by about a point, which can change where the
    // wrapping column breaks its lines: the table's height is not compared.
}

#[test]
fn a_long_column_of_dates_is_not_shaped() {
    // Dates all have nearly the same width, so each one's bound is a little
    // above the widest date's shaped width and pruning would shape them all:
    // a long column takes the bounds as the widths instead.
    // Past the optimizer's 4,096 cells.
    let mut md = String::from("| Key | Date |\n|---|---|\n");
    for i in 0..2_100 {
        md.push_str(&format!(
            "| k{i} | 2026-{:02}-{:02} |\n",
            i % 12 + 1,
            i % 28 + 1
        ));
    }
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let before = table_texts_shaped_for_test();
    for _ in 0..4 {
        render(&ctx, &mut cache, &md, None);
    }
    assert_eq!(table_texts_shaped_for_test() - before, 0);
}
