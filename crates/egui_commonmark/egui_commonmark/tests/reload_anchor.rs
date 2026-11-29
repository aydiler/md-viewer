//! A live reload keeps the reader at the same content (md-viewer devlog 157).
//! The app reads which blocks are on screen (`measured_blocks`) before the
//! text changes, maps one of them into the new text and hands it to the
//! viewer as a scroll anchor.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const VIEW_HEIGHT: f32 = 400.0;
const WIDTH: f32 = 500.0;

#[derive(Clone, Copy)]
struct View {
    progressive: bool,
    blocks: Option<usize>,
    version: u64,
}

const ONE_SHOT: View = View {
    progressive: false,
    blocks: None,
    version: 1,
};

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(WIDTH + 40.0, VIEW_HEIGHT),
        )),
        ..Default::default()
    };
    ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(WIDTH);
            CommonMarkViewer::new()
                .default_width(Some(WIDTH as usize))
                .progressive_measure(view.progressive)
                .progressive_measure_blocks(view.blocks)
                .content_version(view.version)
                .show_scrollable("doc", ui, cache, md);
        });
    });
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
