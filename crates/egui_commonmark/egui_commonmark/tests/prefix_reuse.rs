//! A new text keeps the layout measured for the events it leaves unchanged
//! (md-viewer devlog 228): a live reload or an edit measures from the last
//! split point before the first changed event, not from the top.
//!
//! Each case measures text A, then shows text B in the same cache. The first
//! frame on B must keep the layout up to where the case says, and once B is
//! measured its geometry must be the one B gets measured from the top in the
//! same context (and, where no fold or table history differs, the one-shot
//! geometry).

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Id, Pos2, Rect};
use egui_commonmark_backend_extended::misc::{header_position_key, scroll_cache};
use egui_commonmark_backend_extended::pulldown::MeasureFrontier;
use egui_commonmark_extended::{
    list_items_started_for_test, CommonMarkCache, CommonMarkViewer, ScrollAnchor,
    ScrollAnchorStatus,
};

const VIEWPORT_HEIGHT: f32 = 500.0;
const WIDTH: f32 = 560.0;
const NARROW: f32 = 380.0;

#[derive(Clone, Copy)]
struct View {
    width: f32,
    progressive: bool,
    offset: Option<f32>,
    /// The caller's content version; `None` lets the viewer hash the text.
    version: Option<u64>,
    anchor: Option<ScrollAnchor>,
}

const VIEW: View = View {
    width: WIDTH,
    progressive: true,
    offset: None,
    version: None,
    anchor: None,
};

fn render(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    view: View,
) -> egui::scroll_area::ScrollAreaOutput<()> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(view.width + 40.0, VIEWPORT_HEIGHT),
        )),
        ..Default::default()
    };
    let mut out = None;
    ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(view.width);
            let mut viewer = CommonMarkViewer::new()
                .default_width(Some(view.width as usize))
                .table_max_width(Some(view.width as usize))
                .progressive_measure(view.progressive)
                .progressive_measure_blocks(view.progressive.then_some(4))
                .details(true)
                .heading_folding(true)
                .pending_scroll_offset(view.offset)
                .scroll_anchor(view.anchor);
            if let Some(version) = view.version {
                viewer = viewer.content_version(version);
            }
            out = Some(viewer.show_scrollable("doc", ui, cache, md));
        });
    });
    out.expect("the panel ran")
}

fn frontier(cache: &mut CommonMarkCache) -> Option<MeasureFrontier> {
    scroll_cache(cache, &Id::unique("doc")).measure_frontier
}

/// Render until the document is measured, then once more.
fn measure_all(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) {
    for _ in 0..5000 {
        render(ctx, cache, md, view);
        if frontier(cache).is_none() {
            render(ctx, cache, md, view);
            return;
        }
    }
    panic!("measurement did not finish in 5000 frames");
}

