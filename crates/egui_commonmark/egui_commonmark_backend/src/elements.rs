use crate::typography::TypographyConfig;
use egui::{self, epaint, RichText, Sense, TextStyle, Ui, Vec2};

/// Add extra vertical spacing based on typography configuration.
/// Returns the amount of space added.
#[inline]
pub fn typography_spacing(ui: &mut Ui, spacing: f32) {
    // The spacing is vertical. In the document's wrapping left-to-right
    // layout `add_space` would move the cursor sideways instead: by 2 em
    // before a heading, which made a right-to-left heading start that far in,
    // and past the column's right edge after a block that ends there, which
    // widened the layout and every table after it (devlog 143). The rows
    // there are spaced by `newline` and the heading's own height.
    if spacing > 0.0 && !ui.layout().main_dir().is_horizontal() {
        ui.add_space(spacing);
    }
}

/// Add paragraph spacing based on typography configuration.
#[inline]
pub fn paragraph_end_spacing(ui: &mut Ui, typography: &TypographyConfig) {
    let font_size = ui.text_style_height(&TextStyle::Body);
    let spacing = typography.resolve_paragraph_spacing(font_size);
    typography_spacing(ui, spacing);
}

/// Add heading spacing above based on typography configuration.
#[inline]
pub fn heading_start_spacing(ui: &mut Ui, typography: &TypographyConfig) {
    let font_size = ui.text_style_height(&TextStyle::Body);
    let spacing = typography.resolve_heading_above(font_size);
    typography_spacing(ui, spacing);
}

/// Add heading spacing below based on typography configuration.
#[inline]
pub fn heading_end_spacing(ui: &mut Ui, typography: &TypographyConfig) {
    let font_size = ui.text_style_height(&TextStyle::Body);
    let spacing = typography.resolve_heading_below(font_size);
    typography_spacing(ui, spacing);
}

#[inline]
pub fn rule(ui: &mut Ui, end_line: bool) {
    ui.add(egui::Separator::default().horizontal());
    // This does not add a new line, but instead ends the separator
    if end_line {
        newline(ui);
    }
}

/// A short line above the footnotes at the end of a text, in a row of its own.
pub fn footnote_rule(ui: &mut Ui, end_line: bool) {
    let width = ui.available_width().min(120.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 6.0), Sense::hover());
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(rect.x_range(), rect.center().y, stroke);
    if end_line {
        newline(ui);
    }
}

#[inline]
pub fn soft_break(ui: &mut Ui) {
    ui.label(" ");
}

#[inline]
pub fn newline(ui: &mut Ui) {
    match EDGE.with(std::cell::Cell::take) {
        Some(QuoteEdge::Top) => {}
        Some(QuoteEdge::Bottom) => {
            let row = RichText::new("\n").size(1.0);
            blank(ui, row.line_height(Some(f32::from(QUOTE_PAD))));
        }

        None => blank(ui, "\n"),
    }
}

/// Room without text. Not selectable: egui painted a selection's mark over
/// the first letter of the row below it (md-viewer devlog 275).
fn blank(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).selectable(false));
}

/// The room between a quote's edge and its text, in place of the empty row
/// other blocks have there: inside the bar it looked like a gap (md-viewer
/// devlog 250).
const QUOTE_PAD: i8 = 10;

#[derive(Clone, Copy, Debug)]
pub enum QuoteEdge {
    /// `blockquote_frame` has the room.
    Top,
    Bottom,
}

thread_local! {
    /// The edge the next [`newline`] is at.
    static EDGE: std::cell::Cell<Option<QuoteEdge>> = const { std::cell::Cell::new(None) };
}

/// Run `add_contents`, whose first [`newline`] is at `edge`.
pub fn at_quote_edge<R>(edge: Option<QuoteEdge>, add_contents: impl FnOnce() -> R) -> R {
    EDGE.with(|cell| cell.set(edge));
    let result = add_contents();
    EDGE.with(|cell| cell.set(None));
    result
}

