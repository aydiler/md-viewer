//! A table inside a blockquote is drawn as a table (devlog 229).
//!
//! Both quote paths, the open frame of a top-level quote (`quote_event`,
//! devlog 136) and the collected events of alerts and of quotes in list
//! items (`quote_events`), laid their events out through `event()` alone.
//! `table()`, which takes a table's events, draws it and leaves table mode,
//! runs only from `process_event`. So the cells of a quoted table were drawn
//! as one run of text, and `is_table` stayed set for the rest of the
//! document: no split point after the quote, no paragraph rows.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::scroll_cache;
use egui_commonmark_extended::{tables_parsed_for_test, CommonMarkCache, CommonMarkViewer};
use std::time::Instant;

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
/// Tall enough that one viewport holds the whole fixture.
const WHOLE_HEIGHT: f32 = 200_000.0;

const TABLE: &str =
    "| Head A | Head B |\n|---|---|\n| cell a1 | cell b1 |\n| cell a2 | cell b2 |\n";

/// `TABLE` with every line prefixed, as a container writes it.
fn quoted_table(prefix: &str) -> String {
    TABLE
        .lines()
        .map(|line| format!("{prefix}{line}\n"))
        .collect()
}

/// The same table in each container that lays a quote's events out:
/// a top-level quote (open frame), an alert and a quote in a list item
/// (collected), and a quote nested in a top-level quote.
fn containers() -> Vec<(&'static str, String)> {
    vec![
        (
            "top-level quote",
            format!(
                "# Doc\n\n> Before the table.\n>\n{}\nAfter.\n",
                quoted_table("> ")
            ),
        ),
        (
            "alert",
            format!(
                "# Doc\n\n> [!NOTE]\n> Before the table.\n>\n{}\nAfter.\n",
                quoted_table("> ")
            ),
        ),
        (
            "quote in a list item",
            format!(
                "# Doc\n\n- item\n\n  > Before the table.\n  >\n{}\nAfter.\n",
                quoted_table("  > ")
            ),
        ),
        (
            "nested quote",
            format!(
                "# Doc\n\n> Outer quote.\n>\n> > Before the table.\n> >\n{}\nAfter.\n",
                quoted_table("> > ")
            ),
        ),
    ]
}

struct Painted {
    /// Text, screen x, content y.
    texts: Vec<(String, f32, f32)>,
}

impl Painted {
    fn at(&self, text: &str) -> (f32, f32) {
        let mut found = self.texts.iter().filter(|(t, _, _)| t == text);
        match (found.next(), found.next()) {
            (Some((_, x, y)), None) => (*x, *y),
            _ => panic!(
                "{text:?} is not painted once: {:?}",
                self.texts.iter().map(|(t, _, _)| t).collect::<Vec<_>>()
            ),
        }
    }
}

fn collect(shape: &Shape, origin: f32, texts: &mut Vec<(String, f32, f32)>) {
    match shape {
        Shape::Text(text) => texts.push((
            text.galley.text().to_owned(),
            text.pos.x + text.galley.rect.left(),
            text.pos.y + text.galley.rect.top() - origin,
        )),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, origin, texts)),
        _ => {}
    }
}

fn render(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    height: f32,
    progressive: bool,
    offset: Option<f32>,
) -> Painted {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(WIDTH + 40.0, height),
        )),
        ..Default::default()
    };
    let mut out = None;
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(WIDTH);
            out = Some(
                CommonMarkViewer::new()
                    .default_width(Some(WIDTH as usize))
                    .progressive_measure(progressive)
                    .pending_scroll_offset(offset)
                    .show_scrollable("doc", ui, cache, md),
            );
        });
    });
    let out = out.expect("panel ran once");
    let origin = out.inner_rect.top() - out.state.clamped_offset().y;
    let mut texts = Vec::new();
    for clipped in full.shapes {
        collect(&clipped.shape, origin, &mut texts);
    }
    Painted { texts }
}

/// The whole document laid out in one viewport, settled.
fn whole(md: &str) -> Painted {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    for _ in 0..3 {
        render(&ctx, &mut cache, md, WHOLE_HEIGHT, false, None);
    }
    render(&ctx, &mut cache, md, WHOLE_HEIGHT, false, None)
}

