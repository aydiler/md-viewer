//! A live reload keeps the reader at the same content (md-viewer devlog 157).
//! The app reads which blocks are on screen (`measured_blocks`) before the
//! text changes, maps one of them into the new text and hands it to the
//! viewer as a scroll anchor.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape, Vec2};
use egui_commonmark_extended::{
    CommonMarkCache, CommonMarkViewer, ScrollAnchor, ScrollAnchorStatus,
};

const VIEW_HEIGHT: f32 = 400.0;
const WIDTH: f32 = 500.0;

#[derive(Clone, Copy)]
struct View {
    progressive: bool,
    blocks: Option<usize>,
    version: u64,
    anchor: Option<ScrollAnchor>,
    offset: Option<f32>,
    width: f32,
}

const ONE_SHOT: View = View {
    progressive: false,
    blocks: None,
    version: 1,
    anchor: None,
    offset: None,
    width: WIDTH,
};

struct Frame {
    out: egui::scroll_area::ScrollAreaOutput<()>,
    /// Painted texts and their screen y.
    texts: Vec<(String, f32)>,
    /// Painted rectangles (`true`) and polygons, by their bounds.
    filled: Vec<(bool, Rect)>,
    /// Screen x of the leftmost painted text.
    text_left: f32,
    passes: u32,
}

impl Frame {
    /// Screen y of the painted text that starts with `prefix`.
    fn y_of(&self, prefix: &str) -> Option<f32> {
        self.texts
            .iter()
            .find(|(text, _)| text.starts_with(prefix))
            .map(|(_, y)| *y)
    }

    fn offset(&self) -> f32 {
        self.out.state.unclamped_offset().y
    }
}

fn render_with(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    view: View,
    events: Vec<egui::Event>,
) -> Frame {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(view.width + 40.0, VIEW_HEIGHT),
        )),
        events,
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
                    .progressive_measure_blocks(view.blocks)
                    .content_version(view.version)
                    .scroll_anchor(view.anchor)
                    .pending_scroll_offset(view.offset)
                    .show_scrollable("doc", ui, cache, md),
            );
        });
    });
    let mut texts = Vec::new();
    let mut filled = Vec::new();
    for clipped in &full.shapes {
        collect_texts(&clipped.shape, &mut texts);
        collect_filled(&clipped.shape, &mut filled);
    }
    let text_left = full
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(text) => Some(text.pos.x),
            _ => None,
        })
        .fold(f32::INFINITY, f32::min);
    Frame {
        out: out.expect("the panel ran"),
        texts,
        filled,
        text_left,
        passes: full.platform_output.num_completed_passes as u32,
    }
}

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    render_with(ctx, cache, md, view, Vec::new())
}

fn collect_texts(shape: &Shape, texts: &mut Vec<(String, f32)>) {
    match shape {
        Shape::Text(text) => texts.push((text.galley.text().to_owned(), text.pos.y)),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts(shape, texts);
            }
        }
        _ => {}
    }
}

fn collect_filled(shape: &Shape, filled: &mut Vec<(bool, Rect)>) {
    match shape {
        Shape::Rect(rect) => filled.push((true, rect.rect)),
        Shape::Path(path) => filled.push((false, Rect::from_points(&path.points))),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_filled(shape, filled);
            }
        }
        _ => {}
    }
}

/// The reader settled at `offset` in `md`: frames until nothing moves.
fn settle_at(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    view: View,
    offset: f32,
) -> Frame {
    render(ctx, cache, md, view);
    render(
        ctx,
        cache,
        md,
        View {
            offset: Some(offset),
            ..view
        },
    );
    let mut frame = render(ctx, cache, md, view);
    for _ in 0..3 {
        frame = render(ctx, cache, md, view);
    }
    frame
}

/// What the app records before a reload: the block at the top of the pane
/// and how far its top lies above the pane's top.
fn top_block(cache: &CommonMarkCache, offset: f32) -> (std::ops::Range<usize>, f32) {
    let block = cache
        .measured_blocks("doc", offset..offset + VIEW_HEIGHT)
        .into_iter()
        .next()
        .expect("a block on screen");
    (block.source, offset - block.top)
}

