//! A long top-level blockquote is split between its blocks (devlog 136).
//!
//! A quote was one block: it was laid out in one `egui::Frame` closure, every
//! frame with part of it on screen laid out all of it, and the first frame
//! measured all of it. Now a pass may start or stop between two top-level
//! blocks of a top-level quote, reopening the quote's frame and bar. It must
//! lay the quote out exactly as one pass from the top does.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::{header_position_key, scroll_cache};
use egui_commonmark_extended::{quote_events_laid_out_for_test, CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
/// Tall enough that one viewport holds the whole fixture: its slice starts
/// at the top and lays everything out in one pass.
const WHOLE_HEIGHT: f32 = 200_000.0;
const BLOCKS: usize = 1500;

/// One long top-level quote: paragraphs (every fifth wraps), a heading every
/// 100 blocks, a code block, a nested list, a right-to-left paragraph and,
/// near the end, a nested quote; then a paragraph and an alert after it.
/// Every block's text is unique so painted positions can be matched by text.
fn document(edited: Option<usize>) -> String {
    let mut md = String::from("# Quotes\n\nIntro paragraph before the quote.\n\n");
    for i in 0..BLOCKS {
        let extra = if Some(i) == edited {
            " with words added by an edit that make this paragraph wrap onto another line \
             at the fixture's width"
        } else {
            ""
        };
        if i % 100 == 50 {
            md.push_str(&format!("> ### Quote heading {i}\n>\n"));
        } else if i == 120 {
            md.push_str("> ```\n> code in the quote\n> ```\n>\n");
        } else if i == 130 {
            md.push_str("> - nested item a\n> - nested item b\n>\n");
        } else if i == 140 {
            md.push_str(&format!("> פסקה בעברית מספר {i}\n>\n"));
        } else if i == BLOCKS - 20 {
            md.push_str("> > nested quote line\n> >\n> > nested quote second line\n>\n");
        } else if i % 5 == 0 {
            md.push_str(&format!(
                "> quote paragraph {i} is long enough to wrap onto a second row at the fixture's \
                 reading width{extra}\n>\n"
            ));
        } else {
            md.push_str(&format!("> quote paragraph {i} short{extra}\n>\n"));
        }
    }
    md.push_str("\nA paragraph after the quote.\n\n> [!NOTE]\n> An alert after the quote.\n\n## After the quotes\n\nClosing paragraph.\n");
    md
}

struct Frame {
    /// Painted text and its screen x.
    xs: Vec<(String, f32)>,
    /// Painted line segments: x and content y range.
    bars: Vec<(f32, f32, f32)>,
    /// Events laid out inside quotes during the frame.
    quoted: usize,
    /// Painted text and its content y (screen y minus the content top).
    texts: Vec<(String, f32)>,
}

#[derive(Clone, Copy)]
struct View {
    height: f32,
    width: f32,
    offset: Option<f32>,
    progressive: bool,
}

const SETTLED: View = View {
    height: VIEWPORT_HEIGHT,
    width: WIDTH,
    offset: None,
    progressive: false,
};

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(view.width + 40.0, view.height),
        )),
        ..Default::default()
    };
    let before = quote_events_laid_out_for_test();
    let mut out = None;
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(view.width);
            out = Some(
                CommonMarkViewer::new()
                    .default_width(Some(view.width as usize))
                    .progressive_measure(view.progressive)
                    .progressive_measure_blocks(view.progressive.then_some(2))
                    .pending_scroll_offset(view.offset)
                    .show_scrollable("doc", ui, cache, md),
            );
        });
    });
    let out = out.expect("panel ran once");
    let origin = out.inner_rect.top() - out.state.clamped_offset().y;
    let mut texts = Vec::new();
    let mut xs = Vec::new();
    let mut bars = Vec::new();
    for clipped in full.shapes {
        collect_texts(&clipped.shape, origin, &mut texts);
        collect_extras(&clipped.shape, origin, &mut xs, &mut bars);
    }
    Frame {
        texts,
        xs,
        bars,
        quoted: quote_events_laid_out_for_test() - before,
    }
}

