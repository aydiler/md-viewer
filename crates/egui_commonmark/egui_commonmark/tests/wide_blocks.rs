//! A table that needs more than the text's width reaches past it on both
//! sides, and nothing else moves (md-viewer devlog 261).

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 520.0;
const PANE: f32 = 900.0;
const WIDE: f32 = 120.0;

const TABLE: &str = "| Head A | Head B | Head C |
|---|---|---|
| some words that take a good deal of the room there is for them | as many words here that do so as well | last |
";

struct Painted {
    /// Text, screen x, content y.
    texts: Vec<(String, f32, f32)>,
    extent: f32,
    /// Text and its rows.
    rows: Vec<(String, usize)>,
}

impl Painted {
    fn at(&self, text: &str) -> (f32, f32) {
        let mut found = self.texts.iter().filter(|(t, _, _)| t == text);
        match (found.next(), found.next()) {
            (Some((_, x, y)), None) => (*x, *y),
            _ => panic!(
                "{text:?} is not painted once: {:?}",
                self.texts.iter().map(|(t, _, _)| t).collect::<Vec<_>>()
            ),
        }
    }
}

fn collect(shape: &Shape, origin: f32, texts: &mut Vec<(String, f32, f32)>) {
    match shape {
        Shape::Text(text) => texts.push((
            text.galley.text().to_owned(),
            text.pos.x + text.galley.rect.left(),
            text.pos.y + text.galley.rect.top() - origin,
        )),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, origin, texts)),
        _ => {}
    }
}

fn count_rows(shape: &Shape, rows: &mut Vec<(String, usize)>) {
    match shape {
        Shape::Text(text) => rows.push((text.galley.text().to_owned(), text.galley.rows.len())),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| count_rows(s, rows)),
        _ => {}
    }
}

fn render(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    height: f32,
    progressive: bool,
    offset: Option<f32>,
    wide: f32,
) -> Painted {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(PANE, height))),
        ..Default::default()
    };
    let mut out = None;
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            out = Some(
                CommonMarkViewer::new()
                    .default_width(Some(WIDTH as usize))
                    .progressive_measure(progressive)
                    .wide(wide, wide)
                    .title_scale(1.25)
                    .pending_scroll_offset(offset)
                    .show_scrollable("doc", ui, cache, md),
            );
        });
    });
    let out = out.expect("panel ran once");
    let origin = out.inner_rect.top() - out.state.clamped_offset().y;
    let mut texts = Vec::new();
    let mut rows = Vec::new();
    for clipped in full.shapes {
        count_rows(&clipped.shape, &mut rows);
        collect(&clipped.shape, origin, &mut texts);
    }
    let extent = out.content_size.y;
    Painted {
        texts,
        extent,
        rows,
    }
}

fn settled(md: &str, height: f32, progressive: bool, wide: f32) -> Painted {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    // A busy computer measures less in a frame, so not a number of frames.
    for frame in 0..2000 {
        render(&ctx, &mut cache, md, height, progressive, None, wide);
        if frame >= 10 && cache.measured_source_end("doc").is_none() {
            break;
        }
    }
    assert_eq!(cache.measured_source_end("doc"), None, "measured whole");
    render(&ctx, &mut cache, md, height, progressive, None, wide)
}

#[test]
fn a_wide_table_reaches_past_the_text() {
    let md = format!("# Doc\n\nBefore.\n\n{TABLE}\nAfter.\n");
    let (narrow, wide) = (
        settled(&md, 2000.0, false, 0.0),
        settled(&md, 2000.0, false, WIDE),
    );
    let text = narrow.at("Before.").0;
    let moved = narrow.at("Head A").0 - wide.at("Head A").0;
    assert!(moved > 40.0 && moved <= WIDE + 1.0, "{moved}");
    assert!(wide.at("Head C").0 > narrow.at("Head C").0 + 40.0);
    for word in ["Doc", "Before.", "After."] {
        assert_eq!(wide.at(word).0, text, "{word}");
    }
    // Its rows wrap less.
    assert!(wide.at("After.").1 < narrow.at("After.").1);
}