/// Paragraphs that wrap and headings, `count` of each.
fn document(count: usize) -> String {
    (0..count)
        .map(|i| {
            format!(
                "Paragraph {i} has enough words in it to wrap onto a second line \
                 in a column this narrow.\n\n## Heading {i}\n\n"
            )
        })
        .collect()
}

#[test]
fn measured_blocks_tile_the_measured_layout() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = document(30);
    assert!(
        cache.measured_blocks("doc", 0.0..f32::INFINITY).is_empty(),
        "no layout yet"
    );
    render(&ctx, &mut cache, &md, ONE_SHOT);

    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    assert_eq!(blocks.len(), 60, "every paragraph and heading");
    for pair in blocks.windows(2) {
        assert_eq!(pair[0].bottom, pair[1].top, "blocks follow each other");
        assert!(pair[0].source.end <= pair[1].source.start);
    }
    for block in &blocks {
        assert_eq!(
            cache.measured_block_top("doc", block.source.start),
            Some(block.top)
        );
        let text = &md[block.source.clone()];
        assert!(
            text.starts_with("Paragraph") || text.starts_with("## Heading"),
            "{text:?}"
        );
    }

    // A y range gives the blocks it overlaps.
    let middle = blocks[11].clone();
    assert_eq!(
        cache.measured_blocks("doc", middle.top + 1.0..middle.bottom - 1.0),
        [middle.clone()]
    );
    assert_eq!(
        cache.measured_blocks("doc", middle.top..middle.bottom + 1.0),
        [middle, blocks[12].clone()]
    );

    // Partly measured: nothing past the measured part.
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let progressive = View {
        progressive: true,
        blocks: Some(2),
        ..ONE_SHOT
    };
    render(&ctx, &mut cache, &md, progressive);
    let end = cache
        .measured_source_end("doc")
        .expect("the first frame measures only part of the document");
    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    assert!(!blocks.is_empty());
    assert!(blocks.iter().all(|block| block.source.end <= end));
    assert!(blocks.len() < 60);
}

/// The old document scrolled to its middle; returns the frame, the anchor
/// text at the top of the pane and that block's source and delta.
fn reader_in_the_middle(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    view: View,
) -> (Frame, String, usize, f32) {
    let frame = settle_at(ctx, cache, md, view, 1500.0);
    let (source, delta) = top_block(cache, frame.offset());
    let label: String = md[source.clone()].chars().take(14).collect();
    assert!(frame.y_of(&label).is_some(), "{label:?} is painted");
    (frame, label, source.start, delta)
}

fn inserted_above(count: usize) -> String {
    (0..count)
        .map(|i| format!("Inserted paragraph {i}, pushing everything below it down.\n\n"))
        .collect()
}

#[test]
fn an_insertion_above_keeps_the_text_at_the_top_where_it_was() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = document(40);
    let (before, label, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, ONE_SHOT);
    let y_before = before.y_of(&label).unwrap();

    // The app replaces the cache and bumps the version on a reload.
    let insert = inserted_above(12);
    let new = format!("{insert}{old}");
    let mut cache = CommonMarkCache::default();
    let anchor = Some(ScrollAnchor::Source {
        source: source + insert.len(),
        delta,
    });
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor,
            ..ONE_SHOT
        },
    );
    assert_eq!(after.passes, 2, "the pass at the old offset was discarded");
    let y_after = after.y_of(&label).expect("the anchor text is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "{label:?} at {y_after:.1}, was at {y_before:.1}"
    );
    assert!(
        after.offset() > before.offset() + 300.0,
        "the view moved down with it"
    );
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );

    // At rest: one pass, nothing moves.
    let again = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor,
            ..ONE_SHOT
        },
    );
    assert_eq!(again.passes, 1);
    assert_eq!(again.offset(), after.offset());
}

#[test]
fn a_deletion_above_keeps_the_text_at_the_top_where_it_was() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = document(40);
    let (before, label, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, ONE_SHOT);
    let y_before = before.y_of(&label).unwrap();

    // The first six paragraphs and headings go.
    let cut = old.match_indices("Paragraph 6 ").next().unwrap().0;
    let new = old[cut..].to_owned();
    let mut cache = CommonMarkCache::default();
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::Source {
                source: source - cut,
                delta,
            }),
            ..ONE_SHOT
        },
    );
    let y_after = after.y_of(&label).expect("the anchor text is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "{label:?} at {y_after:.1}, was at {y_before:.1}"
    );
    assert!(after.offset() < before.offset() - 200.0);
}

