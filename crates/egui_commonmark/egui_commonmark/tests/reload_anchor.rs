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

/// What the app records before a reload: the unit at the top of the pane
/// (a paragraph's row, md-viewer devlog 167, else its block) and how far
/// its top lies above the pane's top.
fn top_block(cache: &CommonMarkCache, offset: f32) -> (std::ops::Range<usize>, f32) {
    let block = cache
        .measured_units("doc", offset..offset + VIEW_HEIGHT)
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
        std::slice::from_ref(&middle)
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
    // The label is the block's text: a unit may be a row inside it.
    let block = cache
        .measured_blocks("doc", frame.offset()..frame.offset() + VIEW_HEIGHT)
        .into_iter()
        .find(|block| block.source.contains(&source.start))
        .expect("the unit's block");
    let label: String = md[block.source.clone()].chars().take(14).collect();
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
fn an_anchor_past_the_first_measurement_is_placed_at_once() {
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

    // Far more inserted than a bootstrap pass and its capped measuring reach:
    // the anchor's place is laid out ahead of the measurement (md-viewer
    // devlog 231) and shown on the first frame.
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
        Some(ScrollAnchorStatus::Placed)
    );
    assert!(cache.shows_place_ahead("doc"));
    assert!(
        cache
            .measured_source_end("doc")
            .is_some_and(|end| end < insert.len()),
        "the measurement is far from the anchor"
    );
    for frame in [first, render(&ctx, &mut cache, &new, view)] {
        let y_after = frame.y_of(&label).expect("the anchor text is painted");
        assert!(
            (y_after - y_before).abs() <= 1.0,
            "{label:?} at {y_after:.1}, was at {y_before:.1}"
        );
    }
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
    // The view is as deep as it goes, with the padding below the last block.
    let last = cache
        .measured_blocks("doc", 0.0..f32::INFINITY)
        .pop()
        .expect("measured");
    let below = after.offset() + after.out.inner_rect.height() - last.bottom;
    assert!(
        (20.0..60.0).contains(&below),
        "{below:.1} below the last block"
    );
    assert!((after.offset() - new_deepest).abs() <= 0.5);

    // It stays there, also while text is appended to a layout that is kept:
    // no pass that is shown stands higher than the one before.
    let mut text = new;
    let mut deepest = after.offset();
    for version in 3..8 {
        text.push_str(&inserted_above(2));
        for _ in 0..3 {
            let next = render(
                &ctx,
                &mut cache,
                &text,
                View {
                    version,
                    anchor: Some(ScrollAnchor::End),
                    ..ONE_SHOT
                },
            );
            assert!(next.offset() >= deepest - 0.5, "it bounced");
            deepest = next.offset();
        }
        let now = cache
            .measured_blocks("doc", 0.0..f32::INFINITY)
            .pop()
            .expect("measured");
        let view = after.out.inner_rect.height();
        assert!((deepest + view - now.bottom - below).abs() <= 1.0);
    }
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

/// An intro paragraph, a table of `rows` rows and a closing paragraph.
fn table_document(rows: usize) -> String {
    let mut md = String::from("Intro paragraph above the table.\n\n| Name | Value |\n|---|---|\n");
    for i in 0..rows {
        md.push_str(&format!("| row {i} cell | value {i} |\n"));
    }
    md.push_str("\nClosing paragraph below the table.\n");
    md
}

#[test]
fn a_table_edited_above_the_row_being_read_keeps_that_row() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let old = table_document(150);
    render(&ctx, &mut cache, &old, ONE_SHOT);

    // The rows tile the table's block, the header row first.
    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    let table = blocks
        .iter()
        .find(|block| old[block.source.clone()].starts_with("| Name"))
        .expect("the table is a block");
    let rows = cache.measured_units("doc", table.top..table.bottom);
    assert_eq!(rows.len(), 151, "the header and 150 rows");
    assert_eq!(rows[0].top, table.top);
    assert_eq!(rows[150].bottom, table.bottom);
    for pair in rows.windows(2) {
        assert_eq!(pair[0].bottom, pair[1].top, "rows follow each other");
    }
    assert!(old[rows[0].source.clone()].starts_with("| Name"));
    assert!(old[rows[70].source.clone()].starts_with("| row 69 cell"));
    assert!(!old[rows[70].source.clone()].contains('\n'), "one line");

    // The reader a little past the top of row 69.
    let offset = rows[70].top + 3.0;
    let before = settle_at(&ctx, &mut cache, &old, ONE_SHOT, offset);
    let y_before = before.y_of("row 69 cell").expect("row 69 is painted");
    let unit = cache
        .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
        .into_iter()
        .next()
        .unwrap();
    assert!(old[unit.source.clone()].starts_with("| row 69 cell"));

    // 20 rows inserted near the table's top: the block's top stays, the row
    // moves down by 20 rows.
    let at = old.find("| row 4 cell").unwrap();
    let insert: String = (0..20)
        .map(|k| format!("| new row {k} | added {k} |\n"))
        .collect();
    let new = format!("{}{insert}{}", &old[..at], &old[at..]);
    let mut cache = CommonMarkCache::default();
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::Source {
                source: unit.source.start + insert.len(),
                delta: before.offset() - unit.top,
            }),
            ..ONE_SHOT
        },
    );
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    let y_after = after.y_of("row 69 cell").expect("row 69 is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "row 69 at {y_after:.1}, was at {y_before:.1}"
    );
}

