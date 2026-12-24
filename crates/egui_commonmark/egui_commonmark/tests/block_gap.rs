//! Editing a block in place (md-viewer devlog 241): the viewer leaves a gap
//! where a top-level block would be drawn, and reports where its text was
//! clicked.

use egui::{CentralPanel, Context, Event, Pos2, Rect, Vec2};
use egui_commonmark_extended::{BlockGap, BlockPick, CommonMarkCache, CommonMarkViewer};

const FULL: f32 = 100_000.0;

fn pass(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    text: &str,
    gap: Option<BlockGap>,
    events: Vec<Event>,
) -> Vec<(String, Rect)> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 900.0))),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        CentralPanel::default().show(ui, |ui| {
            CommonMarkViewer::new()
                .text_clicks(true)
                .block_gap(gap)
                .details(true)
                .heading_folding(true)
                .progressive_measure(true)
                .show_scrollable("doc", ui, cache, text);
        });
    });
    out.textures_delta.clear();
    out.shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                // A label that goes on in a row starts right of its galley.
                let mut rect = text.galley.rect;
                if let Some(row) = text.galley.rows.first() {
                    let first = row.glyphs.first().map_or(0.0, |glyph| glyph.pos.x);
                    rect.min.x = row.pos.x + first;
                }
                let rect = rect.translate(text.pos.to_vec2());
                Some((text.galley.text().to_owned(), rect))
            }
            _ => None,
        })
        .collect()
}

fn settled(text: &str, gap: Option<BlockGap>) -> (Context, CommonMarkCache, Vec<(String, Rect)>) {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let mut texts = Vec::new();
    for _ in 0..4 {
        texts = pass(&ctx, &mut cache, text, gap, vec![]);
    }
    (ctx, cache, texts)
}

fn find(texts: &[(String, Rect)], what: &str) -> Rect {
    texts
        .iter()
        .find(|(text, _)| text.contains(what))
        .unwrap_or_else(|| panic!("{what:?} is not drawn: {texts:?}"))
        .1
}

