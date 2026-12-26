//! Right-to-left paragraphs and headings sit flush with the right edge of the
//! reading column (#108), in both the bootstrap and the viewport-slice pass.
//!
//! egui's default fonts have no Hebrew glyphs, so the text lays out as
//! replacement glyphs. That does not matter here: the direction is decided by
//! the renderer from the characters, and only the geometry is asserted.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use std::sync::Arc;

use egui::{vec2, Context, Pos2, RawInput, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer};

const PANE_WIDTH: f32 = 1000.0;
const COLUMN_WIDTH: usize = 600;

/// A wrapped English paragraph: its left edge is the column's left edge.
const ENGLISH: &str = "Reference paragraph that is long enough to wrap onto a second \
row of the reading column so that its left edge marks where the column starts, \
whatever the pane width and the scrollbar reservation.";

struct Painted {
    text: String,
    pos: Pos2,
    galley: Arc<egui::Galley>,
}

impl Painted {
    fn left(&self) -> f32 {
        self.pos.x + self.galley.rect.left()
    }
    fn right(&self) -> f32 {
        self.pos.x + self.galley.rect.right()
    }
}

fn collect(shape: &Shape, out: &mut Vec<Painted>) {
    match shape {
        Shape::Text(t) => out.push(Painted {
            text: t.galley.job.text.clone(),
            pos: t.pos,
            galley: t.galley.clone(),
        }),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

fn context() -> Context {
    let ctx = Context::default();
    let mut style = (*ctx.global_style()).clone();
    style
        .text_styles
        .insert(TextStyle::Body, egui::FontId::proportional(16.0));
    ctx.set_global_style(style);
    ctx
}

fn input() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(PANE_WIDTH, 800.0))),
        ..Default::default()
    }
}

fn frame(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    markdown: &str,
    input: RawInput,
) -> Vec<Painted> {
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .default_width(Some(COLUMN_WIDTH))
                .show_scrollable("rtl-doc", ui, cache, markdown);
        });
    });
    let mut painted = Vec::new();
    for clipped in full.shapes {
        collect(&clipped.shape, &mut painted);
    }
    painted
}

/// Bootstrap pass, then a viewport-slice pass.
fn render(markdown: &str) -> [Vec<Painted>; 2] {
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let bootstrap = frame(&ctx, &mut cache, markdown, input());
    let slice = frame(&ctx, &mut cache, markdown, input());
    [bootstrap, slice]
}

fn find<'a>(painted: &'a [Painted], marker: &str) -> &'a Painted {
    painted
        .iter()
        .find(|p| p.text.contains(marker))
        .unwrap_or_else(|| {
            let texts: Vec<&str> = painted.iter().map(|p| p.text.as_str()).collect();
            panic!("{marker:?} was not painted; painted: {texts:#?}")
        })
}

/// (left, right) of the reading column, from the English reference paragraph.
fn column(painted: &[Painted]) -> (f32, f32) {
    let left = find(painted, "Reference paragraph").left();
    (left, left + COLUMN_WIDTH as f32)
}

#[test]
fn rtl_paragraph_sits_at_the_right_edge() {
    let doc = format!("{ENGLISH}\n\nשלום עולם\n");
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let (left, right) = column(&painted);
        let rtl = find(&painted, "שלום");
        assert!(
            (rtl.right() - right).abs() <= 4.0,
            "{pass}: RTL paragraph should end at the column's right edge {right:.1}, \
             ends at {:.1}",
            rtl.right()
        );
        assert!(
            rtl.left() > left + 100.0,
            "{pass}: a short RTL paragraph should not start at the left edge {left:.1}, \
             starts at {:.1}",
            rtl.left()
        );
    }
}

#[test]
fn every_row_of_a_wrapped_rtl_paragraph_ends_at_the_right_edge() {
    let hebrew = "שלום עולם זה משפט ארוך ".repeat(12);
    let doc = format!("{ENGLISH}\n\n{hebrew}\n");
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let (_, right) = column(&painted);
        let rtl = find(&painted, "שלום");
        let rows: Vec<_> = rtl
            .galley
            .rows
            .iter()
            .filter(|r| !r.glyphs.is_empty())
            .collect();
        assert!(
            rows.len() > 1,
            "{pass}: fixture must wrap, got {} row(s)",
            rows.len()
        );
        for (i, row) in rows.iter().enumerate() {
            let row_right = rtl.pos.x + row.rect().right();
            assert!(
                (row_right - right).abs() <= 4.0,
                "{pass}: row {i} ends at {row_right:.1}, expected the right edge {right:.1}"
            );
        }
    }
}

#[test]
fn ltr_paragraphs_keep_the_left_edge() {
    // A paragraph whose first strong character is Latin is left to right,
    // even when Hebrew follows.
    let doc = format!("{ENGLISH}\n\nEnglish first, then עברית.\n");
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let (left, _) = column(&painted);
        let mixed = find(&painted, "English first");
        assert!(
            (mixed.left() - left).abs() <= 1.0,
            "{pass}: LTR paragraph moved: starts at {:.1}, column left {left:.1}",
            mixed.left()
        );
    }
}

#[test]
fn rtl_heading_sits_at_the_right_edge() {
    let doc = format!("{ENGLISH}\n\n## כותרת ראשית\n\nEnglish after.\n");
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let (left, right) = column(&painted);
        let heading = find(&painted, "כותרת");
        assert!(
            (heading.right() - right).abs() <= 4.0,
            "{pass}: RTL heading ends at {:.1}, expected {right:.1}",
            heading.right()
        );
        // The block after it is back on the left.
        let after = find(&painted, "English after");
        assert!(
            (after.left() - left).abs() <= 1.0,
            "{pass}: following paragraph moved"
        );
        assert!(
            after.pos.y > heading.pos.y,
            "{pass}: following paragraph overlaps the heading"
        );
    }
}

