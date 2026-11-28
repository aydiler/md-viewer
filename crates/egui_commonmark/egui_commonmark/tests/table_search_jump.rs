//! A find-bar match in a table row that is not laid out still has a position
//! (devlog 135).
//!
//! md-viewer scrolls to a match once the renderer records its y
//! (`CommonMarkCache::active_search_y`). Text records it when it is laid out,
//! but egui_extras skips every table row outside the clip rect, and a table
//! is one block: a match deep inside a large table was never laid out, so
//! the jump stopped at the table's top. The table now computes the matching
//! row's top the way egui_extras places its rows.
//!
//! These tests compare that computed position with the one the matching text
//! records once its row is on screen.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 600.0;

/// A 400-row table whose every seventh note wraps, so row heights differ.
fn table(prefix: &str, rows: usize) -> String {
    let mut md = String::from("| Key | Note | Count |\n|---|---|---:|\n");
    for i in 0..rows {
        let long = if i % 7 == 0 {
            ", a longer note that wraps in a capped column at the reading width of the window"
        } else {
            ""
        };
        md.push_str(&format!(
            "| {prefix}key_{i} | {prefix}note for row {i}{long} | {} |\n",
            i * 3
        ));
    }
    md
}

fn document() -> String {
    format!(
        "# Table document\n\nIntro paragraph before the table.\n\n{}\n## After the table\n\nClosing paragraph mentions a needle after the table.\n",
        table("", 400)
    )
}

fn render(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    progressive: bool,
    offset: Option<f32>,
    measure_to: Option<usize>,
) -> Vec<String> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(WIDTH + 40.0, 800.0),
        )),
        ..Default::default()
    };
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(WIDTH);
            CommonMarkViewer::new()
                .default_width(Some(WIDTH as usize))
                .table_max_width(Some(WIDTH as usize))
                .progressive_measure(progressive)
                .pending_scroll_offset(offset)
                .measure_to_source(measure_to)
                .show_scrollable("doc", ui, cache, md);
        });
    });
    let mut texts = Vec::new();
    for clipped in full.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    texts
}

fn collect_texts(shape: &Shape, texts: &mut Vec<String>) {
    match shape {
        Shape::Text(text) => texts.push(text.galley.text().to_owned()),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, texts)),
        _ => {}
    }
}

/// Make `needle` the active match.
fn activate(cache: &mut CommonMarkCache, md: &str, needle: &str) -> std::ops::Range<usize> {
    let start = md
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not in the document"));
    let range = start..start + needle.len();
    cache.set_search_ranges(vec![range.clone()]);
    cache.set_active_search_range(Some(range.clone()));
    range
}

/// The position recorded the way md-viewer's jump finds it, and the one the
/// match's text records once the jump has scrolled there.
///
/// The jump (`resolve_search_jump` in md-viewer) measures toward the match
/// and, while no position is recorded, scrolls to the match's measured block
/// top, whose slice lays the block out. For a table that is its first rows,
/// not the matching one.
fn computed_and_laid_out(md: &str, needle: &str, progressive: bool) -> (f32, f32) {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    for _ in 0..4 {
        render(&ctx, &mut cache, md, progressive, None, None);
    }
    let range = activate(&mut cache, md, needle);
    let mut computed = None;
    let mut located = false;
    for _ in 0..40 {
        render(&ctx, &mut cache, md, progressive, None, Some(range.start));
        if let Some(y) = cache.active_search_y() {
            computed = Some(y);
            break;
        }
        if !located {
            if let Some(top) = cache.measured_block_top("doc", range.start) {
                render(
                    &ctx,
                    &mut cache,
                    md,
                    progressive,
                    Some(top),
                    Some(range.start),
                );
                located = true;
            }
        }
    }
    let computed = computed.unwrap_or_else(|| {
        panic!("progressive={progressive}: no position recorded for {needle:?} (block located: {located})")
    });
    // Scroll there; the row is laid out and its text records the position.
    cache.forget_active_search_y();
    render(
        &ctx,
        &mut cache,
        md,
        progressive,
        Some((computed - 200.0).max(0.0)),
        None,
    );
    let mut painted = Vec::new();
    for _ in 0..3 {
        painted = render(&ctx, &mut cache, md, progressive, None, None);
    }
    // Only a painted match records its text's own position; otherwise the
    // value read below is the table's computed one again.
    let shown = needle.split(" |").next().unwrap_or(needle).trim();
    assert!(
        painted.iter().any(|text| text.contains(shown)),
        "progressive={progressive}: {shown:?} is not painted after scrolling to {computed:.1}"
    );
    let laid_out = cache.active_search_y().unwrap_or_else(|| {
        panic!("progressive={progressive}: {needle:?} was not laid out after scrolling to it")
    });
    (computed, laid_out)
}

#[track_caller]
fn assert_lands_on_row(md: &str, needle: &str) {
    for progressive in [false, true] {
        let (computed, laid_out) = computed_and_laid_out(md, needle, progressive);
        assert!(
            (computed - laid_out).abs() <= 1.0,
            "progressive={progressive}: {needle:?} computed at {computed:.1}, laid out at {laid_out:.1}"
        );
    }
}

#[test]
fn a_match_deep_inside_a_table_has_its_rows_position() {
    let md = document();
    assert_lands_on_row(&md, "note for row 350");
    // A row after many rows of different heights.
    assert_lands_on_row(&md, "key_399 ");
}

#[test]
fn a_match_in_the_first_rows_or_the_header_lands_there() {
    let md = format!("{}\n\n{}", "Intro.\n\n".repeat(60), table("", 40));
    assert_lands_on_row(&md, "Note |");
    assert_lands_on_row(&md, "key_0 ");
    assert_lands_on_row(&md, "note for row 1");
}

#[test]
fn a_match_after_the_table_is_not_claimed_by_it() {
    let md = document();
    let (computed, laid_out) = computed_and_laid_out(&md, "needle", true);
    // Text after a long table moves by one item spacing (3 px) with the
    // scroll position: egui_extras adds the spacing after the last row when
    // it skips that row, not when it lays it out. That predates this fix;
    // what matters here is that the table does not record this match.
    assert!(
        (computed - laid_out).abs() <= 3.5,
        "the paragraph after the table: computed {computed:.1}, laid out {laid_out:.1}"
    );
}

#[test]
fn a_match_in_the_second_table_lands_in_the_second_table() {
    let md = format!(
        "Intro.\n\n{}\nBetween the tables.\n\n{}\nClosing.\n",
        table("a_", 120),
        table("b_", 120)
    );
    assert_lands_on_row(&md, "b_note for row 90");
}

#[test]
fn a_table_does_not_claim_a_match_far_below_it() {
    // The match is screens below the table: a pass that lays out the table
    // does not reach it, so a position recorded then could only be the
    // table's, and wrong.
    let md = format!(
        "Intro.\n\n{}\n{}Closing paragraph mentions a needle far below the table.\n",
        table("", 30),
        "A paragraph of prose that fills a line or two of the reading column.\n\n".repeat(120)
    );
    for progressive in [false, true] {
        let (computed, laid_out) = computed_and_laid_out(&md, "needle", progressive);
        assert!(
            (computed - laid_out).abs() <= 1.0,
            "progressive={progressive}: the match below the table: computed {computed:.1}, laid out {laid_out:.1}"
        );
    }
}