/// One reserved list-marker slot. `List::start_item` reserves these before any
/// item text exists; the slot is painted later, once the item's first line is
/// about to be laid out (see [`paint_list_marker`]).
#[derive(Debug, Clone)]
pub struct ListMarkerSlot {
    /// Horizontal centre for a bullet dot.
    pub centre_x: f32,
    /// Right edge an ordered marker's text aligns to.
    pub right_x: f32,
    /// The body style's natural painted height; the dot radius is `raw / 6`.
    pub raw: f32,
    /// The height the marker's box reserved. Doubles as the line-height hint
    /// when a marker is painted without a text format.
    pub box_height: f32,
}

/// Which glyph or shape paints into a reserved [`ListMarkerSlot`].
#[derive(Debug, Clone)]
pub enum ListMarkerKind {
    Bullet,
    BulletHollow,
    Number(String),
    /// A task item's checkbox, in the bullet's place.
    Task(bool),
}

/// Reserve the horizontal slot for a list marker without painting anything.
///
/// The reserved box is as tall as the item text's line box so the row grows to
/// the same height either way; the vertical position is decided at paint time.
pub fn reserve_list_marker(ui: &mut Ui, row_height: f32) -> ListMarkerSlot {
    let raw = height_body(ui);
    let height = row_height.max(raw);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(list_marker_width(ui), height), Sense::hover());
    ListMarkerSlot {
        centre_x: rect.center().x,
        right_x: rect.right(),
        raw,
        box_height: height,
    }
}

/// Paint a reserved marker so it lands on the item text's first line.
///
/// `format` is the text format the item text will be laid out with — taken from
/// the label's job immediately before `ui.label` runs. `None` falls back to the
/// body style with the marker's own reserved line box.
///
/// The marker's centre is the text's lowercase optical centre: the baseline of
/// a reference `x` glyph (laid out under the same conditions egui will lay out
/// the item text) minus half the glyph's x-height. That derivation has to live
/// at paint time: egui anchors a wrapping label's galley at the cursor's top
/// edge and gives the first row the cursor's current height as a minimum
/// (`Label::layout_in_ui`), so every widget sharing the marker's line — task
/// checkboxes, inline images — moves the text, and the marker must move with it.
pub fn paint_list_marker(
    ui: &Ui,
    slot: &ListMarkerSlot,
    kind: &ListMarkerKind,
    format: Option<&egui::TextFormat>,
) -> Option<egui::Rect> {
    let (baseline_y, x_height) = first_line_baseline(ui, slot, format);
    let optical_centre_y = baseline_y - x_height / 2.0;
    let color = ui.visuals().strong_text_color();
    match kind {
        ListMarkerKind::Bullet => {
            ui.painter().circle_filled(
                egui::pos2(slot.centre_x, optical_centre_y),
                slot.raw / 6.0,
                color,
            );
        }
        ListMarkerKind::BulletHollow => {
            ui.painter().circle(
                egui::pos2(slot.centre_x, optical_centre_y),
                slot.raw / 6.0,
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(0.6_f32, color),
            );
        }
        ListMarkerKind::Task(checked) => {
            let size = task_box_size(slot.raw);
            let center = egui::pos2(slot.right_x - size * 0.5, optical_centre_y);
            let rect = egui::Rect::from_center_size(center, Vec2::splat(size));
            paint_task_box(ui, rect, *checked);
            return Some(rect);
        }
        ListMarkerKind::Number(number) => {
            // Ordered markers are glyphs, so they read as aligned when their
            // baseline matches the item text's baseline; anchoring their box
            // centre on the lowercase optical centre would sink them below it.
            let numbered = format!("{number}.");
            let font = format
                .map(|f| f.font_id.clone())
                .unwrap_or_else(|| TextStyle::Body.resolve(ui.style()));
            let galley = ui.painter().layout_no_wrap(numbered, font, color);
            let row = galley.rows.first()?;
            let glyph = row.glyphs.first()?;
            let baseline_offset = row.pos.y + glyph.pos.y;
            let pos = egui::pos2(slot.right_x - galley.size().x, baseline_y - baseline_offset);
            ui.painter().add(epaint::TextShape::new(pos, galley, color));
        }
    }
    None
}

