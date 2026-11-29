//! The block after a long table has one position at every scroll offset
//! (devlog 139).
//!
//! egui_extras' `heterogeneous_rows` adds one item spacing after the last row
//! when it skips that row, and none when it lays it out, so the table's
//! allocation was 3 pt taller whenever its last row was off screen: the text
//! after the table moved by 3 pt with the scroll position.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

fn document(rows: usize) -> String {
    let mut md = String::from("Intro.\n\n| Key | Note |\n|---|---|\n");
    for i in 0..rows {
        md.push_str(&format!("| key_{i} | note for row {i} |\n"));
    }
    md.push_str("\nAfter the table mentions a needle.\n");
    md
}

/// Where the paragraph after the table is recorded (the find-bar position of
/// "needle"), with the view scrolled to `offset`. A slice that starts above
/// the table lays out the paragraph wherever the viewport is.
fn needle_y(md: &str, offset: f32) -> f32 {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let start = md.find("needle").unwrap();
    for frame in 0..6 {
        if frame == 4 {
            let range = start..start + 6;
            cache.set_search_ranges(vec![range.clone()]);
            cache.set_active_search_range(Some(range));
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 800.0))),
            ..Default::default()
        };
        ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                ui.set_max_width(600.0);
                CommonMarkViewer::new()
                    .default_width(Some(600))
                    .pending_scroll_offset((frame == 2).then_some(offset))
                    .show_scrollable("doc", ui, &mut cache, md);
            });
        });
    }
    cache
        .active_search_y()
        .unwrap_or_else(|| panic!("no position recorded for the paragraph at offset {offset}"))
}

#[test]
fn the_text_after_a_long_table_has_one_position_at_every_scroll_offset() {
    let md = document(400);
    let ys: Vec<f32> = [0.0, 2000.0, 5000.0, 8200.0]
        .into_iter()
        .map(|offset| needle_y(&md, offset))
        .collect();
    for y in &ys {
        assert!(
            (y - ys[3]).abs() <= 0.5,
            "the paragraph after the table is recorded at {ys:?} for different scroll offsets"
        );
    }
}