#[test]
fn an_anchor_past_the_first_measurement_is_placed_once_measured() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let progressive = View {
        progressive: true,
        blocks: Some(1),
        ..ONE_SHOT
    };
    let old = document(40);
    let (before, label, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, progressive);
    let y_before = before.y_of(&label).unwrap();

    // Far more inserted than a bootstrap pass and its capped measuring reach.
    let insert = inserted_above(400);
    let new = format!("{insert}{old}");
    let mut cache = CommonMarkCache::default();
    let view = View {
        version: 2,
        anchor: Some(ScrollAnchor::Source {
            source: source + insert.len(),
            delta,
        }),
        ..progressive
    };
    let first = render(&ctx, &mut cache, &new, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Measuring)
    );
    assert!(!first.texts.is_empty(), "the view keeps painting meanwhile");
    let mut frame = first;
    for _ in 0..200 {
        if cache.scroll_anchor_status("doc") == Some(ScrollAnchorStatus::Placed) {
            break;
        }
        frame = render(&ctx, &mut cache, &new, view);
        assert!(!frame.texts.is_empty());
    }
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    let frame = render(&ctx, &mut cache, &new, view);
    let y_after = frame.y_of(&label).expect("the anchor text is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "{label:?} at {y_after:.1}, was at {y_before:.1}"
    );
}

#[test]
fn a_move_carried_into_a_bootstrap_pass_still_applies() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = document(40);
    let (before, label, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, ONE_SHOT);
    let y_before = before.y_of(&label).unwrap();

    // One pass per frame: the move found in the first cannot discard it.
    ctx.options_mut(|options| options.max_passes = 1.try_into().unwrap());
    let insert = inserted_above(12);
    let new = format!("{insert}{old}");
    let mut cache = CommonMarkCache::default();
    let view = View {
        version: 2,
        anchor: Some(ScrollAnchor::Source {
            source: source + insert.len(),
            delta,
        }),
        ..ONE_SHOT
    };
    let first = render(&ctx, &mut cache, &new, view);
    assert_eq!(first.passes, 1);
    // Something (an image's first size, a formula) invalidates the layout:
    // the next pass is a bootstrap again, and must still take the move.
    cache.mark_layout_changed();
    let second = render(&ctx, &mut cache, &new, view);
    let y_after = second.y_of(&label).expect("the anchor text is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "{label:?} at {y_after:.1}, was at {y_before:.1}"
    );
}

#[test]
fn the_reader_scrolling_or_an_explicit_offset_releases_the_anchor() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = document(40);
    let (_, _, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, ONE_SHOT);
    let insert = inserted_above(12);
    let new = format!("{insert}{old}");
    let view = View {
        version: 2,
        anchor: Some(ScrollAnchor::Source {
            source: source + insert.len(),
            delta,
        }),
        ..ONE_SHOT
    };

    // The reader's scrolling is a stored offset the anchor did not leave.
    let mut cache = CommonMarkCache::default();
    let placed = render(&ctx, &mut cache, &new, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    let scrolled = placed.offset() + 250.0;
    common::store_offset(
        &ctx,
        placed.out.id,
        placed.out.state,
        Vec2::new(0.0, scrolled),
    );
    render(&ctx, &mut cache, &new, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Released)
    );
    // A later layout change does not pull the view back to the anchor.
    cache.mark_layout_changed();
    let later = render(&ctx, &mut cache, &new, view);
    assert!(
        (later.offset() - scrolled).abs() <= 1.0,
        "{} vs {scrolled}",
        later.offset()
    );

    // So does an offset the caller asks for.
    let mut cache = CommonMarkCache::default();
    render(&ctx, &mut cache, &new, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    render(
        &ctx,
        &mut cache,
        &new,
        View {
            offset: Some(100.0),
            ..view
        },
    );
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Released)
    );
}

#[test]
fn a_width_change_releases_the_anchor() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = document(40);
    let (_, _, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, ONE_SHOT);
    let view = View {
        version: 2,
        anchor: Some(ScrollAnchor::Source { source, delta }),
        ..ONE_SHOT
    };
    let new = format!("{old}Appended.\n");
    let mut cache = CommonMarkCache::default();
    render(&ctx, &mut cache, &new, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    render(
        &ctx,
        &mut cache,
        &new,
        View {
            width: WIDTH - 120.0,
            ..view
        },
    );
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Released)
    );
}

