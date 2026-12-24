//! GitHub-style `<details>` blocks (devlog 152): a summary row that opens and
//! closes the Markdown between `<details>` and `</details>`.
//!
//! A closed region's body is not laid out, so what follows moves up; the
//! viewport slice and progressive measurement may start after any region,
//! and must lay the document out exactly as one pass from the top does.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::header_position_key;
use egui_commonmark_extended::{
    table_cells_measured_for_test, CommonMarkCache, CommonMarkViewer, ScrollAnchor,
    ScrollAnchorStatus,
};

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
/// Tall enough that one viewport holds the whole fixture.
const WHOLE_HEIGHT: f32 = 200_000.0;

#[derive(Clone, Copy)]
struct View {
    height: f32,
    offset: Option<f32>,
    progressive: bool,
    details: bool,
    measure_to: Option<usize>,
    anchor: Option<ScrollAnchor>,
}

const VIEW: View = View {
    height: VIEWPORT_HEIGHT,
    offset: None,
    progressive: false,
    details: true,
    measure_to: None,
    anchor: None,
};

struct Painted {
    text: String,
    /// Content y: screen y minus the content's top.
    y: f32,
    /// Screen rectangle.
    rect: Rect,
}

struct Frame {
    texts: Vec<Painted>,
}

impl Frame {
    fn has(&self, needle: &str) -> bool {
        self.texts
            .iter()
            .any(|painted| painted.text.contains(needle))
    }

    #[track_caller]
    fn find(&self, needle: &str) -> &Painted {
        self.texts
            .iter()
            .find(|painted| painted.text.contains(needle))
            .unwrap_or_else(|| {
                let texts: Vec<&str> = self.texts.iter().map(|p| p.text.as_str()).collect();
                panic!("{needle:?} not painted; painted {texts:?}")
            })
    }
}

fn input(height: f32, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(WIDTH + 40.0, height),
        )),
        events,
        ..Default::default()
    }
}

fn render_with(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    view: View,
    events: Vec<egui::Event>,
) -> Frame {
    let mut out = None;
    let full = ctx.run_frame(input(view.height, events), |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(WIDTH);
            out = Some(
                CommonMarkViewer::new()
                    .default_width(Some(WIDTH as usize))
                    .details(view.details)
                    .progressive_measure(view.progressive)
                    .progressive_measure_blocks(view.progressive.then_some(2))
                    .pending_scroll_offset(view.offset)
                    .measure_to_source(view.measure_to)
                    .scroll_anchor(view.anchor)
                    .show_scrollable("doc", ui, cache, md),
            );
        });
    });
    let out = out.expect("panel ran once");
    let origin = out.inner_rect.top() - out.state.clamped_offset().y;
    let mut texts = Vec::new();
    for clipped in full.shapes {
        collect(&clipped.shape, origin, &mut texts);
    }
    Frame { texts }
}

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    render_with(ctx, cache, md, view, Vec::new())
}

fn collect(shape: &Shape, origin: f32, texts: &mut Vec<Painted>) {
    match shape {
        Shape::Text(text) => {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            texts.push(Painted {
                text: text.galley.text().to_owned(),
                y: rect.top() - origin,
                rect,
            });
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, origin, texts)),
        _ => {}
    }
}

fn settle(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    for _ in 0..4 {
        render(ctx, cache, md, view);
    }
    render(ctx, cache, md, view)
}

/// Click at `at`: move, press and release in separate frames, as a pointer
/// does; then two frames, because a click changes the state when the next
/// frame starts.
fn click(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View, at: Pos2) -> Frame {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    render_with(ctx, cache, md, view, vec![egui::Event::PointerMoved(at)]);
    render_with(ctx, cache, md, view, vec![button(true)]);
    render_with(ctx, cache, md, view, vec![button(false)]);
    settle(ctx, cache, md, view)
}

