//! Folding headings (devlog 195): a toggle beside each top-level heading
//! hides its section, up to the next heading of the same or a higher level.
//!
//! The sections are regions of the `<details>` machinery, so a folded
//! section's body is skipped like a closed `<details>` body: not laid out,
//! not counted in the extent, opened by a jump into it, and the slices and
//! progressive measurement must lay the document out as one pass does.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer, ScrollAnchor};

const WIDTH: f32 = 520.0;
const VIEWPORT_HEIGHT: f32 = 600.0;
const WHOLE_HEIGHT: f32 = 200_000.0;

#[derive(Clone, Copy)]
struct View {
    height: f32,
    /// Window width: wider than the column leaves a margin for the toggle.
    window: f32,
    offset: Option<f32>,
    progressive: bool,
    folding: bool,
    measure_to: Option<usize>,
    anchor: Option<ScrollAnchor>,
    scope: Option<&'static str>,
    /// `<details>` blocks fold too.
    details: bool,
}

const VIEW: View = View {
    height: VIEWPORT_HEIGHT,
    window: WIDTH + 40.0,
    offset: None,
    progressive: false,
    folding: true,
    measure_to: None,
    anchor: None,
    scope: None,
    details: false,
};

/// A wide window: the column is centred with a margin on each side.
const WIDE: View = View {
    window: WIDTH + 240.0,
    ..VIEW
};

struct Painted {
    text: String,
    y: f32,
    rect: Rect,
}

struct Frame {
    texts: Vec<Painted>,
    /// Centres of the filled triangles painted: the fold toggles.
    toggles: Vec<Pos2>,
    extent: f32,
    accesskit: Option<egui::accesskit::TreeUpdate>,
}

impl Frame {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|p| p.text.contains(needle))
    }

    #[track_caller]
    fn find(&self, needle: &str) -> &Painted {
        self.texts
            .iter()
            .find(|p| p.text.contains(needle))
            .unwrap_or_else(|| {
                let texts: Vec<&str> = self.texts.iter().map(|p| p.text.as_str()).collect();
                panic!("{needle:?} not painted; painted {texts:?}")
            })
    }

    /// The toggle on the row of the heading that says `heading`.
    #[track_caller]
    fn toggle(&self, heading: &str) -> Pos2 {
        let rect = self.find(heading).rect;
        *self
            .toggles
            .iter()
            .find(|at| at.y >= rect.top() && at.y <= rect.bottom())
            .unwrap_or_else(|| panic!("no toggle beside {heading:?} ({:?})", self.toggles))
    }

    /// AccessKit disclosure triangles: label and expanded state.
    fn disclosures(&self) -> Vec<(String, Option<bool>)> {
        let Some(update) = &self.accesskit else {
            return Vec::new();
        };
        update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == egui::accesskit::Role::DisclosureTriangle)
            .map(|(_, node)| {
                (
                    node.label().unwrap_or_default().to_owned(),
                    node.is_expanded(),
                )
            })
            .collect()
    }
}

fn input(view: View, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(view.window, view.height),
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
    let full = ctx.run_frame(input(view, events), |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            let mut viewer = CommonMarkViewer::new();
            if let Some(scope) = view.scope {
                viewer = viewer.fold_scope(scope);
            }
            out = Some(
                viewer
                    .default_width(Some(WIDTH as usize))
                    .heading_folding(view.folding)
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
    let mut toggles = Vec::new();
    for clipped in &full.shapes {
        collect(&clipped.shape, origin, &mut texts, &mut toggles);
    }
    Frame {
        texts,
        toggles,
        extent: out.content_size.y,
        accesskit: full.platform_output.accesskit_update,
    }
}

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    render_with(ctx, cache, md, view, Vec::new())
}

fn collect(shape: &Shape, origin: f32, texts: &mut Vec<Painted>, toggles: &mut Vec<Pos2>) {
    match shape {
        Shape::Text(text) => {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            texts.push(Painted {
                text: text.galley.text().to_owned(),
                y: rect.top() - origin,
                rect,
            });
        }
        Shape::Path(path) if path.points.len() == 3 && path.closed => {
            let sum = path
                .points
                .iter()
                .fold(egui::Vec2::ZERO, |sum, p| sum + p.to_vec2());
            toggles.push((sum / 3.0).to_pos2());
        }
        Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|s| collect(s, origin, texts, toggles)),
        _ => {}
    }
}