#[test]
fn rtl_paragraph_with_remote_image_keeps_the_old_path() {
    // A remote image may be blocked, which draws a button: this paragraph is
    // not merged, its first text piece still starts at the left edge.
    let doc = format!("{ENGLISH}\n\nשלום ![x](https://example.com/a.png) עולם\n");
    let [painted, _] = render(&doc);
    let (left, _) = column(&painted);
    let first = find(&painted, "שלום");
    assert!(
        (first.left() - left).abs() <= 1.0,
        "ineligible RTL paragraph should keep the per-label path, starts at {:.1}",
        first.left()
    );
    assert!(
        !first.text.contains("עולם"),
        "pieces were merged: {:?}",
        first.text
    );
}

#[test]
fn search_highlight_survives_inside_an_rtl_paragraph() {
    let doc = format!("{ENGLISH}\n\nשלום עולם\n");
    let start = doc.find("עולם").unwrap();
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let word = start..start + "עולם".len();
    cache.set_search_ranges(vec![word]);
    let painted = frame(&ctx, &mut cache, &doc, input());
    let rtl = find(&painted, "שלום");
    let highlighted = rtl
        .galley
        .job
        .sections
        .iter()
        .any(|s| s.format.background != egui::Color32::TRANSPARENT);
    assert!(
        highlighted,
        "no highlighted section in the RTL galley: {:?}",
        rtl.galley.job.sections
    );
}

#[test]
fn links_keep_their_look_inside_an_rtl_paragraph() {
    // Clicking them is tested in the root workspace (`tests/rtl_links.rs`):
    // mapping a pointer to a character in right-to-left text needs the
    // bidi-aware epaint that only md-viewer builds with.
    let doc = format!("{ENGLISH}\n\nשלום [קישור](other.md) עולם\n");
    let [painted, _] = render(&doc);
    let rtl = find(&painted, "קישור");
    assert!(
        rtl.text.contains("שלום") && rtl.text.contains("עולם"),
        "not merged: {:?}",
        rtl.text
    );
    let link_start = rtl.text.find("קישור").unwrap();
    let link_section = rtl
        .galley
        .job
        .sections
        .iter()
        .find(|s| s.byte_range.contains(&link_start.into()))
        .expect("section for the link text");
    assert!(
        link_section.format.underline.width > 0.0,
        "link is not underlined: {link_section:?}"
    );
}

/// Centres of the filled or hollow circles painted (bullet markers).
fn circles(ctx: &Context, cache: &mut CommonMarkCache, markdown: &str) -> Vec<Pos2> {
    fn walk(shape: &Shape, out: &mut Vec<Pos2>) {
        match shape {
            Shape::Circle(c) => out.push(c.center),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let full = ctx.run_frame(input(), |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .default_width(Some(COLUMN_WIDTH))
                .show_scrollable("rtl-doc", ui, cache, markdown);
        });
    });
    let mut out = Vec::new();
    for clipped in full.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

#[test]
fn rtl_bullet_item_puts_text_and_marker_at_the_right_edge() {
    let doc = format!("{ENGLISH}\n\n- שלום עולם\n- English item\n");
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let _ = frame(&ctx, &mut cache, &doc, input());
    let painted = frame(&ctx, &mut cache, &doc, input());
    let bullets = circles(&ctx, &mut cache, &doc);
    let (left, right) = column(&painted);

    let rtl = find(&painted, "שלום");
    assert!(
        rtl.right() < right && rtl.right() > right - 60.0,
        "RTL item text should end just left of the marker at the right edge {right:.1}, \
         ends at {:.1}",
        rtl.right()
    );
    assert!(
        rtl.left() > left + 100.0,
        "RTL item starts at the left edge"
    );
    let rtl_mid = rtl.pos.y + rtl.galley.rect.center().y;
    let marker = bullets
        .iter()
        .find(|c| (c.y - rtl_mid).abs() < 12.0)
        .unwrap_or_else(|| panic!("no bullet on the RTL item's line; bullets {bullets:?}"));
    assert!(
        marker.x > rtl.right() && marker.x <= right,
        "RTL bullet should sit between the text {:.1} and the right edge {right:.1}, at {:.1}",
        rtl.right(),
        marker.x
    );

    // The English item in the same list keeps its marker and text on the left.
    let ltr = find(&painted, "English item");
    assert!(
        ltr.left() < left + 60.0,
        "LTR item moved to {:.1}",
        ltr.left()
    );
    let ltr_mid = ltr.pos.y + ltr.galley.rect.center().y;
    let ltr_marker = bullets
        .iter()
        .find(|c| (c.y - ltr_mid).abs() < 12.0)
        .expect("bullet on the LTR item's line");
    assert!(
        ltr_marker.x < ltr.left(),
        "LTR bullet is not left of its text"
    );
}

#[test]
fn nested_rtl_items_indent_from_the_right_as_far_as_ltr_items_do_from_the_left() {
    let doc =
        format!("{ENGLISH}\n\n- Outer item\n  - Inner item\n\n---\n\n- שלום עולם\n  - תת פריט\n");
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let ltr_step = find(&painted, "Inner item").left() - find(&painted, "Outer item").left();
        let outer = find(&painted, "שלום");
        let inner = find(&painted, "תת");
        let rtl_step = outer.right() - inner.right();
        assert!(
            (rtl_step - ltr_step).abs() <= 2.0,
            "{pass}: nested RTL item steps {rtl_step:.1} px in from its parent, \
             an LTR one {ltr_step:.1} px"
        );
        assert!(inner.pos.y > outer.pos.y, "{pass}: nested item overlaps");
    }
}