fn collect_texts(shape: &Shape, origin: f32, texts: &mut Vec<(String, f32)>) {
    match shape {
        Shape::Text(text) => texts.push((
            text.galley.text().to_owned(),
            text.pos.y + text.galley.rect.top() - origin,
        )),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, origin, texts)),
        _ => {}
    }
}

fn collect_extras(
    shape: &Shape,
    origin: f32,
    xs: &mut Vec<(String, f32)>,
    bars: &mut Vec<(f32, f32, f32)>,
) {
    match shape {
        Shape::Text(text) => xs.push((
            text.galley.text().to_owned(),
            text.pos.x + text.galley.rect.left(),
        )),
        Shape::LineSegment { points, .. } if (points[0].x - points[1].x).abs() < 0.5 => {
            bars.push((points[0].x, points[0].y - origin, points[1].y - origin));
        }
        Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|s| collect_extras(s, origin, xs, bars)),
        _ => {}
    }
}

/// Content y of every painted text, laid out in one pass from the top.
fn one_pass(md: &str, width: f32) -> Vec<(String, f32)> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View {
        height: WHOLE_HEIGHT,
        width,
        ..SETTLED
    };
    for _ in 0..3 {
        render(&ctx, &mut cache, md, view);
    }
    render(&ctx, &mut cache, md, view).texts
}

/// Every text painted in `frame` that the reference paints once, at the
/// reference's content y within 1 pt. Returns how many were compared.
fn assert_same_positions(frame: &Frame, reference: &[(String, f32)], what: &str) -> usize {
    let mut compared = 0;
    for (text, y) in &frame.texts {
        let mut matches = reference.iter().filter(|(t, _)| t == text);
        let (Some((_, expected)), None) = (matches.next(), matches.next()) else {
            continue;
        };
        assert!(
            (y - expected).abs() <= 1.0,
            "{what}: {text:?} painted at {y:.1}, one pass lays it out at {expected:.1}"
        );
        compared += 1;
    }
    compared
}

/// Content y of a text in the one-pass reference.
fn reference_y(reference: &[(String, f32)], needle: &str) -> f32 {
    reference
        .iter()
        .find(|(text, _)| text.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not in the reference"))
        .1
}

fn settle(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) {
    for _ in 0..4 {
        render(ctx, cache, md, view);
    }
}

fn at(ctx: &Context, cache: &mut CommonMarkCache, md: &str, offset: f32) -> Frame {
    let view = View {
        offset: Some(offset.max(0.0)),
        ..SETTLED
    };
    render(ctx, cache, md, view);
    render(
        ctx,
        cache,
        md,
        View {
            offset: None,
            ..view
        },
    )
}

#[test]
fn scrolling_a_long_quote_lays_out_only_the_blocks_near_the_viewport() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in [
        "quote paragraph 400 ",
        "quote paragraph 900 ",
        "quote paragraph 1300 ",
    ] {
        let frame = at(
            &ctx,
            &mut cache,
            &md,
            reference_y(&reference, needle) - 100.0,
        );
        assert!(
            frame.texts.iter().any(|(text, _)| text.contains(needle)),
            "{needle:?} is not painted"
        );
        // A block is about three events; a viewport shows a few dozen.
        assert!(
            frame.quoted < 300,
            "a frame at {needle:?} laid out {} events inside the quote",
            frame.quoted
        );
    }
}

#[test]
fn a_slice_inside_a_quote_paints_where_one_pass_lays_out() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in [
        "quote paragraph 3 ",
        "code in the quote",
        "nested item b",
        "פסקה בעברית",
        "quote paragraph 401 ",
        "Quote heading 750",
        "quote paragraph 1203 ",
        "nested quote line",
        "quote paragraph 1499 ",
        "A paragraph after the quote.",
        "An alert after the quote.",
    ] {
        let frame = at(
            &ctx,
            &mut cache,
            &md,
            reference_y(&reference, needle) - 200.0,
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 10,
            "only {compared} texts compared at {needle:?}"
        );
    }
}

