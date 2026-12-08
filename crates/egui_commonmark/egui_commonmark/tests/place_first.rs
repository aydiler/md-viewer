//! A scroll anchor far past the measured part is shown at once (md-viewer
//! devlog 231): the viewer lays the anchor's place out ahead of the
//! measurement from the top, at an estimated content y, and the view moves
//! into the measured layout's coordinates once the measurement reaches it,
//! with the same text in the same spot on screen.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_backend_extended::misc::header_position_key;
use egui_commonmark_extended::{
    CommonMarkCache, CommonMarkViewer, ScrollAnchor, ScrollAnchorStatus,
};

const VIEW_HEIGHT: f32 = 400.0;
const WIDTH: f32 = 500.0;

#[derive(Clone, Copy)]
struct View {
    progressive: bool,
    blocks: Option<usize>,
    version: u64,
    anchor: Option<ScrollAnchor>,
    offset: Option<f32>,
    width: f32,
    details: bool,
    /// The pane the viewer is drawn in: each keeps its own scroll offset, as
    /// md-viewer's Preview column and Split's preview pane do.
    pane: u8,
}

const ONE_SHOT: View = View {
    progressive: false,
    blocks: None,
    version: 1,
    anchor: None,
    offset: None,
    width: WIDTH,
    details: false,
    pane: 0,
};

/// One block measured per frame: the measurement from the top is far
/// slower than the document is long.
const PROGRESSIVE: View = View {
    progressive: true,
    blocks: Some(1),
    ..ONE_SHOT
};

struct Frame {
    out: egui::scroll_area::ScrollAreaOutput<()>,
    /// Painted texts and their screen y.
    texts: Vec<(String, f32)>,
    passes: u32,
}

impl Frame {
    /// Screen y of the painted text that starts with `prefix`.
    fn y_of(&self, prefix: &str) -> Option<f32> {
        self.texts
            .iter()
            .find(|(text, _)| text.starts_with(prefix))
            .map(|(_, y)| *y)
    }

    fn offset(&self) -> f32 {
        self.out.state.unclamped_offset().y
    }
}

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, view: View) -> Frame {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(view.width + 40.0, VIEW_HEIGHT),
        )),
        ..Default::default()
    };
    let mut out = None;
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(view.width);
            let mut show = |ui: &mut egui::Ui| {
                CommonMarkViewer::new()
                    .default_width(Some(view.width as usize))
                    .progressive_measure(view.progressive)
                    .progressive_measure_blocks(view.blocks)
                    .details(view.details)
                    .content_version(view.version)
                    .scroll_anchor(view.anchor)
                    .pending_scroll_offset(view.offset)
                    .show_scrollable("doc", ui, cache, md)
            };
            out = Some(if view.pane == 0 {
                show(ui)
            } else {
                ui.push_id(view.pane, show).inner
            });
        });
    });
    let mut texts = Vec::new();
    for clipped in &full.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    Frame {
        out: out.expect("the panel ran"),
        texts,
        passes: full.platform_output.num_completed_passes as u32,
    }
}

fn collect_texts(shape: &Shape, texts: &mut Vec<(String, f32)>) {
    match shape {
        Shape::Text(text) => texts.push((text.galley.text().to_owned(), text.pos.y)),
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_texts(shape, texts);
            }
        }
        _ => {}
    }
}

/// Paragraphs that wrap and headings, `count` of each.
fn document(count: usize) -> String {
    (0..count)
        .map(|i| {
            format!(
                "Paragraph {i} has enough words in it to wrap onto a second line \
                 in a column this narrow.\n\n## Heading {i}\n\n"
            )
        })
        .collect()
}

fn inserted_above(count: usize) -> String {
    (0..count)
        .map(|i| format!("Inserted paragraph {i}, pushing everything below it down.\n\n"))
        .collect()
}

/// Where the reader is in `old` laid out in one pass at `offset`: the unit at
/// the top of the pane, how far its top is above the pane's top, and the
/// text of its block with its screen y.
struct Reader {
    source: usize,
    delta: f32,
    label: String,
    y: f32,
}