/// Let the checkbox painted at `rect` take clicks: `source` is where its
/// marker starts in the text. Returns whether it was clicked.
pub fn task_box_clicked(ui: &Ui, rect: egui::Rect, source: usize, checked: bool) -> bool {
    // Measuring passes are invisible but still hit-tested.
    if !ui.is_visible() {
        return false;
    }
    let id = ui.scope_id().with(("task", source));
    let response = ui.interact(rect.expand(4.0), id, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), checked, "Task")
    });
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.hovered() || response.has_focus() {
        // On its own edge: the text is too near for a ring around it.
        ui.painter().rect_stroke(
            rect,
            rect.width() * 0.25,
            egui::Stroke::new(2.0_f32, ui.visuals().hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    response.clicked()
}

/// A rounded checkbox: an outline, or filled in the text's colour with the
/// check in the page's.
fn task_fill_id() -> egui::Id {
    egui::Id::unique("egui_commonmark_task_fill")
}

/// The colour of a ticked box from now on; `None` is the text's.
pub fn set_task_fill(ctx: &egui::Context, color: Option<egui::Color32>) {
    ctx.data_mut(|data| match color {
        Some(color) => {
            data.insert_temp(task_fill_id(), color);
        }
        None => {
            data.remove_temp::<egui::Color32>(task_fill_id());
        }
    });
}

pub fn paint_task_box(ui: &Ui, rect: egui::Rect, checked: bool) {
    let radius = rect.width() * 0.25;
    let painter = ui.painter();
    if !checked {
        painter.rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.3_f32, ui.visuals().weak_text_color()),
            egui::StrokeKind::Inside,
        );
        return;
    }
    let fill = ui.data(|data| data.get_temp::<egui::Color32>(task_fill_id()));
    painter.rect_filled(rect, radius, fill.unwrap_or(ui.visuals().text_color()));
    let at = |x: f32, y: f32| rect.min + rect.size() * egui::vec2(x, y);
    painter.add(egui::Shape::line(
        vec![at(0.25, 0.53), at(0.43, 0.70), at(0.76, 0.32)],
        egui::Stroke::new(rect.width() * 0.11, ui.visuals().panel_fill),
    ));
}

/// The ring around something in the document that has the keyboard.
pub fn paint_focus_ring(ui: &Ui, response: &egui::Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            4.0,
            egui::Stroke::new(1.5_f32, ui.visuals().hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
}

/// How far before the copy button a line of code running under it fades.
const COPY_ICON_FADE: f32 = 24.0;

/// Two sheets, or a check mark once copied.
fn paint_copy_icon(ui: &Ui, button: &egui::Response, copied: bool) {
    if !ui.is_rect_visible(button.rect) {
        return;
    }
    let color = if button.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let stroke = egui::Stroke::new(1.3_f32, color);
    let rect = egui::Rect::from_center_size(button.rect.center(), Vec2::splat(14.0));
    // A long line of code runs under the button: its own ground, the block's.
    // The line fades into it instead of ending within a letter.
    let ground = rect.expand(5.0);
    let fill = ui.visuals().extreme_bg_color;
    ui.painter().rect_filled(ground, 0.0, fill);
    let mut fade = egui::Mesh::default();
    for (x, color) in [
        (ground.left() - COPY_ICON_FADE, fill.gamma_multiply(0.0)),
        (ground.left(), fill),
    ] {
        fade.colored_vertex(egui::pos2(x, ground.top()), color);
        fade.colored_vertex(egui::pos2(x, ground.bottom()), color);
    }
    fade.add_triangle(0, 1, 2);
    fade.add_triangle(1, 2, 3);
    ui.painter().add(fade);
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y);
    let painter = ui.painter();
    if copied {
        painter.line(vec![at(2.0, 7.5), at(5.5, 11.0), at(12.0, 3.5)], stroke);
        return;
    }
    painter.rect_stroke(
        egui::Rect::from_min_max(at(5.0, 5.0), at(13.0, 13.0)),
        2.0,
        stroke,
        egui::StrokeKind::Inside,
    );
    painter.line(
        vec![
            at(3.5, 9.0),
            at(1.5, 9.0),
            at(1.5, 1.5),
            at(9.0, 1.5),
            at(9.0, 3.5),
        ],
        stroke,
    );
}

