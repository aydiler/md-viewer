//! A footnote definition is one block for the viewport slice and progressive
//! measurement (devlog 138).
//!
//! A footnote definition turns the newline rules off for its body. Split points
//! were recorded inside it like anywhere else, and a pass starting there begins
//! from a fresh renderer with the rules on: the note's paragraphs then moved
//! (one 405 pt lower than one pass from the top lays it out).

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::{header_position_key, scroll_cache};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
/// Tall enough that one viewport holds the whole fixture: its slice starts
/// at the top and lays everything out in one pass.
const WHOLE_HEIGHT: f32 = 200_000.0;
const BLOCKS: usize = 300;

/// Prose with a footnote reference, then a long footnote definition: a
/// paragraph, a quote, a list and many more paragraphs, then text after it.
fn document() -> String {
    let mut md = String::from("# Notes\n\nText with a long note[^long].\n\n");
    for k in 0..40 {
        md.push_str(&format!("Body paragraph {k} before the note.\n\n"));
    }
    md.push_str("[^long]: The note opens here.\n\n");
    md.push_str("    > a quote inside the note\n\n");
    md.push_str("    - note item a\n    - note item b\n\n");
    for k in 0..BLOCKS {
        md.push_str(&format!("    Note paragraph {k} goes on.\n\n"));
    }
    md.push_str("After the note.\n\n## Closing\n\nClosing paragraph.\n");
    md
}

#[allow(dead_code)]
struct Frame {
    /// Painted text and its screen x.
    xs: Vec<(String, f32)>,
    /// Painted line segments: x and content y range.
    bars: Vec<(f32, f32, f32)>,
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
    Frame { texts, xs, bars }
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
fn a_slice_inside_a_footnote_paints_where_one_pass_lays_out() {
    let md = document();
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in [
        "a quote inside the note",
        "note item b",
        "Note paragraph 100 ",
        "Note paragraph 250 ",
        "After the note.",
    ] {
        let frame = at(
            &ctx,
            &mut cache,
            &md,
            reference_y(&reference, needle) - 200.0,
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 5,
            "only {compared} texts compared at {needle:?}"
        );
    }
}

#[test]
fn measuring_a_long_footnote_in_steps_ends_with_the_one_shot_geometry() {
    let md = document();
    let reference = one_shot_geometry(&md, WIDTH);
    // The heading, the text and the 40 body paragraphs before the note; the
    // whole footnote definition as one block; the paragraph, heading and
    // closing paragraph after it.
    assert_eq!(reference.splits.len(), 42 + 1 + 3, "split points");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert_same_geometry(&geometry(&mut cache, &md), &reference, "progressive");
}
/// Split points, the extent and heading positions.
#[derive(Debug, PartialEq)]
struct Geometry {
    splits: Vec<(usize, f32, f32)>,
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

/// The case found in devlog 136: a long quote inside a footnote definition.
#[test]
fn a_slice_inside_a_long_quote_in_a_footnote_paints_where_one_pass_lays_out() {
    let mut md = String::from("# Notes\n\nText with a note[^q].\n\n[^q]: The note opens here.\n\n");
    for k in 0..400 {
        md.push_str(&format!("    > note quote {k} line\n    >\n"));
    }
    md.push_str("\nAfter the note.\n");
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in ["note quote 150 ", "note quote 333 ", "After the note."] {
        let frame = at(
            &ctx,
            &mut cache,
            &md,
            reference_y(&reference, needle) - 200.0,
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 3,
            "only {compared} texts compared at {needle:?}"
        );
    }
}

/// Content y of a text in a one-pass layout.
fn y_of(texts: &[(String, f32)], needle: &str) -> f32 {
    reference_y(texts, needle)
}

/// A footnote definition turns the newline rules off so its first paragraph
/// sits on the note number's row; its later blocks are laid out on rows of
/// their own, as outside a footnote (devlog 138).
#[test]
fn a_footnotes_later_blocks_start_on_their_own_rows() {
    let md = "Text with a note[^1].\n\n[^1]: First note paragraph.\n\n    Second note paragraph.\n\n    > quoted line one\n    >\n    > quoted line two\n\nAfter the note.\n";
    let texts = one_pass(md, WIDTH);
    let first = y_of(&texts, "First note");
    let second = y_of(&texts, "Second note");
    let quote_one = y_of(&texts, "quoted line one");
    let quote_two = y_of(&texts, "quoted line two");
    let after = y_of(&texts, "After the note");
    assert!(
        second > first + 10.0,
        "the second paragraph ({second}) shares the first's row ({first})"
    );
    assert!(
        quote_one > second + 10.0,
        "the quote ({quote_one}) shares the second paragraph's row ({second})"
    );
    assert!(
        quote_two > quote_one + 10.0,
        "the quote's lines share a row ({quote_one}, {quote_two})"
    );
    assert!(after > quote_two + 10.0);
    assert_eq!([first, second, quote_one, quote_two, after], PINNED_MULTI);
}

/// Measured on this branch and checked on screen (devlog 138): 30 pt between
/// the note's paragraphs, as between top-level paragraphs.
/// The quote takes 10 pt less since devlog 250.
const PINNED_MULTI: [f32; 5] = [30.0, 60.0, 100.0, 130.0, 170.0];

/// Footnotes of one paragraph are laid out as before (content y measured on
/// `main`).
#[test]
fn single_paragraph_footnotes_keep_their_layout() {
    let md = "Text with notes[^a] and[^b].\n\n[^a]: The first note.\n\n[^b]: The second note.\n\nAfter the notes.\n";
    let texts = one_pass(md, WIDTH);
    let ys: Vec<f32> = ["The first note", "The second note", "After the notes"]
        .iter()
        .map(|needle| y_of(&texts, needle))
        .collect();
    assert_eq!(ys, PINNED_SINGLE);
}

const PINNED_SINGLE: [f32; 3] = [30.0, 60.0, 90.0];