/// Split points, quote boundaries, the extent and heading positions.
#[derive(Debug, PartialEq)]
struct Geometry {
    splits: Vec<(usize, f32, f32)>,
    boundaries: Vec<usize>,
    page_height: f32,
    headers: Vec<Option<f32>>,
}

fn heading_starts(md: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    for (event, span) in
        pulldown_cmark::Parser::new_ext(md, pulldown_cmark::Options::all()).into_offset_iter()
    {
        if let pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. }) = event {
            starts.push(span.start);
        }
    }
    starts
}

fn geometry(cache: &mut CommonMarkCache, md: &str) -> Geometry {
    let headers = heading_starts(md)
        .into_iter()
        .map(|start| cache.get_header_position(&header_position_key(start)))
        .collect();
    let sc = scroll_cache(cache, &Id::unique("doc"));
    Geometry {
        splits: sc
            .split_points
            .iter()
            .map(|(index, start, end)| (*index, start.y, end.y))
            .collect(),
        boundaries: sc.quote_boundaries.iter().copied().collect(),
        page_height: sc.page_size.map_or(0.0, |s| s.y),
        headers,
    }
}

fn one_shot_geometry(md: &str, width: f32) -> Geometry {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View { width, ..SETTLED };
    for _ in 0..3 {
        render(&ctx, &mut cache, md, view);
    }
    geometry(&mut cache, md)
}

fn measuring(cache: &mut CommonMarkCache) -> bool {
    scroll_cache(cache, &Id::unique("doc"))
        .measure_frontier
        .is_some()
}

fn run_to_completion(ctx: &Context, cache: &mut CommonMarkCache, md: &str, width: f32) -> usize {
    let view = View {
        width,
        progressive: true,
        ..SETTLED
    };
    for frame in 1..=5000 {
        render(ctx, cache, md, view);
        if !measuring(cache) {
            // One more frame paints the top again.
            render(ctx, cache, md, view);
            return frame;
        }
    }
    panic!("progressive measurement did not finish");
}

fn assert_same_geometry(progressive: &Geometry, reference: &Geometry, what: &str) {
    let indices = |g: &Geometry| g.splits.iter().map(|s| s.0).collect::<Vec<_>>();
    assert_eq!(
        indices(progressive),
        indices(reference),
        "{what}: split point event indices differ"
    );
    assert_eq!(
        progressive.boundaries, reference.boundaries,
        "{what}: quote boundaries differ"
    );
    for (p, r) in progressive.splits.iter().zip(&reference.splits) {
        assert!(
            (p.1 - r.1).abs() <= 1.0 && (p.2 - r.2).abs() <= 1.0,
            "{what}: split point at event {} is at {:.1}..{:.1}, one-shot {:.1}..{:.1}",
            p.0,
            p.1,
            p.2,
            r.1,
            r.2
        );
    }
    assert!(
        (progressive.page_height - reference.page_height).abs() <= 1.0,
        "{what}: extent {:.1}, one-shot {:.1}",
        progressive.page_height,
        reference.page_height
    );
    for (i, (p, r)) in progressive
        .headers
        .iter()
        .zip(&reference.headers)
        .enumerate()
    {
        let (Some(p), Some(r)) = (p, r) else {
            panic!("{what}: heading {i} position progressive {p:?}, one-shot {r:?}");
        };
        assert!(
            (p - r).abs() <= 1.0,
            "{what}: heading {i} at {p:.1}, one-shot {r:.1}"
        );
    }
}

#[test]
fn measuring_a_long_quote_in_steps_ends_with_the_one_shot_geometry() {
    let md = document(None);
    let reference = one_shot_geometry(&md, WIDTH);
    // A boundary between each two top-level blocks of the quote, its nested
    // quote among them (devlog 265); none inside the nested quote.
    assert_eq!(
        reference.boundaries.len(),
        BLOCKS - 1,
        "quote boundaries recorded"
    );
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frames = run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert!(frames > 5, "measurement finished in {frames} frames");
    assert_same_geometry(&geometry(&mut cache, &md), &reference, "progressive");
}