fn reader_at(_ctx: &Context, md: &str, offset: f32) -> Reader {
    // A context of its own: the scroll offset egui keeps per viewer id would
    // otherwise start the viewer under test where this one ended.
    let ctx = &Context::default();
    let mut cache = CommonMarkCache::default();
    render(ctx, &mut cache, md, ONE_SHOT);
    render(
        ctx,
        &mut cache,
        md,
        View {
            offset: Some(offset),
            ..ONE_SHOT
        },
    );
    let mut frame = render(ctx, &mut cache, md, ONE_SHOT);
    for _ in 0..3 {
        frame = render(ctx, &mut cache, md, ONE_SHOT);
    }
    let offset = frame.offset();
    let unit = cache
        .measured_units("doc", offset..offset + VIEW_HEIGHT)
        .into_iter()
        .next()
        .expect("a unit on screen");
    let block = cache
        .measured_blocks("doc", offset..offset + VIEW_HEIGHT)
        .into_iter()
        .find(|block| block.source.contains(&unit.source.start))
        .expect("the unit's block");
    let label: String = md[block.source.clone()].chars().take(14).collect();
    let y = frame.y_of(&label).expect("the label is painted");
    Reader {
        source: unit.source.start,
        delta: offset - unit.top,
        label,
        y,
    }
}

fn anchored(view: View, reader: &Reader) -> View {
    View {
        anchor: Some(ScrollAnchor::Source {
            source: reader.source,
            delta: reader.delta,
        }),
        ..view
    }
}

/// A long document and the reader deep inside it.
fn far_reader(ctx: &Context) -> (String, Reader) {
    let md = format!("{}{}", inserted_above(400), document(40));
    let at = md.len() - document(40).len();
    let mut cache = CommonMarkCache::default();
    render(&Context::default(), &mut cache, &md, ONE_SHOT);
    // A screen into the appended part.
    let offset = cache
        .measured_blocks("doc", 0.0..f32::INFINITY)
        .into_iter()
        .find(|block| block.source.start >= at)
        .expect("the appended part is measured")
        .top
        + 1500.0;
    (md.clone(), reader_at(ctx, &md, offset))
}

fn assert_at(frame: &Frame, reader: &Reader, what: &str) {
    let y = frame
        .y_of(&reader.label)
        .unwrap_or_else(|| panic!("{what}: {:?} is painted", reader.label));
    assert!(
        (y - reader.y).abs() <= 1.0,
        "{what}: {:?} at {y:.1}, was at {:.1}",
        reader.label,
        reader.y
    );
}