fn heading_starts(md: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in md.split_inclusive('\n') {
        if line.starts_with("## ") {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts
}

#[derive(Debug)]
struct Geometry {
    splits: Vec<(usize, f32, f32)>,
    frontiers: Vec<(usize, f32, usize, f64, f64)>,
    page_height: f32,
    headers: Vec<(usize, Option<f32>)>,
    rows: Vec<(usize, Vec<f32>, f32, usize)>,
}

fn geometry(cache: &mut CommonMarkCache, md: &str) -> Geometry {
    let headers = heading_starts(md)
        .into_iter()
        .map(|start| {
            (
                start,
                cache.get_header_position(&header_position_key(start)),
            )
        })
        .collect();
    let sc = scroll_cache(cache, &Id::unique("doc"));
    Geometry {
        splits: sc
            .split_points
            .iter()
            .map(|(index, start, end)| (*index, start.y, end.y))
            .collect(),
        frontiers: sc
            .split_frontiers
            .values()
            .map(|f| (f.event_index, f.y, f.src_end, f.row_top, f.min_rect_bottom))
            .collect(),
        page_height: sc.page_size.map_or(0.0, |s| s.y),
        headers,
        rows: sc
            .block_rows
            .iter()
            .map(|(start, rows)| (*start, rows.tops.clone(), rows.bottom, rows.end))
            .collect(),
    }
}

fn assert_same(got: &Geometry, want: &Geometry, tolerance: f32, what: &str) {
    let close = |a: f32, b: f32| (a - b).abs() <= tolerance;
    let indices = |g: &Geometry| g.splits.iter().map(|s| s.0).collect::<Vec<_>>();
    assert_eq!(
        indices(got),
        indices(want),
        "{what}: split point indices differ"
    );
    for (g, w) in got.splits.iter().zip(&want.splits) {
        assert!(
            close(g.1, w.1) && close(g.2, w.2),
            "{what}: split point {} at {:.2}..{:.2}, want {:.2}..{:.2}",
            g.0,
            g.1,
            g.2,
            w.1,
            w.2
        );
    }
    assert!(
        close(got.page_height, want.page_height),
        "{what}: extent {:.2}, want {:.2}",
        got.page_height,
        want.page_height
    );
    assert_eq!(got.headers.len(), want.headers.len(), "{what}: headings");
    for ((start, g), (_, w)) in got.headers.iter().zip(&want.headers) {
        match (g, w) {
            (Some(g), Some(w)) => assert!(
                close(*g, *w),
                "{what}: heading at byte {start} at {g:.2}, want {w:.2}"
            ),
            _ => assert_eq!(g, w, "{what}: heading at byte {start}"),
        }
    }
    let keys = |g: &Geometry| g.rows.iter().map(|r| r.0).collect::<Vec<_>>();
    assert_eq!(keys(got), keys(want), "{what}: recorded rows differ");
    for (g, w) in got.rows.iter().zip(&want.rows) {
        assert!(
            g.1.len() == w.1.len()
                && g.1.iter().zip(&w.1).all(|(a, b)| close(*a, *b))
                && close(g.2, w.2)
                && g.3 == w.3,
            "{what}: rows of the block at byte {}: {:?} / {:.2} / end {}, want {:?} / {:.2} / end {}",
            g.0,
            g.1,
            g.2,
            g.3,
            w.1,
            w.2,
            w.3
        );
    }
}

/// The frontiers are compared only where both layouts recorded one: a fresh
/// bootstrap resumes from its own first stop, whose frontier is not a split
/// point's record.
fn assert_same_frontiers(got: &Geometry, want: &Geometry, what: &str) {
    for g in &got.frontiers {
        if let Some(w) = want.frontiers.iter().find(|w| w.0 == g.0) {
            assert!(
                (g.1 - w.1).abs() <= 0.01
                    && g.2 == w.2
                    && (g.3 - w.3).abs() <= 0.01
                    && (g.4 - w.4).abs() <= 0.01,
                "{what}: frontier at {} is {g:?}, want {w:?}",
                g.0
            );
        }
    }
}

/// What the first frame on the new text keeps.
#[derive(Clone, Copy, Debug)]
enum Kept {
    /// The kept layout ends at a source byte in `floor..=bound`.
    Between(usize, usize),
    /// Nothing: the frame measures from the top, as a new viewer does.
    Nothing,
}

#[derive(Clone, Copy)]
struct Setup {
    width: f32,
    /// Measure only this many frames of the old text.
    before_frames: Option<usize>,
    /// Compare with a one-shot layout of the new text in a new context.
    one_shot: bool,
    /// Called once the old text is parsed, before it is measured.
    before: Option<fn(&mut CommonMarkCache)>,
    /// Called right before the first frame on the new text.
    at_change: Option<fn(&mut CommonMarkCache)>,
    /// Where the reader is, for every frame.
    offset: Option<f32>,
}

const SETUP: Setup = Setup {
    width: WIDTH,
    before_frames: None,
    one_shot: true,
    before: None,
    at_change: None,
    offset: None,
};

/// Show `before`, measured as `setup` says; then `after` in the same cache.
/// Returns the frontier after the first frame on `after`.
fn show_change(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    before: &str,
    after: &str,
    setup: Setup,
    forget: bool,
) -> Option<MeasureFrontier> {
    let view = View {
        width: setup.width,
        offset: setup.offset,
        ..VIEW
    };
    render(ctx, cache, before, view);
    if let Some(prepare) = setup.before {
        prepare(cache);
    }
    match setup.before_frames {
        Some(frames) => {
            for _ in 0..frames {
                render(ctx, cache, before, view);
            }
            assert!(
                frontier(cache).is_some(),
                "the old text must stay partly measured"
            );
        }
        None => measure_all(ctx, cache, before, view),
    }
    if let Some(change) = setup.at_change {
        change(cache);
    }
    if forget {
        cache.clear_scrollable_with_id("doc");
    }
    render(ctx, cache, after, view);
    frontier(cache)
}

fn check(name: &str, before: &str, after: &str, kept: Kept, setup: Setup) {
    let view = View {
        width: setup.width,
        offset: setup.offset,
        ..VIEW
    };
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let first = show_change(&ctx, &mut cache, before, after, setup, false);
    match kept {
        Kept::Between(floor, bound) => {
            let first = first.unwrap_or_else(|| panic!("{name}: the new text measured at once"));
            assert!(
                floor <= first.src_end && first.src_end <= bound,
                "{name}: the first frame kept the layout up to byte {}, want {floor}..={bound}",
                first.src_end
            );
        }
        Kept::Nothing => {
            let fresh_ctx = Context::default();
            let mut fresh = CommonMarkCache::default();
            render(&fresh_ctx, &mut fresh, after, view);
            assert_eq!(
                first.map(|f| f.event_index),
                frontier(&mut fresh).map(|f| f.event_index),
                "{name}: the first frame kept a layout"
            );
        }
    }
    // A heading past the kept layout has no position yet: the one the old
    // text recorded at its source start belongs to another layout.
    if let Some(first) = first {
        for start in heading_starts(after) {
            if start >= first.src_end {
                assert_eq!(
                    cache.get_header_position(&header_position_key(start)),
                    None,
                    "{name}: the heading at byte {start}, past the kept layout, has a position"
                );
            }
        }
    }
    measure_all(&ctx, &mut cache, after, view);
    let reused = geometry(&mut cache, after);

    // The same history, the layout forgotten at the change.
    let ctx2 = Context::default();
    let mut cache2 = CommonMarkCache::default();
    show_change(&ctx2, &mut cache2, before, after, setup, true);
    measure_all(&ctx2, &mut cache2, after, view);
    let remeasured = geometry(&mut cache2, after);
    assert_same(
        &reused,
        &remeasured,
        0.01,
        &format!("{name}, measured again"),
    );
    assert_same_frontiers(&reused, &remeasured, name);

    if setup.one_shot {
        let one_ctx = Context::default();
        let mut one = CommonMarkCache::default();
        let one_view = View {
            progressive: false,
            ..view
        };
        for _ in 0..3 {
            render(&one_ctx, &mut one, after, one_view);
        }
        assert_same(
            &reused,
            &geometry(&mut one, after),
            1.0,
            &format!("{name}, one shot"),
        );
    }
}

/// Every block kind the split logic treats differently, over many screens,
/// each section's text its own so a test can find it.
fn document(sections: usize) -> String {
    let mut md = String::new();
    for i in 1..=sections {
        md.push_str(&format!("## Section {i}\n\n"));
        md.push_str(&format!(
            "Section {i} opens with a paragraph long enough to wrap across several \
             lines at the test width, so that its layout depends on line breaking \
             and not only on the number of blocks.\n\n"
        ));
        md.push_str(&format!(
            "- first item of {i}\n- second item of {i} with more words in it\n  - nested item of {i}\n\n"
        ));
        if i % 3 == 0 {
            md.push_str(&format!(
                "```rust\nfn section_{i}() {{\n    println!(\"hello\");\n}}\n```\n\n"
            ));
        }
        if i % 4 == 0 {
            md.push_str(&format!(
                "| key {i} | value |\n|---|---|\n| alpha | a longer cell that wraps |\n| beta | b |\n\n"
            ));
        }
        if i % 5 == 0 {
            md.push_str(&format!(
                "> A quoted remark of section {i} that spans\n> two source lines.\n\n"
            ));
        }
        md.push_str(&format!("Closing words of section {i}.\n\n"));
    }
    md
}

const SECTIONS: usize = 30;

fn at(md: &str, needle: &str) -> usize {
    md.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is in the text"))
}

/// `md` with `insert` put before `needle`.
fn inserted(md: &str, needle: &str, insert: &str) -> String {
    let at = at(md, needle);
    format!("{}{insert}{}", &md[..at], &md[at..])
}

fn replaced(md: &str, from: &str, to: &str) -> String {
    assert_eq!(md.matches(from).count(), 1, "{from:?} is in the text once");
    md.replacen(from, to, 1)
}

#[test]
fn an_appended_paragraph_keeps_the_layout_up_to_the_last_block() {
    let a = document(SECTIONS);
    let b = format!("{a}A paragraph appended at the end.\n");
    for width in [WIDTH, NARROW] {
        check(
            &format!("append at {width}"),
            &a,
            &b,
            Kept::Between(at(&a, &format!("## Section {SECTIONS}")), a.len()),
            Setup { width, ..SETUP },
        );
    }
}

#[test]
fn a_line_changed_mid_document_keeps_the_layout_up_to_its_block() {
    let a = document(SECTIONS);
    let b = replaced(&a, "Section 20 opens with", "Section 20 now opens with");
    for width in [WIDTH, NARROW] {
        check(
            &format!("one line at {width}"),
            &a,
            &b,
            Kept::Between(at(&a, "## Section 20"), at(&a, "Section 20 opens")),
            Setup { width, ..SETUP },
        );
    }
}

#[test]
fn a_block_inserted_or_removed_mid_document() {
    let a = document(SECTIONS);
    let b = inserted(&a, "- first item of 20", "An inserted paragraph.\n\n");
    check(
        "insert",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "- first item of 20")),
        SETUP,
    );
    let b = replaced(
        &a,
        "- first item of 20\n- second item of 20 with more words in it\n  - nested item of 20\n\n",
        "",
    );
    check(
        "remove",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "- first item of 20")),
        SETUP,
    );
    // Text removed at the end: the new events are a prefix of the old ones.
    let b = a[..at(&a, "## Section 28")].to_owned();
    check(
        "cut off",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 27"), at(&a, "## Section 28")),
        SETUP,
    );
}