#[test]
fn a_table_in_every_kind_of_quote_is_drawn_as_a_table() {
    for (what, md) in containers() {
        let parsed = tables_parsed_for_test();
        let painted = whole(&md);
        let (head_a_x, head_a_y) = painted.at("Head A");
        let (head_b_x, _) = painted.at("Head B");
        let (a1_x, a1_y) = painted.at("cell a1");
        let (b1_x, b1_y) = painted.at("cell b1");
        let (a2_x, a2_y) = painted.at("cell a2");
        let (b2_x, b2_y) = painted.at("cell b2");
        // Rows: each below the one before, its cells on one line.
        assert!(
            a1_y > head_a_y + 5.0 && a2_y > a1_y + 5.0,
            "{what}: rows at {head_a_y:.1}, {a1_y:.1}, {a2_y:.1}: not one below the other"
        );
        assert!(
            (b1_y - a1_y).abs() <= 1.0 && (b2_y - a2_y).abs() <= 1.0,
            "{what}: a row's cells are not on one line"
        );
        // Columns: each column's cells share an x, the second right of the first.
        for x in [a1_x, a2_x] {
            assert!(
                (x - head_a_x).abs() <= 1.0,
                "{what}: first column at {head_a_x:.1}, a cell at {x:.1}"
            );
        }
        for x in [b1_x, b2_x] {
            assert!(
                (x - head_b_x).abs() <= 1.0,
                "{what}: second column at {head_b_x:.1}, a cell at {x:.1}"
            );
        }
        assert!(head_b_x > head_a_x + 20.0, "{what}: columns overlap");
        // `table()` parsed it, once, and skipped its events on later frames.
        assert_eq!(
            tables_parsed_for_test() - parsed,
            1,
            "{what}: tables parsed from their events"
        );
        // The text after the quote is drawn below the table.
        let (_, after_y) = painted.at("After.");
        assert!(
            after_y > a2_y + 5.0,
            "{what}: the text after the quote overlaps the table"
        );
    }
}

fn paragraphs_after(container: &str) -> String {
    let mut md = format!("# Doc\n\n{container}\n");
    for i in 0..200 {
        md.push_str(&format!("Paragraph {i} after the quote.\n\n"));
    }
    md
}

/// The split points recorded in the document's scroll cache.
fn split_points(md: &str) -> usize {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    for _ in 0..3 {
        render(&ctx, &mut cache, md, VIEWPORT_HEIGHT, false, None);
    }
    scroll_cache(&mut cache, &Id::unique("doc"))
        .split_points
        .len()
}

#[test]
fn the_blocks_after_a_quoted_table_have_split_points() {
    for (what, container) in [
        (
            "top-level quote",
            format!("> Before.\n>\n{}", quoted_table("> ")),
        ),
        (
            "alert",
            format!("> [!NOTE]\n> Before.\n>\n{}", quoted_table("> ")),
        ),
        (
            "quote in a list item",
            format!("- item\n\n  > Before.\n  >\n{}", quoted_table("  > ")),
        ),
    ] {
        let splits = split_points(&paragraphs_after(&container));
        // One after each paragraph; none after a leaked table mode.
        assert!(
            splits >= 190,
            "{what}: {splits} split points for a document of 200 paragraphs after the quote"
        );
    }
}

#[test]
fn the_text_after_a_quote_ending_in_a_table_is_spaced_as_after_any_quote() {
    for (what, ends_in_table, ends_in_paragraph) in [
        (
            "alert",
            format!("> [!NOTE]\n> Before.\n>\n{}", quoted_table("> ")),
            "> [!NOTE]\n> Before.\n>\n> Only a paragraph.\n".to_owned(),
        ),
        (
            "top-level quote",
            format!("> Before.\n>\n{}", quoted_table("> ")),
            "> Before.\n>\n> Only a paragraph.\n".to_owned(),
        ),
        (
            "quote in a list item",
            format!("- item\n\n  > Before.\n  >\n{}", quoted_table("  > ")),
            "- item\n\n  > Before.\n  >\n  > Only a paragraph.\n".to_owned(),
        ),
    ] {
        let gaps = |md: &str| {
            let painted = whole(md);
            let ys: Vec<f32> = (0..4)
                .map(|i| painted.at(&format!("Paragraph {i} after the quote.")).1)
                .collect();
            let xs: Vec<f32> = (0..4)
                .map(|i| painted.at(&format!("Paragraph {i} after the quote.")).0)
                .collect();
            (ys.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>(), xs)
        };
        let (table_gaps, table_xs) = gaps(&paragraphs_after(&ends_in_table));
        let (plain_gaps, plain_xs) = gaps(&paragraphs_after(&ends_in_paragraph));
        for (t, p) in table_gaps.iter().zip(&plain_gaps) {
            assert!(
                (t - p).abs() <= 0.5,
                "{what}: paragraphs after a table {table_gaps:?} apart, after a paragraph {plain_gaps:?}"
            );
        }
        for (t, p) in table_xs.iter().zip(&plain_xs) {
            assert!(
                (t - p).abs() <= 0.5,
                "{what}: paragraphs after a table at x {table_xs:?}, after a paragraph {plain_xs:?}"
            );
        }
    }
}

/// A 300-row quoted table, every seventh note wrapping.
fn long_quoted_table() -> String {
    let mut md = String::from(
        "# Quoted table\n\nIntro.\n\n> Before the table.\n>\n> | Key | Note |\n> |---|---|\n",
    );
    for i in 0..300 {
        let long = if i % 7 == 0 {
            ", a longer note that wraps in a capped column at the reading width"
        } else {
            ""
        };
        md.push_str(&format!("> | key_{i} | note for row {i}{long} |\n"));
    }
    md.push_str("\nAfter the quote.\n");
    md
}