fn click(at: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(at),
        Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

/// The source byte a click at `at` reports.
fn clicked(ctx: &Context, cache: &mut CommonMarkCache, text: &str, at: Pos2) -> Option<usize> {
    pass(ctx, cache, text, None, click(at, true));
    pass(ctx, cache, text, None, click(at, false));
    cache.take_text_click()
}

const DOC: &str = "\
# Title

First paragraph here.

- one
- two

| a | b |
|---|---|
| c | d |

> quoted

```rust
let x = 1;
let y = 2;
```

---

Last paragraph.
";

#[test]
fn a_gap_replaces_its_block_and_nothing_else() {
    let (_, mut cache, all) = settled(DOC, None);
    assert_eq!(cache.block_gap_rect(), None);
    for (start, gone) in [
        ("# Title", "Title"),
        ("First", "First paragraph"),
        ("- one", "one"),
        ("| a", "a"),
        ("> quoted", "quoted"),
        ("```rust", "let x"),
        ("Last", "Last paragraph"),
    ] {
        let source = DOC.find(start).unwrap();
        let block = cache
            .top_level_block("doc", source, BlockPick::At)
            .expect("a block");
        assert_eq!(block.start, source, "{start}");
        let gap = BlockGap {
            source,
            height: 77.0,
            empty: 0.0,
        };
        let (_, gapped, left) = settled(DOC, Some(gap));
        let rect = gapped.block_gap_rect().expect("a gap on screen");
        assert_eq!(rect.height(), 77.0, "{start}");
        assert!(
            !left.iter().any(|(text, _)| text == gone),
            "{start}: {left:?}"
        );
        for (text, _) in &all {
            // Not the copy button's icon, which is the code block's.
            let other = DOC.contains(text.trim());
            if other && !DOC[block.clone()].contains(text.trim()) {
                assert!(
                    left.iter().any(|(t, _)| t == text),
                    "{start}: {text:?} is gone"
                );
            }
        }
    }
}

#[test]
fn a_gap_as_tall_as_its_paragraph_moves_nothing() {
    let (_, _, all) = settled(DOC, None);
    let first = find(&all, "First paragraph");
    let gap = BlockGap {
        source: DOC.find("First").unwrap(),
        height: first.height(),
        empty: 0.0,
    };
    let (_, cache, left) = settled(DOC, Some(gap));
    let rect = cache.block_gap_rect().unwrap();
    assert!((rect.top() - first.top()).abs() < 1.0, "{rect:?} {first:?}");
    let (was, is) = (find(&all, "Last"), find(&left, "Last"));
    assert!((was.top() - is.top()).abs() < 1.0, "{was:?} {is:?}");
}

#[test]
fn a_gap_as_tall_as_a_heading_moves_nothing() {
    let doc = "# Title\n\nFirst.\n\n## Part\n\nLast.\n";
    let (_, _, all) = settled(doc, None);
    for (source, text) in [(0, "Title"), (doc.find("##").unwrap(), "Part")] {
        let was = find(&all, text);
        let gap = BlockGap {
            source,
            height: was.height(),
            empty: 0.0,
        };
        let (_, cache, left) = settled(doc, Some(gap));
        let rect = cache.block_gap_rect().unwrap();
        assert!((rect.top() - was.top()).abs() < 1.0, "{rect:?} {was:?}");
        let (was, is) = (find(&all, "Last"), find(&left, "Last"));
        assert!((was.top() - is.top()).abs() < 1.0, "{was:?} {is:?}");
    }
}

#[test]
fn a_gap_that_opens_grows_and_closes_ends_as_a_fresh_layout_does() {
    let (ctx, mut cache, before) = settled(DOC, None);
    let source = DOC.find("- one").unwrap();
    for height in [30.0, 60.0, 45.0] {
        let gap = Some(BlockGap {
            source,
            height,
            empty: 0.0,
        });
        let mut now = Vec::new();
        for _ in 0..3 {
            now = pass(&ctx, &mut cache, DOC, gap, vec![]);
        }
        let (_, _, fresh) = settled(DOC, gap);
        assert_eq!(now, fresh, "{height}");
    }
    let mut now = Vec::new();
    for _ in 0..3 {
        now = pass(&ctx, &mut cache, DOC, None, vec![]);
    }
    assert_eq!(now, before);
}

#[test]
fn a_click_reports_the_character_under_the_pointer() {
    let (ctx, mut cache, texts) = settled(DOC, None);
    for what in [
        "First paragraph",
        "Last paragraph",
        "Title",
        "two",
        "quoted",
        "c",
        "let x",
    ] {
        let rect = texts
            .iter()
            .find(|(text, _)| text.starts_with(what))
            .unwrap()
            .1;
        // Just inside the first letter.
        let row = rect.top() + 8.0_f32.min(rect.height() / 2.0);
        let at = clicked(&ctx, &mut cache, DOC, Pos2::new(rect.left() + 1.0, row));
        let wanted = match what {
            "c" => DOC.find("| c").unwrap() + 2,
            what => DOC.find(what).unwrap(),
        };
        assert_eq!(at, Some(wanted), "{what}");
    }
}

#[test]
fn a_click_beside_the_text_reports_the_rows_end() {
    let (ctx, mut cache, texts) = settled(DOC, None);
    let row = find(&texts, "First paragraph");
    let at = clicked(&ctx, &mut cache, DOC, Pos2::new(560.0, row.center().y));
    let end = DOC.find("First").unwrap() + "First paragraph here.".len();
    assert_eq!(at, Some(end));
    // Below everything: the document's end.
    let at = clicked(&ctx, &mut cache, DOC, Pos2::new(300.0, 890.0));
    assert_eq!(at, Some(DOC.trim_end().len()));
}

#[test]
fn text_with_inline_marks_reports_its_own_bytes() {
    let text = "Some **bold** and `code` text, then *more*.\n";
    let (ctx, mut cache, texts) = settled(text, None);
    for what in ["bold", "code", "more"] {
        let rect = find(&texts, what);
        let at = clicked(
            &ctx,
            &mut cache,
            text,
            Pos2::new(rect.left() + 1.0, rect.center().y),
        );
        assert_eq!(at, text.find(what), "{what}");
    }
}

#[test]
fn links_keep_their_clicks_and_off_reports_nothing() {
    let text = "See [the site](https://example.com) now.\n";
    let (ctx, mut cache, texts) = settled(text, None);
    let link = find(&texts, "the site");
    assert_eq!(clicked(&ctx, &mut cache, text, link.center()), None);
}

#[test]
fn blocks_are_found_before_at_and_after() {
    let text = "Intro.\n\n<details>\n<summary>More</summary>\n\nHidden.\n\n</details>\n\nEnd.\n";
    let (_, mut cache, _) = settled(text, None);
    let mut pick = |at: usize, pick| cache.top_level_block("doc", at, pick).map(|r| r.start);
    assert_eq!(pick(3, BlockPick::At), Some(0));
    assert_eq!(pick(0, BlockPick::After), Some(0));
    // The closed region's body and tags are passed over.
    assert_eq!(pick(8, BlockPick::After), text.find("End."));
    assert_eq!(pick(text.len(), BlockPick::Before), text.find("End."));
    assert_eq!(pick(text.find("End.").unwrap(), BlockPick::Before), Some(0));
}

#[test]
fn a_gap_in_a_long_document_keeps_the_layout_above() {
    let mut text = String::new();
    for i in 0..3000 {
        text.push_str(&format!("Paragraph number {i} with some words in it.\n\n"));
    }
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    for _ in 0..200 {
        pass(&ctx, &mut cache, &text, None, vec![]);
    }
    let units = cache.measured_units("doc", 0.0..FULL);
    let source = text.find("Paragraph number 20 ").unwrap();
    let gap = Some(BlockGap {
        source,
        height: 200.0,
        empty: 0.0,
    });
    pass(&ctx, &mut cache, &text, gap, vec![]);
    let now = cache.measured_units("doc", 0.0..FULL);
    assert!(now.len() > 20, "{}", now.len());
    assert_eq!(units[..20], now[..20]);
}