#[test]
fn pulldown_resolves_later_text_into_earlier_events() {
    let a = document(SECTIONS);
    // A setext underline turns the paragraph above it into a heading.
    let b = replaced(
        &a,
        "Closing words of section 20.\n",
        "Closing words of section 20.\n===\n",
    );
    check(
        "setext",
        &a,
        &b,
        Kept::Between(
            at(&a, "## Section 20"),
            at(&a, "Closing words of section 20"),
        ),
        SETUP,
    );
    // A blank line between two items makes the whole list loose.
    let b = replaced(&a, "- first item of 20\n", "- first item of 20\n\n");
    check(
        "loose list",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "- first item of 20")),
        SETUP,
    );
    // A reference definition at the end links `[the guide]` far above it.
    let a = replaced(
        &a,
        "Closing words of section 10.",
        "Closing words of section 10, see [the guide].",
    );
    let b = format!("{a}[the guide]: https://example.com/guide\n");
    check(
        "reference definition",
        &a,
        &b,
        Kept::Between(
            at(&a, "## Section 10"),
            at(&a, "Closing words of section 10"),
        ),
        SETUP,
    );
}

#[test]
fn an_item_appended_to_a_list_keeps_the_items_before_it() {
    let a = document(SECTIONS);
    let b = replaced(
        &a,
        "  - nested item of 20\n",
        "  - nested item of 20\n- third item of 20\n",
    );
    check(
        "item appended",
        &a,
        &b,
        Kept::Between(at(&a, "- first item of 20"), at(&a, "- second item of 20")),
        SETUP,
    );
}