/// An intro paragraph, a code block of `lines` lines (fenced, or indented by
/// four spaces) and a closing paragraph.
fn code_document(lines: usize, fenced: bool) -> String {
    let body: String = (0..lines)
        .map(|i| {
            let line = format!("code line {i} = compute({i});\n");
            if fenced {
                line
            } else {
                format!("    {line}")
            }
        })
        .collect();
    if fenced {
        format!("Intro paragraph above the code.\n\n```\n{body}```\n\nClosing paragraph.\n")
    } else {
        format!("Intro paragraph above the code.\n\n{body}\nClosing paragraph.\n")
    }
}

#[test]
fn a_code_block_edited_above_the_line_being_read_keeps_that_line() {
    for fenced in [true, false] {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let old = code_document(200, fenced);
        render(&ctx, &mut cache, &old, ONE_SHOT);

        // The lines tile the block, one unit each, each on its own line.
        let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
        let code = blocks
            .iter()
            .find(|block| old[block.source.clone()].contains("code line 0 "))
            .expect("the code block is a block");
        let lines = cache.measured_units("doc", code.top..code.bottom);
        assert_eq!(lines.len(), 200, "fenced {fenced}: one unit per line");
        assert_eq!(lines[0].top, code.top);
        assert_eq!(lines[199].bottom, code.bottom);
        for pair in lines.windows(2) {
            assert_eq!(pair[0].bottom, pair[1].top);
            assert!(pair[1].bottom - pair[1].top > 5.0, "a line's height");
        }
        assert_eq!(
            &old[lines[120].source.clone()],
            "code line 120 = compute(120);"
        );

        // The reader a little past the top of line 120.
        let offset = lines[120].top + 3.0;
        let before = settle_at(&ctx, &mut cache, &old, ONE_SHOT, offset);
        // The block is one galley: line 120 sits 120 rows below its top.
        let row = lines[121].top - lines[120].top;
        let y_before = before.y_of("code line 0 ").expect("the code is painted") + 120.0 * row;
        let unit = cache
            .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
            .into_iter()
            .next()
            .unwrap();
        assert!(old[unit.source.clone()].starts_with("code line 120 "));

        // 20 lines inserted near the block's top: the block's top stays, the
        // line moves down by 20 lines.
        let at = old.find("code line 4 ").unwrap() - if fenced { 0 } else { 4 };
        let insert: String = (0..20)
            .map(|k| format!("{}new line {k}\n", if fenced { "" } else { "    " }))
            .collect();
        let new = format!("{}{insert}{}", &old[..at], &old[at..]);
        let mut cache = CommonMarkCache::default();
        let after = render(
            &ctx,
            &mut cache,
            &new,
            View {
                version: 2,
                anchor: Some(ScrollAnchor::Source {
                    source: unit.source.start + insert.len(),
                    delta: before.offset() - unit.top,
                }),
                ..ONE_SHOT
            },
        );
        // 20 more rows above line 120 now.
        let y_after = after.y_of("code line 0 ").expect("the code is painted") + 140.0 * row;
        assert!(
            (y_after - y_before).abs() <= 1.0,
            "fenced {fenced}: line 120 at {y_after:.1}, was at {y_before:.1}"
        );
    }
}