/// The find bar's match in a quoted table row that is not laid out gets the
/// row's position, as in a table outside a quote (devlog 135).
#[test]
fn a_match_deep_in_a_quoted_table_has_its_rows_position() {
    let md = long_quoted_table();
    let needle = "note for row 250";
    let start = md.find(needle).expect("fixture");
    let range = start..start + needle.len();
    for progressive in [false, true] {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        for _ in 0..4 {
            render(&ctx, &mut cache, &md, VIEWPORT_HEIGHT, progressive, None);
        }
        cache.set_search_ranges(vec![range.clone()]);
        cache.set_active_search_range(Some(range.clone()));
        let mut computed = None;
        for _ in 0..40 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(WIDTH + 40.0, VIEWPORT_HEIGHT),
                )),
                ..Default::default()
            };
            ctx.run_frame(input, |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    ui.set_max_width(WIDTH);
                    CommonMarkViewer::new()
                        .default_width(Some(WIDTH as usize))
                        .progressive_measure(progressive)
                        .measure_to_source(Some(range.start))
                        .show_scrollable("doc", ui, &mut cache, &md);
                });
            });
            if let Some(y) = cache.active_search_y() {
                computed = Some(y);
                break;
            }
        }
        let computed = computed
            .unwrap_or_else(|| panic!("progressive={progressive}: no position for the match"));
        cache.forget_active_search_y();
        render(
            &ctx,
            &mut cache,
            &md,
            VIEWPORT_HEIGHT,
            progressive,
            Some((computed - 200.0).max(0.0)),
        );
        let mut painted = Painted { texts: Vec::new() };
        for _ in 0..3 {
            painted = render(&ctx, &mut cache, &md, VIEWPORT_HEIGHT, progressive, None);
        }
        assert!(
            painted.texts.iter().any(|(t, _, _)| t.contains(needle)),
            "progressive={progressive}: the match is not painted after scrolling to {computed:.1}"
        );
        let laid_out = cache
            .active_search_y()
            .unwrap_or_else(|| panic!("progressive={progressive}: the match was not laid out"));
        assert!(
            (computed - laid_out).abs() <= 1.0,
            "progressive={progressive}: computed at {computed:.1}, laid out at {laid_out:.1}"
        );
    }
}

/// About 1 MB of sections with a quoted table near the top.
fn megabyte_with_a_quoted_table() -> String {
    let mut md = format!(
        "# Big\n\n> A quote with a table.\n>\n{}\n",
        quoted_table("> ")
    );
    let mut section = 0;
    while md.len() < 1_000_000 {
        md.push_str(&format!(
            "## Section {section}\n\nParagraph {section} with prose text that wraps onto a second \
             row at the reading width of the window, and a little more.\n\n- item one of {section}\n\
             - item two of {section}\n\n"
        ));
        section += 1;
    }
    md
}

/// Timing for the devlog: the first frame and a painted frame at the middle.
/// `cargo test --release --test quote_tables -- --ignored --nocapture`
#[test]
#[ignore]
fn timing_a_megabyte_with_a_quoted_table() {
    let md = megabyte_with_a_quoted_table();
    let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let mut first = Vec::new();
    let mut middle = Vec::new();
    let mut shown = String::new();
    for _ in 0..5 {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let t = Instant::now();
        render(&ctx, &mut cache, &md, VIEWPORT_HEIGHT, true, None);
        first.push(ms(t));
        // Measure to the end, then scroll to the middle and settle there.
        for _ in 0..3000 {
            render(&ctx, &mut cache, &md, VIEWPORT_HEIGHT, true, None);
            if scroll_cache(&mut cache, &Id::unique("doc"))
                .measure_frontier
                .is_none()
            {
                break;
            }
        }
        let extent = scroll_cache(&mut cache, &Id::unique("doc"))
            .page_size
            .map_or(0.0, |s| s.y);
        render(
            &ctx,
            &mut cache,
            &md,
            VIEWPORT_HEIGHT,
            true,
            Some(extent / 2.0),
        );
        render(&ctx, &mut cache, &md, VIEWPORT_HEIGHT, true, None);
        let mut frames = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            let painted = render(&ctx, &mut cache, &md, VIEWPORT_HEIGHT, true, None);
            frames.push(ms(t));
            shown = painted
                .texts
                .iter()
                .find(|(text, _, _)| text.starts_with("Section"))
                .map(|(text, _, y)| format!("{text} at {y:.0} of {extent:.0}"))
                .unwrap_or_default();
        }
        middle.push(median(frames));
    }
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    println!(
        "{} bytes: first frame {:.1} ms, painted frame at the middle ({shown}) {:.1} ms (median of 5); load {}",
        md.len(),
        median(first),
        median(middle),
        load.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
    );
}