#[test]
fn a_footnote_definition_appended_for_an_earlier_reference() {
    let a = replaced(
        &document(SECTIONS),
        "Closing words of section 10.",
        "Closing words of section 10.[^late]",
    );
    let b = format!("{a}[^late]: A note defined at the end.\n");
    check(
        "footnote",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 10"), a.len()),
        SETUP,
    );
}

/// The line above the footnotes a text ends with goes when text follows them
/// (md-viewer devlog 262).
#[test]
fn text_after_the_last_footnotes_measures_them_again() {
    let a = format!(
        "{}Noted.[^n]\n\n[^n]: A note at the end.\n",
        document(SECTIONS)
    );
    let b = format!("{a}\nMore text.\n\nAnd more.\n");
    let kept = || Kept::Between(at(&a, "## Section 20"), at(&a, "[^n]: A"));
    check("text after", &a, &b, kept(), SETUP);
    check("text gone", &b, &a, kept(), SETUP);
}

#[test]
fn a_code_fence_opened_mid_document_keeps_what_is_above_it() {
    let a = document(SECTIONS);
    let b = inserted(&a, "Closing words of section 20", "```\n");
    check(
        "open fence",
        &a,
        &b,
        Kept::Between(
            at(&a, "## Section 20"),
            at(&a, "Closing words of section 20"),
        ),
        SETUP,
    );
}

#[test]
fn a_table_edited_keeps_what_is_above_it() {
    let a = document(SECTIONS);
    let b = replaced(&a, "| key 20 | value |", "| key 20 | a changed value |");
    check(
        "table",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "| key 20")),
        SETUP,
    );
}

#[test]
fn a_cut_between_two_blocks_of_a_quote_reopens_it() {
    let quote = "> First block of the long quote, which wraps over more than one line at the test width.\n>\n> Second block of the long quote.\n>\n> Third block of the long quote.\n\n";
    let a = inserted(&document(SECTIONS), "## Section 21", quote);
    let b = replaced(
        &a,
        "> Third block of the long",
        "> Third block, changed, of the long",
    );
    check(
        "quote",
        &a,
        &b,
        Kept::Between(
            at(&a, "> Second block of the long"),
            at(&a, "> Third block of the long"),
        ),
        SETUP,
    );
}

#[test]
fn a_cut_between_two_nested_items_reopens_the_item() {
    // A lead text of two rows or more, so its rows are recorded and end
    // where the outer item ends.
    let list = "- outer item whose lead text runs long enough to wrap across two rows \
                or more at either test width, so that the rows of the lead are recorded \
                and end where the item does\n  - nested one\n  - nested two\n  - nested three\n\n";
    let a = inserted(&document(SECTIONS), "## Section 21", list);
    let b = replaced(&a, "  - nested three\n", "  - nested three, changed\n");
    check(
        "nested items",
        &a,
        &b,
        Kept::Between(at(&a, "  - nested two"), at(&a, "  - nested three")),
        SETUP,
    );
}

#[test]
fn edited_front_matter_keeps_nothing() {
    let a = format!("---\ntitle: one\n---\n\n{}", document(SECTIONS));
    let b = replaced(&a, "title: one", "title: two");
    check("front matter", &a, &b, Kept::Nothing, SETUP);
}

#[test]
fn a_right_to_left_paragraph_above_the_change_is_kept() {
    let rtl = "هذه فقرة مكتوبة من اليمين إلى اليسار وطويلة بما يكفي لتلتف على عدة أسطر في عرض الاختبار.\n\n";
    let a = inserted(&document(SECTIONS), "## Section 6", rtl);
    let b = replaced(&a, "Section 20 opens with", "Section 20 now opens with");
    check(
        "rtl",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "Section 20 opens")),
        SETUP,
    );
}

#[test]
fn an_old_text_measured_in_part_keeps_what_was_measured() {
    let a = document(SECTIONS);
    let b = format!("{a}A paragraph appended at the end.\n");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let setup = Setup {
        before_frames: Some(6),
        ..SETUP
    };
    // Where the old text's measurement stood.
    render(&ctx, &mut cache, &a, VIEW);
    for _ in 0..6 {
        render(&ctx, &mut cache, &a, VIEW);
    }
    let stood = frontier(&mut cache).expect("partly measured").src_end;
    check(
        "partly measured",
        &a,
        &b,
        Kept::Between(stood, stood),
        setup,
    );
}

/// A `<details>` region whose opener stays but whose closer is the change:
/// whether the opener pairs depends on the text after it.
#[test]
fn a_details_region_reaching_the_change_is_measured_again() {
    let region = "<details open>\n<summary>More</summary>\n\nFirst body paragraph.\n\nSecond body paragraph.\n\nThird body paragraph.\n\n</details>\n\n";
    let a = inserted(&document(SECTIONS), "## Section 21", region);
    // The closer removed: the opener is plain HTML.
    let b = replaced(&a, "</details>\n", "");
    check(
        "closer removed",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "<details open>")),
        SETUP,
    );
    // The closer added: the opener starts a region.
    let unpaired = replaced(&a, "</details>\n", "");
    check(
        "closer added",
        &unpaired,
        &a,
        Kept::Between(at(&a, "## Section 20"), at(&a, "<details open>")),
        SETUP,
    );
    // A change in its body, after the opener: the region is measured again.
    let b = replaced(
        &a,
        "Third body paragraph.",
        "Third body paragraph, changed.",
    );
    check(
        "body changed",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "<details open>")),
        SETUP,
    );
}

