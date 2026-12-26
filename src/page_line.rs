// SPDX-License-Identifier: GPL-3.0-or-later
//! The line a sidebar is dragged by (devlogs 263, 271, 281): short and always
//! in sight, faint in the middle of the edge while nobody needs it, and
//! clearer and level with the pointer once that is near.

use crate::egui::{self, epaint, pos2, Color32, Pos2, Rect};

/// Half the line's height, and half of the part that does not fade.
const REACH: f32 = 40.0;
const SOLID: f32 = 14.0;
const THICK: f32 = 3.0;
/// From how far away the pointer brings it up.
const NEAR: f32 = 40.0;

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
/// the page has there.
pub(crate) fn paint(ui: &egui::Ui, x: f32, area: Rect, held: &egui::Response) {
    let ctx = ui.ctx();
    let visuals = ui.visuals();
    let painter = ui.painter();
    let y = area.y_range().shrink(REACH.min(area.height() / 2.0));
    let taken = held.hovered() || held.dragged();
    // Not for a pointer that drags something else or is over a menu.
    let near = ctx.input(|i| i.pointer.latest_pos()).filter(|p| {
        let free = !ctx.input(|i| i.pointer.any_down())
            && ctx
                .layer_id_at(*p)
                .is_none_or(|layer| layer.order == egui::Order::Background);
        taken || free && area.y_range().contains(p.y) && (p.x - x).abs() < NEAR
    });
    let level = near.map_or(area.center().y, |p| y.clamp(p.y));
    let level = ctx.animate_value_with_time(held.id.with("level"), level, 0.12);
    let share = match near {
        _ if taken => 0.75,
        Some(p) => egui::lerp(0.55..=0.28, (p.x - x).abs() / NEAR),
        None => 0.28,
    };
    let share = ctx.animate_value_with_time(held.id.with("share"), share, 0.12);
    faded(painter, pos2(x, level), visuals.panel_fill, THICK + 2.0);
    // Who uses the keyboard has no pointer to look at.
    let colour = if held.has_focus() && !taken {
        visuals.hyperlink_color
    } else {
        mixed(visuals, share)
    };
    faded(painter, pos2(x, level), colour, THICK);
}