#[test]
fn the_end_anchor_follows_appended_text() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = document(40);
    let first = render(&ctx, &mut cache, &old, ONE_SHOT);
    let deepest = first.out.content_size.y - first.out.inner_rect.height();
    settle_at(&ctx, &mut cache, &old, ONE_SHOT, deepest);

    let new = format!("{old}{}", inserted_above(8));
    let mut cache = CommonMarkCache::default();
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::End),
            ..ONE_SHOT
        },
    );
    let new_deepest = after.out.content_size.y - after.out.inner_rect.height();
    assert!(new_deepest > deepest + 100.0);
    assert!(
        (after.offset() - new_deepest).abs() <= 2.0 * VIEW_HEIGHT / 10.0,
        "at {:.1}, the end is at {new_deepest:.1}",
        after.offset()
    );
    assert!(
        after.y_of("Inserted paragraph 7").is_some(),
        "the appended text shows"
    );
}

#[test]
fn a_bootstrap_pass_measures_on_to_an_anchor_below_the_view() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let progressive = View {
        progressive: true,
        blocks: Some(2),
        ..ONE_SHOT
    };
    let old = document(40);
    let (before, label, source, delta) = reader_in_the_middle(&ctx, &mut cache, &old, progressive);
    let y_before = before.y_of(&label).unwrap();

    // The anchor now lies two screens and more below where the view was,
    // past what the reload's first pass measures for the view itself.
    let insert = inserted_above(40);
    let new = format!("{insert}{old}");
    let mut cache = CommonMarkCache::default();
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::Source {
                source: source + insert.len(),
                delta,
            }),
            ..progressive
        },
    );
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    let y_after = after.y_of(&label).expect("the anchor text is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "{label:?} at {y_after:.1}, was at {y_before:.1}"
    );
}

#[test]
fn change_marks_put_a_bar_beside_changed_blocks_and_a_wedge_where_text_went() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = document(6);
    let changed = md.find("Paragraph 2").unwrap();
    let changed_end = changed + md[changed..].find("\n\n").unwrap();
    // Text removed between "Paragraph 4" and its heading.
    let removed = md.find("## Heading 4").unwrap();
    cache.set_change_marks(vec![changed..changed_end, removed..removed]);
    let frame = render(&ctx, &mut cache, &md, ONE_SHOT);

    let text_left = frame.text_left;
    assert!(text_left.is_finite());
    let left_of_column: Vec<(bool, Rect)> = frame
        .filled
        .iter()
        .copied()
        .filter(|(_, rect)| rect.max.x <= text_left)
        .collect();
    let bars: Vec<Rect> = left_of_column
        .iter()
        .filter(|(is_rect, _)| *is_rect)
        .map(|(_, rect)| *rect)
        .collect();
    let wedges: Vec<Rect> = left_of_column
        .iter()
        .filter(|(is_rect, _)| !*is_rect)
        .map(|(_, rect)| *rect)
        .collect();
    assert_eq!(bars.len(), 1, "{left_of_column:?}");
    let y_changed = frame.y_of("Paragraph 2").unwrap();
    assert!(bars[0].min.y <= y_changed && y_changed < bars[0].max.y);
    let y_next = frame.y_of("Paragraph 3").unwrap();
    assert!(
        bars[0].max.y <= y_next,
        "the bar ends before the next paragraph"
    );

    assert_eq!(wedges.len(), 1, "{left_of_column:?}");
    let y_before = frame.y_of("Paragraph 4").unwrap();
    let y_heading = frame.y_of("Heading 4").unwrap();
    let wedge = wedges[0].center().y;
    assert!(
        y_before < wedge && wedge <= y_heading + 4.0,
        "the wedge at {wedge:.1}, between {y_before:.1} and {y_heading:.1}"
    );

    // Without marks nothing is painted left of the column.
    cache.clear_change_marks();
    let frame = render(&ctx, &mut cache, &md, ONE_SHOT);
    assert!(frame.filled.iter().all(|(_, rect)| rect.max.x > text_left));
}