fn fold_section(cache: &mut CommonMarkCache, title: &str, open: bool) {
    let details = cache.details();
    let key = details
        .regions
        .iter()
        .find(|region| region.heading.is_some() && region.summary_text() == title)
        .unwrap_or_else(|| panic!("{title} has a section"))
        .key;
    cache.restore_fold_states(vec![(key, open)]);
}

#[test]
fn folded_sections_before_and_across_the_change() {
    let a = document(SECTIONS);
    // A folded section above the change is kept.
    let b = replaced(&a, "Section 20 opens with", "Section 20 now opens with");
    check(
        "fold above",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "Section 20 opens")),
        Setup {
            one_shot: false,
            before: Some(|cache| fold_section(cache, "Section 10", false)),
            ..SETUP
        },
    );
    // A folded section holding the change is measured again from its
    // heading.
    check(
        "fold across",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 19"), at(&a, "## Section 20")),
        Setup {
            one_shot: false,
            before: Some(|cache| fold_section(cache, "Section 20", false)),
            ..SETUP
        },
    );
    // A section folded in the frame the text changes, above the change.
    check(
        "fold now",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 9"), at(&a, "## Section 10")),
        Setup {
            one_shot: false,
            at_change: Some(|cache| fold_section(cache, "Section 10", false)),
            ..SETUP
        },
    );
}

#[test]
fn a_link_hook_registered_since_the_layout_limits_what_is_kept() {
    let a = replaced(
        &document(SECTIONS),
        "Closing words of section 10.",
        "Closing words of section 10, see guide.md for more.",
    );
    let b = replaced(&a, "Section 20 opens with", "Section 20 now opens with");
    check(
        "hook added",
        &a,
        &b,
        Kept::Between(
            at(&a, "## Section 10"),
            at(&a, "Closing words of section 10"),
        ),
        Setup {
            at_change: Some(|cache| {
                cache.add_link_hook("guide.md");
                cache.link_hooks_changed("doc", ["guide.md"]);
            }),
            one_shot: false,
            ..SETUP
        },
    );
    // A hook that did not change limits nothing.
    check(
        "hook kept",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, "Section 20 opens")),
        Setup {
            before: Some(|cache| cache.add_link_hook("guide.md")),
            one_shot: false,
            ..SETUP
        },
    );
}

/// A reader in the middle of the document: an edit below them lays out only
/// the screens around them, not everything from the top.
#[test]
fn a_reader_in_the_middle_lays_out_little_for_an_edit_below_them() {
    let a = document(60);
    let b = replaced(&a, "Section 50 opens with", "Section 50 now opens with");
    let work = |forget: bool| {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        measure_all(&ctx, &mut cache, &a, VIEW);
        let middle = scroll_cache(&mut cache, &Id::unique("doc"))
            .page_size
            .expect("measured")
            .y
            / 2.0;
        render(
            &ctx,
            &mut cache,
            &a,
            View {
                offset: Some(middle),
                ..VIEW
            },
        );
        render(&ctx, &mut cache, &a, VIEW);
        if forget {
            cache.clear_scrollable_with_id("doc");
        }
        let before = list_items_started_for_test();
        render(&ctx, &mut cache, &b, VIEW);
        list_items_started_for_test() - before
    };
    let kept = work(false);
    let forgotten = work(true);
    assert!(
        kept * 4 < forgotten,
        "the first frame after the edit laid out {kept} items, {forgotten} without the kept layout"
    );
}

/// A block replaced by another of the same length, and of another height:
/// the headings after it keep their source starts and move.
#[test]
fn a_block_of_the_same_length_replaced_moves_the_headings_after_it() {
    let a = document(SECTIONS);
    let from = "Closing words of section 20.";
    let to = "- Closing words\n- of sect 20";
    assert_eq!(from.len(), to.len());
    let b = replaced(&a, from, to);
    check(
        "same length",
        &a,
        &b,
        Kept::Between(at(&a, "## Section 20"), at(&a, from)),
        SETUP,
    );
}

/// An item appended to a list changes where the old list ended, not where
/// it started: a `<details>` region in an earlier item stays kept.
#[test]
fn an_item_appended_after_one_holding_a_details_region_keeps_it() {
    let list = "- first item\n\n  <details>\n  <summary>More</summary>\n\n  hidden text\n\n  </details>\n\n- second item\n- third item\n";
    let a = format!("{}{list}", document(SECTIONS));
    let b = format!("{a}- fourth item\n");
    check(
        "item after a details region",
        &a,
        &b,
        Kept::Between(at(&a, "- second item\n"), at(&a, "- third item\n")),
        SETUP,
    );
}

