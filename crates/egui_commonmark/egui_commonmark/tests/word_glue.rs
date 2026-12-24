//! Punctuation after a styled piece of text must not start a row (md-viewer
//! devlog 243): every styled piece is a label of its own, and egui wraps
//! each on its own.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

/// Each painted piece of a row: its top, left and text.
fn collect(shape: &Shape, out: &mut Vec<(f32, f32, String)>) {
    match shape {
        Shape::Text(t) => {
            for row in &t.galley.rows {
                // Without the space hidden at a row's start.
                let glyphs = || {
                    row.glyphs
                        .iter()
                        .filter(|g| g.chr != ' ' || g.advance_width > 1.0)
                };
                if let Some(first) = glyphs().next() {
                    out.push((
                        t.pos.y + row.pos.y + first.pos.y,
                        t.pos.x + row.pos.x + first.pos.x,
                        glyphs().map(|g| g.chr).collect(),
                    ));
                }
            }
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

/// The text of each screen row in a column of `width`.
fn rows(ctx: &Context, markdown: &str, width: usize) -> Vec<String> {
    let mut cache = CommonMarkCache::default();
    let mut pieces = Vec::new();
    for _ in 0..2 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
            ..Default::default()
        };
        let full = ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(width))
                    // md-viewer's: without one, a wrapped link in a heading
                    // stands a few points above its line (devlog 266).
                    .line_height(1.5)
                    .show_scrollable((markdown, width), ui, &mut cache, markdown);
            });
        });
        pieces.clear();
        for clipped in full.shapes {
            collect(&clipped.shape, &mut pieces);
        }
    }
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rows: Vec<Vec<(f32, f32, String)>> = Vec::new();
    for piece in pieces {
        match rows.last_mut() {
            Some(row) if piece.0 - row[0].0 < 5.0 => row.push(piece),
            _ => rows.push(vec![piece]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.1.total_cmp(&b.1));
            row.into_iter().map(|(_, _, text)| text).collect()
        })
        .collect()
}

/// Over many widths, no row starts with `run`, and no text is lost.
fn assert_stays(markdown: &str, plain: &str, run: &str) {
    // One context: a new one loads the fonts again.
    let ctx = Context::default();
    for width in (120..420).step_by(3) {
        let rows = rows(&ctx, markdown, width);
        assert!(
            !rows.iter().any(|row| row.trim_start().starts_with(run)),
            "{run:?} starts a row at {width}: {rows:#?}"
        );
        assert!(
            rows.iter().all(|row| !row.starts_with(' ')),
            "a row starts with a space at {width}: {rows:#?}"
        );
        let words = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(words(&rows.concat()), words(plain), "at {width}");
    }
}

#[test]
fn a_comma_stays_with_the_styled_word_before_it() {
    let plain = "We open the new shop, and then the old one closes for good.";
    for styled in [
        "**new shop**",
        "~~new shop~~",
        "*new shop*",
        "`new shop`",
        "[new shop](x.md)",
        "**[new shop](x.md)**",
    ] {
        assert_stays(&plain.replace("new shop", styled), plain, ",");
    }
}

#[test]
fn a_suffix_stays_with_the_styled_word_before_it() {
    let plain = "Everything on this list is Ana's work and nobody else's.";
    assert_stays(&plain.replace("Ana", "**Ana**"), plain, "'s");
}

#[test]
fn a_comma_stays_with_a_web_address_and_in_lists_quotes_and_headings() {
    let plain = "Read it on https://a.org, then come back here.";
    assert_stays(plain, plain, ",");
    let plain = "The items in new shop, and more of them.";
    let styled = plain.replace("new shop", "**new shop**");
    assert_stays(&format!("> {styled}"), plain, ",");
    let head = "The short new shop, and more";
    assert_stays(
        &format!("## {}", head.replace("new shop", "[new shop](x.md)")),
        head,
        ",",
    );
    assert_stays(
        &format!("## {}", head.replace("new shop", "`new shop`")),
        head,
        ",",
    );
}

#[test]
fn a_link_over_two_rows_is_one_tab_stop() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut cache = CommonMarkCache::default();
    let link = "[a link that is long enough for three rows of this column](https://a.org)";
    let mut focused = 0;
    for frame in 0..4 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
            ..Default::default()
        };
        let full = ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(200))
                    .show_scrollable("tab stops", ui, &mut cache, link);
            });
        });
        if frame == 3 {
            focused = full
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .iter()
                .filter(|(_, node)| node.supports_action(egui::accesskit::Action::Focus))
                .count();
        }
    }
    assert_eq!(focused, 1);
}