const SIMPLE: &str = "Intro paragraph.\n\n<details>\n<summary>Summary title</summary>\n\nHidden body text.\n\n- hidden item\n\n</details>\n\nAfter paragraph.\n";

#[test]
fn a_closed_region_shows_its_summary_and_not_its_body() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, SIMPLE, VIEW);
    let summary = frame.find("Summary title");
    let after = frame.find("After paragraph");
    assert!(!frame.has("Hidden body"), "the closed body was painted");
    assert!(!frame.has("hidden item"));
    assert!(!frame.has("<details") && !frame.has("summary>") && !frame.has("</details"));
    assert!(
        after.y > summary.y && after.y - summary.y < 80.0,
        "what follows a closed region sits right under it: summary at {:.1}, next at {:.1}",
        summary.y,
        after.y
    );

    // Without the option the tags are plain HTML, as before.
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let plain = settle(
        &ctx,
        &mut cache,
        SIMPLE,
        View {
            details: false,
            ..VIEW
        },
    );
    assert!(plain.has("<details>"));
    assert!(plain.has("Hidden body"));
}

#[test]
fn the_open_attribute_lays_out_the_body_under_the_summary() {
    let md = SIMPLE.replace("<details>", "<details open>");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, &md, VIEW);
    let summary = frame.find("Summary title");
    let body = frame.find("Hidden body");
    let item = frame.find("hidden item");
    let after = frame.find("After paragraph");
    assert!(summary.y < body.y && body.y < item.y && item.y < after.y);
    assert!(!frame.has("</details"));
}

#[test]
fn a_click_on_the_summary_opens_and_closes_the_region() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let closed = settle(&ctx, &mut cache, SIMPLE, VIEW);
    let at = closed.find("Summary title").rect.center();
    let after_closed = closed.find("After paragraph").y;

    let opened = click(&ctx, &mut cache, SIMPLE, VIEW, at);
    assert!(
        opened.has("Hidden body"),
        "the click did not open the region"
    );
    assert!(opened.find("After paragraph").y > after_closed + 20.0);

    let at = opened.find("Summary title").rect.center();
    let closed_again = click(&ctx, &mut cache, SIMPLE, VIEW, at);
    assert!(
        !closed_again.has("Hidden body"),
        "the second click did not close it"
    );
    assert!((closed_again.find("After paragraph").y - after_closed).abs() < 0.5);
}

#[test]
fn a_closed_outer_region_hides_the_regions_inside_it() {
    let md = "<details>\n<summary>Outer</summary>\n\nOuter body.\n\n<details open>\n<summary>Inner open</summary>\n\nInner open body.\n\n</details>\n\n<details>\n<summary>Inner closed</summary>\n\nInner closed body.\n\n</details>\n\n</details>\n\nAfter all.\n";
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let closed = settle(&ctx, &mut cache, md, VIEW);
    assert!(closed.has("Outer") && closed.has("After all"));
    assert!(!closed.has("Outer body") && !closed.has("Inner open"));

    let at = closed.find("Outer").rect.center();
    let open = click(&ctx, &mut cache, md, VIEW, at);
    assert!(open.has("Outer body"));
    assert!(
        open.has("Inner open body"),
        "an inner region with `open` shows its body"
    );
    assert!(open.has("Inner closed"));
    assert!(!open.has("Inner closed body"));
    assert!(open.find("Inner closed").y < open.find("After all").y);
}