/// The first frame on a longer text extrapolates the extent over it, as
/// while a document is measured progressively.
#[test]
fn a_kept_layout_estimates_the_extent_of_the_new_text() {
    let a = document(SECTIONS);
    let b = format!("{a}{}", document(SECTIONS).replace("Section", "Part"));
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &a, VIEW);
    let old = geometry(&mut cache, &a).page_height;
    render(&ctx, &mut cache, &b, VIEW);
    let first = frontier(&mut cache).expect("the new text is measured in part");
    assert!(
        first.src_end <= a.len(),
        "the first frame kept the old text"
    );
    let estimated = geometry(&mut cache, &b).page_height;
    assert!(
        estimated > old * 1.5,
        "a text twice as long is estimated at {estimated:.0}, the old one measured {old:.0}"
    );
}

/// The extent floor the old text's end left (`observed_extent_bottom`) is
/// not the new text's: a reader who went to the end and back up, then got a
/// shorter text, would scroll into blank space until it is measured.
#[test]
fn a_shorter_text_drops_the_extent_floor_of_the_old_end() {
    let a = document(SECTIONS);
    let b = format!(
        "{}{}",
        &a[..at(&a, "## Section 21\n")],
        &a[at(&a, "## Section 26\n")..]
    );
    let end = View {
        offset: Some(1.0e7),
        ..VIEW
    };
    let top = View {
        offset: Some(0.0),
        ..VIEW
    };
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &a, VIEW);
    for view in [end, end, end, top, top, top] {
        render(&ctx, &mut cache, &a, view);
    }
    let floor = scroll_cache(&mut cache, &Id::unique("doc")).observed_extent_bottom;
    assert!(floor > 0.0, "the old text's end was painted");
    let first = render(&ctx, &mut cache, &b, VIEW).content_size.y;
    assert!(
        frontier(&mut cache).is_some(),
        "the first frame left the new text measured in part"
    );
    let fresh_ctx = Context::default();
    let mut fresh = CommonMarkCache::default();
    measure_all(&fresh_ctx, &mut fresh, &b, VIEW);
    let want = geometry(&mut fresh, &b).page_height;
    assert!(
        first < want + (floor - want) / 4.0,
        "the first frame on the shorter text reports {first:.0}, measured on its own \
         {want:.0}, the old end's floor {floor:.0}"
    );
}

/// A reader in the middle: the passes that paint the split points there
/// keep the frontiers measuring recorded, and an edit just below the
/// reader keeps the layout up to it.
#[test]
fn a_reader_in_the_middle_keeps_the_frontiers_measured_there() {
    let a = document(SECTIONS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &a, VIEW);
    let measured = geometry(&mut cache, &a);
    let middle = measured.page_height / 2.0;
    let reading = View {
        offset: Some(middle),
        ..VIEW
    };
    for _ in 0..3 {
        render(&ctx, &mut cache, &a, reading);
    }
    let painted = geometry(&mut cache, &a);
    assert_eq!(painted.frontiers.len(), measured.frontiers.len());
    assert_same_frontiers(&painted, &measured, "painted in the middle");

    // The first section whose heading is on screen.
    let section = (1..=SECTIONS)
        .find(|n| {
            let start = at(&a, &format!("## Section {n}\n"));
            cache
                .get_header_position(&header_position_key(start))
                .is_some_and(|y| y >= middle + 50.0)
        })
        .expect("a heading on screen");
    assert!(
        cache
            .get_header_position(&header_position_key(at(
                &a,
                &format!("## Section {section}\n")
            )))
            .is_some_and(|y| y < middle + VIEWPORT_HEIGHT - 100.0),
        "the edit is on screen"
    );
    let b = replaced(
        &a,
        &format!("Section {section} opens with"),
        &format!("Section {section} now opens with"),
    );
    // The first frame measures on from the cut to a screen below the
    // reader, so its frontier is past the edit; what it kept shows in the
    // geometry, measured again from the top for comparison.
    check(
        "reader in the middle",
        &a,
        &b,
        Kept::Between(at(&a, &format!("## Section {section}\n")), a.len()),
        Setup {
            offset: Some(middle),
            ..SETUP
        },
    );
}

// A layout kept aside for a view-mode switch (md-viewer devlog 230): the
// app parks the viewer's layout when it switches to a mode whose column has
// another width, and the viewer takes it back under its own signature.

const THIRD_WIDTH: f32 = 470.0;

fn at_width(width: f32) -> View {
    View { width, ..VIEW }
}

/// Switch to `width` as the app does at a view-mode switch: keep the layout
/// aside if the next pass has another signature.
fn switch_to(ctx: &Context, cache: &mut CommonMarkCache, md: &str, width: f32) {
    cache.park_layout_on_resize("doc");
    render(ctx, cache, md, at_width(width));
}