#[test]
fn a_small_table_and_one_in_a_list_or_quote_stay_in_the_text() {
    let small = "| Head A | Head B |\n|---|---|\n| a | b |\n".to_owned();
    let inside = |prefix: &str| -> String {
        let lines = TABLE.lines().map(|line| format!("{prefix}{line}\n"));
        lines.collect()
    };
    for table in [
        small,
        format!("- item\n\n{}", inside("  ")),
        format!("> quote\n>\n{}", inside("> ")),
    ] {
        let md = format!("Before.\n\n{table}\nAfter.\n");
        let (narrow, wide) = (
            settled(&md, 2000.0, false, 0.0),
            settled(&md, 2000.0, false, WIDE),
        );
        assert_eq!(wide.at("Head A"), narrow.at("Head A"), "{md}");
        assert_eq!(wide.at("After."), narrow.at("After."), "{md}");
    }
}

#[test]
fn measuring_in_pieces_gives_the_same_height() {
    let md: String = (0..60)
        .map(|i| format!("# Part {i}\n\nWords.\n\n{TABLE}\n"))
        .collect();
    let whole = settled(&md, 600.0, false, WIDE);
    let pieces = settled(&md, 600.0, true, WIDE);
    assert!(
        (whole.extent - pieces.extent).abs() < 1.0,
        "{} {}",
        whole.extent,
        pieces.extent
    );
}

/// No ordinary word is cut in two while the columns have the room.
#[test]
fn words_in_a_table_stay_whole() {
    let md = "| Day | To | What we would do differently |\n|---|---|---|\n\
| 1 | Lowerhutte | Start an hour earlier, the path lies in the sun, and take more of the water \
that the spring did not have when we came by late in the day |\n";
    let painted = settled(md, 2000.0, false, 0.0);
    let rows = painted.rows.iter().find(|(text, _)| text == "Lowerhutte");
    assert_eq!(rows.expect("the cell").1, 1);
}

/// Fitted for one font and capped by the needs of another, the columns came
/// out short of the room (md-viewer devlog 262).
#[test]
fn a_table_is_fitted_again_for_another_font() {
    let md = format!("{TABLE}\nAfter.\n");
    let head = |larger_first: bool| {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let mut last = 0.0;
        for size in [if larger_first { 11.0 } else { 17.0 }, 17.0] {
            ctx.all_styles_mut(|style| {
                let font = egui::FontId::proportional(size);
                style.text_styles.insert(egui::TextStyle::Body, font);
            });
            for _ in 0..6 {
                last = render(&ctx, &mut cache, &md, 900.0, false, None, WIDE)
                    .at("Head C")
                    .0;
            }
        }
        last
    };
    let (fresh, changed) = (head(false), head(true));
    assert!((fresh - changed).abs() < 1.5, "{fresh} {changed}");
}

/// A line stands above the footnotes that follow text, once, and not where the
/// text has one of its own (md-viewer devlog 262).
#[test]
fn footnotes_at_the_end_stand_apart() {
    let top = |md: &str, word: &str| settled(md, 2000.0, false, 0.0).at(word).1;
    let gap = |md: &str| top(md, "First.") - top(md, "Text.");
    let apart = gap("[^a] [^b]\n\nText.\n\n[^a]: First.\n[^b]: Second.\n");
    let plain = gap("[^a] [^b]\n\nText.\n\nFirst.\n");
    assert!(apart > plain + 10.0, "{apart} {plain}");
    // The second follows as before.
    let two = "[^a] [^b]\n\nText.\n\n[^a]: First.\n\n[^b]: Second.\n";
    assert!(top(two, "Second.") - top(two, "First.") < apart - 10.0);
    let ruled = gap("[^a] [^b]\n\nText.\n\n---\n\n[^a]: First.\n");
    assert!((ruled - apart).abs() < 12.0, "{ruled} {apart}");
}

/// Each item of a nested list has a place of its own, one row or more
/// (md-viewer devlog 262).
#[test]
fn a_nested_item_is_found_where_it_stands() {
    let md = "Text.\n\n- Outer\n  - Inner one\n  - Inner two\n    - Deep\n- Last\n\n  Later.\n";
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let mut painted = None;
    for _ in 0..4 {
        painted = Some(render(&ctx, &mut cache, md, 900.0, false, None, 0.0));
    }
    let painted = painted.unwrap();
    for word in ["Outer", "Inner one", "Inner two", "Deep", "Last", "Later."] {
        let top = cache
            .measured_unit_top("doc", md.find(word).unwrap())
            .unwrap();
        let y = painted.at(word).1;
        assert!((top - y).abs() < 16.0, "{word}: {top} {y}");
    }
}