fn settle(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    for _ in 0..4 {
        render(ctx, cache, md, view);
    }
    render(ctx, cache, md, view)
}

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
    // Move away, so no toggle is drawn hovered.
    render_with(ctx, cache, md, view, vec![egui::Event::PointerGone]);
    settle(ctx, cache, md, view)
}

/// Fold the section of each heading in `headings`, in order.
fn fold(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    md: &str,
    view: View,
    headings: &[&str],
) -> Frame {
    let mut frame = settle(ctx, cache, md, view);
    for heading in headings {
        let at = frame.toggle(heading);
        frame = click(ctx, cache, md, view, at);
    }
    frame
}

const DOC: &str = "# Guide\n\nIntro text.\n\n## Install\n\nInstall text.\n\n### Deep\n\nDeep text.\n\n## Usage\n\nUsage text.\n\n# Next\n\nNext text.\n";

#[test]
fn a_folded_section_is_not_laid_out_and_the_extent_shrinks() {
    for view in [VIEW, WIDE] {
        let ctx = Context::default();
        let mut cache = CommonMarkCache::default();
        let open = settle(&ctx, &mut cache, DOC, view);
        assert!(open.has("Install text") && open.has("Deep text"));
        assert_eq!(
            open.toggles.len(),
            5,
            "one toggle per heading with a section"
        );
        let usage_open = open.find("Usage text").y;

        let folded = fold(&ctx, &mut cache, DOC, view, &["Install"]);
        assert!(folded.has("Install"), "the heading row stays");
        assert!(!folded.has("Install text"), "the folded body was painted");
        assert!(!folded.has("Deep"), "a heading inside the fold was painted");
        assert!(folded.has("Usage text") && folded.has("Next text"));
        assert!(
            folded.find("Usage text").y < usage_open - 40.0,
            "what follows did not move up: {:.1} → {:.1}",
            usage_open,
            folded.find("Usage text").y
        );
        assert!(
            folded.extent < open.extent - 40.0,
            "the extent did not shrink: {:.1} → {:.1}",
            open.extent,
            folded.extent
        );

        // A second click unfolds it, as it was.
        let at = folded.toggle("Install");
        let unfolded = click(&ctx, &mut cache, DOC, view, at);
        assert!(unfolded.has("Deep text"));
        assert!((unfolded.find("Usage text").y - usage_open).abs() < 0.5);
        assert!((unfolded.extent - open.extent).abs() < 0.5);
    }
}

#[test]
fn the_toggle_sits_in_the_margin_when_there_is_one() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, DOC, WIDE);
    let heading = frame.find("Install").rect;
    let at = frame.toggle("Install");
    assert!(
        at.x < heading.left(),
        "the toggle at {:.1} is not before the heading at {:.1}",
        at.x,
        heading.left()
    );

    // No margin: after the heading's text.
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, DOC, VIEW);
    let heading = frame.find("Install").rect;
    assert!(frame.toggle("Install").x > heading.right());
}

#[test]
fn a_folded_last_section_runs_to_the_end_of_the_document() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let folded = fold(&ctx, &mut cache, DOC, WIDE, &["Next"]);
    assert!(folded.has("Next") && !folded.has("Next text"));
    assert!(folded.has("Usage text"));
    // The fold ends the document: no trailing row below the heading.
    let next = folded.find("Next");
    assert!(
        folded.extent - (next.y + next.rect.height()) < 30.0,
        "the extent {:.1} runs past the heading ending at {:.1}",
        folded.extent,
        next.y + next.rect.height()
    );
}