/// The reader at `offset` in `old`, then `insert` added at byte `at`, with
/// the anchor the app takes: the first unit on screen. The text nearest the
/// top of the pane stays where it was.
fn keeps_its_place(what: &str, old: &str, at: usize, insert: &str, offset: f32) {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let before = settle_at(&ctx, &mut cache, old, ONE_SHOT, offset);
    let pane_top = before.out.inner_rect.top();
    let (label, y_before) = before
        .texts
        .iter()
        .filter(|(text, y)| *y >= pane_top + 1.0 && text.chars().any(|c| c.is_ascii_digit()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .cloned()
        .unwrap_or_else(|| panic!("{what}: no text on screen"));
    let unit = cache
        .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{what}: no unit on screen"));
    let new = format!("{}{insert}{}", &old[..at], &old[at..]);
    let source = if unit.source.start >= at {
        unit.source.start + insert.len()
    } else {
        unit.source.start
    };
    let mut cache = CommonMarkCache::default();
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::Source {
                source,
                delta: before.offset() - unit.top,
            }),
            ..ONE_SHOT
        },
    );
    let y_after = after
        .texts
        .iter()
        .find(|(text, _)| *text == label)
        .map(|(_, y)| *y)
        .unwrap_or_else(|| panic!("{what}: {label:?} is not painted"));
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "{what}: {label:?} at {y_after:.1}, was at {y_before:.1}"
    );
}

#[test]
fn the_anchor_keeps_lists_nested_items_quotes_and_right_to_left_text_in_place() {
    let list: String = (0..80)
        .map(|i| format!("- Item {i} has enough words in it to wrap onto a second line here.\n"))
        .collect();
    let new_items: String = (0..12)
        .map(|k| format!("- New item {k} added to the list above the reader.\n"))
        .collect();
    keeps_its_place("list, items added above", &list, 0, &new_items, 1500.0);

    let nested: String = (0..40)
        .map(|i| {
            format!(
                "- Outer item {i} with a few words.\n  - Nested item {i} a with words enough to wrap here.\n  - Nested item {i} b with words enough to wrap here.\n"
            )
        })
        .collect();
    let at = nested.find("  - Nested item 2 a").unwrap();
    let new_nested: String = (0..10)
        .map(|k| format!("  - New nested item {k} added above the reader.\n"))
        .collect();
    keeps_its_place("nested items added above", &nested, at, &new_nested, 1500.0);

    let quote: String = (0..60)
        .map(|i| {
            format!(
                "> Quoted paragraph {i} has enough words in it to wrap onto a second line.\n>\n"
            )
        })
        .collect();
    let new_quoted: String = (0..10)
        .map(|k| format!("> New quoted paragraph {k} above the reader.\n>\n"))
        .collect();
    keeps_its_place(
        "quote, paragraphs added above",
        &quote,
        0,
        &new_quoted,
        1500.0,
    );

    let rtl: String = (0..60)
        .map(|i| format!("פסקה {i} עם מספיק מילים כדי לגלוש לשורה שנייה בעמודה צרה כזאת.\n\n"))
        .collect();
    keeps_its_place("right-to-left", &rtl, 0, &inserted_above(12), 1500.0);
}