#[test]
fn a_layout_kept_for_a_view_switch_comes_back_whole() {
    let md = document(SECTIONS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
    let wide = geometry(&mut cache, &md);

    switch_to(&ctx, &mut cache, &md, NARROW);
    assert!(
        frontier(&mut cache).is_some(),
        "the narrow column is measured anew"
    );
    measure_all(&ctx, &mut cache, &md, at_width(NARROW));
    let narrow = geometry(&mut cache, &md);

    for (width, want, what) in [
        (WIDTH, &wide, "back at the wide column"),
        (NARROW, &narrow, "back at the narrow column"),
        (WIDTH, &wide, "at the wide column again"),
    ] {
        switch_to(&ctx, &mut cache, &md, width);
        assert!(
            frontier(&mut cache).is_none(),
            "{what}: the first pass has the whole layout"
        );
        // Split points, extent, frontiers, heading positions and rows all
        // come back as they were measured.
        let got = geometry(&mut cache, &md);
        assert_same(&got, want, 0.0, what);
        assert_same_frontiers(&got, want, what);
    }
}

#[test]
fn a_resize_without_a_view_switch_forgets_as_before() {
    let md = document(SECTIONS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
    let wide = geometry(&mut cache, &md);
    switch_to(&ctx, &mut cache, &md, NARROW);
    measure_all(&ctx, &mut cache, &md, at_width(NARROW));

    // A window resize in the narrow mode: the narrow layout is forgotten,
    // the wide one stays kept.
    render(&ctx, &mut cache, &md, at_width(THIRD_WIDTH));
    assert!(
        frontier(&mut cache).is_some(),
        "a resize measures the new width anew"
    );
    measure_all(&ctx, &mut cache, &md, at_width(THIRD_WIDTH));
    switch_to(&ctx, &mut cache, &md, WIDTH);
    assert!(
        frontier(&mut cache).is_none(),
        "the wide layout outlived the resize"
    );
    assert_same(&geometry(&mut cache, &md), &wide, 0.0, "after a resize");

    // The narrow layout was forgotten by the resize, not kept.
    switch_to(&ctx, &mut cache, &md, NARROW);
    assert!(
        frontier(&mut cache).is_some(),
        "the narrow layout was forgotten"
    );
}

#[test]
fn a_kept_layout_of_an_older_text_keeps_what_is_above_the_change() {
    let a = document(SECTIONS);
    let b = replaced(&a, "Section 20 opens with", "Section 20 now opens with");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &a, at_width(WIDTH));
    switch_to(&ctx, &mut cache, &a, NARROW);
    measure_all(&ctx, &mut cache, &a, at_width(NARROW));
    // Edited in the narrow mode.
    measure_all(&ctx, &mut cache, &b, at_width(NARROW));

    switch_to(&ctx, &mut cache, &b, WIDTH);
    let first = frontier(&mut cache).expect("the edited part is measured again");
    assert!(
        at(&a, "## Section 20") <= first.src_end && first.src_end <= at(&a, "Section 20 opens"),
        "the wide layout came back up to byte {}, want the section before the edit",
        first.src_end
    );
    measure_all(&ctx, &mut cache, &b, at_width(WIDTH));
    let kept = geometry(&mut cache, &b);

    let fresh_ctx = Context::default();
    let mut fresh = CommonMarkCache::default();
    measure_all(&fresh_ctx, &mut fresh, &b, at_width(WIDTH));
    let remeasured = geometry(&mut fresh, &b);
    assert_same(&kept, &remeasured, 0.01, "kept, measured again");
    assert_same_frontiers(&kept, &remeasured, "kept");
}

#[test]
fn a_kept_layout_is_forgotten_after_a_layout_revision_or_fold_change() {
    let md = document(SECTIONS);
    type Change = fn(&mut CommonMarkCache);
    let changes: [(&str, Change); 2] = [
        ("layout revision", |cache| cache.mark_layout_changed()),
        ("fold", |cache| fold_section(cache, "Section 10", false)),
    ];
    for (what, change) in changes {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
        switch_to(&ctx, &mut cache, &md, NARROW);
        measure_all(&ctx, &mut cache, &md, at_width(NARROW));
        change(&mut cache);
        measure_all(&ctx, &mut cache, &md, at_width(NARROW));

        switch_to(&ctx, &mut cache, &md, WIDTH);
        assert!(
            frontier(&mut cache).is_some(),
            "{what}: the kept layout is measured again"
        );
        measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
        let got = geometry(&mut cache, &md);

        // The same history without the switch: measured at the wide
        // column after the change.
        let fresh_ctx = Context::default();
        let mut fresh = CommonMarkCache::default();
        render(&fresh_ctx, &mut fresh, &md, at_width(WIDTH));
        change(&mut fresh);
        measure_all(&fresh_ctx, &mut fresh, &md, at_width(WIDTH));
        assert_same(&got, &geometry(&mut fresh, &md), 0.01, what);
    }
}

#[test]
fn a_hook_registered_while_a_layout_is_kept_limits_its_reuse() {
    let a = replaced(
        &document(SECTIONS),
        "Closing words of section 10.",
        "Closing words of section 10, see guide.md for more.",
    );
    let b = replaced(&a, "Section 20 opens with", "Section 20 now opens with");
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &a, at_width(WIDTH));
    switch_to(&ctx, &mut cache, &a, NARROW);
    measure_all(&ctx, &mut cache, &a, at_width(NARROW));
    cache.add_link_hook("guide.md");
    cache.link_hooks_changed("doc", ["guide.md"]);
    measure_all(&ctx, &mut cache, &b, at_width(NARROW));

    switch_to(&ctx, &mut cache, &b, WIDTH);
    let first = frontier(&mut cache).expect("measured again from the mention");
    assert!(
        at(&a, "## Section 10") <= first.src_end
            && first.src_end <= at(&a, "Closing words of section 10"),
        "the wide layout came back up to byte {}, want the section before the mention",
        first.src_end
    );
}

