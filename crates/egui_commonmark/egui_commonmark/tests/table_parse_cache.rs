//! A markdown table is parsed from its events once per text (devlog 134).
//!
//! Every frame used to copy each event of a table on screen into header, rows
//! and cells, and the viewport slice copied the events first: 37 ms per frame
//! for a 1 MB table that measures nothing any more (devlog 131). Now the
//! parsed rows are kept in `CommonMarkCache` for the cached event stream, and
//! a later pass skips the table's events. Skipping one event too few or too
//! many breaks the block after the table, which is what most of these tests
//! look at, together with the parse count.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use egui::{Context, Pos2, Rect, Shape};
use egui_commonmark_extended::{tables_parsed_for_test, CommonMarkCache, CommonMarkViewer};

const WIDTH: f32 = 600.0;

fn table(prefix: &str, rows: usize) -> String {
    let mut md = String::from("| Key | Note |\n|---|---|\n");
    for i in 0..rows {
        md.push_str(&format!("| {prefix}key_{i} | {prefix}note row {i} |\n"));
    }
    md
}

/// Intro, a long table, then a heading and a paragraph after it.
fn document(rows: usize) -> String {
    format!(
        "# Table\n\nIntro paragraph before the table.\n\n{}\n## After the table\n\nClosing paragraph.\n",
        table("", rows)
    )
}

struct Frame {
    height: f32,
    texts: Vec<(String, Rect, f32)>,
}

impl Frame {
    fn find(&self, wanted: &str) -> Option<(Rect, f32)> {
        self.texts
            .iter()
            .find(|(text, _, _)| text == wanted)
            .map(|(_, rect, size)| (*rect, *size))
    }
}

fn render(ctx: &Context, cache: &mut CommonMarkCache, md: &str, offset: Option<f32>) -> Frame {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(WIDTH + 40.0, 800.0),
        )),
        ..Default::default()
    };
    let mut height = 0.0;
    let full = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            ui.set_max_width(WIDTH);
            height = CommonMarkViewer::new()
                .default_width(Some(WIDTH as usize))
                .table_max_width(Some(WIDTH as usize))
                .pending_scroll_offset(offset)
                .show_scrollable("doc", ui, cache, md)
                .content_size
                .y;
        });
    });
    let mut texts = Vec::new();
    for clipped in full.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    Frame { height, texts }
}

fn collect_texts(shape: &Shape, texts: &mut Vec<(String, Rect, f32)>) {
    match shape {
        Shape::Text(text) => {
            let size = text
                .galley
                .job
                .sections
                .first()
                .map_or(0.0, |section| section.format.font_id.size);
            texts.push((
                text.galley.text().trim_end().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
                size,
            ))
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_texts(s, texts)),
        _ => {}
    }
}

fn settle(ctx: &Context, cache: &mut CommonMarkCache, md: &str) -> Frame {
    let mut frame = render(ctx, cache, md, None);
    for _ in 0..5 {
        frame = render(ctx, cache, md, None);
    }
    frame
}

/// Painted rows `from..to` of the table, each with its own note on its row,
/// in order, none missing.
#[track_caller]
fn assert_rows_painted(frame: &Frame, prefix: &str, rows: std::ops::Range<usize>, what: &str) {
    let mut last_top = f32::NEG_INFINITY;
    for i in rows {
        let (key, _) = frame
            .find(&format!("{prefix}key_{i}"))
            .unwrap_or_else(|| panic!("{what}: row {i} is not painted"));
        let (note, _) = frame
            .find(&format!("{prefix}note row {i}"))
            .unwrap_or_else(|| panic!("{what}: row {i}'s note is not painted"));
        assert!(
            (key.top() - note.top()).abs() <= 1.0,
            "{what}: row {i}'s key at {:.1} and note at {:.1} are on different rows",
            key.top(),
            note.top()
        );
        assert!(
            key.top() > last_top,
            "{what}: row {i} is not below row {}",
            i.max(1) - 1
        );
        last_top = key.top();
    }
}

/// The heading after the table is painted as a heading, below the table's
/// last row, and the paragraph after it follows.
#[track_caller]
fn assert_after_table_intact(frame: &Frame, last_row: &str, what: &str) {
    let (heading, heading_size) = frame
        .find("After the table")
        .unwrap_or_else(|| panic!("{what}: the heading after the table is not painted"));
    let (_, body_size) = frame
        .find("Closing paragraph.")
        .unwrap_or_else(|| panic!("{what}: the paragraph after the table is not painted"));
    assert!(
        heading_size > body_size + 1.0,
        "{what}: the heading after the table is painted at {heading_size}, body size {body_size}"
    );
    let (row, _) = frame
        .find(last_row)
        .unwrap_or_else(|| panic!("{what}: {last_row:?} is not painted"));
    assert!(
        heading.top() > row.bottom(),
        "{what}: the heading at {:.1} is not below the table's last row ending at {:.1}",
        heading.top(),
        row.bottom()
    );
}

