//! Split points between the nested items of one top-level list item
//! (devlog 151).
//!
//! A top-level item used to be laid out as one block: its events were
//! collected and laid out in one wrapping flow, so a document whose single
//! item holds thousands of nested items laid out all of them on every frame
//! that showed any part of it. Now the item's flow stays open across events
//! and a pass may start between two of its nested items. It must lay the
//! item out exactly as one pass from the top does.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::{header_position_key, scroll_cache};
use egui_commonmark_extended::{list_items_started_for_test, CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
/// Tall enough that one viewport holds the whole fixture.
const WHOLE_HEIGHT: f32 = 200_000.0;
const NESTED: usize = 400;
const NUMBERED: usize = 120;
const FIRST_NUMBER: usize = 3;

/// One top-level item holding many nested items (tasks, wrapped text, a
/// deeper level, code blocks), with a paragraph after the nested list; a
/// second top-level item holding a numbered list that starts at 3; headings
/// around them. Every text is unique.
fn document(edited: Option<usize>) -> String {
    let mut md = String::from(
        "# Nested\n\nIntro paragraph.\n\n1. The only big item, holding a nested list\n",
    );
    for i in 0..NESTED {
        let extra = if Some(i) == edited {
            " with words added by an edit that make this item wrap onto another line \
             at the fixture's width"
        } else {
            ""
        };
        if i % 4 == 0 {
            md.push_str(&format!("   - [ ] nested task {i}{extra}\n"));
        } else if i % 9 == 4 {
            md.push_str(&format!(
                "   - nested item {i} whose text is long enough to wrap onto a second row at \
                 the width of this fixture{extra}\n"
            ));
        } else {
            md.push_str(&format!("   - nested item {i} with a few words{extra}\n"));
        }
        if i % 25 == 7 {
            md.push_str(&format!("     - deeper {i} a\n     - deeper {i} b\n"));
        }
        if i % 31 == 11 {
            md.push_str(&format!("     ```\n     code in nested {i}\n     ```\n"));
        }
    }
    md.push_str("\n   Closing paragraph of the big item.\n\n");
    md.push_str("2. Second top-level item, with a numbered list\n\n");
    for i in 0..NUMBERED {
        md.push_str(&format!(
            "   {}. numbered nested {i} here\n",
            FIRST_NUMBER + i
        ));
    }
    md.push_str("\n## After the list\n\nClosing paragraph.\n");
    md
}

struct Frame {
    /// Painted text and its content y (screen y minus the content top).
    texts: Vec<(String, f32)>,
    /// Painted text and its left edge (the pane does not scroll sideways).
    lefts: Vec<(String, f32)>,
    started: usize,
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
    let before = list_items_started_for_test();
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
    let started = list_items_started_for_test() - before;
    let out = out.expect("panel ran once");
    let origin = out.inner_rect.top() - out.state.clamped_offset().y;
    let mut texts = Vec::new();
    let mut lefts = Vec::new();
    for clipped in full.shapes {
        collect_texts(&clipped.shape, origin, &mut texts, &mut lefts);
    }
    Frame {
        texts,
        lefts,
        started,
    }
}

fn collect_texts(
    shape: &Shape,
    origin: f32,
    texts: &mut Vec<(String, f32)>,
    lefts: &mut Vec<(String, f32)>,
) {
    match shape {
        Shape::Text(text) => {
            texts.push((
                text.galley.text().to_owned(),
                text.pos.y + text.galley.rect.top() - origin,
            ));
            lefts.push((
                text.galley.text().to_owned(),
                text.pos.x + text.galley.rect.left(),
            ));
        }
        Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|s| collect_texts(s, origin, texts, lefts)),
        _ => {}
    }
}