#[test]
fn a_new_version_of_the_same_text_keeps_the_whole_layout() {
    // md-viewer bumps its content version at every view-mode switch, since
    // the editor may have changed the text (devlog 230).
    let a = replaced(
        &document(SECTIONS),
        "Closing words of section 10.",
        "Closing words of section 10, see guide.md for more.",
    );
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let version = |version| View {
        version: Some(version),
        ..VIEW
    };
    measure_all(&ctx, &mut cache, &a, version(1));
    let measured = geometry(&mut cache, &a);
    render(&ctx, &mut cache, &a, version(2));
    assert!(
        frontier(&mut cache).is_none(),
        "the same text measured anew"
    );
    assert_same(&geometry(&mut cache, &a), &measured, 0.0, "a new version");

    // A hook registered meanwhile lays its mentions out again.
    cache.add_link_hook("guide.md");
    cache.link_hooks_changed("doc", ["guide.md"]);
    render(&ctx, &mut cache, &a, version(3));
    let first = frontier(&mut cache).expect("measured again from the mention");
    assert!(
        at(&a, "## Section 10") <= first.src_end
            && first.src_end <= at(&a, "Closing words of section 10"),
        "kept up to byte {}, want the section before the mention",
        first.src_end
    );
}

#[test]
fn a_switch_that_keeps_the_width_parks_nothing_on_a_later_resize() {
    // A switch whose next pass has the same width (Preview→Edit→Preview)
    // keeps the layout as it is, and the request ends with that pass: a
    // later resize forgets the layout as before, and the one kept aside
    // stays.
    let md = document(SECTIONS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
    switch_to(&ctx, &mut cache, &md, NARROW);
    measure_all(&ctx, &mut cache, &md, at_width(NARROW));
    let narrow = geometry(&mut cache, &md);
    switch_to(&ctx, &mut cache, &md, WIDTH);
    switch_to(&ctx, &mut cache, &md, WIDTH);
    assert!(
        frontier(&mut cache).is_none(),
        "the same width keeps the layout"
    );

    render(&ctx, &mut cache, &md, at_width(THIRD_WIDTH));
    assert!(
        frontier(&mut cache).is_some(),
        "a resize measures the new width anew"
    );
    measure_all(&ctx, &mut cache, &md, at_width(THIRD_WIDTH));
    switch_to(&ctx, &mut cache, &md, NARROW);
    assert!(
        frontier(&mut cache).is_none(),
        "the narrow layout outlived the resize"
    );
    assert_same(&geometry(&mut cache, &md), &narrow, 0.0, "after a resize");
}

#[test]
fn a_kept_layout_lets_a_scroll_anchor_go_at_a_resize_as_before() {
    // Keeping a layout aside changes how fast a width comes back, nothing
    // else: an anchor held at one width lets go at another, whether that
    // width's layout was kept or is measured anew.
    let md = document(SECTIONS);
    let anchored = |width| View {
        anchor: Some(ScrollAnchor::Source {
            source: at(&md, "Section 20 opens with"),
            delta: 0.0,
        }),
        ..at_width(width)
    };
    for kept in [true, false] {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
        switch_to(&ctx, &mut cache, &md, NARROW);
        measure_all(&ctx, &mut cache, &md, at_width(NARROW));
        for _ in 0..3 {
            render(&ctx, &mut cache, &md, anchored(NARROW));
        }
        assert_ne!(
            cache.scroll_anchor_status("doc"),
            Some(ScrollAnchorStatus::Released),
            "the anchor holds at the narrow width"
        );
        let width = if kept { WIDTH } else { THIRD_WIDTH };
        render(&ctx, &mut cache, &md, anchored(width));
        assert_eq!(
            frontier(&mut cache).is_none(),
            kept,
            "the wide layout comes back, the third width is measured"
        );
        assert_eq!(
            cache.scroll_anchor_status("doc"),
            Some(ScrollAnchorStatus::Released),
            "a resize lets the anchor go (kept layout: {kept})"
        );
    }
}

#[test]
fn a_kept_layout_forgets_the_active_match_position_of_the_other() {
    // The active find-bar match's recorded position belongs to the layout
    // it was laid out in: a jump must not scroll to the narrow layout's y
    // in the wide one.
    let md = document(SECTIONS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    measure_all(&ctx, &mut cache, &md, at_width(WIDTH));
    switch_to(&ctx, &mut cache, &md, NARROW);
    measure_all(&ctx, &mut cache, &md, at_width(NARROW));
    let start = at(&md, "Section 25 opens with");
    let heading = cache
        .get_header_position(&header_position_key(at(&md, "## Section 25")))
        .expect("Section 25 is measured");
    let found = start..start + "Section 25".len();
    cache.set_search_ranges(vec![found.clone()]);
    cache.set_active_search_range(Some(found));
    for _ in 0..3 {
        render(
            &ctx,
            &mut cache,
            &md,
            View {
                offset: Some(heading),
                ..at_width(NARROW)
            },
        );
    }
    let narrow_y = cache.active_search_y().expect("the match is laid out");

    switch_to(&ctx, &mut cache, &md, WIDTH);
    assert!(frontier(&mut cache).is_none(), "the wide layout came back");
    assert!(
        cache
            .active_search_y()
            .is_none_or(|y| (y - narrow_y).abs() > 1.0),
        "the narrow layout's position {narrow_y} is not the wide one's: {:?}",
        cache.active_search_y()
    );
}