#[test]
fn change_marks_mark_text_removed_at_the_start_and_at_the_end() {
    for md in [document(2), format!("\n\n{}", document(2))] {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        cache.set_change_marks(vec![0..0, md.len()..md.len()]);
        let frame = render(&ctx, &mut cache, &md, ONE_SHOT);
        let text_left = frame.text_left;
        let wedges: Vec<f32> = frame
            .filled
            .iter()
            .filter(|(is_rect, rect)| !*is_rect && rect.max.x <= text_left)
            .map(|(_, rect)| rect.center().y)
            .collect();
        assert_eq!(wedges.len(), 2, "{wedges:?}");
        let first = frame.y_of("Paragraph 0").unwrap();
        let last = frame.y_of("Heading 1").unwrap();
        assert!(wedges[0] <= first + 4.0, "{wedges:?} vs {first:.1}");
        assert!(wedges[1] > last, "{wedges:?} vs {last:.1}");
    }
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

// Devlog 165: tables and code blocks inside list items and quotes.

/// A code block of `lines` lines inside a container, each of its lines
/// written after `prefix`, with text before and after it there, and
/// `lead` opening the container.
fn nested_code_document(lead: &str, prefix: &str, lines: usize) -> String {
    let mut md = String::from("Intro paragraph above the list.\n\n");
    md.push_str(lead);
    md.push_str(&format!("{prefix}```\n"));
    for i in 0..lines {
        md.push_str(&format!("{prefix}code line {i} = compute({i});\n"));
    }
    md.push_str(&format!("{prefix}```\n{}\n", prefix.trim_end()));
    md.push_str(&format!("{prefix}Text after the code in the same block.\n"));
    md.push_str("\nClosing paragraph.\n");
    md
}

/// Where a code block sits, by its container: the lines that open it and
/// the prefix of the code block's own lines.
const NESTED_CODE: [(&str, &str, &str); 4] = [
    ("a list item", "- Step one runs the build.\n\n", "  "),
    (
        "a nested item",
        "- Outer step.\n  - Inner step runs the build.\n\n",
        "    ",
    ),
    (
        "a quote inside a list item",
        "- Step one.\n\n  > The log says:\n  >\n",
        "  > ",
    ),
    ("a top-level quote", "> The log says:\n>\n", "> "),
];

#[test]
fn a_code_block_in_a_list_item_or_quote_keeps_the_line_being_read() {
    for (place, lead, prefix) in NESTED_CODE {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let old = nested_code_document(lead, prefix, 200);
        render(&ctx, &mut cache, &old, ONE_SHOT);

        // The lines are units of their own, inside the block that holds
        // them, and the units tile that block.
        let units = cache.measured_units("doc", 0.0..f32::INFINITY);
        let line = |n: usize| {
            units
                .iter()
                .position(|unit| {
                    old[unit.source.clone()] == format!("code line {n} = compute({n});")
                })
                .unwrap_or_else(|| panic!("{place}: line {n} is no unit"))
        };
        let (l120, l121) = (line(120), line(121));
        for pair in units.windows(2) {
            assert_eq!(pair[0].bottom, pair[1].top, "{place}: units tile");
        }
        assert!(
            units
                .iter()
                .any(|unit| old[unit.source.clone()].contains("Text after the code")),
            "{place}: the text after the code is a unit"
        );
        // So is the text before it, without the code.
        let lead_words = lead.trim_end().rsplit(['-', '>']).next().unwrap().trim();
        let lead_words = &lead_words[..lead_words.len().min(12)];
        assert!(
            units.iter().any(|unit| {
                let text = &old[unit.source.clone()];
                text.contains(lead_words) && !text.contains("code line")
            }),
            "{place}: the text before the code ({lead_words:?}) is no unit of its own"
        );

        let offset = units[l120].top + 3.0;
        let before = settle_at(&ctx, &mut cache, &old, ONE_SHOT, offset);
        let row = units[l121].top - units[l120].top;
        let y_before = before.y_of("code line 0 ").expect("the code is painted") + 120.0 * row;
        let unit = cache
            .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
            .into_iter()
            .next()
            .unwrap();
        assert!(
            old[unit.source.clone()].starts_with("code line 120 "),
            "{place}: the unit at the top is {:?}",
            &old[unit.source.clone()]
        );

        // 20 lines inserted above line 4.
        let at = old.find("code line 4 ").unwrap() - prefix.len();
        let insert: String = (0..20).map(|k| format!("{prefix}new line {k}\n")).collect();
        let new = format!("{}{insert}{}", &old[..at], &old[at..]);
        let mut cache = CommonMarkCache::default();
        let after = render(
            &ctx,
            &mut cache,
            &new,
            View {
                version: 2,
                anchor: Some(ScrollAnchor::Source {
                    source: unit.source.start + insert.len(),
                    delta: before.offset() - unit.top,
                }),
                ..ONE_SHOT
            },
        );
        let y_after = after.y_of("code line 0 ").expect("the code is painted") + 140.0 * row;
        assert!(
            (y_after - y_before).abs() <= 1.0,
            "{place}: line 120 at {y_after:.1}, was at {y_before:.1}"
        );
    }
}

#[test]
fn a_table_in_a_list_item_keeps_the_row_being_read() {
    let mut old = String::from("Intro paragraph above the list.\n\n- Step one measured:\n\n  | Name | Value |\n  |---|---|\n");
    for i in 0..150 {
        old.push_str(&format!("  | row {i} cell | value {i} |\n"));
    }
    old.push_str("\n  Text after the table in the item.\n- Step two.\n\nClosing paragraph.\n");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    render(&ctx, &mut cache, &old, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let row69 = units
        .iter()
        .position(|unit| old[unit.source.clone()].starts_with("| row 69 cell"))
        .expect("row 69 is a unit");
    for pair in units.windows(2) {
        assert_eq!(pair[0].bottom, pair[1].top, "units tile");
    }

    let before = settle_at(&ctx, &mut cache, &old, ONE_SHOT, units[row69].top + 3.0);
    let y_before = before.y_of("row 69 cell").expect("row 69 is painted");
    let unit = cache
        .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
        .into_iter()
        .next()
        .unwrap();
    assert!(old[unit.source.clone()].starts_with("| row 69 cell"));

    let at = old.find("  | row 4 cell").unwrap();
    let insert: String = (0..20)
        .map(|k| format!("  | new row {k} | added {k} |\n"))
        .collect();
    let new = format!("{}{insert}{}", &old[..at], &old[at..]);
    let mut cache = CommonMarkCache::default();
    let after = render(
        &ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::Source {
                source: unit.source.start + insert.len(),
                delta: before.offset() - unit.top,
            }),
            ..ONE_SHOT
        },
    );
    let y_after = after.y_of("row 69 cell").expect("row 69 is painted");
    assert!(
        (y_after - y_before).abs() <= 1.0,
        "row 69 at {y_after:.1}, was at {y_before:.1}"
    );
}