/// Left edge of every painted text, laid out in one pass from the top.
fn one_pass_lefts(md: &str, width: f32) -> Vec<(String, f32)> {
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
    render(&ctx, &mut cache, md, view).lefts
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

/// Split points, item resumes, the extent and heading positions.
#[derive(Debug, PartialEq)]
struct Geometry {
    splits: Vec<(usize, f32, f32)>,
    resumes: Vec<(usize, String)>,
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
        resumes: sc
            .item_resumes
            .iter()
            .map(|(index, resume)| (*index, format!("{resume:?}")))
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
    assert_eq!(
        progressive.resumes, reference.resumes,
        "{what}: item resumes differ"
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

fn scrolled(ctx: &Context, cache: &mut CommonMarkCache, md: &str, y: f32) -> Frame {
    let view = View {
        offset: Some(y.max(0.0)),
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
fn scrolling_one_big_item_lays_out_only_the_nested_items_near_the_viewport() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    for needle in [
        "nested item 150 ",
        "nested item 333 ",
        "numbered nested 80 ",
    ] {
        let frame = scrolled(
            &ctx,
            &mut cache,
            &md,
            reference_y(&reference, needle) - 100.0,
        );
        assert!(
            frame.texts.iter().any(|(text, _)| text.contains(needle)),
            "{needle:?} is not painted"
        );
        assert!(
            frame.started < 80,
            "a frame at {needle:?} started {} list items",
            frame.started
        );
    }
}

#[test]
fn a_slice_inside_one_big_item_paints_where_one_pass_lays_out() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let reference_lefts = one_pass_lefts(&md, WIDTH);
    let mut outer_marker_seen = false;
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);
    let mut numbers_seen = 0;
    for needle in [
        "nested item 2 ",
        "nested item 101 ",
        "deeper 207 b",
        "code in nested 290",
        "nested task 396",
        "Closing paragraph of the big item",
        "numbered nested 40 ",
        "numbered nested 119 ",
    ] {
        let frame = scrolled(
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
        // The item's flow is reopened at its own left edge, past the outer
        // marker: every text sits where one pass puts it sideways too.
        for (text, x) in &frame.lefts {
            let mut matches = reference_lefts.iter().filter(|(t, _)| t == text);
            if let (Some((_, expected)), None) = (matches.next(), matches.next()) {
                assert!(
                    (x - expected).abs() <= 1.0,
                    "{needle}: {text:?} painted at x {x:.1}, one pass at {expected:.1}"
                );
            }
        }
        // The outer list goes on numbered after a pass that starts inside
        // its first item.
        if let Some((_, y)) = frame.texts.iter().find(|(t, _)| t == "2.") {
            let item = reference_y(&reference, "Second top-level item");
            assert!(
                (y - item).abs() < 4.0,
                "the outer marker 2. painted at {y:.1}, its item at {item:.1}"
            );
            outer_marker_seen = true;
        }
        for i in [40, 119] {
            let marker = format!("{}.", FIRST_NUMBER + i);
            if let Some((_, y)) = frame.texts.iter().find(|(t, _)| *t == marker) {
                let item = reference_y(&reference, &format!("numbered nested {i} "));
                assert!(
                    (y - item).abs() < 4.0,
                    "marker {marker} painted at {y:.1}, its item at {item:.1}"
                );
                numbers_seen += 1;
            }
        }
    }
    assert!(numbers_seen >= 2, "no numbered marker was checked");
    assert!(outer_marker_seen, "the outer marker 2. was not checked");
}

#[test]
fn measuring_one_big_item_in_steps_ends_with_the_one_shot_geometry() {
    let md = document(None);
    let reference = one_shot_geometry(&md, WIDTH);
    assert!(
        reference.splits.len() > NESTED,
        "{} split points recorded in a document of {NESTED} nested items",
        reference.splits.len()
    );
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frames = run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert!(frames > 5, "measurement finished in {frames} frames");
    assert_same_geometry(&geometry(&mut cache, &md), &reference, "progressive");
}

#[test]
fn changes_while_measuring_one_big_item_end_with_the_one_shot_geometry() {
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
    assert!(measuring(&mut cache), "still measuring the item");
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
    run_to_completion(&ctx, &mut cache, &edited, narrow);
    assert_same_geometry(
        &geometry(&mut cache, &edited),
        &one_shot_geometry(&edited, narrow),
        "after an edit",
    );
}