#[test]
fn rtl_ordered_item_paints_its_number_on_the_right() {
    let doc = format!("{ENGLISH}\n\n1. שלום עולם\n2. עוד פריט\n");
    let [painted, _] = render(&doc);
    let item = find(&painted, "שלום");
    let number = painted
        .iter()
        .find(|p| p.text.contains('1') && (p.pos.y - item.pos.y).abs() < 12.0)
        .unwrap_or_else(|| panic!("no number on the first item's line"));
    assert!(
        number.left() > item.right(),
        "number {:.1}..{:.1} should be right of the item text ending at {:.1}",
        number.left(),
        number.right(),
        item.right()
    );
}

#[test]
fn loose_rtl_list_items_sit_at_the_right_edge() {
    let doc = format!("{ENGLISH}\n\n- שלום עולם\n\n- עוד פריט\n");
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let (left, right) = column(&painted);
        for marker in ["שלום", "עוד"] {
            let item = find(&painted, marker);
            assert!(
                item.right() > right - 60.0 && item.left() > left + 100.0,
                "{pass}: loose item {marker} at {:.1}..{:.1}, column {left:.1}..{right:.1}",
                item.left(),
                item.right()
            );
        }
    }
}

#[test]
fn rtl_table_cell_aligns_its_text_right() {
    // Tables stretch to the pane (#211), so a column's right edge is measured
    // as the start of the column after it.
    let doc = format!(
        "{ENGLISH}\n\n| First header | Second header |\n|---|---|\n| שלום | x |\n| English cell | y |\n"
    );
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let first = find(&painted, "First header");
        let second = find(&painted, "Second header");
        let rtl = find(&painted, "שלום");
        let ltr = find(&painted, "English cell");
        assert!(
            rtl.right() < second.left() && rtl.right() > second.left() - 24.0,
            "{pass}: RTL cell should end just before the next column at {:.1}, ends at {:.1}",
            second.left(),
            rtl.right()
        );
        assert!(
            rtl.left() > first.left() + 40.0,
            "{pass}: RTL cell starts at the column's left edge"
        );
        assert!(
            (ltr.left() - first.left()).abs() <= 1.0,
            "{pass}: LTR cell moved"
        );
    }
}

/// A cell that wraps aligns each of its rows as its column says, whatever
/// inline text it holds, and lines up with the cells of one row (md-viewer
/// devlog 253).
#[test]
fn wrapped_table_cells_follow_their_columns_alignment() {
    let long = "long words that have to **wrap over** some rows of `the column` here ".repeat(5);
    let doc = format!(
        "{ENGLISH}\n\n| Head | Middle | Right |\n|---|:---:|---:|\n\
         | a | one | two |\n| b | centred {long} | flush {long} |\n\
         | c | [link](https://example.com) {long} | end |\n"
    );
    for (pass, painted) in ["bootstrap", "slice"].iter().zip(render(&doc)) {
        let row_edges = |cell: &Painted| -> Vec<(f32, f32)> {
            let rows = cell.galley.rows.iter();
            rows.map(|row| {
                // The space a row wraps at hangs over its end.
                let ink = row.glyphs.iter().filter(|glyph| glyph.chr != ' ');
                let (left, right) = ink.fold((f32::MAX, f32::MIN), |(left, right), glyph| {
                    let x = cell.pos.x + row.pos.x + glyph.pos.x;
                    (left.min(x), right.max(x + glyph.advance_width))
                });
                (left, right)
            })
            .collect()
        };
        let (left, right) = row_edges(find(&painted, "one"))[0];
        let middle = (left + right) / 2.0;
        let centred = row_edges(find(&painted, "centred"));
        assert!(centred.len() > 2, "{pass}: the cell does not wrap");
        for (left, right) in centred {
            let off = (left + right) / 2.0 - middle;
            assert!(off.abs() < 1.5, "{pass}: a centred row is {off} off");
        }
        let edge = row_edges(find(&painted, "two"))[0].1;
        let flush = row_edges(find(&painted, "flush"));
        assert!(flush.len() > 2, "{pass}: the cell does not wrap");
        for (_, right) in flush {
            assert!(
                (right - edge).abs() < 1.5,
                "{pass}: a row ends at {right}, the column at {edge}"
            );
        }
    }
}

/// Square rectangles of checkbox size: the boxes of task-list checkboxes.
fn checkboxes(ctx: &Context, cache: &mut CommonMarkCache, markdown: &str) -> Vec<Rect> {
    fn walk(shape: &Shape, out: &mut Vec<Rect>) {
        match shape {
            Shape::Rect(r)
                if (8.0..=24.0).contains(&r.rect.width())
                    && (r.rect.width() - r.rect.height()).abs() < 1.0 =>
            {
                out.push(r.rect)
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let full = ctx.run_frame(input(), |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .default_width(Some(COLUMN_WIDTH))
                .show_scrollable("rtl-doc", ui, cache, markdown);
        });
    });
    let mut out = Vec::new();
    for clipped in full.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// Horizontal extent of the glyphs on a label's first row. A wrapping label's
/// galley starts at the row's left edge, before any widget on that row, so its
/// rect says nothing about where the text begins.
fn first_row_glyphs(text: &Painted) -> (f32, f32) {
    let row = text.galley.rows.first().expect("a row");
    let x = text.pos.x + row.pos.x;
    let left = row.glyphs.iter().map(|g| g.pos.x).fold(f32::MAX, f32::min);
    let right = row
        .glyphs
        .iter()
        .map(|g| g.pos.x + g.advance_width)
        .fold(f32::MIN, f32::max);
    (x + left, x + right)
}

fn on_row<'a>(rects: &'a [Rect], text: &Painted) -> &'a Rect {
    let mid = text.pos.y + text.galley.rect.center().y;
    rects
        .iter()
        .find(|r| (r.center().y - mid).abs() < 12.0)
        .unwrap_or_else(|| panic!("no checkbox on {:?}'s row; checkboxes {rects:?}", text.text))
}

