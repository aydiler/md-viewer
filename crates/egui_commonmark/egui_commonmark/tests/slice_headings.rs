//! A viewport slice that starts right before a heading lays it out where one
//! pass from the top does (devlog 153).
//!
//! A slice starts at its split point's recorded end, the
//! `next_widget_position` after the previous block: the bottom of the empty
//! row that block left. Text is bottom-aligned in that row, so a paragraph
//! lands where one pass puts it. A heading starts with `ui.end_row()`, which
//! is measured from the row's top, so in a slice it landed one row lower
//! (15 pt with a 15 pt body row), and the position it recorded for outline
//! jumps was off by as much.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::{header_position_key, scroll_cache};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 520.0;

/// Headings after paragraphs, lists, code blocks and inside a quote, each with
/// unique text.
fn document() -> String {
    let mut md = String::from("# Title\n\nIntro paragraph.\n\n");
    for i in 0..120 {
        md.push_str(&format!(
            "## Heading number {i}\n\nParagraph {i} with words that fill most of a line in the column.\n\n"
        ));
        match i % 4 {
            1 => md.push_str(&format!("- list {i} a\n- list {i} b\n\n")),
            2 => md.push_str(&format!("```\ncode {i}\n```\n\n")),
            3 => md.push_str(&format!(
                "> quote paragraph {i}\n>\n> ### Quoted heading {i}\n>\n> after quoted heading {i}\n\n"
            )),
            _ => {}
        }
        if i % 5 == 0 {
            md.push_str(&format!("### Sub heading {i}\n\nSub paragraph {i}.\n\n"));
        }
    }
    md
}

fn render(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    height: f32,
    offset: Option<f32>,
) -> Vec<(String, f32)> {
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
            // md-viewer's typography.
            out = Some(
                CommonMarkViewer::new()
                    .default_width(Some(WIDTH as usize))
                    .line_height(1.5)
                    .paragraph_spacing(2.0)
                    .heading_spacing_above(2.0)
                    .heading_spacing_below(0.75)
                    .pending_scroll_offset(offset)
                    .show_scrollable("doc", ui, cache, md),
            );
        });
    });
    let out = out.expect("panel ran");
    let origin = out.inner_rect.top() - out.state.clamped_offset().y;
    fn walk(shape: &Shape, origin: f32, texts: &mut Vec<(String, f32)>) {
        match shape {
            Shape::Text(t) => texts.push((
                t.galley.text().to_owned(),
                t.pos.y + t.galley.rect.top() - origin,
            )),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, origin, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in full.shapes {
        walk(&clipped.shape, origin, &mut texts);
    }
    texts
}

fn heading_starts(md: &str) -> Vec<usize> {
    pulldown_cmark::Parser::new_ext(md, pulldown_cmark::Options::all())
        .into_offset_iter()
        .filter_map(|(event, span)| {
            matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. })
            )
            .then_some(span.start)
        })
        .collect()
}

#[test]
fn slices_starting_at_a_heading_lay_it_out_where_one_pass_does() {
    let md = document();
    // One pass: a viewport tall enough for the whole document.
    let one = Context::default();
    let mut one_cache = CommonMarkCache::default();
    let mut reference = Vec::new();
    for _ in 0..4 {
        reference = render(&one, &mut one_cache, &md, 200_000.0, None);
    }

    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    for _ in 0..4 {
        render(&ctx, &mut cache, &md, 600.0, None);
    }
    // Every split point that has a heading right after it.
    let starts = heading_starts(&md);
    let ends: Vec<f32> = scroll_cache(&mut cache, &Id::unique("doc"))
        .split_points
        .iter()
        .map(|(_, _, end)| end.y)
        .collect();
    let mut compared = 0;
    let mut mismatches = Vec::new();
    for end in ends.iter().step_by(7) {
        // A whole-point offset just past the split point. At a fractional
        // offset egui rounds each scroll area's content to whole pixels, and
        // a code block's text sits in its own horizontal scroll area, so it
        // lands up to a pixel off one pass's position (devlog 159).
        render(&ctx, &mut cache, &md, 600.0, Some(end.floor() + 1.0));
        let frame = render(&ctx, &mut cache, &md, 600.0, None);
        for (text, y) in &frame {
            let mut matches = reference.iter().filter(|(t, _)| t == text);
            if let (Some((_, expected)), None) = (matches.next(), matches.next()) {
                if (y - expected).abs() > 1.0 {
                    mismatches.push(format!(
                        "slice from {end:.1}: {text:?} painted at {y:.1}, one pass {expected:.1}"
                    ));
                }
                compared += 1;
            }
        }
    }
    assert!(compared > 500, "only {compared} texts compared");
    assert!(
        mismatches.is_empty(),
        "{} painted texts differ from one pass:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
    // The positions slices recorded for outline jumps match one pass's.
    for start in starts {
        let key = header_position_key(start);
        let (Some(a), Some(b)) = (
            one_cache.get_header_position(&key),
            cache.get_header_position(&key),
        ) else {
            continue;
        };
        assert!(
            (a - b).abs() <= 1.0,
            "heading at byte {start}: recorded at {b:.1}, one pass at {a:.1}"
        );
    }
}