#[test]
fn the_first_frame_stops_measuring_inside_a_long_quote() {
    let md = document(None);
    let quote_end = md.find("\nA paragraph after").expect("fixture");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    render(
        &ctx,
        &mut cache,
        &md,
        View {
            progressive: true,
            ..SETTLED
        },
    );
    let frontier = scroll_cache(&mut cache, &Id::unique("doc"))
        .measure_frontier
        .expect("still measuring after frame 1");
    assert!(
        frontier.src_end < quote_end / 4,
        "frame 1 measured to byte {} of the {quote_end}-byte quote",
        frontier.src_end
    );
}

#[test]
fn changes_while_measuring_inside_a_quote_end_with_the_one_shot_geometry() {
    let md = document(None);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View {
        progressive: true,
        ..SETTLED
    };
    for _ in 0..3 {
        render(&ctx, &mut cache, &md, view);
    }
    assert!(measuring(&mut cache), "still measuring the quote");
    let narrow = 380.0;
    run_to_completion(&ctx, &mut cache, &md, narrow);
    assert_same_geometry(
        &geometry(&mut cache, &md),
        &one_shot_geometry(&md, narrow),
        "after a resize",
    );
    let edited = document(Some(2));
    for _ in 0..3 {
        render(
            &ctx,
            &mut cache,
            &edited,
            View {
                width: narrow,
                ..view
            },
        );
    }
    assert!(measuring(&mut cache), "still measuring the edited quote");
    run_to_completion(&ctx, &mut cache, &edited, narrow);
    assert_same_geometry(
        &geometry(&mut cache, &edited),
        &one_shot_geometry(&edited, narrow),
        "after an edit",
    );
}

/// Painted texts in the reference with their screen x.
fn one_pass_xs(md: &str) -> Vec<(String, f32)> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View {
        height: WHOLE_HEIGHT,
        ..SETTLED
    };
    for _ in 0..3 {
        render(&ctx, &mut cache, md, view);
    }
    render(&ctx, &mut cache, md, view).xs
}

#[test]
fn a_slice_inside_a_quote_keeps_the_quotes_indent_and_bar() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let reference_xs = one_pass_xs(&md);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in [
        "quote paragraph 401 ",
        "Quote heading 750",
        "quote paragraph 1203 ",
        "A paragraph after the quote.",
        "Closing paragraph.",
    ] {
        let top = reference_y(&reference, needle) - 200.0;
        let frame = at(&ctx, &mut cache, &md, top);
        let mut compared = 0;
        for (text, x) in &frame.xs {
            let mut matches = reference_xs.iter().filter(|(t, _)| t == text);
            let (Some((_, expected)), None) = (matches.next(), matches.next()) else {
                continue;
            };
            assert!(
                (x - expected).abs() <= 1.0,
                "{needle}: {text:?} painted at x {x:.1}, one pass at {expected:.1}"
            );
            compared += 1;
        }
        assert!(
            compared >= 10,
            "only {compared} x positions compared at {needle:?}"
        );
        if !needle.starts_with("Quote") && !needle.starts_with("quote") {
            continue;
        }
        // One bar runs through the whole viewport, without a gap at the top.
        let bottom = top + VIEWPORT_HEIGHT;
        assert!(
            frame
                .bars
                .iter()
                .any(|(_, from, to)| *from <= top && *to >= bottom),
            "{needle}: no bar covers the viewport {top:.0}..{bottom:.0}: {:?}",
            frame.bars
        );
    }
}

#[test]
fn an_alert_and_a_quote_in_a_list_item_render_as_before() {
    let md = "# Doc\n\n> [!NOTE]\n> The alert body.\n\n- item\n\n  > quoted in an item\n\nAfter.\n";
    let frame = one_pass(md, WIDTH);
    let texts: Vec<&str> = frame.iter().map(|(text, _)| text.as_str()).collect();
    assert!(
        texts.contains(&"Note"),
        "the alert's title is not painted: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("[!NOTE]")),
        "the alert marker is painted: {texts:?}"
    );
    assert!(texts.iter().any(|t| t.contains("The alert body.")));
    assert!(texts.iter().any(|t| t.contains("quoted in an item")));
}