#[test]
fn rtl_task_item_mirrors_the_ltr_task_item() {
    let doc = format!("{ENGLISH}\n\n- [ ] English task\n\n---\n\n- [x] שלום עולם\n");
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let _ = frame(&ctx, &mut cache, &doc, input());
    let painted = frame(&ctx, &mut cache, &doc, input());
    let boxes = checkboxes(&ctx, &mut cache, &doc);
    let bullets = circles(&ctx, &mut cache, &doc);
    let (left, right) = column(&painted);

    let ltr = find(&painted, "English task");
    let ltr_box = on_row(&boxes, ltr);
    let ltr_gap = first_row_glyphs(ltr).0 - ltr_box.right();

    let rtl = find(&painted, "שלום");
    let rtl_box = on_row(&boxes, rtl);
    let rtl_mid = rtl.pos.y + rtl.galley.rect.center().y;
    assert!(
        !bullets.iter().any(|c| (c.y - rtl_mid).abs() < 12.0),
        "a bullet beside the RTL task's checkbox; bullets {bullets:?}"
    );
    assert!(
        rtl.left() > left + 100.0 && rtl.right() > right - 100.0,
        "RTL task text at {:.1}..{:.1} is not at the right of the column {left:.1}..{right:.1}",
        rtl.left(),
        rtl.right()
    );
    let rtl_text_right = first_row_glyphs(rtl).1;
    assert!(
        rtl_text_right <= rtl_box.left() && rtl_box.right() <= right,
        "expected text {rtl_text_right:.1} <= checkbox {:.1}..{:.1} <= right edge {right:.1}",
        rtl_box.left(),
        rtl_box.right(),
    );
    let rtl_gap = rtl_box.left() - rtl_text_right;
    assert!(
        (rtl_gap - ltr_gap).abs() <= 2.0,
        "checkbox-to-text gap: RTL {rtl_gap:.1} px, LTR {ltr_gap:.1} px"
    );
    assert!(
        (rtl_box.center().y - ltr_box.center().y - (rtl.pos.y - ltr.pos.y)).abs() <= 2.0,
        "RTL checkbox sits {:.1} px from its text's row top, LTR {:.1} px",
        rtl_box.center().y - rtl.pos.y,
        ltr_box.center().y - ltr.pos.y
    );
}

#[test]
fn loose_rtl_task_items_put_their_checkboxes_right_of_the_text() {
    let doc = format!("{ENGLISH}\n\n- [ ] שלום עולם\n\n- [x] עוד פריט\n");
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let _ = frame(&ctx, &mut cache, &doc, input());
    let painted = frame(&ctx, &mut cache, &doc, input());
    let boxes = checkboxes(&ctx, &mut cache, &doc);
    let (_, right) = column(&painted);
    for marker in ["שלום", "עוד"] {
        let item = find(&painted, marker);
        let checkbox = on_row(&boxes, item);
        let text_right = first_row_glyphs(item).1;
        assert!(
            text_right <= checkbox.left() && checkbox.right() < right,
            "{marker}: text ends {text_right:.1}, checkbox {:.1}..{:.1}, right edge {right:.1}",
            checkbox.left(),
            checkbox.right()
        );
    }
}

#[test]
fn clicking_an_rtl_task_checkbox_toggles_it_in_the_source() {
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let mut text = "- [ ] שלום עולם\n".to_owned();
    let run = |input: RawInput, text: &mut String, cache: &mut CommonMarkCache| {
        let full = ctx.run_frame(input, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                CommonMarkViewer::new()
                    .default_width(Some(COLUMN_WIDTH))
                    .show_mut(ui, cache, text);
            });
        });
        let mut boxes = Vec::new();
        fn walk(shape: &Shape, out: &mut Vec<Rect>) {
            match shape {
                Shape::Rect(r)
                    if (8.0..=24.0).contains(&r.rect.width())
                        && (r.rect.width() - r.rect.height()).abs() < 1.0 =>
                {
                    out.push(r.rect)
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        for clipped in full.shapes {
            walk(&clipped.shape, &mut boxes);
        }
        boxes
    };
    let _ = run(input(), &mut text, &mut cache);
    let boxes = run(input(), &mut text, &mut cache);
    // egui's checkbox paints two concentric squares; one checkbox means one centre.
    let at = boxes.first().expect("a checkbox").center();
    assert!(
        boxes.iter().all(|b| (b.center() - at).length() < 3.0),
        "one checkbox: {boxes:?}"
    );
    assert!(
        at.x > PANE_WIDTH / 2.0,
        "the RTL checkbox is not on the right half: {at:?}"
    );
    let pointer = |pressed: bool| RawInput {
        events: vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ],
        ..input()
    };
    let _ = run(pointer(true), &mut text, &mut cache);
    let _ = run(pointer(false), &mut text, &mut cache);
    assert_eq!(text, "- [x] שלום עולם\n");
}

/// A paint step of a frame, in order: text galleys, filled rectangles and
/// textured rectangles (images).
#[cfg(feature = "math")]
#[derive(Debug)]
enum Step {
    Text(String, Rect, Vec<Rect>),
    Fill(Rect, egui::Color32),
    Image(Rect),
}

/// Render with `$x^2$` seeded as a rendered formula of `size`, then return the
/// paint steps of the last frame.
#[cfg(feature = "math")]
fn math_frames(markdown: &str, size: egui::Vec2) -> (Vec<Step>, egui::Color32) {
    fn walk(shape: &Shape, out: &mut Vec<Step>) {
        match shape {
            Shape::Text(t) => {
                // The ink of the formula placeholders (U+FFFC), in screen space.
                let mut ink = Vec::new();
                for row in &t.galley.rows {
                    for g in row.glyphs.iter().filter(|g| g.chr == '\u{FFFC}') {
                        let min = t.pos + row.pos.to_vec2() + g.pos.to_vec2() + g.uv_rect.offset;
                        ink.push(Rect::from_min_size(min, g.uv_rect.size));
                    }
                }
                out.push(Step::Text(
                    t.galley.job.text.clone(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                    ink,
                ))
            }
            Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
                out.push(Step::Image(r.rect))
            }
            Shape::Rect(r) => out.push(Step::Fill(r.rect, r.fill)),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    let mut steps = Vec::new();
    let mut panel_fill = egui::Color32::TRANSPARENT;
    for _ in 0..3 {
        let full = ctx.run_frame(input(), |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                panel_fill = ui.visuals().panel_fill;
                egui_commonmark_extended::seed_inline_math_size_for_test(
                    ui,
                    &mut cache,
                    "x^2",
                    &egui_commonmark_backend_extended::CommonMarkOptions::default(),
                    size,
                );
                CommonMarkViewer::new()
                    .default_width(Some(COLUMN_WIDTH))
                    .show_scrollable("rtl-doc", ui, &mut cache, markdown);
            });
        });
        steps.clear();
        for clipped in full.shapes {
            walk(&clipped.shape, &mut steps);
        }
    }
    (steps, panel_fill)
}