/// Width of a list marker's slot: four body spaces, as `reserve_list_marker`
/// allocates.
pub fn list_marker_width(ui: &Ui) -> f32 {
    (width_body_space(ui) * 4.0).max(task_box_size(height_body(ui)))
}

/// How far in a list item's text is from its marker's place, and how much
/// further in the marker of an item one level deeper is, with
/// `indentation_spaces` set to `spaces`: for an app that edits a list where it
/// is drawn.
pub fn list_insets(ui: &Ui, spaces: usize) -> [f32; 2] {
    let marker = list_marker_width(ui) + LIST_MARKER_GAP;
    [marker, marker + body_spaces_width(ui, spaces)]
}

/// The room after a list marker's slot.
pub const LIST_MARKER_GAP: f32 = 4.0;

/// The side of a task's checkbox beside text `raw` points high. A face with
/// narrow spaces, as md-viewer's book face, has less than that in four.
fn task_box_size(raw: f32) -> f32 {
    (raw * 0.75).round()
}

/// Width of `count` body spaces, the unit of list indentation.
pub fn body_spaces_width(ui: &Ui, count: usize) -> f32 {
    width_body_space(ui) * count as f32
}

/// Paint the marker of a right-to-left list item (#108), whose slot sits to
/// the right of the item text: `slot_left` is the slot's edge next to the text.
///
/// The item text is already laid out, so its first row's baseline and the
/// x-height of its format are known and passed in, rather than predicted from
/// the cursor as `paint_list_marker` must. A number is drawn as `.1`, the
/// visual order a right-to-left line gives `1.`, with its left edge at
/// `slot_left` so it sits next to the text, as the left-to-right number sits
/// with its right edge next to the text.
pub fn paint_rtl_list_marker(
    ui: &Ui,
    slot_left: f32,
    kind: &ListMarkerKind,
    baseline_y: f32,
    x_height: f32,
    font: egui::FontId,
) -> Option<egui::Rect> {
    let raw = height_body(ui);
    let color = ui.visuals().strong_text_color();
    let centre_x = slot_left + list_marker_width(ui) / 2.0;
    let optical_centre_y = baseline_y - x_height / 2.0;
    match kind {
        ListMarkerKind::Bullet => {
            ui.painter()
                .circle_filled(egui::pos2(centre_x, optical_centre_y), raw / 6.0, color);
        }
        ListMarkerKind::BulletHollow => {
            ui.painter().circle(
                egui::pos2(centre_x, optical_centre_y),
                raw / 6.0,
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(0.6_f32, color),
            );
        }
        ListMarkerKind::Task(checked) => {
            let size = task_box_size(raw);
            let centre = egui::pos2(slot_left + size * 0.5, optical_centre_y);
            let rect = egui::Rect::from_center_size(centre, Vec2::splat(size));
            paint_task_box(ui, rect, *checked);
            return Some(rect);
        }
        ListMarkerKind::Number(number) => {
            let galley = ui
                .painter()
                .layout_no_wrap(format!(".{number}"), font, color);
            let row = galley.rows.first()?;
            let glyph = row.glyphs.first()?;
            let baseline_offset = row.pos.y + glyph.pos.y;
            let pos = egui::pos2(slot_left, baseline_y - baseline_offset);
            ui.painter().add(epaint::TextShape::new(pos, galley, color));
        }
    }
    None
}