#[test]
fn a_region_written_as_one_block_shows_its_text_when_open() {
    let md = "<details open><summary>One block</summary>Plain <b>bold</b> &amp; more</details>\n\nAfter.\n";
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, md, VIEW);
    let text = frame.find("Plain bold & more");
    assert!(frame.find("One block").y < text.y && text.y < frame.find("After.").y);
    assert!(!frame.has("<b>"));
    // The block holds the whole region, so what follows keeps a paragraph's
    // distance from its text, as from a closed region.
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let paragraphs = settle(
        &ctx,
        &mut cache,
        "One block\n\nPlain bold & more\n\nAfter.\n",
        VIEW,
    );
    let gap = |frame: &Frame| frame.find("After.").y - frame.find("Plain bold & more").y;
    assert!(
        (gap(&frame) - gap(&paragraphs)).abs() < 0.5,
        "after the region's text {:.1}, after a paragraph {:.1}",
        gap(&frame),
        gap(&paragraphs)
    );

    let closed = md.replace("<details open>", "<details>");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, &closed, VIEW);
    assert!(frame.has("One block") && !frame.has("Plain bold"));
}

#[test]
fn a_jump_target_inside_a_closed_region_opens_it() {
    let md = format!(
        "# Top\n\n{}<details>\n<summary>Reference</summary>\n\n## Hidden heading\n\nHidden text.\n\n</details>\n\nAfter.\n",
        "Filler paragraph with enough words to take a line or two.\n\n".repeat(40)
    );
    let heading = md.find("## Hidden heading").unwrap();
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View {
        progressive: true,
        ..VIEW
    };
    render(&ctx, &mut cache, &md, view);
    assert!(cache
        .get_header_position(&header_position_key(heading))
        .is_none());
    let jumping = View {
        measure_to: Some(heading),
        ..view
    };
    for _ in 0..8 {
        render(&ctx, &mut cache, &md, jumping);
    }
    assert!(
        cache
            .get_header_position(&header_position_key(heading))
            .is_some(),
        "the heading inside the closed region was never laid out"
    );
    // It stays open once the jump is done.
    let offset = cache.get_header_position(&header_position_key(heading));
    let frame = settle(&ctx, &mut cache, &md, View { offset, ..view });
    assert!(frame.has("Hidden text"));
}

#[test]
fn a_readers_choice_survives_a_reload_with_the_same_summary() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let closed = settle(&ctx, &mut cache, SIMPLE, VIEW);
    let at = closed.find("Summary title").rect.center();
    assert!(click(&ctx, &mut cache, SIMPLE, VIEW, at).has("Hidden body"));

    // A reload: a new cache for the same document id, text added above.
    let edited = format!("A paragraph added above.\n\n{SIMPLE}");
    let mut reloaded = CommonMarkCache::default();
    let frame = settle(&ctx, &mut reloaded, &edited, VIEW);
    assert!(
        frame.has("Hidden body"),
        "the region closed again after the reload"
    );
}

#[test]
fn a_toggle_measures_no_table_again() {
    let md = format!(
        "| a | b |\n|---|---|\n{}\n{SIMPLE}",
        (0..10)
            .map(|i| format!("| cell {i} | value {i} |\n"))
            .collect::<String>()
    );
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let closed = settle(&ctx, &mut cache, &md, VIEW);
    let before = table_cells_measured_for_test();
    let at = closed.find("Summary title").rect.center();
    let open = click(&ctx, &mut cache, &md, VIEW, at);
    assert!(open.has("Hidden body"));
    assert_eq!(
        table_cells_measured_for_test(),
        before,
        "opening a region measured the table above it again"
    );
}