#[cfg(feature = "math")]
#[test]
fn rtl_paragraph_with_inline_math_sits_at_the_right_edge() {
    let doc = format!("{ENGLISH}\n\nשלום $x^2$ עולם\n");
    let (steps, _) = math_frames(&doc, vec2(30.0, 20.0));
    let english = steps
        .iter()
        .find_map(|s| match s {
            Step::Text(t, r, _) if t.contains("Reference paragraph") => Some(*r),
            _ => None,
        })
        .expect("reference paragraph");
    let (left, right) = (english.left(), english.left() + COLUMN_WIDTH as f32);
    let rtl = steps
        .iter()
        .find_map(|s| match s {
            Step::Text(t, r, _) if t.contains("שלום") => Some(*r),
            _ => None,
        })
        .expect("the RTL paragraph");
    assert!(
        rtl.right() > right - 4.0 && rtl.right() <= right + 0.5 && rtl.left() > left + 100.0,
        "RTL paragraph with a formula at {:.1}..{:.1}, column {left:.1}..{right:.1}",
        rtl.left(),
        rtl.right()
    );
    let image = steps
        .iter()
        .find_map(|s| match s {
            Step::Image(r) => Some(*r),
            _ => None,
        })
        .expect("the formula's image");
    assert!(
        rtl.contains_rect(image.shrink(0.5)) && (image.width() - 30.0).abs() < 0.5,
        "formula image {image:?} should lie inside the paragraph {rtl:?} at 30 px wide"
    );
    assert!(
        rtl.height() >= 20.0,
        "the paragraph's row ({:.1}) is lower than the formula",
        rtl.height()
    );
}

#[cfg(feature = "math")]
#[test]
fn rtl_inline_math_is_painted_over_a_patch_after_its_text() {
    let doc = format!("{ENGLISH}\n\nשלום $x^2$ עולם\n");
    let (steps, panel_fill) = math_frames(&doc, vec2(30.0, 20.0));
    let text_at = steps
        .iter()
        .position(|s| matches!(s, Step::Text(t, _, _) if t.contains("שלום")))
        .expect("the RTL paragraph");
    let image_at = steps
        .iter()
        .position(|s| matches!(s, Step::Image(_)))
        .expect("the formula's image");
    let Step::Image(image) = &steps[image_at] else {
        unreachable!()
    };
    // The patch hides the placeholder glyphs, which turn visible when selected.
    let patch_at = steps
        .iter()
        .position(|s| {
            matches!(s, Step::Fill(r, fill) if *fill == panel_fill
                && r.contains_rect(image.shrink(0.5))
                && (r.width() - image.width()).abs() < 1.0)
        })
        .unwrap_or_else(|| panic!("no patch under the formula; steps {steps:#?}"));
    assert!(
        text_at < patch_at && patch_at < image_at,
        "paint order text {text_at}, patch {patch_at}, image {image_at}"
    );
    let (Step::Text(_, _, ink), Step::Fill(patch, _)) = (&steps[text_at], &steps[patch_at]) else {
        unreachable!()
    };
    assert!(!ink.is_empty(), "no placeholder glyphs in the paragraph");
    for glyph in ink {
        assert!(
            patch.expand(0.5).contains_rect(*glyph),
            "placeholder ink {glyph:?} is not under the patch {patch:?}: it shows when selected"
        );
    }
}

/// A formula in a right-to-left table cell is painted over a patch of what
/// lies under the cell: the page background, and in the header row its fill
/// over it (devlogs 140, 237).
#[cfg(feature = "math")]
#[test]
fn rtl_inline_math_in_a_table_cell_is_painted_over_the_rows_background() {
    let doc = format!(
        "{ENGLISH}\n\n| שלום $x^2$ | b |\n|---|---|\n| עולם $x^2$ | d |\n| סכום $x^2$ | f |\n"
    );
    let (steps, panel_fill) = math_frames(&doc, vec2(30.0, 20.0));
    let faint_bg = context().global_style().visuals.faint_bg_color;
    let images: Vec<(usize, egui::Rect)> = steps
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s {
            Step::Image(r) => Some((i, *r)),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 3, "three formulas; steps {steps:#?}");
    let patch_with = |image: &egui::Rect, fill: egui::Color32, before: usize| {
        steps[..before].iter().rposition(|s| {
            matches!(s, Step::Fill(r, f) if *f == fill
                && r.contains_rect(image.shrink(0.5))
                && (r.width() - image.width()).abs() < 1.0)
        })
    };
    // Only the header row is filled.
    let (header_at, header) = images[0];
    let base = patch_with(&header, panel_fill, header_at).expect("the header formula's patch");
    let stripe = patch_with(&header, faint_bg, header_at)
        .expect("the header formula's patch in the header's colour");
    assert!(base < stripe, "the fill goes over the background patch");
    for &(at, body) in &images[1..] {
        assert!(
            patch_with(&body, panel_fill, at).is_some(),
            "a body formula's patch"
        );
        assert!(
            patch_with(&body, faint_bg, at).is_none(),
            "a body row has no fill, so its patch is the page background only"
        );
    }
}