/// A paragraph written as one long line, as agents write them, after
/// `lead`, its own lines prefixed with `prefix`.
fn long_paragraph_document(lead: &str, prefix: &str, words: usize) -> String {
    let line: Vec<String> = (0..words).map(|i| format!("w{i:03} alpha beta.")).collect();
    format!(
        "Intro paragraph above.\n\n{lead}{prefix}{}\n\nClosing paragraph.\n",
        line.join(" ")
    )
}

/// Where a long paragraph sits: the lines that open its container and its
/// own prefix.
const PARAGRAPH_PLACES: [(&str, &str, &str); 3] = [
    ("the top level", "", ""),
    ("a list item", "- Step one:\n\n", "  "),
    ("a quote", "> The agent wrote:\n>\n", "> "),
];

/// Each wrapped row of a long paragraph is a unit (md-viewer devlog 167):
/// the rows tile the block, their sources follow one another, and a
/// sentence added at the paragraph's start keeps the row being read.
#[test]
fn a_long_paragraph_keeps_the_row_being_read() {
    for (place, lead, prefix) in PARAGRAPH_PLACES {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let old = long_paragraph_document(lead, prefix, 400);
        render(&ctx, &mut cache, &old, ONE_SHOT);
        let units = cache.measured_units("doc", 0.0..f32::INFINITY);
        for pair in units.windows(2) {
            assert_eq!(pair[0].bottom, pair[1].top, "{place}: units tile");
        }
        let start = old.find("w000").unwrap();
        let end = old.find("w399 alpha beta.").unwrap() + "w399 alpha beta.".len();
        let rows: Vec<_> = units
            .iter()
            .filter(|unit| unit.source.start >= start && unit.source.start < end)
            .collect();
        assert!(rows.len() > 20, "{place}: {} rows", rows.len());
        for pair in rows.windows(2) {
            assert_eq!(
                pair[0].source.end, pair[1].source.start,
                "{place}: sources follow"
            );
            assert!(pair[0].bottom - pair[0].top < 40.0, "{place}: one row each");
        }
        // Every row starts at a word, the first at the paragraph's.
        assert_eq!(rows[0].source.start, start, "{place}");
        for row in &rows {
            assert!(
                old[row.source.clone()].starts_with('w')
                    || old[row.source.clone()].starts_with("alpha")
                    || old[row.source.clone()].starts_with("beta"),
                "{place}: a row starts with {:?}",
                &old[row.source.start..row.source.start + 6]
            );
        }
        // The last row runs to the paragraph's end, its line ending included.
        let last = rows.last().unwrap().source.end;
        assert!(
            last >= end && old[end..last].trim().is_empty(),
            "{place}: the last row ends at {last}, the text at {end}"
        );

        let reading = rows
            .iter()
            .find(|row| old[row.source.clone()].contains("w250 "))
            .expect("a row with w250");
        let before = settle_at(&ctx, &mut cache, &old, ONE_SHOT, reading.top + 3.0);
        let unit = cache
            .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
            .into_iter()
            .next()
            .unwrap();
        assert!(
            unit.source.start >= start && unit.source.end <= end,
            "{place}: the unit at the top is a row of the paragraph"
        );
        let screen_before = unit.top - before.offset();

        // A sentence added at the paragraph's start rewraps every row.
        // Some four rows of text: a sentence about one row long can fit in
        // the slack of the rows it rewraps and move nothing.
        let insert =
            "The agent added this sentence at the start, long enough to move every row. ".repeat(4);
        let insert = insert.as_str();
        let new = format!("{}{insert}{}", &old[..start], &old[start..]);
        let source = unit.source.start + insert.len();
        let mut cache = CommonMarkCache::default();
        let after = render(
            &ctx,
            &mut cache,
            &new,
            View {
                version: 2,
                anchor: Some(ScrollAnchor::Source {
                    source,
                    delta: before.offset() - unit.top,
                }),
                ..ONE_SHOT
            },
        );
        let top = cache
            .measured_units("doc", 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| unit.source.contains(&source))
            .expect("the row is measured")
            .top;
        let screen_after = top - after.offset();
        assert!(
            (screen_after - screen_before).abs() <= 1.0,
            "{place}: the row at {screen_after:.1}, was at {screen_before:.1}"
        );
        assert!(
            after.offset() > before.offset(),
            "{place}: the view moved with the text: {:.1} -> {:.1}, row {:?} -> top {top:.1}",
            before.offset(),
            after.offset(),
            unit
        );
    }
}