#[test]
fn a_folded_outer_section_hides_the_sections_inside_it() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let folded = fold(&ctx, &mut cache, DOC, WIDE, &["Deep", "Guide"]);
    for hidden in ["Intro text", "Install", "Deep", "Usage"] {
        assert!(!folded.has(hidden), "{hidden:?} was painted");
    }
    assert!(folded.has("Guide") && folded.has("Next text"));
    // Unfolding the outer one shows the inner one still folded.
    let at = folded.toggle("Guide");
    let open = click(&ctx, &mut cache, DOC, WIDE, at);
    assert!(open.has("Install text") && open.has("Deep") && !open.has("Deep text"));
}

#[test]
fn headings_in_lists_and_quotes_get_no_toggle() {
    let md = "- ## Listed heading\n\n  Listed text.\n\n> ## Quoted heading\n>\n> Quoted text.\n\n## Top heading\n\nTop text.\n";
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, md, WIDE);
    assert!(frame.has("Listed heading") && frame.has("Quoted heading"));
    assert_eq!(frame.toggles.len(), 1, "{:?}", frame.toggles);
    frame.toggle("Top heading");
    assert_eq!(
        frame.disclosures(),
        vec![("Top heading".to_owned(), Some(true))]
    );
}

#[test]
fn the_toggle_is_an_accesskit_disclosure_triangle() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut cache = CommonMarkCache::default();
    let open = settle(&ctx, &mut cache, DOC, WIDE);
    let mut labels = open.disclosures();
    labels.sort();
    assert_eq!(
        labels,
        ["Deep", "Guide", "Install", "Next", "Usage"]
            .map(|label| (label.to_owned(), Some(true)))
            .to_vec()
    );
    let folded = fold(&ctx, &mut cache, DOC, WIDE, &["Usage"]);
    assert!(folded
        .disclosures()
        .contains(&("Usage".to_owned(), Some(false))));
}

#[test]
fn without_the_option_nothing_folds() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(
        &ctx,
        &mut cache,
        DOC,
        View {
            folding: false,
            ..WIDE
        },
    );
    assert!(frame.toggles.is_empty());
}

#[test]
fn a_jump_target_inside_a_folded_section_unfolds_it() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let folded = fold(&ctx, &mut cache, DOC, WIDE, &["Install"]);
    assert!(!folded.has("Deep text"));
    let target = DOC.find("Deep text").unwrap();
    render(
        &ctx,
        &mut cache,
        DOC,
        View {
            measure_to: Some(target),
            ..WIDE
        },
    );
    let frame = settle(&ctx, &mut cache, DOC, WIDE);
    assert!(
        frame.has("Deep text"),
        "the jump did not unfold the section"
    );

    // A jump to the heading itself does not unfold its own section.
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    fold(&ctx, &mut cache, DOC, WIDE, &["Install"]);
    let heading = DOC.find("## Install").unwrap();
    render(
        &ctx,
        &mut cache,
        DOC,
        View {
            measure_to: Some(heading),
            ..WIDE
        },
    );
    assert!(!settle(&ctx, &mut cache, DOC, WIDE).has("Install text"));
}

#[test]
fn a_new_scroll_anchor_inside_a_folded_section_unfolds_it() {
    // Back and Forward restore a place with a scroll anchor (devlog 192).
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    fold(&ctx, &mut cache, DOC, WIDE, &["Install"]);
    let view = View {
        anchor: Some(ScrollAnchor::Source {
            source: DOC.find("Deep text").unwrap(),
            delta: 0.0,
        }),
        ..WIDE
    };
    assert!(settle(&ctx, &mut cache, DOC, view).has("Deep text"));
}

#[test]
fn a_fold_survives_a_reload_of_the_same_text() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    fold(&ctx, &mut cache, DOC, WIDE, &["Install"]);
    // A reload: a new cache for the same document id.
    let mut reloaded = CommonMarkCache::default();
    let frame = settle(&ctx, &mut reloaded, DOC, WIDE);
    assert!(
        frame.has("Install") && !frame.has("Install text"),
        "the section unfolded after a reload"
    );
    // Text added above keeps it too: the key is the heading's text.
    let edited = format!("A paragraph added above.\n\n{DOC}");
    let mut edited_cache = CommonMarkCache::default();
    assert!(!settle(&ctx, &mut edited_cache, &edited, WIDE).has("Install text"));
}