/// Serves `test://` images of `IMAGE_SIZE` texels, so tests need no decoder.
struct TestImages;

const IMAGE_SIZE: [usize; 2] = [40, 24];

impl egui::load::ImageLoader for TestImages {
    fn id(&self) -> &str {
        "rtl_alignment::TestImages"
    }
    fn load(
        &self,
        _ctx: &Context,
        uri: &str,
        _size_hint: egui::load::SizeHint,
    ) -> egui::load::ImageLoadResult {
        if !uri.starts_with("test://") {
            return Err(egui::load::LoadError::NotSupported);
        }
        Ok(egui::load::ImagePoll::Ready {
            image: Arc::new(egui::ColorImage::filled(IMAGE_SIZE, egui::Color32::RED)),
        })
    }
    fn forget(&self, _uri: &str) {}
    fn forget_all(&self) {}
    fn byte_size(&self) -> usize {
        0
    }
}

/// Texts and textured rectangles (images) of a frame, in screen space.
fn texts_and_images(shapes: Vec<egui::epaint::ClippedShape>) -> (Vec<(String, Rect)>, Vec<Rect>) {
    fn walk(shape: &Shape, texts: &mut Vec<(String, Rect)>, images: &mut Vec<Rect>) {
        match shape {
            Shape::Text(t) => texts.push((
                t.galley.job.text.clone(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
                images.push(r.rect)
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, texts, images)),
            _ => {}
        }
    }
    let (mut texts, mut images) = (Vec::new(), Vec::new());
    for clipped in shapes {
        walk(&clipped.shape, &mut texts, &mut images);
    }
    (texts, images)
}

/// A context and cache whose image loaders serve `test://` images. The
/// renderer installs egui_extras' loaders on its first frame, and the last
/// loader added is asked first, so the test's goes in after that frame.
fn image_context() -> (Context, CommonMarkCache) {
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    image_frame(&ctx, &mut cache, "", input());
    ctx.add_image_loader(Arc::new(TestImages));
    (ctx, cache)
}

fn image_frame(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    markdown: &str,
    input: RawInput,
) -> (Vec<(String, Rect)>, Vec<Rect>) {
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .default_width(Some(COLUMN_WIDTH))
                .show_scrollable("rtl-doc", ui, cache, markdown);
        });
    });
    texts_and_images(full.shapes)
}

/// A local image in a right-to-left paragraph takes its place among the words
/// of the paragraph's galley, which ends at the column's right edge (devlog
/// 141).
#[test]
fn rtl_paragraph_and_heading_with_inline_image_reserve_the_image_box() {
    for block in ["", "## "] {
        let doc = format!("{ENGLISH}\n\n{block}שלום ![x](test://a.png) עולם\n");
        let (ctx, mut cache) = image_context();
        for pass in 0..3 {
            let pass = format!("{block:?} {pass}");
            let (texts, images) = image_frame(&ctx, &mut cache, &doc, input());
            let english = texts
                .iter()
                .find(|(t, _)| t.contains("Reference paragraph"))
                .expect("reference paragraph")
                .1;
            let (left, right) = (english.left(), english.left() + COLUMN_WIDTH as f32);
            let (text, rtl) = texts
                .iter()
                .find(|(t, _)| t.contains("שלום"))
                .expect("the RTL paragraph");
            assert!(
                text.contains("עולם"),
                "pass {pass}: the paragraph was not merged into one galley: {text:?}"
            );
            assert!(
            rtl.right() > right - 4.0 && rtl.right() <= right + 0.5 && rtl.left() > left + 100.0,
            "pass {pass}: RTL paragraph with an image at {:.1}..{:.1}, column {left:.1}..{right:.1}",
            rtl.left(),
            rtl.right()
        );
            let [image] = images[..] else {
                panic!("pass {pass}: expected one image, painted {images:?}")
            };
            assert!(
            rtl.expand(0.5).contains_rect(image)
                && (image.width() - IMAGE_SIZE[0] as f32).abs() < 0.5
                && (image.height() - IMAGE_SIZE[1] as f32).abs() < 0.5,
            "pass {pass}: image {image:?} should lie inside the paragraph {rtl:?} at its own size"
        );
            assert!(
                (image.bottom() - rtl.bottom()).abs() < 1.0,
                "pass {pass}: the image should sit on the row's bottom: {image:?} in {rtl:?}"
            );
        }
    }
}

/// Clicking an image in a right-to-left paragraph opens the image viewer, as
/// it does elsewhere.
#[test]
fn clicking_an_rtl_inline_image_opens_it() {
    let doc = format!("{ENGLISH}\n\nשלום ![x](test://a.png) עולם\n");
    let (ctx, mut cache) = image_context();
    let mut image = None;
    for _ in 0..3 {
        image = image_frame(&ctx, &mut cache, &doc, input())
            .1
            .first()
            .copied();
    }
    let at = image.expect("the image").center();
    let event = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let moved = RawInput {
        events: vec![egui::Event::PointerMoved(at)],
        ..input()
    };
    image_frame(&ctx, &mut cache, &doc, moved);
    assert!(cache.take_clicked_image().is_none());
    let press = RawInput {
        events: vec![event(true)],
        ..input()
    };
    image_frame(&ctx, &mut cache, &doc, press);
    let release = RawInput {
        events: vec![event(false)],
        ..input()
    };
    image_frame(&ctx, &mut cache, &doc, release);
    let clicked = cache.take_clicked_image();
    assert_eq!(
        clicked.map(|(_, size)| size),
        Some(vec2(IMAGE_SIZE[0] as f32, IMAGE_SIZE[1] as f32)),
        "the click did not open the image"
    );
}