#[test]
fn a_settled_table_scrolls_without_parsing_it_again() {
    const ROWS: usize = 2000;
    let md = document(ROWS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let settled = settle(&ctx, &mut cache, &md);
    assert_rows_painted(&settled, "", 0..5, "settled");

    let before = tables_parsed_for_test();
    let mut deep = None;
    for step in 1..=12 {
        let offset = settled.height * step as f32 / 14.0;
        // One frame applies the offset, the next paints there.
        render(&ctx, &mut cache, &md, Some(offset));
        deep = Some(render(&ctx, &mut cache, &md, None));
    }
    assert_eq!(
        tables_parsed_for_test() - before,
        0,
        "scrolling a settled table parsed it again"
    );
    let deep = deep.unwrap();
    let first = (0..ROWS)
        .find(|i| deep.find(&format!("key_{i}")).is_some())
        .expect("no table row painted deep in the table");
    assert!(
        first > 1000,
        "the scrolled frame shows row {first}, not deep rows"
    );
    assert_rows_painted(&deep, "", first..first + 10, "deep in the table");
}

#[test]
fn the_block_after_a_skipped_table_is_laid_out_as_before() {
    const ROWS: usize = 12;
    let md = document(ROWS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    // The first frame parses the table; the frames after it skip its events.
    let first = render(&ctx, &mut cache, &md, None);
    let settled = settle(&ctx, &mut cache, &md);
    let last_row = format!("note row {}", ROWS - 1);
    assert_after_table_intact(&settled, &last_row, "settled");
    assert_rows_painted(&settled, "", 0..ROWS, "settled");
    // The same height as the frame that parsed the table.
    assert!(
        (settled.height - first.height).abs() <= 0.5,
        "the document is {:.1} high after skipping the table, {:.1} after parsing it",
        settled.height,
        first.height
    );
}

#[test]
fn an_edit_parses_the_table_again() {
    const ROWS: usize = 12;
    let md = document(ROWS);
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    settle(&ctx, &mut cache, &md);

    let edited = md.replace("| note row 3 |", "| an edited note |");
    let before = tables_parsed_for_test();
    let frame = settle(&ctx, &mut cache, &edited);
    assert!(
        tables_parsed_for_test() > before,
        "an edit inside the table reused the old parse"
    );
    assert!(
        frame.find("an edited note").is_some(),
        "the edited cell is not painted"
    );
    assert!(
        frame.find("note row 3").is_none(),
        "the old cell text is still painted"
    );
    assert_after_table_intact(&frame, &format!("note row {}", ROWS - 1), "after the edit");

    // An edit elsewhere moves the table's events: parse it again too.
    let moved = edited.replace("Intro paragraph", "A longer intro paragraph");
    let before = tables_parsed_for_test();
    let frame = settle(&ctx, &mut cache, &moved);
    assert!(
        tables_parsed_for_test() > before,
        "an edit above the table reused the old parse"
    );
    assert_after_table_intact(
        &frame,
        &format!("note row {}", ROWS - 1),
        "after an edit above",
    );
}

#[test]
fn two_tables_keep_their_own_rows() {
    let md = format!(
        "Intro.\n\n{}\nBetween the tables.\n\n{}\n## After the table\n\nClosing paragraph.\n",
        table("a_", 6),
        table("b_", 9)
    );
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    render(&ctx, &mut cache, &md, None);
    let before = tables_parsed_for_test();
    let frame = settle(&ctx, &mut cache, &md);
    assert_eq!(
        tables_parsed_for_test() - before,
        0,
        "settled tables were parsed again"
    );
    assert_rows_painted(&frame, "a_", 0..6, "first table");
    assert_rows_painted(&frame, "b_", 0..9, "second table");
    let (between, _) = frame
        .find("Between the tables.")
        .expect("text between the tables");
    let (last_a, _) = frame.find("a_note row 5").unwrap();
    let (first_b, _) = frame.find("b_key_0").unwrap();
    assert!(last_a.bottom() < between.top() && between.bottom() < first_b.top());
    assert_after_table_intact(&frame, "b_note row 8", "two tables");
}

#[test]
fn a_table_at_the_end_or_after_a_list_ends_the_stream_cleanly() {
    let ctx = Context::default();
    let mut cache = CommonMarkCache::default();
    let last = format!("Intro.\n\n{}", table("", 8));
    render(&ctx, &mut cache, &last, None);
    let frame = settle(&ctx, &mut cache, &last);
    assert_rows_painted(&frame, "", 0..8, "table at the end");

    let mut cache = CommonMarkCache::default();
    let after_list = format!(
        "- one\n- two\n- three\n\n{}\n## After the table\n\nClosing paragraph.\n",
        table("", 8)
    );
    render(&ctx, &mut cache, &after_list, None);
    let frame = settle(&ctx, &mut cache, &after_list);
    let (three, _) = frame.find("three").expect("the list is painted");
    let (key, _) = frame.find("key_0").expect("the table is painted");
    assert!(
        three.bottom() < key.top(),
        "the table overlaps the list above it"
    );
    assert_rows_painted(&frame, "", 0..8, "table after a list");
    assert_after_table_intact(&frame, "note row 7", "table after a list");
}
