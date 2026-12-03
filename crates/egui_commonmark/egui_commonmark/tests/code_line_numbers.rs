//! Code-block line numbers (devlog 189): a gutter of numbers left of the code,
//! painted, not text. It must not move the code's rows (the scroll anchor
//! measures them, devlog 162), the change bars, or what the copy button copies.

mod common;
#[allow(unused_imports)]
use common::{FrameExt as _, PanelExt as _};

use std::sync::Arc;

use egui::{vec2, Context, Event, Pos2, RawInput, Rect, Shape, TextStyle};
use egui_commonmark_extended::{CommonMarkCache, CommonMarkViewer, MeasuredBlock, COPY_ICON};

const SOURCE_ID: &str = "doc";

/// `lines` lines of code between two paragraphs.
fn document(lines: usize) -> (String, String) {
    let code: String = (1..=lines)
        .map(|n| format!("let value_{n} = {n};\n"))
        .collect();
    (format!("Intro.\n\n```rust\n{code}```\n\nAfter.\n"), code)
}

struct Painted {
    text: String,
    pos: Pos2,
    galley: Arc<egui::Galley>,
}

impl Painted {
    fn row_tops(&self) -> Vec<f32> {
        self.galley
            .rows
            .iter()
            .map(|row| self.pos.y + row.pos.y)
            .collect()
    }
}

struct Frame {
    texts: Vec<Painted>,
    /// Filled rects at most 4 points wide: the change bars.
    bars: Vec<Rect>,
    copied: Vec<String>,
}

fn collect(shape: &Shape, frame: &mut Frame) {
    match shape {
        Shape::Text(t) => frame.texts.push(Painted {
            text: t.galley.job.text.clone(),
            pos: t.pos,
            galley: t.galley.clone(),
        }),
        Shape::Rect(r) if r.fill.a() > 0 && r.rect.width() <= 4.0 => frame.bars.push(r.rect),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, frame)),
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

fn frame(
    ctx: &Context,
    cache: &mut CommonMarkCache,
    markdown: &str,
    numbers: bool,
    events: Vec<Event>,
) -> Frame {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 900.0))),
        events,
        ..Default::default()
    };
    let out = ctx.run_frame(input, |ctx| {
        egui::CentralPanel::default().show_ctx(ctx, |ui| {
            CommonMarkViewer::new()
                .default_width(Some(700))
                .code_line_height(1.3)
                .code_line_numbers(numbers)
                .show_scrollable(SOURCE_ID, ui, cache, markdown);
        });
    });
    let mut frame = Frame {
        texts: Vec::new(),
        bars: Vec::new(),
        copied: Vec::new(),
    };
    for clipped in &out.shapes {
        collect(&clipped.shape, &mut frame);
    }
    for command in &out.platform_output.commands {
        if let egui::OutputCommand::CopyText(text) = command {
            frame.copied.push(text.clone());
        }
    }
    frame
}

/// A settled frame of `markdown`, with the cache it was drawn with.
fn settled(
    markdown: &str,
    numbers: bool,
    marks: Option<Vec<std::ops::Range<usize>>>,
) -> (Context, CommonMarkCache, Frame) {
    let ctx = context();
    let mut cache = CommonMarkCache::default();
    if let Some(marks) = marks {
        cache.set_change_marks(marks);
    }
    let mut last = frame(&ctx, &mut cache, markdown, numbers, vec![]);
    for _ in 0..3 {
        last = frame(&ctx, &mut cache, markdown, numbers, vec![]);
    }
    (ctx, cache, last)
}

fn code_label<'a>(frame: &'a Frame) -> &'a Painted {
    frame
        .texts
        .iter()
        .find(|p| p.text.starts_with("let value_1 = 1;"))
        .expect("the code is painted")
}

/// The gutter: the text that holds only digits, spaces and newlines and
/// starts with the number 1.
fn find_gutter(frame: &Frame) -> Option<&Painted> {
    frame.texts.iter().find(|p| {
        p.text.trim_start().starts_with('1')
            && p.text
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ' || c == '\n')
            && p.text.contains('\n')
    })
}