/// A click on an image records the document's images around it, in source
/// order and each once, so the image viewer can step through them (md-viewer
/// devlog 176); the right-to-left path records them as `Image::end` does.
#[test]
fn clicking_an_image_records_the_documents_images() {
    let doc = format!(
        "![p](test://p.png)\n\n{ENGLISH}\n\nשלום ![x](test://a.png) עולם\n\n\
         ![q](test://q.png) ![again](test://a.png)\n"
    );
    let (ctx, mut cache) = image_context();
    let mut images = Vec::new();
    for _ in 0..3 {
        images = image_frame(&ctx, &mut cache, &doc, input()).1;
    }
    assert_eq!(images.len(), 4, "painted {images:?}");
    for (target, expected) in [(images[1], 1), (images[0], 0)] {
        let at = target.center();
        let event = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![event(true)],
            vec![event(false)],
        ] {
            let raw = RawInput { events, ..input() };
            image_frame(&ctx, &mut cache, &doc, raw);
        }
        assert!(
            cache.take_clicked_image().is_some(),
            "the click did not open the image"
        );
        let gallery = cache.take_clicked_image_gallery().expect("a gallery");
        assert_eq!(
            gallery.uris,
            ["test://p.png", "test://a.png", "test://q.png"],
            "the document's images, each once"
        );
        assert_eq!(gallery.index, expected);
        assert!(cache.take_clicked_image_gallery().is_none(), "taken once");
    }
}

/// An image in a right-to-left list item sits inside the item's text, which
/// ends left of the marker on the right.
#[test]
fn rtl_list_item_with_inline_image_reserves_the_image_box() {
    let doc = format!("{ENGLISH}\n\n- שלום ![x](test://a.png) עולם\n");
    let (ctx, mut cache) = image_context();
    for pass in 0..3 {
        let (texts, images) = image_frame(&ctx, &mut cache, &doc, input());
        let english = texts
            .iter()
            .find(|(t, _)| t.contains("Reference paragraph"))
            .expect("reference paragraph")
            .1;
        let right = english.left() + COLUMN_WIDTH as f32;
        let (text, item) = texts
            .iter()
            .find(|(t, _)| t.contains("שלום"))
            .expect("the RTL item");
        assert!(
            text.contains("עולם") && item.right() < right - 4.0 && item.right() > right - 60.0,
            "pass {pass}: item text {text:?} at {item:?} should be one galley ending left of the marker"
        );
        let [image] = images[..] else {
            panic!("pass {pass}: expected one image, painted {images:?}")
        };
        assert!(
            item.expand(0.5).contains_rect(image)
                && (image.width() - IMAGE_SIZE[0] as f32).abs() < 0.5,
            "pass {pass}: image {image:?} should lie inside the item's text {item:?}"
        );
    }
}

