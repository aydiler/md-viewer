//! A long top-level list is split between its items (devlog 132).
//!
//! The viewport slice and progressive measurement start from a fresh renderer
//! at a split point, so split points used to be recorded only outside lists:
//! a list was one block, every frame with part of it on screen laid out all of
//! its items, and the first frame measured all of it. Now a pass may start
//! between two items of a top-level list, restoring the list's number and
//! newline rules from `ScrollableCache::item_resumes`. It must lay the list
//! out exactly as one pass from the top does.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::{header_position_key, scroll_cache};
use egui_commonmark_extended::{list_items_started_for_test, CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
/// Tall enough that one viewport holds the whole fixture: its slice starts
/// at the top and lays everything out in one pass.
const WHOLE_HEIGHT: f32 = 200_000.0;
const BULLETS: usize = 300;
const NUMBERED: usize = 300;
const FIRST_NUMBER: usize = 7;

/// A tight bullet list with task items, nested lists, code blocks and
/// right-to-left items; a loose ordered list starting at 7 with a heading in
/// one item; and a list inside a footnote definition. Every item's text is
/// unique so painted positions can be matched by text.
fn document(edited: Option<usize>) -> String {
    let mut md = String::from("# Lists\n\nIntro paragraph before the lists.\n\n");
    for i in 0..BULLETS {
        let extra = if Some(i) == edited {
            " with words added by an edit that make this item wrap onto another line \
             at the fixture's width"
        } else {
            ""
        };
        if i % 13 == 5 {
            md.push_str(&format!("- عنصر القائمة رقم {i} بالعربية{extra}\n"));
        } else if i % 4 == 0 {
            md.push_str(&format!("- [ ] task bullet {i}{extra}\n"));
        } else {
            md.push_str(&format!("- bullet item {i} with a few words{extra}\n"));
        }
        if i % 10 == 3 {
            md.push_str(&format!("  - nested {i} a\n  - nested {i} b\n"));
        }
        if i % 17 == 8 {
            md.push_str(&format!("  ```\n  code in bullet {i}\n  ```\n"));
        }
    }
    md.push_str("\nA paragraph between the lists[^n].\n\n");
    for i in 0..NUMBERED {
        let number = FIRST_NUMBER + i;
        if i == NUMBERED / 2 {
            md.push_str(&format!("{number}. ## Heading in item {i}\n\n"));
        } else {
            // A continuation paragraph is indented past the marker, or it
            // ends the list.
            let indent = " ".repeat(format!("{number}. ").len());
            md.push_str(&format!(
                "{number}. numbered item {i} opens here\n\n{indent}Second paragraph of item {i}.\n\n"
            ));
        }
    }
    md.push_str("## After the lists\n\nClosing paragraph.\n\n");
    md.push_str("[^n]: A footnote with a list:\n\n    - footnote item a\n    - footnote item b\n");
    md
}

struct Frame {
    /// Painted text and its content y (screen y minus the content top).
    texts: Vec<(String, f32)>,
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
    for clipped in full.shapes {
        collect_texts(&clipped.shape, origin, &mut texts);
    }
    Frame { texts, started }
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

#[test]
fn scrolling_a_long_list_lays_out_only_the_items_near_the_viewport() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);

    for needle in [
        "bullet item 150 ",
        "numbered item 100 ",
        "numbered item 250 ",
    ] {
        let y = reference_y(&reference, needle) - 100.0;
        let view = View {
            offset: Some(y),
            ..SETTLED
        };
        render(&ctx, &mut cache, &md, view);
        let frame = render(
            &ctx,
            &mut cache,
            &md,
            View {
                offset: None,
                ..view
            },
        );
        assert!(
            frame.texts.iter().any(|(text, _)| text.contains(needle)),
            "{needle:?} is not painted at offset {y:.0}"
        );
        assert!(
            frame.started < 60,
            "a frame at {needle:?} started {} list items",
            frame.started
        );
    }
}

#[test]
fn a_slice_inside_a_list_paints_where_one_pass_lays_out() {
    let md = document(None);
    let reference = one_pass(&md, WIDTH);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, SETTLED);

    let numbers_checked = [FIRST_NUMBER + 100, FIRST_NUMBER + 249];
    let mut numbers_seen = 0;
    for needle in [
        "bullet item 2 ",
        "bullet item 101 ",
        "bullet item 202 ",
        "task bullet 296",
        "numbered item 3 ",
        "numbered item 100 ",
        "Heading in item",
        "numbered item 249 ",
        "footnote item b",
    ] {
        let y = reference_y(&reference, needle) - 200.0;
        let view = View {
            offset: Some(y.max(0.0)),
            ..SETTLED
        };
        render(&ctx, &mut cache, &md, view);
        let frame = render(
            &ctx,
            &mut cache,
            &md,
            View {
                offset: None,
                ..view
            },
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 10,
            "only {compared} texts compared at {needle:?}"
        );
        for number in numbers_checked {
            let marker = format!("{number}.");
            if let Some((_, y)) = frame.texts.iter().find(|(t, _)| *t == marker) {
                let item = reference_y(
                    &reference,
                    &format!("numbered item {} ", number - FIRST_NUMBER),
                );
                assert!(
                    (y - item).abs() < 4.0,
                    "marker {marker} painted at {y:.1}, its item at {item:.1}"
                );
                numbers_seen += 1;
            }
        }
    }
    assert!(numbers_seen >= 2, "no ordered-list marker was checked");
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