/// A paragraph on one row records nothing: it is a unit already.
#[test]
fn a_one_row_paragraph_is_one_unit() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = "Short paragraph.\n\nAnother short one.\n";
    render(&ctx, &mut cache, md, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    assert_eq!(units, blocks);
}

/// Where a long bullet sits in a tight list (md-viewer devlog 168): the
/// list's text before and after the long item's words.
const ITEM_PLACES: [(&str, &str, &str); 3] = [
    ("a top-level item", "- ", "\n- Short item.\n"),
    (
        "a nested item",
        "- Outer item.\n  - ",
        "\n  - Short nested item.\n- Next item.\n",
    ),
    (
        "an item with a nested list after its text",
        "- ",
        "\n  - nested a\n  - nested b\n- Next item.\n",
    ),
];

/// Each wrapped row of a long tight list item's text is a unit, as a long
/// paragraph's are (md-viewer devlog 168), and the item's nested list is a
/// unit apart from them.
#[test]
fn a_long_list_item_keeps_the_row_being_read() {
    for (place, before, after) in ITEM_PLACES {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let words: Vec<String> = (0..400).map(|i| format!("w{i:03} alpha beta.")).collect();
        let old = format!(
            "Intro paragraph above.\n\n{before}{}{after}\nClosing paragraph.\n",
            words.join(" ")
        );
        render(&ctx, &mut cache, &old, ONE_SHOT);
        let units = cache.measured_units("doc", 0.0..f32::INFINITY);
        for pair in units.windows(2) {
            assert_eq!(pair[0].bottom, pair[1].top, "{place}: units tile");
        }
        let start = old.find("w000").unwrap();
        let end = old.find("w399 alpha beta.").unwrap() + "w399 alpha beta.".len();
        let rows: Vec<_> = units
            .iter()
            .filter(|unit| unit.source.start >= start && unit.source.start < end)
            .collect();
        assert!(rows.len() > 20, "{place}: {} rows", rows.len());
        for pair in rows.windows(2) {
            assert_eq!(
                pair[0].source.end, pair[1].source.start,
                "{place}: sources follow"
            );
            assert!(pair[0].bottom - pair[0].top < 40.0, "{place}: one row each");
        }
        let last = rows.last().unwrap().source.end;
        assert!(
            last >= end && old[end..last].trim().is_empty(),
            "{place}: the last row ends at {last}, the text at {end}"
        );
        if after.contains("nested a") {
            // Its one-row items record nothing: the list after the lead
            // text is one unit, apart from the lead's rows.
            assert!(
                units.iter().any(|unit| {
                    let text = &old[unit.source.clone()];
                    text.contains("nested a") && !text.contains("w399")
                }),
                "{place}: the nested list is a unit apart from the lead's rows"
            );
        }

        let reading = rows
            .iter()
            .find(|row| old[row.source.clone()].contains("w250 "))
            .expect("a row with w250");
        let before_frame = settle_at(&ctx, &mut cache, &old, ONE_SHOT, reading.top + 3.0);
        let unit = cache
            .measured_units(
                "doc",
                before_frame.offset()..before_frame.offset() + VIEW_HEIGHT,
            )
            .into_iter()
            .next()
            .unwrap();
        assert!(
            unit.source.start >= start && unit.source.end <= end + 1,
            "{place}: the unit at the top is a row of the item"
        );
        let screen_before = unit.top - before_frame.offset();
        let insert =
            "The agent added this sentence at the start, long enough to move every row. ".repeat(4);
        let new = format!("{}{insert}{}", &old[..start], &old[start..]);
        let source = unit.source.start + insert.len();
        let mut cache = CommonMarkCache::default();
        let after_frame = render(
            &ctx,
            &mut cache,
            &new,
            View {
                version: 2,
                anchor: Some(ScrollAnchor::Source {
                    source,
                    delta: before_frame.offset() - unit.top,
                }),
                ..ONE_SHOT
            },
        );
        let top = cache
            .measured_units("doc", 0.0..f32::INFINITY)
            .into_iter()
            .find(|unit| unit.source.contains(&source))
            .expect("the row is measured")
            .top;
        let screen_after = top - after_frame.offset();
        assert!(
            (screen_after - screen_before).abs() <= 1.0,
            "{place}: the row at {screen_after:.1}, was at {screen_before:.1}"
        );
        assert!(
            after_frame.offset() > before_frame.offset(),
            "{place}: the view moved with the text"
        );
    }
}

