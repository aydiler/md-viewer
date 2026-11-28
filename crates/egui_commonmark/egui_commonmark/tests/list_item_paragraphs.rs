//! A list item with more than one paragraph lays each paragraph out on its
//! own rows (devlog 133). An item's content is one wrapping row and lists turn
//! the paragraph newlines off, so the second paragraph used to continue the
//! first one's row.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 600.0;

struct PaintedText {
    text: String,
    rect: Rect,
}

fn collect(shape: &Shape, texts: &mut Vec<PaintedText>) {
    match shape {
        Shape::Text(t) => texts.push(PaintedText {
            text: t.galley.job.text.clone(),
            rect: t.galley.rect.translate(t.pos.to_vec2()),
        }),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect(shape, texts);
            }
        }
        _ => {}
    }
}

fn render(markdown: &str) -> Vec<PaintedText> {
    let ctx = Context::default();
    let mut style = (*ctx.global_style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, egui::FontId::proportional(16.0));
    ctx.set_global_style(style);

    let mut cache = CommonMarkCache::default();
    let mut texts = Vec::new();
    // Two passes so font and layout caches settle; only the last one counts.
    for pass in 0..2 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH + 40.0, 800.0))),
            ..Default::default()
        };
        let full = ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                ui.set_max_width(WIDTH);
                CommonMarkViewer::new()
                    .default_width(Some(WIDTH as usize))
                    .show(ui, &mut cache, markdown);
            });
        });
        if pass == 1 {
            for clipped in full.shapes {
                collect(&clipped.shape, &mut texts);
            }
        }
    }
    texts
}

#[track_caller]
fn find<'a>(texts: &'a [PaintedText], prefix: &str) -> &'a PaintedText {
    texts
        .iter()
        .find(|t| t.text.starts_with(prefix))
        .unwrap_or_else(|| {
            let all: Vec<_> = texts.iter().map(|t| (&t.text, t.rect.min)).collect();
            panic!("no painted text starting with {prefix:?} in {all:?}")
        })
}

/// `later` starts on a row of its own below `earlier`, at the same left edge.
#[track_caller]
fn assert_below_same_column(texts: &[PaintedText], earlier: &str, later: &str) {
    let a = find(texts, earlier).rect;
    let b = find(texts, later).rect;
    assert!(
        b.top() >= a.bottom() - 0.5,
        "{later:?} (top {}) must start below {earlier:?} (bottom {})",
        b.top(),
        a.bottom()
    );
    assert!(
        (b.left() - a.left()).abs() <= 1.0,
        "{later:?} (left {}) must start in {earlier:?}'s column (left {})",
        b.left(),
        a.left()
    );
}

/// Distance from the bottom of `earlier` to the top of `later`.
fn gap(texts: &[PaintedText], earlier: &str, later: &str) -> f32 {
    find(texts, later).rect.top() - find(texts, earlier).rect.bottom()
}

#[test]
fn a_bullet_items_second_paragraph_starts_below_the_first() {
    let texts =
        render("- Alpha first paragraph.\n\n  Bravo second paragraph.\n- Charlie next item.\n");
    assert_below_same_column(&texts, "Alpha", "Bravo");
    assert_below_same_column(&texts, "Bravo", "Charlie");
}

#[test]
fn paragraphs_in_an_item_are_as_far_apart_as_top_level_paragraphs() {
    let top = render("Alpha first paragraph.\n\nBravo second paragraph.\n");
    let item = render("- Alpha first paragraph.\n\n  Bravo second paragraph.\n");
    let top_gap = gap(&top, "Alpha", "Bravo");
    let item_gap = gap(&item, "Alpha", "Bravo");
    assert!(
        (top_gap - item_gap).abs() <= 1.0,
        "gap inside an item {item_gap} must match the top-level gap {top_gap}"
    );
}