#[test]
fn measuring_a_long_list_in_steps_ends_with_the_one_shot_geometry() {
    let md = document(None);
    let reference = one_shot_geometry(&md, WIDTH);
    let numbered = reference
        .resumes
        .iter()
        .filter(|(_, resume)| resume.contains("Some("))
        .count();
    assert!(
        reference.resumes.len() > BULLETS && numbered == NUMBERED - 1,
        "{} item boundaries recorded, {numbered} of them numbered",
        reference.resumes.len()
    );

    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frames = run_to_completion(&ctx, &mut cache, &md, WIDTH);
    assert!(frames > 5, "measurement finished in {frames} frames");
    assert_same_geometry(&geometry(&mut cache, &md), &reference, "progressive");
}

#[test]
fn the_first_frame_stops_measuring_inside_a_long_list() {
    let md = document(None);
    let list_end = md.find("\nA paragraph between").expect("fixture");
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
        frontier.src_end < list_end / 4,
        "frame 1 measured to byte {} of the {list_end}-byte list",
        frontier.src_end
    );
}

#[test]
fn changes_while_measuring_inside_a_list_end_with_the_one_shot_geometry() {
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
    assert!(measuring(&mut cache), "still measuring the list");

    // A narrower pane mid-measurement.
    let narrow = 380.0;
    run_to_completion(&ctx, &mut cache, &md, narrow);
    assert_same_geometry(
        &geometry(&mut cache, &md),
        &one_shot_geometry(&md, narrow),
        "after a resize",
    );

    // An edit that makes an early item wrap, mid-measurement.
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
    assert!(measuring(&mut cache), "still measuring the edited list");
    run_to_completion(&ctx, &mut cache, &edited, narrow);
    assert_same_geometry(
        &geometry(&mut cache, &edited),
        &one_shot_geometry(&edited, narrow),
        "after an edit",
    );
}

/// After an edit, the event indices that were boundaries between items can
/// be ordinary block boundaries. A pass starting there must not continue a
/// list that is gone: the paragraphs here would lose the newline between
/// them and paint one row too high.
#[test]
fn an_edit_that_removes_the_list_forgets_its_item_boundaries() {
    // The same number of events before each boundary: `- item k` is
    // Start(Item), Text, End(Item) after one Start(List); `para k` is
    // Start(Paragraph), Text, End(Paragraph) after a heading with one more
    // event (the inline code).
    let items = 400;
    let mut list = String::from("# T\n\n");
    let mut paragraphs = String::from("# T `c`\n\n");
    for k in 0..items {
        list.push_str(&format!("- entry {k}\n"));
        paragraphs.push_str(&format!("entry {k}\n\n"));
    }

    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &list, SETTLED);
    let list_boundaries: Vec<usize> = scroll_cache(&mut cache, &Id::unique("doc"))
        .item_resumes
        .keys()
        .copied()
        .collect();

    let reference = one_pass(&paragraphs, WIDTH);
    settle(&ctx, &mut cache, &paragraphs, SETTLED);
    let sc = scroll_cache(&mut cache, &Id::unique("doc"));
    let reused = sc
        .split_points
        .iter()
        .filter(|(index, _, _)| list_boundaries.contains(index))
        .count();
    assert!(
        reused > items / 2,
        "the fixture must put paragraph boundaries where the items were ({reused} shared)"
    );
    assert!(sc.item_resumes.is_empty(), "item resumes outlived the list");

    for needle in ["entry 150", "entry 333"] {
        let y = reference_y(&reference, needle) - 200.0;
        let view = View {
            offset: Some(y),
            ..SETTLED
        };
        render(&ctx, &mut cache, &paragraphs, view);
        let frame = render(
            &ctx,
            &mut cache,
            &paragraphs,
            View {
                offset: None,
                ..view
            },
        );
        let compared = assert_same_positions(&frame, &reference, needle);
        assert!(
            compared >= 10,
            "only {compared} texts compared at {needle:?}"
        );
    }
}
