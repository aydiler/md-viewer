//! The document's scrollbar shows only when the document is taller than its
//! pane, as long as the bar cannot change the column width (devlog 148).
//! egui's default floating bar allocates no width, so a short document gets
//! no bar at all, and its column is the one a long document gets: the gutter
//! for the bar stays reserved (devlog 111). A solid bar takes width, so it
//! stays permanent and the column never flips between frames (b84b163).

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::style::ScrollStyle;
use egui::{Context, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const PANE_WIDTH: f32 = 520.0;
const PANE_HEIGHT: f32 = 400.0;

const SHORT: &str = "# A short document\n\nOne paragraph, far shorter than the pane.\n\n```rust\nfn main() { println!(\"a code block spans the column\"); }\n```\n";

fn long() -> String {
    let mut text = SHORT.to_owned();
    text.push_str(&"A paragraph that fills a few rows of the column, repeated until the document is several panes tall.\n\n".repeat(60));
    text
}

fn collect(shape: &Shape, out: &mut Vec<egui::epaint::RectShape>) {
    match shape {
        Shape::Rect(r) => out.push(r.clone()),
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

struct Painted {
    /// Visible rects in the bar's strip. The scroll area shrinks to a short
    /// document's height, and so does its bar.
    bars: Vec<Rect>,
    /// The right edge of the code block's background: the column's.
    code_block_right: f32,
}

/// Render `markdown` through `show_scrollable` with the pointer resting on
/// the document's first rows: a floating bar that is shown at all is drawn
/// while the pointer is over its scroll area, which is only as tall as a
/// short document.
fn render(style: ScrollStyle, markdown: &str) -> Painted {
    let ctx = Context::default();
    ctx.global_style_mut(|s| s.spacing.scroll = style);
    let reach = style.bar_inner_margin + style.bar_width + style.bar_outer_margin;
    let mut cache = CommonMarkCache::default();
    let mut rects = Vec::new();
    let mut inner = Rect::NOTHING;
    for frame in 0..12 {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 600.0),
            )),
            ..Default::default()
        };
        if frame > 0 {
            input
                .events
                .push(egui::Event::PointerMoved(egui::pos2(200.0, 40.0)));
        }
        ctx.begin_pass(input);
        egui::CentralPanel::default().show_ctx(&ctx, |ui| {
            let pane = Rect::from_min_size(ui.max_rect().min, egui::vec2(PANE_WIDTH, PANE_HEIGHT));
            ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                let out = CommonMarkViewer::new().show_scrollable(
                    "visibility_test",
                    ui,
                    &mut cache,
                    markdown,
                );
                inner = out.inner_rect;
            });
        });
        let output = ctx.end_frame();
        rects.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut rects);
        }
    }
    // The strip a bar can occupy: over the gutter for a floating bar, right
    // of the content for a solid one. Nothing else paints a rect there.
    let (strip_left, strip_right) = (inner.right() - reach - 1.0, inner.right() + reach + 1.0);
    let bars = rects
        .iter()
        .filter(|r| {
            r.fill.a() > 0
                && r.rect.left() >= strip_left
                && r.rect.right() <= strip_right
                && r.rect.height() > 10.0
        })
        .map(|r| r.rect)
        .collect();
    let code_block_right = rects
        .iter()
        // Opaque, inside the pane, one code line tall. Its colour is the
        // syntax theme's with `better_syntax_highlighting`.
        .filter(|r| {
            r.fill.a() == 255
                && r.rect.left() >= inner.left() - 1.0
                && r.rect.width() > 100.0
                && r.rect.height() < 100.0
        })
        .map(|r| r.rect.right())
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        code_block_right.is_finite(),
        "no code block painted: {:?}",
        rects
            .iter()
            .filter(|r| r.rect.width() > 100.0)
            .map(|r| (r.rect, r.fill))
            .collect::<Vec<_>>()
    );
    Painted {
        bars,
        code_block_right,
    }
}

#[test]
fn a_short_document_has_no_floating_scrollbar() {
    let short = render(ScrollStyle::floating(), SHORT);
    assert!(
        short.bars.is_empty(),
        "a document shorter than the pane shows a bar: {:?}",
        short.bars
    );
}

#[test]
fn a_long_document_shows_its_floating_scrollbar() {
    let long = render(ScrollStyle::floating(), &long());
    assert!(
        !long.bars.is_empty(),
        "no bar beside a document taller than the pane"
    );
}

#[test]
fn the_column_does_not_depend_on_the_floating_bar_being_shown() {
    // The gutter for the bar stays reserved without a bar: hiding the bar
    // must not widen the column, or a document growing past the pane height
    // (a live reload) would re-flow it.
    let short = render(ScrollStyle::floating(), SHORT);
    let long = render(ScrollStyle::floating(), &long());
    assert!(short.bars.is_empty() && !long.bars.is_empty(), "setup");
    assert_eq!(short.code_block_right, long.code_block_right);
}

#[test]
fn a_solid_scrollbar_stays_even_beside_a_short_document() {
    // A solid bar takes width from the column: shown only when needed, it
    // would flip the column and re-measure the document (b84b163).
    let short = render(ScrollStyle::solid(), SHORT);
    assert!(
        !short.bars.is_empty(),
        "the solid bar went away beside a short document"
    );
    let long = render(ScrollStyle::solid(), &long());
    assert_eq!(short.code_block_right, long.code_block_right);
}