#[test]
fn ordered_and_task_items_keep_their_markers_on_the_first_paragraph() {
    let texts =
        render("7. Alpha first paragraph.\n\n   Bravo second paragraph.\n8. Charlie next item.\n");
    assert_below_same_column(&texts, "Alpha", "Bravo");
    let marker = find(&texts, "7.").rect;
    let alpha = find(&texts, "Alpha").rect;
    assert!(
        (marker.center().y - alpha.center().y).abs() <= 2.0,
        "the number must stay on the first paragraph's row: {marker:?} vs {alpha:?}"
    );
    assert!(find(&texts, "8.").rect.top() >= find(&texts, "Bravo").rect.bottom() - 0.5);

    let texts = render("- [ ] Alpha task paragraph.\n\n  Bravo second paragraph.\n");
    assert_below_same_column(&texts, "Alpha", "Bravo");
}

#[test]
fn a_paragraph_after_a_nested_list_returns_to_the_outer_column() {
    let texts = render(
        "- Alpha outer paragraph.\n\n  - Bravo nested item.\n  - Charlie nested item.\n\n  Delta outer paragraph.\n- Echo next item.\n",
    );
    assert_below_same_column(&texts, "Alpha", "Delta");
    let charlie = find(&texts, "Charlie").rect;
    let delta = find(&texts, "Delta").rect;
    assert!(
        delta.top() >= charlie.bottom() - 0.5,
        "Delta (top {}) must start below the nested list (bottom {})",
        delta.top(),
        charlie.bottom()
    );
    assert_below_same_column(&texts, "Delta", "Echo");
}

#[test]
fn a_paragraph_after_a_code_block_in_an_item_starts_below_it() {
    let texts = render(
        "- Alpha first paragraph.\n\n  ```\n  code line\n  ```\n\n  Bravo after the code.\n",
    );
    let code = find(&texts, "code line").rect;
    let bravo = find(&texts, "Bravo").rect;
    assert!(
        bravo.top() >= code.bottom(),
        "{bravo:?} must start below {code:?}"
    );
    assert!((bravo.left() - find(&texts, "Alpha").rect.left()).abs() <= 1.0);
}

/// Only the item's lead text takes the right-to-left path; a later paragraph
/// in the item is laid out left to right (`rtl_block_starts`). It still
/// belongs on its own row.
#[test]
fn a_right_to_left_items_second_paragraph_starts_below_the_first() {
    let texts = render("- שלום פסקה ראשונה.\n\n  עולם פסקה שנייה.\n- Charlie next item.\n");
    let first = find(&texts, "שלום").rect;
    let second = find(&texts, "עולם").rect;
    assert!(
        second.top() >= first.bottom() - 0.5,
        "the second paragraph (top {}) must start below the first (bottom {})",
        second.top(),
        first.bottom()
    );
    assert!(find(&texts, "Charlie").rect.top() >= second.bottom() - 0.5);
}

/// Item tops measured before devlog 133: lists whose items hold one
/// paragraph each keep their layout.
#[test]
fn lists_without_multi_paragraph_items_keep_their_layout() {
    let tight = render("- Alpha one\n- Bravo two\n- Charlie three\n\nDelta after.\n");
    let loose = render("- Alpha one\n\n- Bravo two\n\n- Charlie three\n\nDelta after.\n");
    let tops = |texts: &[PaintedText]| -> Vec<f32> {
        ["Alpha", "Bravo", "Charlie", "Delta"]
            .iter()
            .map(|p| find(texts, p).rect.top())
            .collect()
    };
    let (tight, loose) = (tops(&tight), tops(&loose));
    assert_eq!(tight, PINNED_TIGHT, "tight list moved");
    assert_eq!(loose, PINNED_LOOSE, "loose list moved");
}

const PINNED_TIGHT: [f32; 4] = [8.0, 26.0, 44.0, 80.0];
const PINNED_LOOSE: [f32; 4] = [8.0, 26.0, 44.0, 80.0];

/// The row break is for list items only: a footnote definition's text stays
/// on its number's row.
#[test]
fn a_footnote_definition_keeps_its_text_on_the_numbers_row() {
    let texts = render("Alpha text[^1].\n\n[^1]: Bravo note text.\n");
    let note = find(&texts, "Bravo").rect;
    let number = texts
        .iter()
        .filter(|t| t.text == "1.")
        .map(|t| t.rect)
        .next()
        .unwrap_or_else(|| panic!("no footnote number \"1.\""));
    assert!(
        (number.center().y - note.center().y).abs() <= 4.0,
        "the note text {note:?} must stay on the number's row {number:?}"
    );
}