/// After an edit, the event indices that were boundaries inside a quote can be
/// ordinary paragraph boundaries. A pass starting there must not reopen a
/// quote that is gone: the paragraphs would move 10 pt right, into a frame.
#[test]
fn an_edit_that_removes_the_quote_forgets_its_boundaries() {
    // The same number of events before each boundary: the quote adds one
    // Start(BlockQuote), the heading of the plain version one inline code.
    let blocks = 400;
    let mut quote = String::from("# T\n\n");
    let mut plain = String::from("# T `c`\n\n");
    for k in 0..blocks {
        quote.push_str(&format!("> entry {k}\n>\n"));
        plain.push_str(&format!("entry {k}\n\n"));
    }

    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &quote, SETTLED);
    let quote_boundaries: Vec<usize> = scroll_cache(&mut cache, &Id::unique("doc"))
        .quote_boundaries
        .iter()
        .copied()
        .collect();
    assert!(
        quote_boundaries.len() > blocks / 2,
        "the quote recorded no boundaries"
    );

    let reference = one_pass(&plain, WIDTH);
    let reference_xs = one_pass_xs(&plain);
    settle(&ctx, &mut cache, &plain, SETTLED);
    let sc = scroll_cache(&mut cache, &Id::unique("doc"));
    let reused = sc
        .split_points
        .iter()
        .filter(|(index, _, _)| quote_boundaries.contains(index))
        .count();
    assert!(
        reused > blocks / 2,
        "the fixture must put paragraph boundaries where the quote's were ({reused} shared)"
    );
    assert!(
        sc.quote_boundaries.is_empty(),
        "quote boundaries outlived the quote"
    );

    for needle in ["entry 150", "entry 333"] {
        let frame = at(
            &ctx,
            &mut cache,
            &plain,
            reference_y(&reference, needle) - 200.0,
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 10,
            "only {compared} texts compared at {needle:?}"
        );
        for (text, x) in &frame.xs {
            if let Some((_, expected)) = reference_xs.iter().find(|(t, _)| t == text) {
                assert!(
                    (x - expected).abs() <= 1.0,
                    "{needle}: {text:?} at x {x:.1}, one pass at {expected:.1}"
                );
            }
        }
    }
}

/// A viewport that starts just below a boundary inside the quote: the slice
/// starts at that boundary, and its part of the bar must reach the slice's
/// top, or the bar shows a gap at the top of the pane.
#[test]
fn the_bar_has_no_gap_where_a_slice_starts_inside_the_quote() {
    let md = document(None);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    let sc = scroll_cache(&mut cache, &Id::unique("doc"));
    let boundaries: Vec<f32> = sc
        .split_points
        .iter()
        .filter(|(index, _, _)| sc.quote_boundaries.contains(index))
        .map(|(_, _, end)| end.y)
        .collect();
    for pick in [boundaries.len() / 3, boundaries.len() / 2] {
        let top = boundaries[pick] + 2.0;
        let frame = at(&ctx, &mut cache, &md, top);
        assert!(
            frame
                .bars
                .iter()
                .any(|(_, from, to)| *from <= top && *to >= top + VIEWPORT_HEIGHT),
            "no bar covers the viewport from {top:.1}: {:?}",
            frame.bars
        );
    }
}

/// A footnote definition turns the newline rules off, and a pass starting
/// inside its quote would not know: such a quote is laid out in one piece
/// and records no quote boundaries. (Slices that start inside a footnote
/// definition are wrong on `main` already; devlog 136.)
#[test]
fn a_quote_in_a_footnote_is_not_split() {
    let mut md = String::from("# Notes\n\nText with a note[^q].\n\n[^q]: The note opens here.\n\n");
    for k in 0..200 {
        md.push_str(&format!("    > note quote {k} line\n    >\n"));
    }
    md.push_str("\nAfter the note.\n");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    let boundaries = scroll_cache(&mut cache, &Id::unique("doc"))
        .quote_boundaries
        .len();
    assert_eq!(boundaries, 0, "a quote in a footnote was split");
}