#[test]
fn a_right_to_left_heading_gets_its_toggle_on_the_right() {
    let md = "## عنوان القسم\n\nنص القسم هنا.\n\n## Left heading\n\nLeft text.\n";
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let frame = settle(&ctx, &mut cache, md, WIDE);
    let heading = frame.find("عنوان").rect;
    let at = frame.toggle("عنوان");
    assert!(
        at.x > heading.right(),
        "the toggle at {:.1} is not right of the heading ending at {:.1}",
        at.x,
        heading.right()
    );
    let folded = click(&ctx, &mut cache, md, WIDE, at);
    assert!(!folded.has("نص القسم"));
    assert!(folded.has("Left text"));
}

/// Sections with unique text, some of them long.
fn long_document() -> String {
    let mut md = String::from("Intro paragraph.\n\n");
    for i in 0..16 {
        md.push_str(&format!("## Section {i}\n\nSection paragraph {i}.\n\n"));
        md.push_str(&format!("### Sub {i}\n\nSub paragraph {i} with words enough to wrap onto a second line at this width.\n\n- item {i} a\n- item {i} b\n\n"));
        if i % 3 == 0 {
            md.push_str(&format!("```\ncode {i}\n```\n\n> quote {i}\n\n"));
        }
    }
    md.push_str("# Last\n\nClosing paragraph.\n");
    md
}

#[test]
fn slices_and_stepwise_measurement_lay_folded_sections_out_as_one_pass_does() {
    let md = long_document();
    let folded = [
        "Sub 1",
        "Section 3",
        "Section 6",
        "Sub 7",
        "Section 10",
        "Last",
    ];
    // The fold state lives in the context; every cache below shares it.
    let ctx = Context::default();
    let whole = View {
        height: WHOLE_HEIGHT,
        ..WIDE
    };
    let mut cache = CommonMarkCache::default();
    fold(&ctx, &mut cache, &md, whole, &folded);
    let mut cache = CommonMarkCache::default();
    let reference: Vec<(String, f32)> = settle(&ctx, &mut cache, &md, whole)
        .texts
        .into_iter()
        .map(|painted| (painted.text, painted.y))
        .collect();
    for hidden in [
        "Sub paragraph 1 ",
        "Section paragraph 3.",
        "Sub 3",
        "code 6",
        "item 7 a",
        "Closing paragraph.",
    ] {
        assert!(
            !reference
                .iter()
                .any(|(text, _)| text.trim() == hidden.trim() || text.starts_with(hidden)),
            "{hidden:?} was painted"
        );
    }
    let extent = reference.iter().map(|(_, y)| *y).fold(0.0, f32::max);

    let mut cache = CommonMarkCache::default();
    let view = View {
        progressive: true,
        ..WIDE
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
    assert!(compared > 100, "only {compared} texts compared");
}

#[test]
fn a_fold_scope_keeps_each_documents_folds_apart() {
    // One viewer id (a tab) showing two documents with a heading in common.
    let other = "# Other\n\n## Install\n\nOther install text.\n";
    let ctx = Context::default();
    let a = View {
        scope: Some("a.md"),
        ..WIDE
    };
    let b = View {
        scope: Some("b.md"),
        ..WIDE
    };
    let mut cache = CommonMarkCache::default();
    fold(&ctx, &mut cache, DOC, a, &["Install"]);
    let mut cache = CommonMarkCache::default();
    assert!(settle(&ctx, &mut cache, other, b).has("Other install text"));
    // Back to the first document: still folded.
    let mut cache = CommonMarkCache::default();
    assert!(!settle(&ctx, &mut cache, DOC, a).has("Install text"));
    // Without a scope the two documents share the fold.
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    fold(&ctx, &mut cache, DOC, WIDE, &["Install"]);
    let mut cache = CommonMarkCache::default();
    assert!(!settle(&ctx, &mut cache, other, WIDE).has("Other install text"));
}

#[test]
fn fold_states_restored_into_a_new_context_keep_the_fold() {
    // An app restart (devlog 200): the egui context and the cache are new,
    // and the app hands the states it saved back before the first pass.
    let view = View {
        scope: Some("a.md"),
        ..WIDE
    };
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    assert!(settle(&ctx, &mut cache, DOC, view).has("Install text"));
    assert!(cache.fold_states().is_empty(), "nothing chosen yet");
    fold(&ctx, &mut cache, DOC, view, &["Install"]);
    let states = cache.fold_states().to_vec();
    assert_eq!(states.len(), 1, "one section folded: {states:?}");
    assert!(!states[0].1, "recorded as folded");

    let restarted = Context::default();
    let mut fresh = CommonMarkCache::default();
    fresh.restore_fold_states(states.clone());
    assert_eq!(
        fresh.fold_states(),
        states,
        "readable before the first pass"
    );
    let first = render(&restarted, &mut fresh, DOC, view);
    assert!(
        first.has("Install") && !first.has("Install text"),
        "the first pass painted the folded section"
    );
    let frame = settle(&restarted, &mut fresh, DOC, view);
    assert!(!frame.has("Install text") && frame.has("Usage text"));
    assert_eq!(fresh.fold_states(), states);

    // Unfolded again, the choice is the default and nothing is kept.
    let at = frame.toggle("Install");
    click(&restarted, &mut fresh, DOC, view, at);
    assert!(fresh.fold_states().is_empty());
}

#[test]
fn restored_fold_states_of_regions_the_document_lacks_are_ignored() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    cache.restore_fold_states(vec![(0x1234_5678, false)]);
    let frame = settle(&ctx, &mut cache, DOC, WIDE);
    assert!(frame.has("Install text") && frame.has("Next text"));
    assert!(cache.fold_states().is_empty(), "{:?}", cache.fold_states());
}