#[test]
fn a_far_anchor_is_shown_on_the_first_frame() {
    let ctx = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    let view = anchored(PROGRESSIVE, &reader);
    let first = render(&ctx, &mut cache, &md, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    assert!(cache.shows_place_ahead("doc"));
    assert_eq!(first.passes, 2, "the pass at the top was discarded");
    assert_at(&first, &reader, "first frame");
    let measured = cache.measured_source_end("doc").expect("still measuring");
    assert!(
        measured < reader.source / 2,
        "measured to {measured}, the anchor is at {}",
        reader.source
    );
    // The app reads the place's units in the view's coordinates.
    let units = cache.measured_units("doc", first.offset()..first.offset() + VIEW_HEIGHT);
    assert!(
        units
            .iter()
            .any(|unit| unit.source.contains(&reader.source)),
        "the anchor's unit is on screen"
    );
    // Its headings get no position: the app takes a heading's position for
    // one the measurement from the top found.
    let heading = reader.source + md[reader.source..].find("## Heading").expect("a heading");
    assert!(
        cache
            .measured_units("doc", 0.0..f32::INFINITY)
            .iter()
            .any(|unit| unit.source.contains(&heading)),
        "the heading is laid out in the place"
    );
    assert_eq!(
        cache.get_header_position(&header_position_key(heading)),
        None
    );
}

#[test]
fn the_text_stays_put_when_the_measurement_arrives() {
    let ctx = Context::default();
    // The reference layout keeps its scroll offset apart from the viewer's.
    let reference = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    // Faster than one block a frame, so the test ends.
    let view = anchored(
        View {
            blocks: Some(8),
            ..PROGRESSIVE
        },
        &reader,
    );
    let mut frames = 0;
    loop {
        let frame = render(&ctx, &mut cache, &md, view);
        assert_at(&frame, &reader, &format!("frame {frames}"));
        frames += 1;
        if !cache.shows_place_ahead("doc") {
            break;
        }
        assert!(frames < 400, "the measurement never took the view over");
    }
    // Once left, the measured layout is what one pass lays out.
    for _ in 0..400 {
        if cache.measured_source_end("doc").is_none() {
            break;
        }
        let frame = render(&ctx, &mut cache, &md, view);
        assert_at(&frame, &reader, "measuring on");
    }
    assert_eq!(cache.measured_source_end("doc"), None);
    let mut one_shot = CommonMarkCache::default();
    render(&reference, &mut one_shot, &md, ONE_SHOT);
    assert_eq!(
        cache.measured_blocks("doc", 0.0..f32::INFINITY),
        one_shot.measured_blocks("doc", 0.0..f32::INFINITY),
        "the place left nothing in the measured layout"
    );
    assert_eq!(
        cache.measured_units("doc", 0.0..f32::INFINITY),
        one_shot.measured_units("doc", 0.0..f32::INFINITY)
    );
    for (start, _) in md.match_indices("## Heading") {
        let key = header_position_key(start);
        assert_eq!(
            cache.get_header_position(&key),
            one_shot.get_header_position(&key),
            "heading at {start}"
        );
    }
}

#[test]
fn the_reader_scrolls_inside_the_place() {
    let ctx = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    let first = render(&ctx, &mut cache, &md, anchored(PROGRESSIVE, &reader));
    assert!(cache.shows_place_ahead("doc"));
    let start = first.offset();
    // A key's step from where the view is: in the place's coordinates.
    let step = |offset: f32| View {
        offset: Some(offset),
        ..PROGRESSIVE
    };
    // A text in the middle of the pane, to follow.
    let (middle, middle_y) = first
        .texts
        .iter()
        .find(|(text, y)| text.trim().len() > 8 && (150.0..300.0).contains(y))
        .cloned()
        .expect("a text in the middle of the pane");
    let middle: String = middle.chars().take(14).collect();
    let down = render(&ctx, &mut cache, &md, step(start + 100.0));
    assert!(cache.shows_place_ahead("doc"));
    let y = down.y_of(&middle).expect("still on screen");
    assert!(
        (y - (middle_y - 100.0)).abs() <= 1.0,
        "{middle:?} at {y:.1}, expected {:.1}",
        middle_y - 100.0
    );
    // Three screens down, a screen at a time, each within the extent the
    // last frame reported, as md-viewer's Page Down clamps its step.
    let mut frame = down;
    for page in 0..3 {
        let deepest = frame.out.content_size.y - frame.out.inner_rect.height();
        let to = (frame.offset() + VIEW_HEIGHT).min(deepest);
        frame = render(&ctx, &mut cache, &md, step(to));
        assert!(cache.shows_place_ahead("doc"), "page {page}: in the place");
        assert!((frame.offset() - to).abs() < 0.5, "page {page}");
    }
    assert!(
        frame.offset() > start + 2.0 * VIEW_HEIGHT,
        "{:.0} is not far below {start:.0}",
        frame.offset()
    );
    let back = render(&ctx, &mut cache, &md, step(start));
    assert_at(&back, &reader, "back where it was");
    // Six screens up, half a screen at a time, above where the place
    // started: each step shows the text above the last.
    let half = VIEW_HEIGHT / 2.0;
    let mut offset = start;
    let mut previous = back;
    for step_index in 0..12 {
        offset -= half;
        let frame = render(&ctx, &mut cache, &md, step(offset));
        assert!(
            cache.shows_place_ahead("doc"),
            "step {step_index}: still in the place"
        );
        assert!((frame.offset() - offset).abs() < 0.5, "step {step_index}");
        // What was at the pane's top is half a screen lower now.
        let (text, y) = previous
            .texts
            .iter()
            .find(|(text, y)| text.trim().len() > 8 && (0.0..half - 30.0).contains(y))
            .cloned()
            .expect("a text on screen");
        let text: String = text.chars().take(28).collect();
        let now = frame
            .y_of(&text)
            .unwrap_or_else(|| panic!("step {step_index}: {text:?} painted"));
        assert!(
            (now - (y + half)).abs() <= 1.0,
            "step {step_index}: {text:?} at {now:.1}, expected {:.1}",
            y + half
        );
        previous = frame;
    }
    assert!(
        previous
            .texts
            .iter()
            .any(|(text, _)| text.starts_with("Inserted")),
        "the text above the anchor is painted: {:?}",
        previous.texts
    );
    let back = render(&ctx, &mut cache, &md, step(start));
    assert_at(&back, &reader, "back again");
}

#[test]
fn the_end_anchor_shows_the_end_at_once() {
    let ctx = Context::default();
    // The reference layout keeps its scroll offset apart from the viewer's.
    let reference = Context::default();
    let md = format!("{}{}", inserted_above(400), document(40));
    let mut one_shot = CommonMarkCache::default();
    let end = View {
        anchor: Some(ScrollAnchor::End),
        ..ONE_SHOT
    };
    render(&reference, &mut one_shot, &md, end);
    let expected = render(&reference, &mut one_shot, &md, end);
    let last_y = expected.y_of("Heading 39").expect("the end is painted");

    let mut cache = CommonMarkCache::default();
    let view = View {
        anchor: Some(ScrollAnchor::End),
        ..PROGRESSIVE
    };
    let first = render(&ctx, &mut cache, &md, view);
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    assert!(cache.shows_place_ahead("doc"));
    let y = first
        .y_of("Heading 39")
        .expect("the end is painted at once");
    assert!(
        (y - last_y).abs() <= 1.0,
        "the last heading at {y:.1}, one pass puts it at {last_y:.1}"
    );
}

#[test]
fn an_offset_into_the_measured_part_leaves_the_place() {
    let ctx = Context::default();
    // The reference layout keeps its scroll offset apart from the viewer's.
    let reference = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    render(&ctx, &mut cache, &md, anchored(PROGRESSIVE, &reader));
    assert!(cache.shows_place_ahead("doc"));
    let home = View {
        offset: Some(100.0),
        ..PROGRESSIVE
    };
    let frame = render(&ctx, &mut cache, &md, home);
    assert!(!cache.shows_place_ahead("doc"));

    let mut one_shot = CommonMarkCache::default();
    render(&reference, &mut one_shot, &md, ONE_SHOT);
    let expected = render(
        &ctx,
        &mut one_shot,
        &md,
        View {
            offset: Some(100.0),
            ..ONE_SHOT
        },
    );
    for label in ["Inserted paragraph 2,", "Inserted paragraph 5,"] {
        assert_eq!(frame.y_of(label), expected.y_of(label), "{label}");
    }
}

#[test]
fn an_offset_past_the_place_measures_the_whole_document() {
    // An offset past the end of what the view shows (an app asking for the
    // whole layout) drops the place and measures all of it, as it does
    // without a place.
    let ctx = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    let view = anchored(PROGRESSIVE, &reader);
    for _ in 0..2 {
        render(&ctx, &mut cache, &md, view);
    }
    assert!(cache.shows_place_ahead("doc"));
    let past = View {
        offset: Some(1.0e7),
        ..view
    };
    render(&ctx, &mut cache, &md, past);
    assert!(!cache.shows_place_ahead("doc"));
    assert_eq!(cache.measured_source_end("doc"), None, "measured whole");
}

#[test]
fn a_new_width_or_text_rebuilds_the_place_around_its_anchor() {
    let ctx = Context::default();
    // The reference layout keeps its scroll offset apart from the viewer's.
    let reference = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    let view = anchored(PROGRESSIVE, &reader);
    render(&ctx, &mut cache, &md, view);
    assert!(cache.shows_place_ahead("doc"));

    // Another width (a Split divider drag): the app starts the anchor afresh.
    let narrower = View {
        width: WIDTH - 60.0,
        ..view
    };
    let narrower_reader = {
        let one = View {
            width: WIDTH - 60.0,
            ..ONE_SHOT
        };
        let mut one_shot = CommonMarkCache::default();
        render(&reference, &mut one_shot, &md, one);
        let frame = render(&reference, &mut one_shot, &md, anchored(one, &reader));
        let frame = if frame.y_of(&reader.label).is_some() {
            frame
        } else {
            render(&reference, &mut one_shot, &md, anchored(one, &reader))
        };
        Reader {
            y: frame
                .y_of(&reader.label)
                .expect("one pass shows the anchor"),
            label: reader.label.clone(),
            ..reader
        }
    };
    cache.reset_scroll_anchor("doc");
    let frame = render(&ctx, &mut cache, &md, narrower);
    assert!(cache.shows_place_ahead("doc"));
    assert_at(&frame, &narrower_reader, "narrower");

    // A new text above it: the place is laid out again for the anchor
    // mapped into it.
    let insert = inserted_above(30);
    let new = format!("{insert}{md}");
    let moved = View {
        version: 2,
        anchor: Some(ScrollAnchor::Source {
            source: reader.source + insert.len(),
            delta: reader.delta,
        }),
        ..view
    };
    cache.reset_scroll_anchor("doc");
    render(&ctx, &mut cache, &md, view);
    let frame = render(&ctx, &mut cache, &new, moved);
    assert!(cache.shows_place_ahead("doc"));
    assert_at(&frame, &reader, "new text");
}

#[test]
fn a_place_comes_back_with_its_layout() {
    // md-viewer's Split pane shows the reader's place; the reader goes to
    // Preview and back. The pane's scroll offset is in the place's
    // coordinates, so the layout kept aside for the switch (devlog 230)
    // keeps the place too: without it the offset lands far past the
    // measured part, which the pass then measures to at once.
    let ctx = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    let split = View {
        width: WIDTH - 60.0,
        pane: 2,
        ..anchored(PROGRESSIVE, &reader)
    };
    let mut frame = render(&ctx, &mut cache, &md, split);
    for _ in 0..3 {
        frame = render(&ctx, &mut cache, &md, split);
    }
    assert!(cache.shows_place_ahead("doc"));
    let y = frame
        .y_of(&reader.label)
        .expect("the place shows the anchor");
    let measured = cache.measured_source_end("doc").expect("measuring");

    let preview = View {
        pane: 1,
        ..PROGRESSIVE
    };
    cache.park_layout_on_resize("doc");
    for _ in 0..3 {
        render(&ctx, &mut cache, &md, preview);
    }

    // Back in the pane, before the app gives its anchor again.
    cache.park_layout_on_resize("doc");
    let frame = render(
        &ctx,
        &mut cache,
        &md,
        View {
            anchor: None,
            ..split
        },
    );
    assert!(cache.shows_place_ahead("doc"), "the place is back");
    assert_at(
        &frame,
        &Reader {
            y,
            label: reader.label.clone(),
            ..reader
        },
        "back in the pane",
    );
    let now = cache.measured_source_end("doc").expect("still measuring");
    assert!(
        now < measured + (reader.source - measured) / 4,
        "measured on from {measured} to {now}, the anchor is at {}",
        reader.source
    );
}

#[test]
fn the_place_never_shows_a_folded_body() {
    let ctx = Context::default();
    // The reference layout keeps its scroll offset apart from the viewer's.
    let reference = Context::default();
    let hidden: String = (0..60)
        .map(|i| format!("Hidden paragraph {i} inside a closed region.\n\n"))
        .collect();
    let md = format!(
        "{}<details>\n<summary>Closed</summary>\n\n{hidden}</details>\n\n{}",
        inserted_above(400),
        document(40)
    );
    let with_details = View {
        details: true,
        ..ONE_SHOT
    };
    let at = md.len() - document(40).len();
    // The reader at the start of the text after the closed region: the
    // place starts a screen above it, where the region is.
    let reader = {
        let mut one_shot = CommonMarkCache::default();
        render(&reference, &mut one_shot, &md, with_details);
        let top = one_shot
            .measured_blocks("doc", 0.0..f32::INFINITY)
            .into_iter()
            .find(|block| block.source.start >= at)
            .expect("measured")
            .top;
        let offset = top + 2.0;
        let frame = render(
            &ctx,
            &mut one_shot,
            &md,
            View {
                offset: Some(offset),
                ..with_details
            },
        );
        let frame = render(&reference, &mut one_shot, &md, with_details).max_by_offset(frame);
        let offset = frame.offset();
        let unit = one_shot
            .measured_units("doc", offset..offset + VIEW_HEIGHT)
            .into_iter()
            .next()
            .expect("a unit");
        let label: String = md[unit.source.clone()].chars().take(14).collect();
        Reader {
            source: unit.source.start,
            delta: offset - unit.top,
            y: frame.y_of(&label).expect("painted"),
            label,
        }
    };
    let mut cache = CommonMarkCache::default();
    let view = anchored(
        View {
            details: true,
            ..PROGRESSIVE
        },
        &reader,
    );
    for frame_index in 0..3 {
        let frame = render(&ctx, &mut cache, &md, view);
        assert!(cache.shows_place_ahead("doc"));
        assert_at(&frame, &reader, &format!("frame {frame_index}"));
        let shown: Vec<_> = frame
            .texts
            .iter()
            .filter(|(text, _)| text.starts_with("Hidden"))
            .collect();
        assert!(shown.is_empty(), "the closed body is painted: {shown:?}");
    }
    // The body's bytes are reported hidden (md-viewer's outline skips its
    // headings); the summary and the text after it are not.
    let body = md.find("Hidden paragraph 0").expect("the body");
    let closed = cache
        .closed_range_at("doc", body)
        .expect("the body is hidden");
    assert!(closed.contains(&md.find("Hidden paragraph 59").expect("its end")));
    assert_eq!(
        cache.closed_range_at("doc", md.find("<summary>").unwrap()),
        None
    );
    assert_eq!(cache.closed_range_at("doc", reader.source), None);
    // Just above the view: the region's summary, and still not its body.
    let offset = render(&ctx, &mut cache, &md, view).offset();
    let frame = render(
        &ctx,
        &mut cache,
        &md,
        View {
            offset: Some(offset - 60.0),
            anchor: None,
            ..view
        },
    );
    assert!(cache.shows_place_ahead("doc"));
    assert!(
        frame.texts.iter().any(|(text, _)| text.contains("Closed")),
        "its summary is painted: {:?}",
        frame.texts
    );
    assert!(!frame
        .texts
        .iter()
        .any(|(text, _)| text.starts_with("Hidden")));
}

trait MaxByOffset {
    fn max_by_offset(self, other: Frame) -> Frame;
}

impl MaxByOffset for Frame {
    /// The later of two frames that settled at the same offset.
    fn max_by_offset(self, other: Frame) -> Frame {
        if (self.offset() - other.offset()).abs() < 0.5 {
            self
        } else {
            other
        }
    }
}

/// Content y of the top of the last block the measurement from the top
/// measured, or `None` before it measured one.
fn last_measured_top(cache: &CommonMarkCache) -> Option<f32> {
    let end = cache.measured_source_end("doc")?;
    // The bytes between two blocks belong to neither.
    (end.saturating_sub(16)..end)
        .rev()
        .find_map(|source| cache.measured_block_top("doc", source))
}

/// While a place shows and the measurement has not reached its start, the
/// measurement stays clear of it: more than two screens above the place,
/// so an offset the app takes from it (a heading, a match, a change) is
/// told apart from one in the place.
fn assert_clear_of_the_place(cache: &CommonMarkCache, what: &str) {
    if !cache.shows_place_ahead("doc") {
        return;
    }
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    let first = units.first().expect("the place's units");
    let (Some(end), Some(top)) = (cache.measured_source_end("doc"), last_measured_top(cache))
    else {
        return;
    };
    if end <= first.source.start {
        assert!(
            top < first.top - 2.0 * VIEW_HEIGHT,
            "{what}: the measurement reached {top:.0}, the place starts at {:.0}",
            first.top
        );
    }
}

#[test]
fn scrolling_up_into_the_measurement_keeps_the_text_in_place() {
    // The reader scrolls up from the place until the measurement from the
    // top takes over: every step shows the text above the last, the step
    // that leaves the place too, and the one after it.
    let ctx = Context::default();
    let (md, reader) = far_reader(&ctx);
    let mut cache = CommonMarkCache::default();
    let mut previous = render(&ctx, &mut cache, &md, anchored(PROGRESSIVE, &reader));
    assert!(cache.shows_place_ahead("doc"));
    let half = VIEW_HEIGHT / 2.0;
    let mut left_at = None;
    for step_index in 0..400 {
        // A key's step from where the view is.
        let view = View {
            offset: Some(previous.offset() - half),
            ..PROGRESSIVE
        };
        let frame = render(&ctx, &mut cache, &md, view);
        let (text, y) = previous
            .texts
            .iter()
            .find(|(text, y)| text.trim().len() > 8 && (0.0..half - 30.0).contains(y))
            .cloned()
            .expect("a text on screen");
        let text: String = text.chars().take(28).collect();
        let now = frame
            .y_of(&text)
            .unwrap_or_else(|| panic!("step {step_index}: {text:?} painted"));
        assert!(
            (now - (y + half)).abs() <= 1.0,
            "step {step_index}: {text:?} at {now:.1}, expected {:.1}",
            y + half
        );
        assert_clear_of_the_place(&cache, &format!("step {step_index}"));
        previous = frame;
        match left_at {
            None if !cache.shows_place_ahead("doc") => left_at = Some(step_index),
            Some(_) => break,
            None => {}
        }
    }
    let left_at = left_at.expect("the measurement took over");
    assert!(left_at > 2, "left the place after {left_at} steps");
}

#[test]
fn the_place_moves_down_when_the_measurement_runs_into_it() {
    let ctx = Context::default();
    // The reference layout keeps its scroll offset apart from the viewer's.
    let reference = Context::default();
    // Long paragraphs at the top estimate few points per byte; the short
    // ones after them are far taller per byte, so the place's estimated y
    // is too high up and the measurement runs into it.
    let long: String = (0..30)
        .map(|i| {
            format!(
                "Long paragraph {i} {}\n\n",
                "with many words that wrap over several rows ".repeat(8)
            )
        })
        .collect();
    let short: String = (0..1500).map(|i| format!("s{i}\n\n")).collect();
    let md = format!("{long}{short}{}", document(40));
    let at = md.len() - document(40).len();
    let mut one_shot = CommonMarkCache::default();
    render(&reference, &mut one_shot, &md, ONE_SHOT);
    let offset = one_shot
        .measured_blocks("doc", 0.0..f32::INFINITY)
        .into_iter()
        .find(|block| block.source.start >= at)
        .expect("measured")
        .top
        + 1500.0;
    let reader = reader_at(&ctx, &md, offset);

    let mut cache = CommonMarkCache::default();
    let view = anchored(
        View {
            blocks: Some(16),
            ..PROGRESSIVE
        },
        &reader,
    );
    let first = render(&ctx, &mut cache, &md, view);
    assert!(cache.shows_place_ahead("doc"));
    let first_offset = first.offset();
    let mut moved_down = false;
    for frame_index in 0..1000 {
        let frame = render(&ctx, &mut cache, &md, view);
        assert_at(&frame, &reader, &format!("frame {frame_index}"));
        if cache.shows_place_ahead("doc") && frame.offset() > first_offset + 1.0 {
            moved_down = true;
        }
        assert_clear_of_the_place(&cache, &format!("frame {frame_index}"));
        if !cache.shows_place_ahead("doc") {
            break;
        }
    }
    assert!(
        moved_down,
        "the place moved down out of the measurement's way"
    );
    assert!(!cache.shows_place_ahead("doc"), "the view left the place");
    // Measured units never overlap.
    let units = cache.measured_units("doc", 0.0..f32::INFINITY);
    for pair in units.windows(2) {
        assert!(
            pair[0].bottom <= pair[1].top + 0.01,
            "{:?} overlaps {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn no_place_for_an_anchor_inside_a_huge_list() {
    let ctx = Context::default();
    let list: String = (0..3000)
        .map(|i| format!("- List item {i} with a few words\n"))
        .collect();
    let md = format!("{}{list}", inserted_above(100));
    let source = md.find("List item 2500 ").expect("the item");
    let mut cache = CommonMarkCache::default();
    let view = View {
        anchor: Some(ScrollAnchor::Source { source, delta: 0.0 }),
        ..PROGRESSIVE
    };
    render(&ctx, &mut cache, &md, view);
    assert!(!cache.shows_place_ahead("doc"));
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Measuring)
    );
}

#[test]
fn no_place_for_an_anchor_the_measurement_reaches_this_frame() {
    let ctx = Context::default();
    let md = format!("{}{}", inserted_above(12), document(40));
    let reader = reader_at(&ctx, &md, 1500.0);
    let mut cache = CommonMarkCache::default();
    let frame = render(&ctx, &mut cache, &md, anchored(PROGRESSIVE, &reader));
    assert_eq!(
        cache.scroll_anchor_status("doc"),
        Some(ScrollAnchorStatus::Placed)
    );
    assert!(!cache.shows_place_ahead("doc"));
    assert_at(&frame, &reader, "first frame");
}