/// The Xvfb comparison document of devlog 136: a list inside the quote, then
/// a nested quote that ends the quote's frame, then a list item with a quote.
fn mixed_document() -> String {
    let mut md = vec![
        "# Quote document".to_string(),
        String::new(),
        "Intro paragraph before the quote.".to_string(),
        String::new(),
    ];
    for i in 0..600 {
        if i % 100 == 50 {
            md.push(format!("> ### Quote heading {i}"));
            md.push(">".into());
        } else if i == 120 {
            md.extend(["> ```", "> code in the quote", "> ```", ">"].map(String::from));
        } else if i == 130 {
            md.extend(["> - nested item a", "> - nested item b", ">"].map(String::from));
        } else if i == 140 {
            md.push(format!("> פסקה בעברית מספר {i}"));
            md.push(">".into());
        } else if i == 580 {
            md.extend(
                [
                    "> > nested quote line",
                    "> >",
                    "> > nested quote second line",
                    ">",
                ]
                .map(String::from),
            );
        } else if i % 5 == 0 {
            md.push(format!(
                "> quote paragraph {i} is long enough to wrap onto a second row at the reading \
                 width of the window, so the quote has rows of two heights"
            ));
            md.push(">".into());
        } else {
            md.push(format!("> quote paragraph {i} short"));
            md.push(">".into());
        }
    }
    md.extend(
        [
            "",
            "A paragraph after the quote.",
            "",
            "> [!NOTE]",
            "> An alert after the quote.",
            "",
            "- item",
            "",
            "  > quoted in an item",
            "",
            "## After the quotes",
            "",
            "Closing paragraph.",
            "",
        ]
        .map(String::from),
    );
    md.join("\n")
}