#[test]
fn an_opened_details_block_is_restored_open() {
    let md = "# Doc\n\n<details>\n<summary>More info</summary>\n\nHidden body text.\n\n</details>\n\nAfter.\n";
    let view = View {
        scope: Some("d.md"),
        details: true,
        ..WIDE
    };
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let closed = settle(&ctx, &mut cache, md, view);
    assert!(!closed.has("Hidden body text"), "closed by default");
    let at = closed.find("More info").rect.center();
    let opened = click(&ctx, &mut cache, md, view, at);
    assert!(
        opened.has("Hidden body text"),
        "the summary click opened it"
    );
    let states = cache.fold_states().to_vec();
    assert_eq!(states.len(), 1);
    assert!(states[0].1, "recorded as open");

    let restarted = Context::default();
    let mut fresh = CommonMarkCache::default();
    fresh.restore_fold_states(states);
    assert!(settle(&restarted, &mut fresh, md, view).has("Hidden body text"));
}

#[test]
fn fold_all_closes_every_section_and_unfold_all_opens_them() {
    let md = "# Guide\n\nIntro text.\n\n## Install\n\nInstall text.\n\n<details>\n<summary>More info</summary>\n\nHidden body text.\n\n</details>\n\n# Next\n\nNext text.\n";
    let view = View {
        details: true,
        ..WIDE
    };
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let open = settle(&ctx, &mut cache, md, view);
    assert!(open.has("Intro text") && open.has("Next text"));

    cache.queue_fold_all(false);
    let folded = settle(&ctx, &mut cache, md, view);
    assert!(
        folded.has("Guide") && folded.has("Next"),
        "top headings stay"
    );
    assert!(!folded.has("Intro text") && !folded.has("Next text"));
    assert!(!folded.has("Install"), "a nested heading is folded away");

    // Unfold All opens every section and leaves the <details> block shut.
    cache.queue_fold_all(true);
    let unfolded = settle(&ctx, &mut cache, md, view);
    assert!(unfolded.has("Intro text") && unfolded.has("Install text"));
    assert!(unfolded.has("Next text") && unfolded.has("More info"));
    assert!(
        !unfolded.has("Hidden body text"),
        "the details block kept its state"
    );
    assert!(cache.fold_states().is_empty(), "back to the defaults");
}
