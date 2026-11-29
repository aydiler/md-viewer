//! A right-to-left paragraph after a list item's first paragraph is laid out
//! right to left too (devlog 137).
//!
//! Only an item's lead text took the right-to-left path; a later paragraph of
//! the item, and a right-to-left paragraph in a left-to-right item, were
//! laid out left to right at the item's left edge.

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
fn find<'a>(texts: &'a [PaintedText], needle: &str) -> &'a PaintedText {
    texts
        .iter()
        .find(|t| t.text.contains(needle))
        .unwrap_or_else(|| {
            let all: Vec<_> = texts.iter().map(|t| (&t.text, t.rect.min)).collect();
            panic!("no painted text containing {needle:?} in {all:?}")
        })
}

/// `later` is below `earlier` and ends at the same right edge.
#[track_caller]
fn assert_below_same_right_edge(texts: &[PaintedText], earlier: &str, later: &str) {
    let a = find(texts, earlier).rect;
    let b = find(texts, later).rect;
    assert!(
        b.top() >= a.bottom() - 0.5,
        "{later:?} (top {:.1}) must be below {earlier:?} (bottom {:.1})",
        b.top(),
        a.bottom()
    );
    assert!(
        (b.right() - a.right()).abs() <= 1.0,
        "{later:?} must end at {earlier:?}'s right edge: {:.1} vs {:.1}",
        b.right(),
        a.right()
    );
}

#[test]
fn a_right_to_left_items_later_paragraphs_end_at_its_text_edge() {
    let texts = render(
        "- שלום פסקה ראשונה.\n\n  עולם פסקה שנייה.\n\n  ירושלים פסקה שלישית.\n- English next item.\n",
    );
    assert_below_same_right_edge(&texts, "שלום", "עולם");
    assert_below_same_right_edge(&texts, "עולם", "ירושלים");
    // Right-aligned: far from the left edge.
    assert!(find(&texts, "עולם").rect.left() > WIDTH / 2.0);
}

#[test]
fn a_nested_right_to_left_items_later_paragraph_ends_at_its_own_edge() {
    let texts = render("- שלום חיצוני\n  - פנימי ראשון.\n\n    פנימי שני.\n- English next item.\n");
    assert_below_same_right_edge(&texts, "פנימי ראשון", "פנימי שני");
    let outer = find(&texts, "שלום חיצוני").rect;
    let inner = find(&texts, "פנימי שני").rect;
    assert!(
        inner.right() < outer.right() - 10.0,
        "the nested item's paragraph ({:.1}) must sit inside the outer item's edge ({:.1})",
        inner.right(),
        outer.right()
    );
}

#[test]
fn a_right_to_left_task_items_later_paragraph_ends_where_its_checkbox_does() {
    let texts = render("- [ ] משימה ראשונה.\n\n  משימה שנייה.\n");
    let lead = find(&texts, "ראשונה").rect;
    let later = find(&texts, "שנייה").rect;
    assert!(later.top() >= lead.bottom() - 0.5);
    // The lead's text ends left of the checkbox; a later paragraph runs to
    // the marker's gap, as a left-to-right task item's later paragraph starts
    // at the marker's gap rather than after the checkbox.
    let shift = later.right() - lead.right();
    assert!(
        (10.0..40.0).contains(&shift),
        "the later paragraph should end a checkbox's width right of the lead text, not {shift:.1}"
    );
}

#[test]
fn a_right_to_left_paragraph_in_a_left_to_right_item_ends_at_the_column_edge() {
    let texts = render("שלום פסקה למעלה.\n\n- English lead paragraph.\n\n  עולם פסקה בפריט.\n");
    let top_level = find(&texts, "שלום").rect;
    let in_item = find(&texts, "עולם").rect;
    assert!(
        (in_item.right() - top_level.right()).abs() <= 1.0,
        "the paragraph in the item ({:.1}) must end at the column's edge ({:.1})",
        in_item.right(),
        top_level.right()
    );
    assert!(in_item.top() >= find(&texts, "English lead").rect.bottom() - 0.5);
}

/// After a nested right-to-left item ends, a later paragraph of its
/// left-to-right parent ends at the column's edge, not at the nested item's.
#[test]
fn a_paragraph_after_a_nested_right_to_left_item_belongs_to_its_parent() {
    let texts = render(
        "שלום פסקה למעלה.\n\n- English outer lead.\n\n  - פנימי ראשון.\n\n  עולם פסקה של ההורה.\n",
    );
    let top_level = find(&texts, "שלום").rect;
    let parent_para = find(&texts, "עולם").rect;
    assert!(
        (parent_para.right() - top_level.right()).abs() <= 1.0,
        "the parent's paragraph ({:.1}) must end at the column's edge ({:.1})",
        parent_para.right(),
        top_level.right()
    );
}