/// Where the item text's first line will paint its baseline, and how tall a
/// lowercase `x` is under that format, both in ui coordinates.
///
/// The reference galley reproduces what `Label::layout_in_ui` does to the job
/// it lays out on a wrapping horizontal row: `first_row_min_height` from the
/// cursor's current height, the job's `valign` (`ui.text_valign()` without a
/// format; the text's own, which is top after a tall inline image in the row,
/// devlog 150), and the format's own line height. The row box that drives
/// glyph placement is
/// `max(cursor height, line height)` — so this must run after every widget
/// sharing the marker's line has been allocated, right before the text's own
/// label.
fn first_line_baseline(
    ui: &Ui,
    slot: &ListMarkerSlot,
    format: Option<&egui::TextFormat>,
) -> (f32, f32) {
    let cursor_top = ui.cursor().top();
    let format = format.cloned().unwrap_or_else(|| egui::TextFormat {
        font_id: TextStyle::Body.resolve(ui.style()),
        line_height: Some(slot.box_height),
        valign: ui.text_valign(),
        ..egui::TextFormat::default()
    });
    let job = egui::text::LayoutJob {
        text: "x".to_owned(),
        sections: vec![egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: egui::text::ByteIndex(0)..egui::text::ByteIndex(1),
            format,
        }],
        first_row_min_height: ui.cursor().height(),
        halign: egui::Align::LEFT,
        justify: false,
        wrap: egui::text::TextWrapping::default(),
        ..egui::text::LayoutJob::default()
    };
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let row = galley.rows.first().expect("galleys are never empty");
    let glyph = row
        .glyphs
        .first()
        .expect("a one-character job lays out one glyph");
    let baseline_offset = row.pos.y + glyph.pos.y;
    (cursor_top + baseline_offset, glyph.uv_rect.size.y)
}

/// Reserve and immediately paint a bullet marker.
///
/// The code generated by `egui_commonmark_macros` has no render state to defer
/// a paint with, so it cannot wait for the item text's layout. Positioning from
/// the live cursor is still exact whenever the item text directly follows the
/// marker on the same line.
pub fn bullet_point(ui: &mut Ui, row_height: f32) {
    let slot = reserve_list_marker(ui, row_height);
    paint_list_marker(ui, &slot, &ListMarkerKind::Bullet, None);
}

pub fn bullet_point_hollow(ui: &mut Ui, row_height: f32) {
    let slot = reserve_list_marker(ui, row_height);
    paint_list_marker(ui, &slot, &ListMarkerKind::BulletHollow, None);
}

pub fn number_point(ui: &mut Ui, number: &str, row_height: f32) {
    let slot = reserve_list_marker(ui, row_height);
    paint_list_marker(ui, &slot, &ListMarkerKind::Number(number.to_owned()), None);
}

#[inline]
pub fn footnote_start(ui: &mut Ui, note: &str) {
    footnote_reference(ui, note, false);
}