/// Every form, closed and open, with unique text, and headings inside an open
/// region and between regions, so that some slices start at a heading.
fn long_document() -> String {
    let mut md = String::from("Intro paragraph.\n\n");
    for i in 0..24 {
        match i % 6 {
            0 => md.push_str(&format!(
                "<details>\n<summary>Closed {i}</summary>\n\nHidden paragraph {i}.\n\n- hidden item {i}\n\n</details>\n\nVisible after closed {i}.\n\n"
            )),
            1 => md.push_str(&format!(
                "<details open>\n<summary>Open {i}</summary>\n\n### Open heading {i}\n\nOpen paragraph {i} with words enough to wrap onto a second line at this width.\n\n```\ncode in open {i}\n```\n\n</details>\n\nVisible after open {i}.\n\n"
            )),
            2 => md.push_str(&format!(
                "<details><summary>Question {i} a</summary>\n\nHidden answer {i} a.\n\n</details>\n<details open><summary>Question {i} b</summary>\n\nOpen answer {i} b.\n\n</details>\n\nVisible after chain {i}.\n\n"
            )),
            3 => md.push_str(&format!(
                "<details open><summary>One block {i}</summary>Raw text {i} here</details>\n\nVisible after one block {i}.\n\n"
            )),
            4 => md.push_str(&format!(
                "<details open>\n<summary>Outer {i}</summary>\n\nOuter paragraph {i}.\n\n<details>\n<summary>Inner {i}</summary>\n\nHidden inner {i}.\n\n</details>\n\nOuter tail {i}.\n\n</details>\n\nVisible after nested {i}.\n\n"
            )),
            _ => md.push_str(&format!(
                "Plain paragraph {i} between regions.\n\n## Plain heading {i}\n\n"
            )),
        }
    }
    md.push_str("Closing paragraph.\n");
    md
}

fn one_pass(md: &str) -> Vec<(String, f32)> {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View {
        height: WHOLE_HEIGHT,
        ..VIEW
    };
    settle(&ctx, &mut cache, md, view)
        .texts
        .into_iter()
        .map(|painted| (painted.text, painted.y))
        .collect()
}

#[test]
fn slices_and_stepwise_measurement_lay_regions_out_as_one_pass_does() {
    let md = long_document();
    let reference = one_pass(&md);
    let extent = reference.iter().map(|(_, y)| *y).fold(0.0, f32::max);
    for hidden in [
        "Hidden paragraph",
        "hidden item",
        "Hidden answer",
        "Hidden inner",
    ] {
        assert!(
            !reference.iter().any(|(text, _)| text.contains(hidden)),
            "{hidden:?} was painted"
        );
    }
    assert!(!reference.iter().any(|(text, _)| text.contains("details>")));
    for shown in [
        "Closed 0",
        "Open paragraph 1",
        "Open answer 2 b",
        "Raw text 3 here",
        "Inner 4",
        "Outer tail 4",
    ] {
        assert!(
            reference.iter().any(|(text, _)| text.contains(shown)),
            "{shown:?} was not painted"
        );
    }

    assert_slices_match(&md, &reference, extent, 200);
}

/// Measured two blocks at a time, every region boundary is a frontier
/// somewhere; then slices start at split points all over the document, and
/// each text they paint sits where one pass lays it out.
fn assert_slices_match(md: &str, reference: &[(String, f32)], extent: f32, at_least: usize) {
    let md = md.to_owned();
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let view = View {
        progressive: true,
        ..VIEW
    };
    for _ in 0..200 {
        render(&ctx, &mut cache, &md, view);
    }
    let mut compared = 0;
    let mut offset = 0.0;
    while offset < extent {
        let frame = settle(
            &ctx,
            &mut cache,
            &md,
            View {
                offset: Some(offset),
                ..view
            },
        );
        for painted in &frame.texts {
            let mut matches = reference.iter().filter(|(text, _)| *text == painted.text);
            let (Some((_, expected)), None) = (matches.next(), matches.next()) else {
                continue;
            };
            assert!(
                (painted.y - expected).abs() <= 1.0,
                "offset {offset}: {:?} painted at {:.1}, one pass lays it out at {expected:.1}",
                painted.text,
                painted.y
            );
            compared += 1;
        }
        offset += VIEWPORT_HEIGHT * 0.37;
    }
    assert!(compared > at_least, "only {compared} texts compared");
}

