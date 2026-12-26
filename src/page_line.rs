//! The line a sidebar is dragged by (devlogs 263, 271, 281, 286): short, level
//! with the pointer, and only there once that has rested on the edge.

use crate::egui::{self, epaint, pos2, Color32, Pos2, Rect};

/// Half the line's height, and half of the part that does not fade.
const REACH: f32 = 40.0;
const SOLID: f32 = 14.0;
const THICK: f32 = 3.0;
/// How long the pointer rests on the edge before the line comes, in seconds:
/// one that only crosses it brings nothing up.
const REST: f64 = 0.3;
const FADE: f32 = 0.15;

/// A line `REACH` up and down from `at` that fades at both ends.
fn faded(painter: &egui::Painter, at: Pos2, colour: Color32, thick: f32) {
    let pixel = 1.0 / painter.pixels_per_point();
    let left = ((at.x - thick / 2.0) / pixel).round() * pixel;
    let mut mesh = epaint::Mesh::default();
    for (y, colour) in [
        (-REACH, Color32::TRANSPARENT),
        (-SOLID, colour),
        (SOLID, colour),
        (REACH, Color32::TRANSPARENT),
    ] {
        mesh.colored_vertex(pos2(left, at.y + y), colour);
        mesh.colored_vertex(pos2(left + thick, at.y + y), colour);
    }
    for row in [0, 2, 4] {
        mesh.add_triangle(row, row + 1, row + 2);
        mesh.add_triangle(row + 1, row + 2, row + 3);
    }
    painter.add(mesh);
}

fn mixed(visuals: &egui::Visuals, share: f32) -> Color32 {
    visuals
        .panel_fill
        .lerp_to_gamma(visuals.text_color(), share)
}

/// Draw the line at `x`, the edge of the document area `area`, over whatever
/// the page has there. The pointer's shape says at once that something can be
/// dragged; the line follows when it stays.
pub(crate) fn paint(ui: &egui::Ui, x: f32, area: Rect, held: &egui::Response) {
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let taken = held.dragged();
    let (since, place) = (held.id.with("since"), held.id.with("level"));
    let over = held.hovered() || taken;
    let rested = ctx.data_mut(|data| {
        if !over {
            data.remove::<f64>(since);
            return None;
        }
        Some(now - *data.get_temp_mut_or(since, now))
    });
    if let Some(wait) = rested
        .map(|rested| REST - rested)
        .filter(|wait| *wait > 0.0)
    {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }
    let focused = held.has_focus();
    let shown = taken || focused || rested.is_some_and(|rested| rested >= REST);
    let share = ctx.animate_bool_with_time(held.id.with("shown"), shown, FADE);
    let firm = ctx.animate_bool_with_time(held.id.with("firm"), taken, FADE);
    if share == 0.0 {
        return;
    }
    // Level with the pointer, and where it was left while it fades.
    let pointer = ctx.input(|i| i.pointer.latest_pos()).filter(|_| over);
    let level = ctx.data_mut(|data| {
        let level = data.get_temp_mut_or(place, area.center().y);
        if let Some(pointer) = pointer {
            *level = pointer.y;
        }
        *level
    });
    let level = area
        .y_range()
        .shrink(REACH.min(area.height() / 2.0))
        .clamp(level);
    let visuals = ui.visuals();
    // Who uses the keyboard has no pointer to look at.
    let colour = if focused && !over {
        visuals.hyperlink_color
    } else {
        mixed(visuals, egui::lerp(0.55..=0.75, firm))
    };
    let painter = ui.painter();
    let at = pos2(x, level);
    let around = visuals.panel_fill.gamma_multiply(share);
    faded(painter, at, around, THICK + 2.0);
    faded(painter, at, colour.gamma_multiply(share), THICK);
}