/// A tight list of one-row items records nothing: each item is a unit
/// already. Only a nested one, inside another's block, has its row recorded
/// (devlog 262).
#[test]
fn a_list_of_short_items_keeps_its_units() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = "- One.\n- Two.\n- Three.\n";
    render(&ctx, &mut cache, md, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    assert_eq!(units, blocks);

    let mut cache = CommonMarkCache::default();
    let md = "- One.\n- Two.\n  - Nested.\n- Three.\n";
    render(&ctx, &mut cache, md, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let texts: Vec<_> = units
        .iter()
        .map(|unit| md[unit.source.clone()].trim())
        .collect();
    assert_eq!(texts, ["- One.", "- Two.", "Nested.", "- Three."]);
}

/// `measured_unit_top` answers the top of the unit holding a byte: a
/// paragraph's row, not its block (md-viewer devlog 169).
#[test]
fn the_top_of_the_unit_holding_a_byte_is_its_row() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = long_paragraph_document("", "", 400);
    render(&ctx, &mut cache, &md, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let row = units
        .iter()
        .find(|unit| md[unit.source.clone()].contains("w200 "))
        .expect("a row with w200");
    let at = md.find("w200 ").unwrap();
    assert_eq!(cache.measured_unit_top("doc", at), Some(row.top));
    let block_top = cache.measured_block_top("doc", at).unwrap();
    assert!(row.top > block_top + 100.0, "a row deep in its block");
    assert_eq!(cache.measured_unit_top("other", at), None);
}

/// Hebrew words for a long right-to-left paragraph: `מילה000 אלפא בטא.`.
fn rtl_words(count: usize) -> String {
    let words: Vec<String> = (0..count)
        .map(|i| format!("מילה{i:03} אלפא בטא."))
        .collect();
    words.join(" ")
}

/// The rows of a long right-to-left text, from `מילה000` to `מילה399`, are
/// units that tile and follow one another, each starting at a word; a
/// sentence added before the text keeps the row being read where it was
/// (md-viewer devlog 172).
fn rtl_text_keeps_the_row_being_read(ctx: &Context, place: &str, old: &str) {
    let mut cache = CommonMarkCache::default();
    render(ctx, &mut cache, old, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    for pair in units.windows(2) {
        assert_eq!(pair[0].bottom, pair[1].top, "{place}: units tile");
    }
    let start = old.find("מילה000").unwrap();
    let end = old.find("מילה399 אלפא בטא.").unwrap() + "מילה399 אלפא בטא.".len();
    let rows: Vec<_> = units
        .iter()
        .filter(|unit| unit.source.start >= start && unit.source.start < end)
        .collect();
    assert!(rows.len() > 20, "{place}: {} rows", rows.len());
    for pair in rows.windows(2) {
        assert_eq!(
            pair[0].source.end, pair[1].source.start,
            "{place}: sources follow"
        );
        assert!(pair[0].bottom - pair[0].top < 40.0, "{place}: one row each");
    }
    assert_eq!(rows[0].source.start, start, "{place}");
    for row in &rows {
        let text = &old[row.source.clone()];
        assert!(
            ["מילה", "אלפא", "בטא"]
                .iter()
                .any(|word| text.starts_with(word)),
            "{place}: a row starts with {:?}",
            text.chars().take(6).collect::<String>()
        );
    }

    let reading = rows
        .iter()
        .find(|row| old[row.source.clone()].contains("מילה250 "))
        .expect("a row with word 250");
    let before = settle_at(ctx, &mut cache, old, ONE_SHOT, reading.top + 3.0);
    let unit = cache
        .measured_units("doc", before.offset()..before.offset() + VIEW_HEIGHT)
        .into_iter()
        .next()
        .unwrap();
    assert!(
        unit.source.start >= start && unit.source.end <= end,
        "{place}: the unit at the top is a row of the text"
    );
    let screen_before = unit.top - before.offset();

    let insert = "הסוכן הוסיף את המשפט הזה בהתחלה, ארוך מספיק כדי להזיז כל שורה. ".repeat(4);
    let new = format!("{}{insert}{}", &old[..start], &old[start..]);
    let source = unit.source.start + insert.len();
    let mut cache = CommonMarkCache::default();
    let after = render(
        ctx,
        &mut cache,
        &new,
        View {
            version: 2,
            anchor: Some(ScrollAnchor::Source {
                source,
                delta: before.offset() - unit.top,
            }),
            ..ONE_SHOT
        },
    );
    let top = cache
        .measured_units("doc", 0.0..f32::INFINITY)
        .into_iter()
        .find(|unit| unit.source.contains(&source))
        .expect("the row is measured")
        .top;
    let screen_after = top - after.offset();
    assert!(
        (screen_after - screen_before).abs() <= 1.0,
        "{place}: the row at {screen_after:.1}, was at {screen_before:.1}"
    );
    assert!(
        after.offset() > before.offset(),
        "{place}: the view moved with the text"
    );
}

/// A long right-to-left paragraph records its rows as a left-to-right one
/// does (md-viewer devlog 172), at the top level, after a left-to-right
/// item's lead and in a quote. Needs the vendored epaint (devlog 173).
#[test]
fn a_long_rtl_paragraph_keeps_the_row_being_read() {
    let ctx = Context::default();
    if !common::require_bidi(&ctx) {
        return;
    }
    for (place, lead, prefix) in PARAGRAPH_PLACES {
        let old = format!(
            "Intro paragraph above.\n\n{lead}{prefix}{}\n\nClosing paragraph.\n",
            rtl_words(400)
        );
        rtl_text_keeps_the_row_being_read(&ctx, place, &old);
    }
}

/// A long right-to-left bullet's text records its rows (md-viewer devlog
/// 172), as a left-to-right one's do (devlog 168). Needs the vendored epaint.
#[test]
fn a_long_rtl_list_item_keeps_the_row_being_read() {
    let ctx = Context::default();
    if !common::require_bidi(&ctx) {
        return;
    }
    for (place, before, after) in ITEM_PLACES {
        let old = format!(
            "Intro paragraph above.\n\n{before}{}{after}\nClosing paragraph.\n",
            rtl_words(400)
        );
        rtl_text_keeps_the_row_being_read(&ctx, place, &old);
    }
}

/// On crates.io epaint, which has no bidi layout, a right-to-left galley has
/// more glyphs than characters, so its rows cannot be found by counting
/// glyphs: a long right-to-left paragraph stays one unit, as before
/// (md-viewer devlog 172). Skipped on the vendored epaint.
#[test]
fn a_long_rtl_paragraph_without_bidi_layout_stays_one_unit() {
    let ctx = Context::default();
    if !common::stock_epaint(&ctx) {
        return;
    }
    let mut cache = CommonMarkCache::default();
    let md = format!(
        "Intro paragraph.\n\n{}\n\nClosing paragraph.\n",
        rtl_words(400)
    );
    render(&ctx, &mut cache, &md, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    assert_eq!(units, blocks);
}

/// A short right-to-left paragraph records nothing: it is a unit already.
#[test]
fn a_one_row_rtl_paragraph_is_one_unit() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = "פסקה קצרה.\n\nעוד אחת קצרה.\n";
    render(&ctx, &mut cache, md, ONE_SHOT);
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let blocks = cache.measured_blocks("doc", 0.0..f32::INFINITY);
    assert_eq!(units, blocks);
}
