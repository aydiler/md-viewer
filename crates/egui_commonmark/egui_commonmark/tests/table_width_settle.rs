//! A table that measuring passes lay out before its first paint, while the
//! pane is still settling (md-viewer's zoom and window size arrive over the
//! first frames), is painted fitted to the width it is shown at (devlog 161).

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const HEIGHT: f32 = 400.0;

/// Paragraphs that push the tables below the first screen, then a Markdown
/// table and an HTML table.
fn document() -> String {
    let mut md = String::new();
    for i in 0..30 {
        md.push_str(&format!(
            "Paragraph {i} has enough words in it to wrap in a narrow column.\n\n"
        ));
    }
    md.push_str("| Key | Action |\n|---|---|\n");
    for i in 0..6 {
        md.push_str(&format!("| key {i} | action {i} |\n"));
    }
    md.push_str("\n<table>\n<tr><th>Name</th><th>Role</th></tr>\n");
    for i in 0..6 {
        md.push_str(&format!("<tr><td>name {i}</td><td>role {i}</td></tr>\n"));
    }
    md.push_str("</table>\n\nAfter the tables.\n");
    md
}

/// One frame with the pane `width` wide; the screen x of each painted text.
fn render(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    width: f32,
    offset: Option<f32>,
) -> Vec<(String, f32)> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, HEIGHT))),
        ..Default::default()
    };
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .pending_scroll_offset(offset)
                .show_scrollable("doc", ui, cache, md);
        });
    });
    let mut texts = Vec::new();
    for clipped in &full.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    texts
}

fn collect_texts(shape: &Shape, texts: &mut Vec<(String, f32)>) {
    match shape {
        Shape::Text(text) => texts.push((text.galley.text().to_owned(), text.pos.x)),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts(shape, texts);
            }
        }
        _ => {}
    }
}

fn x_of(texts: &[(String, f32)], text: &str) -> f32 {
    texts
        .iter()
        .find(|(painted, _)| painted == text)
        .map(|(_, x)| *x)
        .unwrap_or_else(|| panic!("{text:?} is not painted"))
}

/// Two frames at each of `widths` in turn, the tables below the view all the
/// while; then the view scrolled to them, at the last width.
fn tables_painted_after(widths: &[f32]) -> Vec<(String, f32)> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let md = document();
    for &width in widths {
        for _ in 0..2 {
            let texts = render(&ctx, &mut cache, &md, width, None);
            assert!(
                !texts.iter().any(|(text, _)| text == "key 0"),
                "the table is not painted yet"
            );
        }
    }
    let width = *widths.last().unwrap();
    let top = cache
        .measured_block_top("doc", md.find("| Key").unwrap())
        .expect("the table is measured");
    render(&ctx, &mut cache, &md, width, Some(top - 10.0));
    let mut texts = Vec::new();
    for _ in 0..3 {
        texts = render(&ctx, &mut cache, &md, width, None);
    }
    texts
}

#[test]
fn a_table_measured_at_a_passing_width_is_painted_fitted_to_the_final_one() {
    let settled = tables_painted_after(&[900.0]);
    let raced = tables_painted_after(&[500.0, 900.0]);
    // The Markdown table is the case. An HTML table keys its state on the
    // pass's scope, so the painted one never reads a measuring pass's entry:
    // it is a guard here.
    for text in ["action 3", "role 3"] {
        let (x, expected) = (x_of(&raced, text), x_of(&settled, text));
        assert!(
            (x - expected).abs() <= 1.0,
            "{text:?} at x {x:.1}; {expected:.1} where the pane was never narrower"
        );
    }
}