/// A footnote reference. With `linked` (its definition exists) it is
/// clickable and drawn in the link colour (devlog 177).
pub fn footnote_reference(ui: &mut Ui, note: &str, linked: bool) -> egui::Response {
    let mut text = RichText::new(note).raised().strong().small();
    if linked {
        text = text.color(ui.visuals().hyperlink_color);
    }
    let response = ui.add(egui::Label::new(text).sense(if linked {
        Sense::click()
    } else {
        Sense::hover()
    }));
    if linked {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn footnote(ui: &mut Ui, text: &str) {
    footnote_number(ui, text, false);
}

/// A footnote definition's number. With `linked` (it has a reference) it
/// is clickable, leading back to the reference (devlog 177).
pub fn footnote_number(ui: &mut Ui, text: &str, linked: bool) -> egui::Response {
    let font = TextStyle::Small.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(format!("{text}."), font, egui::Color32::PLACEHOLDER);
    // Four spaces, or wider for a long label, which would otherwise be
    // drawn left of the column.
    let gap = width_body_space(ui) * 1.5;
    let width = (width_body_space(ui) * 4.0).max(galley.size().x + gap);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, height_body(ui)),
        if linked {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let color = if linked && response.hovered() {
        ui.visuals().hyperlink_color
    } else {
        ui.visuals().strong_text_color()
    };
    // On the baseline of the text, with a space before it.
    let baseline = |galley: &egui::Galley| {
        let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
        glyph.map_or(0.0, |glyph| glyph.pos.y)
    };
    let body = TextStyle::Body.resolve(ui.style());
    let body = ui
        .painter()
        .layout_no_wrap("1".to_owned(), body, egui::Color32::PLACEHOLDER);
    let at =
        rect.right_top() + egui::vec2(-galley.size().x - gap, baseline(&body) - baseline(&galley));
    ui.painter().galley(at, galley, color);
    if linked {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Back to reference")
    } else {
        response
    }
}

fn height_body(ui: &Ui) -> f32 {
    ui.text_style_height(&TextStyle::Body)
}

fn width_body_space(ui: &Ui) -> f32 {
    let id = TextStyle::Body.resolve(ui.style());
    ui.fonts_mut(|f| f.glyph_width(&id, ' '))
}

/// Label of a code block's copy button.
///
/// egui 0.37 no longer ships `emoji-icon-font` by default, and the previous
/// glyph (U+1F5D0) is in no font that remains, so it painted as a missing-glyph
/// box. U+1F4CB is what egui's own widgets use for copy, and it is in the
/// common emoji fonts. U+FE0E asks for the monochrome text presentation, so the
/// button keeps the plain look of the old icon instead of a colour emoji.
pub const COPY_ICON: &str = "\u{1F4CB}\u{FE0E}";

/// Label of a code block's copy button right after its text was copied.
pub const COPIED_ICON: &str = "\u{2714}";

/// Enhanced/specialized version of egui's code blocks. This one features copy button and borders.
/// Uses selectable Label instead of TextEdit to allow text selection across code block boundaries.
/// Temp-memory key under which the renderer tells [`code_block`] that the
/// column already leaves a gutter for a floating scrollbar.
#[doc(hidden)]
pub fn scrollbar_clear_id(block_id: egui::Id) -> egui::Id {
    block_id.with("scrollbar_clear")
}

/// Returns the rect of the code's text: one row per line, since code does
/// not wrap.
pub fn code_block(
    ui: &mut Ui,
    text: &str,
    layout_job: egui::text::LayoutJob,
    max_width: f32,
    id: egui::Id,
) -> egui::Rect {
    code_block_with_line_numbers(ui, text, layout_job, max_width, id, false).rect
}

/// The text of a code block's line-number gutter: `1` to `lines`, one per
/// row, right-aligned to the widest number (devlog 189). The gutter is laid
/// out in the code's own monospace font, so equal-width digits line up.
pub fn line_number_gutter_text(lines: usize) -> String {
    let width = lines.max(1).to_string().len();
    (1..=lines.max(1))
        .map(|n| format!("{n:>width$}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The number of lines a code block's text shows: its trailing newline ends
/// the last line rather than starting another.
pub fn code_block_line_count(text: &str) -> usize {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.split('\n').count()
}

/// Paint the line numbers of a code block left of its text, in the format of
/// the code's first section (font and line height), so each number sits on
/// its line. Painted, not a label: selecting the code never takes the numbers.
fn line_number_gutter(ui: &mut Ui, lines: usize, format: &egui::TextFormat) {
    let mut job = egui::text::LayoutJob::default();
    let mut number_format = format.clone();
    number_format.color = ui.visuals().weak_text_color();
    number_format.background = egui::Color32::TRANSPARENT;
    job.append(&line_number_gutter_text(lines), 0.0, number_format);
    job.wrap.max_width = f32::INFINITY;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    // One em between the numbers and the code: the reading column sets the
    // item spacing to 0, so nothing else separates them.
    let gap = format.font_id.size;
    let (rect, _) =
        ui.allocate_exact_size(galley.size() + egui::vec2(gap, 0.0), egui::Sense::hover());
    ui.painter()
        .galley(rect.min, galley, ui.visuals().weak_text_color());
}

/// [`code_block`], with a gutter of line numbers on the left when
/// `line_numbers` is set (devlog 189). The returned response is the code text's
/// own, as without numbers: its rows are what the scroll anchor measures.
pub fn code_block_with_line_numbers(
    ui: &mut Ui,
    text: &str,
    mut layout_job: egui::text::LayoutJob,
    _max_width: f32,
    id: egui::Id,
    line_numbers: bool,
) -> egui::Response {
    let gutter_format = line_numbers
        .then(|| layout_job.sections.first().map(|s| s.format.clone()))
        .flatten();
    let line_count = code_block_line_count(text);
    let text = text.strip_suffix('\n').unwrap_or(text);

    let box_lines = crate::box_lines::take(&mut layout_job);

    // Use a Frame with horizontal scroll for wide code blocks.
    // All code blocks use the same width with horizontal scrolling
    // for content that exceeds it.
    // The frame has the block's colour: a scroll area fades its edges to the
    // ground its frame says it is on (md-viewer devlog 279).
    let frame_response = egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(ui.style().noninteractive().corner_radius)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            // Force all code blocks to fill the available width, but never
            // wider than what is visible: the CentralPanel's clip spans the
            // whole window (egui clips only side panels to their own rect),
            // so an unclamped fill used to paint over the right sidebar.
            let visible_width = (ui.clip_rect().right() - ui.max_rect().left()).max(0.0);
            ui.set_min_width(ui.available_width().min(visible_width));
            let code = |ui: &mut Ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(id)
                    .show(ui, |ui| {
                        let noted = crate::text_places::wanted(ui).then(|| {
                            let mut job = layout_job.clone();
                            job.wrap.max_width = f32::INFINITY;
                            job
                        });
                        let label = ui.add(
                            egui::Label::new(layout_job)
                                .selectable(true)
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                        if let Some(lines) = box_lines {
                            lines.paint(ui, label.rect.min);
                        }
                        if let Some(job) = noted {
                            crate::text_places::note_code(ui, &label, job);
                        }
                        label
                    })
                    .inner
            };
            match gutter_format {
                // Top-aligned, so the first number and the first line of
                // code share their row top.
                Some(format) => {
                    ui.horizontal_top(|ui| {
                        line_number_gutter(ui, line_count, &format);
                        code(ui)
                    })
                    .inner
                }
                None => code(ui),
            }
        });

    let frame_rect = frame_response.response.rect;

    // Copy icon, in a slot at the block's top-right corner (#256).
    //
    // The slot is right-aligned and as wide as the block, so the label never
    // wraps. It used to be `ui.put` into a zero-size rect: the button was
    // measured against zero available width, its label ("📋" + U+FE0E)
    // wrapped onto two rows, and the hover frame came out twice as tall as
    // the icon.
    //
    // The slot also keeps clear of a floating scrollbar. egui's default bars
    // float over the content, and with Full Width a code block reaches the
    // pane's right edge, so the right half of the button sat under the bar
    // and a click there went to the scrollbar instead of copying. Inside the
    // renderer's own scroll area the column already leaves a gutter for the
    // bar (devlog 111), and reserving it here too left the button short of
    // the corner (devlog 112).
    let column_clears_bar =
        ui.data(|d| d.get_temp::<bool>(scrollbar_clear_id(id)).unwrap_or(false));
    let spacing = ui.spacing();
    let scroll = spacing.scroll;
    let bar_reach = if scroll.floating && !column_clears_bar {
        scroll.bar_width + scroll.bar_outer_margin
    } else {
        0.0
    };
    let slot = egui::Rect::from_min_max(
        egui::pos2(
            frame_rect.left(),
            frame_rect.top() + spacing.button_padding.y * 2.0,
        ),
        egui::pos2(
            frame_rect.right() - bar_reach - spacing.button_padding.x,
            frame_rect.bottom(),
        ),
    );

    // Show COPIED_ICON instead of COPY_ICON while the copied text's button stays hovered
    let persistent_id = ui.make_persistent_id(frame_response.response.id);
    let copied_icon = ui.memory_mut(|m| *m.data.get_temp_mut_or_default::<bool>(persistent_id));

    let copy_button = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(slot)
                .layout(egui::Layout::right_to_left(egui::Align::TOP)),
            |ui| {
                ui.add(
                    // The text sizes and names the button; the icon drawn
                    // over it does not depend on the fonts installed.
                    egui::Button::new(
                        egui::RichText::new(if copied_icon { COPIED_ICON } else { COPY_ICON })
                            .color(egui::Color32::TRANSPARENT),
                    )
                    .small()
                    .frame(false)
                    .fill(egui::Color32::TRANSPARENT),
                )
            },
        )
        .inner
        .on_hover_cursor(
            ui.visuals()
                .interact_cursor
                .unwrap_or(egui::CursorIcon::Default),
        );
    let copy_button = copy_button.accessible_name(if copied_icon { "Copied" } else { "Copy code" });
    paint_copy_icon(ui, &copy_button, copied_icon);
    // Update icon state in persistent memory
    if copied_icon && !copy_button.hovered() {
        ui.memory_mut(|m| *m.data.get_temp_mut_or_default(persistent_id) = false);
    }
    if !copied_icon && copy_button.clicked() {
        ui.memory_mut(|m| *m.data.get_temp_mut_or_default(persistent_id) = true);
    }

    // Copy full code block text when button clicked
    if copy_button.clicked() {
        ui.ctx().copy_text(text.to_owned());
    }
    frame_response.inner
}

/// The space after an [`ImmutableCheckbox`]'s box.
pub const IMMUTABLE_CHECKBOX_GAP: f32 = 4.0;

// Stripped down version of egui's Checkbox. The only difference is that this
// creates a noninteractive checkbox. ui.add_enabled could have been used instead,
// but it makes the checkbox too grey.
pub struct ImmutableCheckbox<'a> {
    checked: &'a mut bool,
}

impl<'a> ImmutableCheckbox<'a> {
    pub fn without_text(checked: &'a mut bool) -> Self {
        ImmutableCheckbox { checked }
    }
}

impl egui::Widget for ImmutableCheckbox<'_> {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let ImmutableCheckbox { checked } = self;

        let spacing = &ui.spacing();
        let icon_width = spacing.icon_width;

        // As wide as the box and its gap, not as egui's touch target: the
        // text follows it.
        let desired_size = egui::vec2(
            icon_width + IMMUTABLE_CHECKBOX_GAP,
            spacing.interact_size.y.max(icon_width),
        );
        let (rect, response) = ui.allocate_exact_size(desired_size, Sense::click());

        if ui.is_rect_visible(rect) {
            let box_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.center().y - icon_width * 0.5),
                Vec2::splat(icon_width),
            );
            paint_task_box(ui, box_rect, *checked);
        }

        response
    }
}