/// Frames of a document whose `$x^2$` is seeded as a rendered 30 × 20
/// formula, with `a.md` as a link hook. Returns the cache and the paint steps
/// of the last frame.
#[cfg(feature = "math")]
fn linked_math_frames(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    markdown: &str,
    events: Vec<egui::Event>,
) -> Vec<(String, Rect, bool)> {
    let full = ctx.run_frame(RawInput { events, ..input() }, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            egui_commonmark_extended::seed_inline_math_size_for_test(
                ui,
                cache,
                "x^2",
                &egui_commonmark_backend_extended::CommonMarkOptions::default(),
                vec2(30.0, 20.0),
            );
            CommonMarkViewer::new()
                .default_width(Some(COLUMN_WIDTH))
                .show_scrollable("rtl-doc", ui, cache, markdown);
        });
    });
    // (text or "IMAGE", rect, is image)
    fn walk(shape: &Shape, out: &mut Vec<(String, Rect, bool)>) {
        match shape {
            Shape::Text(t) => out.push((
                t.galley.job.text.clone(),
                t.galley.rect.translate(t.pos.to_vec2()),
                false,
            )),
            Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
                out.push(("IMAGE".into(), r.rect, true))
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in full.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// A formula inside a link in a right-to-left paragraph sits in the
/// paragraph's galley, which ends at the column's right edge, among the
/// link's words, so the link's character range covers it (devlog 144). A
/// link of nothing but a formula keeps it.
///
/// Clicking it is checked in the app: egui's default fonts have no Hebrew, and
/// the replacement glyphs they lay out do not map one to one to characters,
/// so a hit test on this galley lands on the wrong character.
#[cfg(feature = "math")]
#[test]
fn rtl_inline_math_inside_a_link_is_part_of_the_link() {
    for (doc, link_text, what) in [
        (
            format!("{ENGLISH}\n\nשלום [קישור $x^2$ כאן](a.md) עולם\n"),
            "קישור \u{FFFC}",
            "text and formula",
        ),
        (
            format!("{ENGLISH}\n\nשלום [$x^2$](a.md) עולם\n"),
            "שלום \u{FFFC}",
            "formula only",
        ),
        (
            format!("{ENGLISH}\n\n## שלום [קישור $x^2$ כאן](a.md) עולם\n"),
            "קישור \u{FFFC}",
            "heading",
        ),
    ] {
        let ctx = context();
        let mut cache = CommonMarkCache::default();
        let mut steps = Vec::new();
        for _ in 0..3 {
            steps = linked_math_frames(&ctx, &mut cache, &doc, Vec::new());
        }
        let english = steps
            .iter()
            .find(|(t, _, _)| t.contains("Reference paragraph"))
            .expect("reference paragraph")
            .1;
        let (left, right) = (english.left(), english.left() + COLUMN_WIDTH as f32);
        let (text, rtl, _) = steps
            .iter()
            .find(|(t, _, _)| t.contains("שלום"))
            .expect("the RTL paragraph");
        assert!(
            text.contains("עולם")
                && rtl.right() > right - 4.0
                && rtl.right() <= right + 0.5
                && rtl.left() > left + 100.0,
            "{what}: the paragraph {text:?} at {rtl:?} should be one galley at the column's right edge {right:.1}"
        );
        assert!(
            text.contains(link_text),
            "{what}: the formula's placeholder is not in its place in {text:?}"
        );
        let image = steps
            .iter()
            .find(|(_, _, image)| *image)
            .unwrap_or_else(|| panic!("{what}: the formula was not painted"))
            .1;
        assert!(
            rtl.contains_rect(image.shrink(0.5)),
            "{what}: the formula {image:?} lies outside the paragraph {rtl:?}"
        );
        // A click is hit-tested against the link's character range: every
        // placeholder must lie inside it.
        let spans = egui_commonmark_extended::rtl_link_spans_for_test();
        let (_, ranges) = spans
            .iter()
            .rev()
            .find(|(galley_text, _)| galley_text == text)
            .unwrap_or_else(|| panic!("{what}: no link in {text:?}"));
        for (index, chr) in text.chars().enumerate() {
            if chr == '\u{FFFC}' {
                assert!(
                    ranges.iter().any(|range| range.contains(&index)),
                    "{what}: placeholder {index} of {text:?} lies outside the link {ranges:?}"
                );
            }
        }
    }
}

/// A local image inside a link in a right-to-left paragraph takes its place
/// among the link's words, inside the link's character range, and the
/// paragraph stays one galley at the right edge (devlog 155). As in
/// left-to-right text, a link holding nothing but the image is the image.
#[test]
fn rtl_inline_image_inside_a_link_is_laid_out_in_the_paragraph() {
    for (doc, placed, what) in [
        (
            format!("{ENGLISH}\n\nשלום [קישור ![x](test://a.png) כאן](b.md) עולם\n"),
            "קישור \u{FFFC}",
            "text and image",
        ),
        (
            format!("{ENGLISH}\n\nשלום [![x](test://a.png)](b.md) עולם\n"),
            "שלום \u{FFFC}",
            "image only",
        ),
    ] {
        let (ctx, mut cache) = image_context();
        let mut frame = (Vec::new(), Vec::new());
        for _ in 0..3 {
            frame = image_frame(&ctx, &mut cache, &doc, input());
        }
        let (texts, images) = frame;
        let english = texts
            .iter()
            .find(|(t, _)| t.contains("Reference paragraph"))
            .expect("reference paragraph")
            .1;
        let right = english.left() + COLUMN_WIDTH as f32;
        let (text, rtl) = texts
            .iter()
            .find(|(t, _)| t.contains("שלום"))
            .unwrap_or_else(|| panic!("{what}: the RTL paragraph"));
        assert!(
            text.contains("עולם") && (rtl.right() - right).abs() <= 4.0,
            "{what}: {text:?} at {rtl:?} should be one galley ending at {right:.1}"
        );
        assert!(
            text.contains(placed),
            "{what}: the image's placeholder is not in its place in {text:?}"
        );
        let [image] = images[..] else {
            panic!("{what}: expected one image, painted {images:?}")
        };
        assert!(
            rtl.expand(0.5).contains_rect(image),
            "{what}: the image {image:?} lies outside the paragraph {rtl:?}"
        );
        if what == "text and image" {
            let spans = egui_commonmark_extended::rtl_link_spans_for_test();
            let (_, ranges) = spans
                .iter()
                .rev()
                .find(|(galley_text, _)| galley_text == text)
                .unwrap_or_else(|| panic!("{what}: no link in {text:?}"));
            for (index, chr) in text.chars().enumerate() {
                if chr == '\u{FFFC}' {
                    assert!(
                        ranges.iter().any(|range| range.contains(&index)),
                        "{what}: placeholder {index} lies outside the link {ranges:?}"
                    );
                }
            }
        }
    }
}

/// Press and release the primary button at `at`, a frame each.
fn click_at(ctx: &Context, cache: &mut CommonMarkCache, doc: &str, at: Pos2) {
    let event = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for events in [
        vec![egui::Event::PointerMoved(at)],
        vec![event(true)],
        vec![event(false)],
    ] {
        let raw = RawInput { events, ..input() };
        image_frame(ctx, cache, doc, raw);
    }
}

/// A footnote reference leads to its definition, and the definition's
/// number back to the reference that was followed (devlog 177).
#[test]
fn footnote_references_and_numbers_jump_both_ways() {
    // pulldown-cmark leaves `[^nope]`, with no definition, as text.
    let doc = "First fnq[^fnq] here.\n\nAgain fnq[^fnq] there, and a lost one[^nope].\n\n\
               [^fnq]: The note text.\n";
    let definition = doc.find("[^fnq]:").unwrap();
    let first = doc.find("[^fnq]").unwrap();
    let second = doc[first + 1..].find("[^fnq]").unwrap() + first + 1;
    let (ctx, mut cache) = image_context();
    let mut texts = Vec::new();
    for _ in 0..3 {
        texts = image_frame(&ctx, &mut cache, doc, input()).0;
    }
    let references: Vec<Rect> = texts
        .iter()
        .filter(|(t, _)| t == "fnq")
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(references.len(), 2, "painted {texts:?}");
    let number = texts
        .iter()
        .find(|(t, _)| t == "fnq.")
        .expect("the definition's number")
        .1;

    // A text's rect starts at its row's left edge here: click its end.
    let end = |r: Rect| Pos2::new(r.right() - 3.0, r.center().y);

    // Back with no reference followed yet: the first one.
    click_at(&ctx, &mut cache, doc, end(number));
    assert_eq!(cache.take_footnote_jump(), Some(first));

    // The second reference leads to the definition ...
    click_at(&ctx, &mut cache, doc, end(references[1]));
    assert_eq!(cache.take_footnote_jump(), Some(definition));
    assert_eq!(cache.take_footnote_jump(), None, "taken once");
    // ... and its number back to that reference.
    click_at(&ctx, &mut cache, doc, end(number));
    assert_eq!(cache.take_footnote_jump(), Some(second));
}