#[test]
fn the_gutter_numbers_every_line_on_its_row() {
    let (md, _) = document(12);
    let (_, _, frame) = settled(&md, true, None);
    let gutter = find_gutter(&frame).expect("a gutter is painted");
    let numbers: Vec<&str> = gutter.text.lines().map(str::trim).collect();
    let expected: Vec<String> = (1..=12).map(|n| n.to_string()).collect();
    assert_eq!(numbers, expected);

    let code = code_label(&frame);
    let code_rows = code.row_tops();
    for (i, top) in gutter.row_tops().iter().enumerate() {
        assert_eq!(*top, code_rows[i], "number {} sits off its line", i + 1);
    }
    assert!(
        gutter.pos.x + gutter.galley.rect.right() <= code.pos.x,
        "the numbers end left of the code"
    );

    let (_, _, off) = settled(&md, false, None);
    assert!(find_gutter(&off).is_none(), "no gutter with the option off");
}

#[test]
fn the_gutter_widens_with_the_digit_count() {
    let width = |lines| {
        let (md, _) = document(lines);
        let (_, _, frame) = settled(&md, true, None);
        let gutter = find_gutter(&frame).expect("a gutter is painted");
        (gutter.galley.rect.width(), code_label(&frame).pos.x)
    };
    let (nine, code_x_nine) = width(9);
    let (hundred, code_x_hundred) = width(100);
    assert!(
        hundred > nine * 2.5,
        "three digits ({hundred}) against one ({nine})"
    );
    assert!(
        code_x_hundred > code_x_nine,
        "the code moves right with the gutter"
    );
}

#[test]
fn numbers_leave_the_measured_lines_and_the_change_bars_where_they_were() {
    let (md, code) = document(12);
    let start = md.find(&code).unwrap();
    // A changed line in the middle of the block.
    let line = md.find("let value_6").unwrap();
    let marks = vec![line..line + "let value_6 = 6;".len()];
    let measure = |numbers: bool| {
        let (_, cache, frame) = settled(&md, numbers, Some(marks.clone()));
        let units: Vec<MeasuredBlock> = cache.measured_units(SOURCE_ID, 0.0..10_000.0);
        let lines: Vec<(std::ops::Range<usize>, f32, f32)> = units
            .into_iter()
            .filter(|u| u.source.start >= start && u.source.start < start + code.len())
            .map(|u| (u.source, u.top, u.bottom))
            .collect();
        let rows = code_label(&frame).row_tops();
        (lines, frame.bars, rows)
    };
    let (lines_off, bars_off, rows_off) = measure(false);
    let (lines_on, bars_on, rows_on) = measure(true);
    assert_eq!(lines_off.len(), 12, "one measured unit per code line");
    assert_eq!(lines_on, lines_off);
    assert_eq!(rows_on, rows_off, "the code's rows do not move");
    assert!(!bars_off.is_empty(), "the change is marked");
    assert_eq!(bars_on, bars_off);
}

#[test]
fn the_copy_button_copies_the_code_without_its_numbers() {
    let (md, code) = document(3);
    let (ctx, mut cache, frame0) = settled(&md, true, None);
    let icon = frame0
        .texts
        .iter()
        .find(|p| p.text == COPY_ICON)
        .map(|p| p.galley.rect.translate(p.pos.to_vec2()).center())
        .expect("copy icon painted");
    frame(&ctx, &mut cache, &md, true, vec![Event::PointerMoved(icon)]);
    let press = Event::PointerButton {
        pos: icon,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    let release = Event::PointerButton {
        pos: icon,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    };
    let mut copied = frame(&ctx, &mut cache, &md, true, vec![press]).copied;
    copied.extend(frame(&ctx, &mut cache, &md, true, vec![release]).copied);
    assert_eq!(copied, vec![code.trim_end_matches('\n').to_owned()]);
}