#[test]
fn a_click_on_a_summary_releases_a_scroll_anchor() {
    // After a live reload the view keeps an anchor until the reader moves.
    // Opening a region is the reader's move too: anchored on the paragraph
    // after it, the view would push the summary just clicked up and away.
    let mut md = String::new();
    for i in 0..30 {
        md.push_str(&format!("Paragraph {i} before the region.\n\n"));
    }
    md.push_str(SIMPLE);
    for i in 0..30 {
        md.push_str(&format!("Paragraph {i} after the region.\n\n"));
    }
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md, VIEW);
    let region = md.find("<details>").unwrap();
    let offset = cache.measured_block_top("doc", region).unwrap() - 100.0;
    settle(
        &ctx,
        &mut cache,
        &md,
        View {
            offset: Some(offset),
            ..VIEW
        },
    );
    let after = md.find("After paragraph").unwrap();
    let after_top = cache.measured_block_top("doc", after).unwrap();
    let view = View {
        anchor: Some(ScrollAnchor::Source {
            source: after,
            delta: offset - after_top,
        }),
        ..VIEW
    };
    let before = settle(&ctx, &mut cache, &md, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    let at = before.find("Summary title").rect;
    let opened = click(&ctx, &mut cache, &md, view, at.center());
    assert!(opened.has("Hidden body text."), "the region opened");
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Released)
    );
    let now = opened.find("Summary title").rect;
    assert!(
        (now.top() - at.top()).abs() <= 1.0,
        "the summary moved from {:.1} to {:.1}",
        at.top(),
        now.top()
    );
}

// Devlog 164: regions inside list items and blockquotes.

/// `body` indented as the child blocks of a container whose continuation
/// lines start with `prefix`.
fn nested_region(prefix: &str, summary: &str, body: &str, open: bool) -> String {
    let tag = if open { "<details open>" } else { "<details>" };
    [
        tag,
        &format!("<summary>{summary}</summary>"),
        "",
        body,
        "",
        "</details>",
    ]
    .iter()
    .map(|line| {
        if line.is_empty() {
            prefix.trim_end().to_owned()
        } else {
            format!("{prefix}{line}")
        }
    })
    .collect::<Vec<_>>()
    .join("\n")
}

/// Documents with one closed region inside a container, by where it sits.
fn nested_cases() -> Vec<(&'static str, String)> {
    let region = |prefix: &str| nested_region(prefix, "Nested summary", "Nested body text.", false);
    vec![
        (
            "a list item",
            format!(
                "Intro.\n\n- First item\n{}\n- Second item\n\nAfter all.\n",
                region("  ")
            ),
        ),
        (
            "a nested list item",
            format!(
                "Intro.\n\n- Outer item\n  - Inner item\n{}\n  - Inner next\n- Outer next\n\nAfter all.\n",
                region("    ")
            ),
        ),
        (
            "a blockquote",
            format!(
                "Intro.\n\n> Quote lead.\n>\n{}\n>\n> Quote tail.\n\nAfter all.\n",
                region("> ")
            ),
        ),
        (
            "a right-to-left list item",
            format!(
                "Intro.\n\n- نص عربي في البند\n{}\n- البند التالي\n\nAfter all.\n",
                region("  ")
            ),
        ),
        (
            "a quote inside a list item",
            format!(
                "Intro.\n\n- Item lead\n\n  > Quote lead.\n  >\n{}\n  >\n  > Quote tail.\n- Item next\n\nAfter all.\n",
                region("  > ")
            ),
        ),
    ]
}