#[test]
fn measuring_the_mixed_quote_document_in_steps_ends_with_the_one_shot_geometry() {
    let md = mixed_document();
    let reference = one_shot_geometry(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert_same_geometry(&geometry(&mut cache, &md), &reference, "progressive");
}

const TABLE_BLOCKS: usize = 300;

/// One long top-level quote whose every 25th block is a table, the first
/// block included (devlog 229). Every text is unique.
fn document_with_tables() -> String {
    let mut md = String::from("# Tables in a quote\n\nIntro paragraph before the quote.\n\n");
    for i in 0..TABLE_BLOCKS {
        if i % 25 == 0 {
            md.push_str(&format!(
                "> | Key {i} | Value {i} |\n> |---|---|\n> | key {i} a | value {i} a |\n\
                 > | key {i} b | value {i} b is long enough to wrap in its column at the \
                 fixture's reading width |\n>\n"
            ));
        } else if i % 5 == 0 {
            md.push_str(&format!(
                "> quote paragraph {i} is long enough to wrap onto a second row at the fixture's \
                 reading width\n>\n"
            ));
        } else {
            md.push_str(&format!("> quote paragraph {i} short\n>\n"));
        }
    }
    md.push_str("\nA paragraph after the quote.\n\n## After the quote\n\nClosing paragraph.\n");
    md
}

#[test]
fn measuring_a_quote_with_tables_in_steps_ends_with_the_one_shot_geometry() {
    let md = document_with_tables();
    let reference = one_shot_geometry(&md, WIDTH);
    // A boundary after every block of the quote but its last, tables
    // included: `table()` takes a table's events, its end included, so the
    // boundary is recorded from its `Start(Table)`.
    assert_eq!(
        reference.boundaries.len(),
        TABLE_BLOCKS - 1,
        "quote boundaries recorded"
    );
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frames = run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert!(frames > 5, "measurement finished in {frames} frames");
    assert_same_geometry(&geometry(&mut cache, &md), &reference, "progressive");
}

#[test]
fn a_slice_after_a_table_in_a_quote_paints_where_one_pass_lays_out() {
    let md = document_with_tables();
    let reference = one_pass(&md, WIDTH);
    let reference_xs = one_pass_xs(&md);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in [
        "quote paragraph 1 ",
        "key 100 b",
        "quote paragraph 101 ",
        "quote paragraph 226 ",
        "quote paragraph 299 ",
        "A paragraph after the quote.",
    ] {
        let frame = at(
            &ctx,
            &mut cache,
            &md,
            reference_y(&reference, needle) - 200.0,
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 10,
            "only {compared} texts compared at {needle:?}"
        );
        for (text, x) in &frame.xs {
            let mut matches = reference_xs.iter().filter(|(t, _)| t == text);
            let (Some((_, expected)), None) = (matches.next(), matches.next()) else {
                continue;
            };
            assert!(
                (x - expected).abs() <= 1.0,
                "{needle}: {text:?} painted at x {x:.1}, one pass at {expected:.1}"
            );
        }
    }
}

fn document_with_nested_quotes() -> String {
    let mut md = String::from("Intro paragraph.\n\n");
    for i in 0..120 {
        md.push_str(&format!("> outer paragraph {i}\n>\n"));
        if i % 6 == 0 {
            md.push_str(&format!(
                "> > inner paragraph {i}\n> >\n> > > deepest paragraph {i}\n> >\n> > inner after {i}\n>\n"
            ));
        }
    }
    md.push_str("> > the quote ends inside\n\nAfter the quote.\n\n- item text\n  > quote in item\n  > > inner in item\n  >\n  > outer again\n\n  rest of the item\n\nClosing paragraph.\n");
    md
}

/// The first `End(BlockQuote)` ended the outer quote too, and its later text
/// stood outside (devlog 265).
#[test]
fn a_nested_quote_is_indented_and_its_outer_quote_goes_on_after_it() {
    let xs = one_pass_xs(&document_with_nested_quotes());
    let x = |needle: &str| {
        let found = xs.iter().find(|(text, _)| text.contains(needle));
        found.unwrap_or_else(|| panic!("{needle:?} is missing")).1
    };
    let (page, outer) = (x("After the quote"), x("outer paragraph 5"));
    assert!(outer > page + 4.0);
    for i in [0, 6, 114] {
        assert_eq!(x(&format!("outer paragraph {}", i + 1)), outer);
        let inner = x(&format!("inner paragraph {i}"));
        assert!(inner > outer + 4.0, "{i}");
        assert!(x(&format!("deepest paragraph {i}")) > inner + 4.0, "{i}");
        assert_eq!(x(&format!("inner after {i}")), inner);
    }
    let quoted = x("quote in item");
    assert!(quoted > x("item text") + 4.0);
    assert!(x("inner in item") > quoted + 4.0);
    assert_eq!(x("outer again"), quoted);
    assert_eq!(x("rest of the item"), x("item text"));
}

#[test]
fn a_quote_in_an_item_stands_below_the_items_text() {
    let texts = one_pass("- item text\n  > quoted\n- next item\n", WIDTH);
    let y = |needle: &str| reference_y(&texts, needle);
    assert!(y("quoted") > y("item text") + 10.0);
    assert!(y("next item") > y("quoted") + 10.0);
}

#[test]
fn slices_and_steps_lay_nested_quotes_out_as_one_pass_does() {
    let md = document_with_nested_quotes();
    let mut cache = CommonMarkCache::default();
    let ctx = Context::default();
    run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert_same_geometry(
        &geometry(&mut cache, &md),
        &one_shot_geometry(&md, WIDTH),
        "nested quotes",
    );
    let reference = one_pass(&md, WIDTH);
    let end = reference.iter().map(|(_, y)| *y).fold(0.0, f32::max);
    let (mut offset, mut compared) = (0.0, 0);
    while offset < end {
        let frame = at(&ctx, &mut cache, &md, offset);
        compared += assert_same_positions(&frame, &reference, &format!("offset {offset}"));
        offset += 170.0;
    }
    assert!(compared > 100, "only {compared} positions compared");
}