pub fn blockquote(ui: &mut Ui, accent: egui::Color32, add_contents: impl FnOnce(&mut Ui)) {
    let start = ui.painter().add(egui::Shape::Noop);
    let response = blockquote_frame(true).show(ui, add_contents).response;
    paint_blockquote_bar(ui, start, response.rect, accent);
}

/// The frame a blockquote's content is laid out in. A pass that starts
/// further in the quote (devlog 136) is not `from_start` and has no room above.
pub fn blockquote_frame(from_start: bool) -> egui::Frame {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            top: if from_start { QUOTE_PAD } else { 0 },
            ..Default::default()
        })
        // offset the frame so that we can use the space for the horizontal line and other stuff
        // By not using a separator we have better control
        .outer_margin(egui::Margin {
            left: 10,

            ..Default::default()
        })
}

/// Paint a blockquote's bar into the `start` placeholder, along the left edge
/// of the frame's `rect`.
pub fn paint_blockquote_bar(
    ui: &Ui,
    start: egui::layers::ShapeIdx,
    rect: egui::Rect,
    accent: egui::Color32,
) {
    // FIXME: Add some rounding
    ui.painter().set(
        start,
        egui::epaint::Shape::line_segment(
            [
                egui::pos2(rect.left_top().x, rect.left_top().y),
                egui::pos2(rect.left_bottom().x, rect.left_bottom().y),
            ],
            egui::Stroke::new(3.0_f32, accent),
        ),
    );
}

#[cfg(test)]
mod line_number_tests {
    use super::*;

    #[test]
    fn numbers_are_right_aligned_to_the_widest() {
        assert_eq!(line_number_gutter_text(3), "1\n2\n3");
        let ten = line_number_gutter_text(10);
        let rows: Vec<&str> = ten.split('\n').collect();
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0], " 1");
        assert_eq!(rows[9], "10");
        assert!(rows.iter().all(|r| r.len() == 2));
        assert_eq!(line_number_gutter_text(100).split('\n').next(), Some("  1"));
    }

    #[test]
    fn the_trailing_newline_ends_the_last_line() {
        assert_eq!(code_block_line_count("a\nb\n"), 2);
        assert_eq!(code_block_line_count("a\nb"), 2);
        assert_eq!(code_block_line_count("a\n\nb\n"), 3);
        assert_eq!(code_block_line_count(""), 1);
    }
}