#[test]
fn a_region_inside_a_list_item_or_quote_opens_and_closes() {
    for (place, md) in nested_cases() {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let closed = settle(&ctx, &mut cache, &md, VIEW);
        assert!(closed.has("Nested summary"), "{place}: no summary row");
        // The summary starts its own row, under the container's lead text.
        let lead = [
            "First item",
            "Inner item",
            "Quote lead",
            "نص عربي",
            "Item lead",
        ]
        .iter()
        .filter(|lead| md.contains(*lead))
        .map(|lead| closed.find(lead).rect.bottom())
        .fold(f32::MIN, f32::max);
        assert!(
            closed.find("Nested summary").rect.top() >= lead - 1.0,
            "{place}: the summary shares a row with the text before it"
        );
        assert!(
            !closed.has("Nested body"),
            "{place}: the closed body was painted"
        );
        assert!(
            !closed.has("details>") && !closed.has("summary>"),
            "{place}: tags painted as HTML"
        );
        let after_closed = closed.find("After all").y;

        let at = closed.find("Nested summary").rect.center();
        let opened = click(&ctx, &mut cache, &md, VIEW, at);
        assert!(
            opened.has("Nested body"),
            "{place}: the click did not open it"
        );
        let summary = opened.find("Nested summary");
        let body = opened.find("Nested body");
        assert!(summary.y < body.y, "{place}: body above its summary");
        assert!(
            opened.find("After all").y > after_closed + 10.0,
            "{place}: opening moved nothing below"
        );

        let at = summary.rect.center();
        let closed_again = click(&ctx, &mut cache, &md, VIEW, at);
        assert!(!closed_again.has("Nested body"), "{place}: did not close");
        assert!(
            (closed_again.find("After all").y - after_closed).abs() < 0.5,
            "{place}: closing again left the layout moved"
        );

        // Without the option the tags stay plain HTML, as before.
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let plain = settle(
            &ctx,
            &mut cache,
            &md,
            View {
                details: false,
                ..VIEW
            },
        );
        assert!(
            plain.has("Nested body"),
            "{place}: body hidden without the option"
        );
    }
}

#[test]
fn a_jump_target_inside_a_nested_closed_region_opens_it() {
    for (place, md) in nested_cases() {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        settle(&ctx, &mut cache, &md, VIEW);
        let target = md.find("Nested body").unwrap();
        let frame = settle(
            &ctx,
            &mut cache,
            &md,
            View {
                measure_to: Some(target),
                ..VIEW
            },
        );
        assert!(
            frame.has("Nested body"),
            "{place}: the jump did not open the region"
        );
    }
}

#[test]
fn a_region_around_a_nested_quote_in_a_quote_laid_out_whole_folds() {
    // The quote inside the item is laid out from its events up to its own
    // end, past the nested quote's (devlog 265).
    let md = "- Item\n\n  > <details>\n  > <summary>Around</summary>\n  >\n  > > Nested quote text.\n  >\n  > Tail inside.\n  >\n  > </details>\n  >\n  > Rest of the quote.\n\nAfter all.\n";
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, md, VIEW);
    for shown in ["Around", "Rest of the quote", "After all"] {
        assert!(frame.has(shown), "{shown} is missing");
    }
    for hidden in ["<details>", "Nested quote text", "Tail inside"] {
        assert!(!frame.has(hidden), "{hidden} shows");
    }
}

#[test]
fn slices_and_stepwise_measurement_lay_nested_regions_out_as_one_pass_does() {
    let mut md = String::from("Intro paragraph.\n\n");
    for i in 0..16 {
        for (_, case) in nested_cases() {
            md.push_str(
                &case
                    .replace("Intro.\n\n", "")
                    .replace("After all.", &format!("Between {i}.")),
            );
            md.push('\n');
        }
        md.push_str(&format!(
            "- Open item {i}\n{}\n- Item after open {i}\n\n",
            nested_region(
                "  ",
                &format!("Open nested {i}"),
                &format!(
                    "Open nested body {i} with words enough to wrap at this width, twice over."
                ),
                true
            )
        ));
    }
    md.push_str("Closing paragraph.\n");
    let reference = one_pass(&md);
    assert!(!reference
        .iter()
        .any(|(text, _)| text.contains("Nested body")));
    assert!(reference
        .iter()
        .any(|(text, _)| text.contains("Open nested body 3")));
    let extent = reference.iter().map(|(_, y)| *y).fold(0.0, f32::max);
    assert_slices_match(&md, &reference, extent, 100);
}
